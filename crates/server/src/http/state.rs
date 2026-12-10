use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};

use anyhow::{Context, anyhow};
use lumen_engine::render::{OutputFormat, RenderConfig, SequenceLimits};
use lumen_ffmpeg::QualityConfig;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::{
    MediaClient, QueueSpot, RenderJobError, RenderRecord, RenderStatus, assets::AssetStore,
};

use super::Args;

#[derive(Clone)]
pub(super) struct AppState {
    pub api_token: Option<String>,
    pub assets: AssetStore,
    pub media_client: MediaClient,
    pub progress_min_delta: f32,
    pub max_text_glyphs: usize,
    pub quality: Arc<QualityConfig>,
    pub sequence_limits: SequenceLimits,
    pub render_config: RenderConfig,
    pub render_slots: Arc<Semaphore>,
    /// Checks that may run at once, as many as renders. Later checks wait for one to end.
    pub check_slots: Arc<Semaphore>,
    /// Checks that may wait or run at once, as many as renders that may. Taken before the body is
    /// read, so a check past it is refused without being parsed.
    pub check_admissions: Arc<Semaphore>,
    queued_renders: Arc<AtomicUsize>,
    max_queued_renders: usize,
    renders: Arc<Mutex<RenderRegistry>>,
    retained_renders: usize,
    /// Where finished renders are kept, one file each.
    render_dir: Arc<tempfile::TempDir>,
}

impl AppState {
    /// Fails when the quality config doesn't load, the media directory can't be opened or the
    /// directory for finished renders can't be created in the render's temporary directory.
    pub fn new(args: Args, render_config: RenderConfig) -> anyhow::Result<Self> {
        let temp_dir = render_config
            .temp_dir
            .clone()
            .unwrap_or_else(std::env::temp_dir);
        let render_dir = tempfile::Builder::new()
            .prefix("lumen-server-renders-")
            .tempdir_in(&temp_dir)
            .with_context(|| {
                format!(
                    "failed to create a directory for finished renders in `{}`",
                    temp_dir.display()
                )
            })?;
        let assets = AssetStore::open(
            &args.media_dir,
            args.media_ttl,
            args.media_max_bytes,
            args.media_max_pending.get(),
        )
        .with_context(|| {
            format!(
                "failed to open the media directory `{}`",
                args.media_dir.display()
            )
        })?;
        let quality = QualityConfig::load(
            args.quality_config
                .as_deref()
                .filter(|path| !path.as_os_str().is_empty()),
        )
        .map_err(|error| anyhow!(error))?;
        Ok(Self {
            api_token: args.token,
            assets,
            media_client: MediaClient::new(args.allowed_media_hosts)?,
            progress_min_delta: args.progress_min_delta,
            max_text_glyphs: args.max_text_glyphs as usize,
            quality: Arc::new(quality),
            sequence_limits: SequenceLimits {
                max_frames: args.max_sequence_frames,
                max_bytes: args.max_sequence_bytes,
            },
            render_config,
            render_slots: Arc::new(Semaphore::new(args.max_concurrent_renders.get())),
            check_slots: Arc::new(Semaphore::new(args.max_concurrent_renders.get())),
            check_admissions: Arc::new(Semaphore::new(
                args.max_concurrent_renders
                    .get()
                    .saturating_add(args.max_queued_renders)
                    .min(Semaphore::MAX_PERMITS),
            )),
            queued_renders: Arc::new(AtomicUsize::new(0)),
            max_queued_renders: args.max_queued_renders,
            renders: Arc::new(Mutex::new(RenderRegistry::default())),
            retained_renders: args.retained_renders.get(),
            render_dir: Arc::new(render_dir),
        })
    }

    /// Where render `id` writes its finished output.
    pub fn render_destination(&self, id: &str, format: OutputFormat) -> PathBuf {
        self.render_dir
            .path()
            .join(format!("{id}.{}", format.extension()))
    }

    /// Registers `record` and spawns its render task atomically, returning `None` once
    /// [`shut_down`](Self::shut_down) has begun so no task can miss cancellation or the drain.
    pub fn start_render(
        &self,
        record: RenderRecord,
        spawn: impl FnOnce(Arc<RenderRecord>) -> tokio::task::JoinHandle<()>,
    ) -> Option<Arc<RenderRecord>> {
        let mut registry = self.registry();
        if registry.shutting_down {
            return None;
        }
        let record = Arc::new(record);
        registry
            .records
            .insert(record.id.clone(), Arc::clone(&record));
        registry.tasks.retain(|task| !task.is_finished());
        registry.tasks.push(spawn(Arc::clone(&record)));
        Some(record)
    }

    /// Stops accepting new renders, cancels every render that hasn't ended, waits for active
    /// render tasks to exit, and deletes every finished render's file with the directory that
    /// holds them.
    pub async fn shut_down(&self) {
        let handles = {
            let mut registry = self.registry();
            registry.shutting_down = true;
            for record in registry.records.values() {
                record.cancellation.cancel();
            }
            std::mem::take(&mut registry.tasks)
        };
        for handle in handles {
            let _ = handle.await;
        }
        if let Err(error) = std::fs::remove_dir_all(self.render_dir.path())
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "failed to remove finished renders directory");
        }
    }

    /// Takes a render slot if one is free, and otherwise a place in the queue for one. `None` when
    /// `--max-queued-renders` renders are already waiting.
    pub fn reserve_render(&self) -> Option<RenderTicket> {
        if let Ok(permit) = Arc::clone(&self.render_slots).try_acquire_owned() {
            return Some(RenderTicket::Running(permit));
        }
        self.queued_renders
            .try_update(Ordering::AcqRel, Ordering::Acquire, |queued| {
                (queued < self.max_queued_renders).then_some(queued + 1)
            })
            .ok()?;
        Some(RenderTicket::Waiting(QueueSpot::new(Arc::clone(
            &self.queued_renders,
        ))))
    }

    pub fn max_queued_renders(&self) -> usize {
        self.max_queued_renders
    }

    #[cfg(test)]
    pub fn insert(&self, record: RenderRecord) -> Arc<RenderRecord> {
        let record = Arc::new(record);
        self.registry()
            .records
            .insert(record.id.clone(), Arc::clone(&record));
        record
    }

    pub fn get(&self, id: &str) -> Option<Arc<RenderRecord>> {
        self.registry().records.get(id).cloned()
    }

    /// Ends a render in `status`, which every current and later subscriber sees, and drops the
    /// oldest finished renders beyond the retained count, deleting their files.
    pub fn finish(&self, record: &RenderRecord, status: RenderStatus) {
        let mut registry = self.registry();
        record.status.send_replace(status);
        registry.retain_finished(&record.id, self.retained_renders);
    }

    /// Ends a render as failed at the progress it had reached, or as cancelled when `error` says
    /// it was.
    pub fn fail(&self, record: &RenderRecord, error: RenderJobError) {
        let progress = record.status.borrow().progress();
        let status = if error.is_cancelled() {
            RenderStatus::Cancelled { error, progress }
        } else {
            RenderStatus::Failed { error, progress }
        };
        self.finish(record, status);
    }

    /// Asks a render that hasn't ended to stop. A queued render ends here and never starts, and
    /// its place in the queue is free before it ends; a running one ends when its task sees the
    /// request, at its next frame boundary.
    pub fn cancel(&self, record: &RenderRecord) {
        if record.status.borrow().is_terminal() {
            return;
        }
        record.cancellation.cancel();
        let mut registry = self.registry();
        let ended = record.status.send_if_modified(|status| {
            let queued = matches!(status, RenderStatus::Queued);
            if queued {
                record.release_queue_spot();
                *status = RenderStatus::Cancelled {
                    error: RenderJobError::cancelled(),
                    progress: 0.0,
                };
            }
            queued
        });
        if ended {
            registry.retain_finished(&record.id, self.retained_renders);
        }
    }

    fn registry(&self) -> MutexGuard<'_, RenderRegistry> {
        self.renders.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What lets a render start: a free slot, or a place in the queue for one.
pub(super) enum RenderTicket {
    Running(OwnedSemaphorePermit),
    Waiting(QueueSpot),
}

#[derive(Default)]
struct RenderRegistry {
    records: HashMap<String, Arc<RenderRecord>>,
    finished: VecDeque<String>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
    shutting_down: bool,
}

impl RenderRegistry {
    fn retain_finished(&mut self, id: &str, retained: usize) {
        self.finished.push_back(id.to_string());
        while self.finished.len() > retained {
            if let Some(oldest) = self.finished.pop_front()
                && let Some(record) = self.records.remove(&oldest)
                && let Some(artifact) = record.status.borrow().artifact()
            {
                artifact.file.remove();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    fn state(args: &[&str]) -> AppState {
        let media = tempfile::tempdir().unwrap();
        let media = media.path().to_str().unwrap();
        AppState::new(
            Args::parse_from(
                ["lumen-server", "--media-dir", media]
                    .into_iter()
                    .chain(args.iter().copied()),
            ),
            RenderConfig::default(),
        )
        .unwrap()
    }

    fn record(id: &str) -> RenderRecord {
        RenderRecord::new(id.to_string(), String::new(), String::new())
    }

    fn failure() -> RenderJobError {
        RenderJobError::new(lumen_server_api::ErrorCode::RenderFailed, "failed", false)
    }

    #[tokio::test]
    async fn a_subscriber_still_gets_the_end_of_a_render_that_was_evicted() {
        let state = state(&["--retained-renders", "1"]);
        let first = state.insert(record("first"));
        let mut socket = first.status.subscribe();

        state.fail(&first, failure());
        let second = state.insert(record("second"));
        state.fail(&second, failure());
        drop(first);

        assert!(state.get("first").is_none());
        socket.changed().await.unwrap();
        assert!(socket.borrow_and_update().is_terminal());
    }

    #[test]
    fn cancelling_a_queued_render_frees_its_place_in_the_queue_at_once() {
        let state = state(&["--max-concurrent-renders", "1", "--max-queued-renders", "1"]);
        let _running = state.reserve_render().unwrap();
        let Some(RenderTicket::Waiting(spot)) = state.reserve_render() else {
            panic!("the slot is taken, so the render queues");
        };
        let queued = state.insert(record("queued"));
        queued.hold_queue_spot(spot);
        assert!(state.reserve_render().is_none(), "the queue is full");

        state.cancel(&queued);
        state.cancel(&queued);

        assert!(matches!(
            state.reserve_render(),
            Some(RenderTicket::Waiting(_))
        ));
        assert!(queued.status.borrow().is_terminal());
    }

    #[test]
    fn a_failed_render_keeps_the_progress_it_reached() {
        let state = state(&[]);
        let record = state.insert(record("r"));
        let mut woken_at = 0.0;
        record.set_frame(50, 100, 0.02, &mut woken_at);
        let reached = record.status.borrow().progress();

        state.fail(&record, failure());

        assert!(reached > 0.05 && reached < 0.99, "{reached}");
        assert_eq!(record.status.borrow().progress(), reached);
    }

    #[test]
    fn frames_wake_sockets_per_stage_and_delta_but_always_update_the_status() {
        let record = record("r");
        let mut socket = record.status.subscribe();
        let mut woken_at = 0.0;

        record.set_frame(1, 100, 0.1, &mut woken_at);
        assert!(
            socket.has_changed().unwrap(),
            "the first frame changes the stage"
        );
        socket.borrow_and_update();

        record.set_frame(2, 100, 0.1, &mut woken_at);
        assert!(!socket.has_changed().unwrap(), "a small step stays quiet");
        assert!(matches!(
            *socket.borrow(),
            RenderStatus::Rendering { frame: 2, .. }
        ));

        record.set_frame(20, 100, 0.1, &mut woken_at);
        assert!(socket.has_changed().unwrap(), "a large step wakes sockets");
    }

    #[tokio::test]
    async fn shut_down_waits_for_tracked_render_tasks_and_refuses_new_ones() {
        let state = state(&[]);
        let dir = state.render_destination("r", OutputFormat::Mp4);
        let saw_dir_alive = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = Arc::clone(&saw_dir_alive);
        let dir_for_task = dir.parent().unwrap().to_path_buf();
        assert!(
            state
                .start_render(record("r"), move |task_record| {
                    tokio::spawn(async move {
                        task_record.cancellation.cancelled().await;
                        flag.store(dir_for_task.exists(), Ordering::SeqCst);
                    })
                })
                .is_some()
        );

        state.shut_down().await;

        assert!(saw_dir_alive.load(Ordering::SeqCst));
        assert!(!dir.parent().unwrap().exists());
        assert!(
            state
                .start_render(record("late"), |_| panic!("must not spawn after shut_down"))
                .is_none()
        );
    }
}
