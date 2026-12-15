use std::{
    fs,
    ops::Range,
    panic,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crate::{
    composition::Composition,
    gpu::{DEFAULT_MAX_TEXT_GLYPHS, GpuCompositionRenderer, NodeTiming, OutputAlpha},
};
use lumen_ffmpeg::{EncodeCodec, QualityConfig, QualityRequest, VideoEncoderChoice};

use super::{
    CancelToken, Error, ErrorCode, OutputFormat, RenderOptions, RenderOutput, RenderProgress,
    SequenceLimits,
    archive::{ArchiveError, StoredZip},
    encode_target::{EncodeTarget, audio_render_failed},
    encoder::encode_composited_audio,
    image_render::ImageRender,
    job::{FrameJob, HeldRenderer, Job, OpenTiming, RendererConfig, RendererOpen},
    media::{LocalMediaStore, media_root},
    output::{self, archive_frame_name},
    resolve_encoder,
    session::RenderSession,
};

/// What [`render_project`] produced: the bytes of a file in `format`, which for a sequence is the
/// ZIP of its frames. [`OutputFormat::content_type`] and [`OutputFormat::extension`] describe it.
#[derive(Debug, Clone)]
pub struct RenderedOutput {
    pub format: OutputFormat,
    pub bytes: Vec<u8>,
}

/// Renders `composition` as `options.output` says: an MP4, MOV or WebM, a PNG or JPEG of one frame, or a ZIP of
/// a PNG or JPEG per frame, named `frame_0000.png` and so on with the composition's frame numbers,
/// padded for the timeline's last frame whatever range is rendered.
/// An output that can't be rendered, or a sequence past `options.sequence_limits`, ends the render
/// before any GPU work. Frames are encoded while later ones render and written to the ZIP in order,
/// so a sequence takes memory for a frame per encoder thread plus the readback ring and, at the
/// end, for the archive that holds them.
/// [`render_project_to_path`] writes the output to a file without holding it in memory.
pub fn render_project(
    composition: &Composition,
    options: &RenderOptions,
    on_progress: &mut dyn FnMut(RenderProgress),
) -> Result<RenderedOutput, Error> {
    RenderedOutput::from_temp_file(options, |path| {
        render_project_to_path(composition, options, path, on_progress)
    })
}

impl RenderedOutput {
    /// The output `write` writes to a path in a temporary directory of its own, read back.
    pub(super) fn from_temp_file(
        options: &RenderOptions,
        write: impl FnOnce(&Path) -> Result<OutputFormat, Error>,
    ) -> Result<Self, Error> {
        let tmp = match &options.config.temp_dir {
            Some(dir) => tempfile::tempdir_in(dir),
            None => tempfile::tempdir(),
        }
        .map_err(|err| output_io("failed to create temp dir", err))?;
        let output_path = tmp
            .path()
            .join(format!("output.{}", options.output.format.extension()));
        let format = write(&output_path)?;
        let bytes = fs::read(&output_path)
            .map_err(|err| output_io("failed to read encoded output", err))?;
        Ok(Self { format, bytes })
    }
}

/// Renders `composition` as [`render_project`] does and writes the output to `path`, replacing any
/// file there, and returns its format. The output is written to a new file in `path`'s directory
/// and renamed to `path` once it is complete, so a render that fails or is cancelled leaves no file
/// and keeps any earlier one. A process killed mid-render leaves the new file, named
/// `.lumen-*.partial.<extension>`, behind.
pub fn render_project_to_path(
    composition: &Composition,
    options: &RenderOptions,
    path: &Path,
    on_progress: &mut dyn FnMut(RenderProgress),
) -> Result<OutputFormat, Error> {
    render_to_path(None, composition, options, path, on_progress)
}

/// [`render_project_to_path`], drawing with `session`'s renderer when it lends one, and giving the
/// renderer to it to keep once the output is in place.
pub(super) fn render_to_path(
    mut session: Option<&mut RenderSession>,
    composition: &Composition,
    options: &RenderOptions,
    path: &Path,
    on_progress: &mut dyn FnMut(RenderProgress),
) -> Result<OutputFormat, Error> {
    let format = options.output.format;
    options.output.validate(
        composition.timeline().duration_frames,
        &options.sequence_limits,
    )?;
    if options.cancel.is_cancelled() {
        return Err(Error::cancelled());
    }
    let media_root = media_root(options.media_root.as_deref())?;
    crate::gpu::render_scale::validate(options.config.render_scale).map_err(|_| {
        Error::new(
            ErrorCode::InvalidConfig,
            format!(
                "render scale must be a finite number above 0, got {}",
                options.config.render_scale
            ),
            false,
        )
    })?;
    if let Some(dir) = options.config.font_dir()
        && !dir.is_dir()
    {
        return Err(Error::new(
            ErrorCode::InvalidConfig,
            format!("font directory `{}` is not a directory", dir.display()),
            false,
        ));
    }
    let renderer = RendererConfig {
        gpu: session
            .as_deref()
            .map_or(&options.config.gpu, |session| &session.gpu)
            .clone(),
        render_scale: options.config.render_scale,
        max_text_glyphs: options.max_text_glyphs.unwrap_or(DEFAULT_MAX_TEXT_GLYPHS),
        profile_nodes: false,
    };
    let mut media_store =
        LocalMediaStore::new(media_root, &options.config).with_bindings(options.bindings.clone());
    if let Some(assets) = &options.assets {
        media_store = media_store.with_assets(Arc::clone(assets));
    }
    let partial = partial_file(path, format)?;

    let held = if format.is_video() {
        let choice = match &options.encoder {
            Some(choice) => choice.clone(),
            None => resolve_encoder(
                &QualityConfig::built_in(),
                composition,
                format,
                QualityRequest::default(),
            )?,
        };
        let render = VideoRender::open_with(
            composition,
            media_store,
            &renderer,
            choice,
            &partial,
            &options.output,
            options.cancel.clone(),
            session.as_deref_mut(),
        )?;
        render.run_for_session(on_progress)?.1
    } else {
        let render = ImageRender::open_with(
            composition,
            media_store,
            &renderer,
            &options.output,
            options.cancel.clone(),
            session.as_deref_mut(),
        )?;
        if format.is_still() {
            let mut still = Vec::new();
            let (_, held) = render.run_for_session(
                &mut |image| {
                    still = image.bytes;
                    Ok(())
                },
                on_progress,
            )?;
            options.cancel.check()?;
            fs::write(&partial, still)
                .map_err(|err| output_io("failed to write the output", err))?;
            held
        } else {
            write_archive(
                render,
                composition.timeline().duration_frames - 1,
                &partial,
                format,
                &options.sequence_limits,
                on_progress,
            )?
        }
    };

    options.cancel.check()?;
    partial
        .persist(path)
        .map_err(|err| output_io("failed to move the output into place", err.error))?;
    if let (Some(session), Some(held)) = (session, held) {
        session.keep(held);
    }
    Ok(format)
}

/// A new, empty file beside `path` that is removed when dropped. Its name keeps the format's
/// extension, which names the container a video encoder writes.
fn partial_file(path: &Path, format: OutputFormat) -> Result<tempfile::TempPath, Error> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let suffix = format!(".partial.{}", format.extension());
    let mut builder = tempfile::Builder::new();
    builder.prefix(".lumen-").suffix(&suffix);
    // The output gets the permissions a newly created file would, rather than owner-only.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    let file = builder
        .tempfile_in(directory)
        .map_err(|err| output_io("failed to create the output file", err))?;
    Ok(file.into_temp_path())
}

fn output_io(context: &str, error: std::io::Error) -> Error {
    Error::new(ErrorCode::OutputIo, context, true).caused_by(error)
}

/// Runs `render` and stores each of its frames in the ZIP at `path`, named for a timeline whose last
/// frame is `last_frame`. Returns the renderer when a session may keep it.
fn write_archive(
    render: ImageRender<'_>,
    last_frame: u32,
    path: &Path,
    format: OutputFormat,
    limits: &SequenceLimits,
    on_progress: &mut dyn FnMut(RenderProgress),
) -> Result<Option<HeldRenderer>, Error> {
    let extension = format.image_extension().expect("a sequence is images");
    let file =
        fs::File::create(path).map_err(|err| output_io("failed to create the archive", err))?;
    let mut zip = StoredZip::new(std::io::BufWriter::new(file));
    let mut total_bytes = 0_u64;
    let archive_failed = |error: ArchiveError| match error {
        ArchiveError::Full => Error::new(
            ErrorCode::OutputTooLarge,
            "the sequence is too large for one archive",
            false,
        ),
        ArchiveError::Io(err) => output_io("failed to write the archive", err),
    };
    let (_, held) = render.run_for_session(
        &mut |image| {
            total_bytes += image.bytes.len() as u64;
            if total_bytes > limits.max_bytes {
                return Err(Error::new(
                    ErrorCode::OutputTooLarge,
                    format!(
                        "the sequence is past {} bytes of images at frame {}",
                        limits.max_bytes, image.frame
                    ),
                    false,
                )
                .into());
            }
            let name = archive_frame_name(image.frame, last_frame, extension);
            Ok(zip.add(&name, &image.bytes).map_err(archive_failed)?)
        },
        on_progress,
    )?;
    zip.finish()
        .map_err(archive_failed)?
        .into_inner()
        .map_err(|err| output_io("failed to write the archive", err.into_error()))?;
    Ok(held)
}

/// What a finished render did and where its time went.
#[derive(Debug, Clone, Default)]
pub struct RenderReport {
    pub frames: u32,
    /// Warnings rendering raised, such as fonts that fell back.
    pub diagnostics: Vec<crate::diagnostic::Diagnostic>,
    /// Resource reuse and peak transient texture demand over the render.
    pub frame_graph: crate::gpu::FrameGraphStats,
    pub held_bytes: u64,
    pub submitted_passes: u64,
    pub skipped_passes: u64,
    pub timing: RenderTiming,
    /// Each node's own bind time, slowest first. Empty unless the render profiled nodes.
    pub node_timing: Vec<NodeTiming>,
}

impl RenderReport {
    pub(super) fn finish(
        renderer: &mut GpuCompositionRenderer,
        frames: u32,
        timing: RenderTiming,
    ) -> Self {
        let frame_graph = renderer.frame_graph_stats();
        Self {
            frames,
            diagnostics: renderer.take_diagnostics(),
            held_bytes: frame_graph.held_bytes,
            submitted_passes: frame_graph.recorder.passes,
            skipped_passes: renderer.skipped_pass_count(),
            frame_graph,
            timing,
            node_timing: renderer.take_node_timing(),
        }
    }
}

/// Time spent per step, summed over the render.
///
/// `device_wait`, `device_open`, `encoder_open` and `compile` are spent opening the render, before
/// [`VideoRender::run`] or [`ImageRender::run`] starts, and the rest while it runs. `audio_mix`
/// runs on a thread of its own while frames render, so the steps don't add up to `total`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RenderTiming {
    /// Waiting for room in the GPU device budget, which other renders hold.
    pub device_wait: Duration,
    /// Creating the renderer and its devices. Zero for a renderer a [`RenderSession`] lent.
    pub device_open: Duration,
    /// Starting the video encoder and its output, including candidates that failed to start.
    pub encoder_open: Duration,
    /// Compiling the composition into the renderer's pipeline.
    pub compile: Duration,
    pub bind: Duration,
    pub upload: Duration,
    pub render: Duration,
    /// Collecting finished GPU work without waiting for it.
    pub flush: Duration,
    /// Blocked waiting for the GPU to finish drawing and converting frames.
    pub gpu: Duration,
    /// Copying finished frames to the CPU, which only the CPU paths do.
    pub readback: Duration,
    pub encode_send: Duration,
    /// Mixing and encoding the audio, on its own thread while frames render.
    pub audio_mix: Duration,
    pub encode_finish: Duration,
    /// The wall time of the run, which leaves out opening the render.
    pub total: Duration,
}

/// A render with its encoder open and its composition compiled, ready to write frames to `output`.
pub struct VideoRender<'a> {
    frames: Range<u32>,
    target: EncodeTarget,
    encoder: String,
    path: &'static str,
    /// The session [`run`](Self::run) gives the renderer back to.
    session: Option<&'a mut RenderSession>,
    // Last, so the encoder closes before the devices it may share do.
    job: Job<'a>,
}

impl<'a> VideoRender<'a> {
    /// Checks that `render` is a video of a range that fits the timeline, in a format that holds
    /// the codec and alpha `choice` encodes, then opens the first of `choice`'s encoders that
    /// starts, on the path that keeps frames on the GPU when it has one and the render is opaque,
    /// writing to `output`, whose extension names the container. Cancelling `cancel` ends the wait
    /// for GPU device room, and stops [`run`](Self::run) with [`ErrorCode::Cancelled`].
    pub fn open(
        composition: &'a Composition,
        media_store: LocalMediaStore,
        renderer: &RendererConfig,
        choice: VideoEncoderChoice,
        output: &Path,
        render: &RenderOutput,
        cancel: CancelToken,
    ) -> Result<Self, Error> {
        Self::open_with(
            composition,
            media_store,
            renderer,
            choice,
            output,
            render,
            cancel,
            None,
        )
    }

    /// [`Self::open`], with `session`'s renderer when it lends one. The render doesn't give it
    /// back: [`Self::run_for_session`] returns it.
    #[allow(
        clippy::too_many_arguments,
        reason = "what `open` takes, and the session that may lend its renderer"
    )]
    pub(super) fn open_with(
        composition: &'a Composition,
        media_store: LocalMediaStore,
        renderer: &RendererConfig,
        choice: VideoEncoderChoice,
        output: &Path,
        render: &RenderOutput,
        cancel: CancelToken,
        session: Option<&mut RenderSession>,
    ) -> Result<Self, Error> {
        if !render.format.is_video() {
            return Err(Error::new(
                ErrorCode::InvalidOutput,
                "a video render needs the mp4, mov or webm format",
                false,
            ));
        }
        let frames = render.resolve(composition.timeline().duration_frames)?;
        let (choice, info) = choice
            .look_up(|warning| tracing::warn!("{warning}"))
            .map_err(invalid_render_profile)?;
        output::check_video(
            render.format,
            Some(EncodeCodec::of(info.codec).ok_or_else(|| {
                Error::new(
                    ErrorCode::InvalidOutput,
                    format!(
                        "`{}` encodes {:?}, which lumen doesn't write",
                        choice.first().encoder,
                        info.codec
                    ),
                    false,
                )
            })?),
            choice.alpha(),
        )
        .map_err(|message| Error::new(ErrorCode::InvalidOutput, message, false))?;
        tracing::info!(encoder = %choice.first().encoder, codec = ?info.codec, "selected video encoder");

        let (job, opened) = Job::open(
            composition,
            media_store,
            renderer,
            cancel,
            session,
            EncodeTarget::gpu_encoder(&choice),
            |renderer, lent, cancel| {
                EncodeTarget::open(&choice, composition, renderer, output, cancel, lent)
            },
        )?;
        let mut video = Self {
            frames,
            target: opened.target,
            encoder: opened.encoder,
            path: opened.path,
            session: None,
            job,
        };
        tracing::info!(
            encoder = video.encoder,
            path = video.path,
            "opened video encoder"
        );
        if let Some(adapter) = video.job.renderer.gpu_renderer().adapter_info() {
            tracing::info!(
                adapter = %adapter.name,
                backend = ?adapter.backend,
                device_type = ?adapter.device_type,
                vendor = adapter.vendor,
                device = adapter.device,
                driver = %adapter.driver,
                driver_info = %adapter.driver_info,
                "rendering with GPU adapter"
            );
        }
        // An encoder without alpha shows the frame over black; one with alpha takes it
        // premultiplied.
        let alpha = if choice.alpha() {
            OutputAlpha::Premultiplied
        } else {
            OutputAlpha::Opaque
        };
        video.job.compile(alpha, video.target.output_format())?;
        Ok(video)
    }

    /// This render, giving its renderer to `session` once it has run.
    pub(super) fn kept_by(self, session: &'a mut RenderSession) -> Self {
        Self {
            session: Some(session),
            ..self
        }
    }

    /// The encoder that opened, which is a later candidate when an earlier one wouldn't.
    pub fn encoder(&self) -> &str {
        &self.encoder
    }

    /// How frames reach the encoder: `cpu_upload`, `zero_copy` or `cuda`.
    pub fn path(&self) -> &'static str {
        self.path
    }

    /// Renders and encodes the frames of the range while the audio of the same span mixes and
    /// encodes on another thread, then writes the audio after the last frame and finishes the
    /// output, which starts at time 0. Cancelling stops it at the next frame boundary, audio chunk
    /// or drained frame, and before the encoder finishes; once the output is complete it is too
    /// late. A failure of either the video or the audio stops the other. A render opened with
    /// [`RenderSession::open_video`] then gives its renderer back to the session.
    pub fn run(
        mut self,
        on_progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<RenderReport, Error> {
        let session = self.session.take();
        let (report, held) = self.run_for_session(on_progress)?;
        if let (Some(session), Some(held)) = (session, held) {
            session.keep(held);
        }
        Ok(report)
    }

    /// [`Self::run`], also returning the renderer when a session may keep it.
    pub(super) fn run_for_session(
        mut self,
        on_progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<(RenderReport, Option<HeldRenderer>), Error> {
        let started = Instant::now();
        let total_frames = self.frames.end - self.frames.start;
        let mut timing = self.job.open_timing;
        let audio = self.target.take_audio_encoder();
        let frames = self.frames.clone();
        let target = &mut self.target;
        let job = &mut self.job;
        // Set when the video or the audio fails, so the other stops early. The caller's token is
        // left alone.
        let stop = AtomicBool::new(false);
        let audio = thread::scope(|scope| {
            let (composition, media, cancel) = (job.composition, &job.media, &job.cancel);
            let (stop, frames) = (&stop, &frames);
            let audio_thread = audio.map(|encoder| {
                scope.spawn(move || {
                    let started = Instant::now();
                    let packets =
                        encode_composited_audio(composition, media, cancel, stop, frames, encoder);
                    if packets.is_err() {
                        stop.store(true, Ordering::Relaxed);
                    }
                    (packets, started.elapsed())
                })
            });
            let mut frame_job = FrameJob {
                composition,
                media,
                cancel,
                renderer: &mut job.renderer,
            };
            let video = render_frames(
                &mut frame_job,
                target,
                frames,
                stop,
                &mut timing,
                on_progress,
            );
            if video.is_err() {
                stop.store(true, Ordering::Relaxed);
            }
            let audio = audio_thread.map(|thread| match thread.join() {
                Ok((packets, spent)) => {
                    timing.audio_mix = spent;
                    packets
                }
                Err(panicked) => panic::resume_unwind(panicked),
            });
            let rendered_all = video?;
            let packets = match audio {
                Some(packets) => packets.map_err(audio_render_failed)?,
                None => Vec::new(),
            };
            if !rendered_all {
                return Err(Error::new(
                    ErrorCode::RenderFailed,
                    "the video stopped before its last frame",
                    false,
                ));
            }
            Ok(packets)
        })?;
        on_progress(RenderProgress {
            stage: "finalizing",
            frame: total_frames,
            total_frames,
            ratio: 1.0,
        });
        self.target.finish(&self.job, audio, &mut timing)?;
        timing.total = started.elapsed();
        Ok(self.job.finish(total_frames, timing))
    }
}

/// Renders and encodes `frames` of `job`, reporting each. Returns `false` when it stopped early
/// because `stop` was set.
fn render_frames(
    job: &mut FrameJob,
    target: &mut EncodeTarget,
    frames: &Range<u32>,
    stop: &AtomicBool,
    timing: &mut RenderTiming,
    on_progress: &mut dyn FnMut(RenderProgress),
) -> Result<bool, Error> {
    let total_frames = frames.end - frames.start;
    for frame in frames.clone() {
        job.cancel.check()?;
        if stop.load(Ordering::Relaxed) {
            return Ok(false);
        }
        job.prefetch(frame);
        let pts = frame - frames.start;
        target.write_frame(job, frame, pts, timing)?;
        let completed = pts + 1;
        let ratio = (completed as f32 / total_frames as f32).clamp(0.0, 1.0);
        on_progress(RenderProgress {
            stage: "rendering",
            frame: completed,
            total_frames,
            ratio,
        });
    }
    Ok(true)
}

fn invalid_render_profile(err: lumen_ffmpeg::FfmpegError) -> Error {
    Error::new(ErrorCode::InvalidRenderProfile, err.to_string(), false)
}

/// Creates a renderer with `config` that the media store's hardware decoders share a device with,
/// when it decodes on hardware and the hardware has it.
pub fn create_gpu_renderer(
    media_store: &mut LocalMediaStore,
    config: &RendererConfig,
) -> anyhow::Result<GpuCompositionRenderer> {
    let (renderer, video) = RendererOpen {
        config,
        hardware_decode: media_store.video_options.prefer_hardware_decode,
        timing: &OpenTiming::default(),
    }
    .renderer()?;
    media_store.decode_on(&video);
    Ok(renderer)
}

#[cfg(test)]
mod tests {
    use lumen_ffmpeg::EncoderQuality;

    use super::*;
    use crate::render::RenderConfig;

    fn solid() -> Composition {
        super::super::parse_composition(&serde_json::json!({
            "timeline": { "fps": 24, "duration_frames": 1 },
            "render_settings": { "width": 16, "height": 16 },
            "nodes": [
                { "id": 1, "type": "background", "params": { "paint": [255, 0, 0, 255], "width": 16, "height": 16 } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "from_port": "output", "to_node": 2, "to_port": "source" }]
        }))
        .unwrap()
    }

    #[cfg(target_os = "linux")]
    fn image(source: &str) -> Composition {
        super::super::parse_composition(&serde_json::json!({
            "timeline": { "fps": 24, "duration_frames": 1 },
            "render_settings": { "width": 16, "height": 16 },
            "assets": { source: "image" },
            "nodes": [
                { "id": 1, "type": "media_in", "params": { "source": source } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "from_port": "output", "to_node": 2, "to_port": "source" }]
        }))
        .unwrap()
    }

    /// One transparent pixel.
    #[cfg(target_os = "linux")]
    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8,
        0xef, 0xa0, 0xf0, 0x1f, 0x00, 0x06, 0x00, 0x02, 0x5f, 0x34, 0xcd, 0x40, 0xc0, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    fn libx264() -> Option<VideoEncoderChoice> {
        Some(VideoEncoderChoice::single(
            "libx264",
            EncoderQuality::default(),
        ))
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn encoder_that_cannot_open_is_not_retryable() {
        let _gpu = crate::render::gpu_test_guard();
        let options = RenderOptions {
            // libx264 only checks `tune` when it opens.
            encoder: Some(VideoEncoderChoice::single(
                "libx264",
                EncoderQuality {
                    options: vec![("tune".to_string(), "not-a-tune".to_string())],
                    ..EncoderQuality::default()
                },
            )),
            ..RenderOptions::default()
        };

        let error = render_project(&solid(), &options, &mut |_| {}).unwrap_err();

        assert_eq!(error.code(), ErrorCode::EncodeFailed, "{error}");
        assert!(!error.retryable(), "{error}");
    }

    #[cfg(target_os = "linux")]
    fn frames(count: u32) -> Composition {
        super::super::parse_composition(&serde_json::json!({
            "timeline": { "fps": 24, "duration_frames": count },
            "render_settings": { "width": 16, "height": 16 },
            "nodes": [
                { "id": 1, "type": "background", "params": { "paint": [255, 0, 0, 255], "width": 16, "height": 16 } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "from_port": "output", "to_node": 2, "to_port": "source" }]
        }))
        .unwrap()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn cancelling_stops_at_the_next_frame_and_leaves_no_output() {
        let _gpu = crate::render::gpu_test_guard();
        let temp = tempfile::tempdir().unwrap();
        let cancel = CancelToken::new();
        let options = RenderOptions {
            config: RenderConfig {
                temp_dir: Some(temp.path().to_path_buf()),
                ..RenderConfig::default()
            },
            encoder: libx264(),
            cancel: cancel.clone(),
            ..RenderOptions::default()
        };

        let mut rendered = 0;
        let error = render_project(&frames(50), &options, &mut |progress| {
            rendered = progress.frame;
            if progress.frame == 3 {
                cancel.cancel();
            }
        })
        .unwrap_err();

        assert_eq!(error.code(), ErrorCode::Cancelled, "{error}");
        assert!(!error.retryable());
        assert_eq!(rendered, 3);
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);

        let error = render_project(&frames(50), &options, &mut |_| {
            panic!("a cancelled token renders nothing")
        })
        .unwrap_err();
        assert_eq!(error.code(), ErrorCode::Cancelled, "{error}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn cancelling_after_the_last_frame_still_stops_the_render() {
        let _gpu = crate::render::gpu_test_guard();
        let temp = tempfile::tempdir().unwrap();
        let cancel = CancelToken::new();
        let options = RenderOptions {
            config: RenderConfig {
                temp_dir: Some(temp.path().to_path_buf()),
                ..RenderConfig::default()
            },
            encoder: libx264(),
            cancel: cancel.clone(),
            ..RenderOptions::default()
        };

        let error = render_project(&frames(4), &options, &mut |progress| {
            if progress.frame == progress.total_frames {
                cancel.cancel();
            }
        })
        .unwrap_err();

        assert_eq!(error.code(), ErrorCode::Cancelled, "{error}");
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    }

    #[test]
    fn an_unknown_encoder_is_an_invalid_render_profile() {
        let _gpu = crate::render::gpu_test_guard();
        let options = RenderOptions {
            encoder: Some(VideoEncoderChoice::single(
                "definitely_not_an_encoder",
                EncoderQuality::default(),
            )),
            ..RenderOptions::default()
        };

        let error = render_project(&solid(), &options, &mut |_| {}).unwrap_err();

        assert_eq!(error.code(), ErrorCode::InvalidRenderProfile, "{error}");
        assert!(
            error.to_string().contains("definitely_not_an_encoder"),
            "{error}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn media_resolves_in_the_root_the_options_name_with_the_engine_code_when_missing() {
        let _gpu = crate::render::gpu_test_guard();
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("hero.png"), TINY_PNG).unwrap();
        let options = RenderOptions {
            media_root: Some(root.path().to_path_buf()),
            encoder: libx264(),
            ..RenderOptions::default()
        };

        let output = render_project(&image("hero.png"), &options, &mut |_| {}).unwrap();
        assert!(!output.bytes.is_empty());

        let error = render_project(&image("missing.png"), &options, &mut |_| {}).unwrap_err();
        assert_eq!(
            error.code(),
            ErrorCode::Engine("media.not_found"),
            "{error}"
        );
        assert!(!error.retryable(), "{error}");
        assert!(error.engine_error().is_some());
    }

    #[test]
    fn a_font_directory_that_does_not_exist_is_invalid_config() {
        let options = RenderOptions {
            config: RenderConfig {
                font_dir: Some("no-such-fonts".into()),
                ..RenderConfig::default()
            },
            encoder: libx264(),
            ..RenderOptions::default()
        };

        let error = render_project(&solid(), &options, &mut |_| {}).unwrap_err();

        assert_eq!(error.code(), ErrorCode::InvalidConfig, "{error}");
        assert!(error.to_string().contains("no-such-fonts"), "{error}");
    }
}
