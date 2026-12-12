mod assets;
pub mod http;
mod media_staging;
mod types;
mod util;
mod wire;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use clap::Parser;

pub use types::{
    Artifact, ArtifactFile, Cancellation, QueueSpot, RenderJobError, RenderRecord, RenderStatus,
    sanitized_diagnostics,
};

use lumen_engine::render::{
    self, ErrorCode, OutputFormat, RenderConfig, RenderOptions, RenderOutput, RenderProgress,
    SequenceLimits, render_project_to_path,
};
use lumen_engine::{composition::Composition, media::MediaBindings};
use lumen_ffmpeg::VideoEncoderChoice;
use lumen_server_api::ErrorCode as ApiErrorCode;

use media_staging::{MediaClient, asset_bindings, validate_media_manifest};
use util::{current_timestamp, input_hash, new_render_id};

use self::{
    assets::JobAssets,
    media_staging::{lut_only_sources, stage_remote_media},
    util::{hide_server_paths, sanitize_error_message},
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    lumen_ffmpeg::raise_open_file_limit();
    http::run(http::Args::parse()).await
}

pub struct RenderJob {
    pub id: String,
    pub composition: Composition,
    pub media: HashMap<String, String>,
    /// The encoders an MP4 render tries. Image outputs have none.
    pub encoder: Option<VideoEncoderChoice>,
    pub output: RenderOutput,
    /// Device pixels per canvas pixel: the output is the composition's size times this.
    pub render_scale: f32,
    pub sequence_limits: SequenceLimits,
    /// The most glyph, stroke and decoration instances one text node may draw.
    pub max_text_glyphs: usize,
    /// The `asset:` references and bound names this render resolves, held until it ends.
    pub assets: Arc<JobAssets>,
    /// The uploaded media names in the composition are bound to.
    pub bindings: MediaBindings,
    /// Where the finished render is written.
    pub destination: PathBuf,
}

pub struct CompletedRender {
    pub file: ArtifactFile,
    pub format: OutputFormat,
    pub render_ms: u64,
}

pub async fn execute_render_job<F>(
    job: RenderJob,
    media_client: &MediaClient,
    config: &RenderConfig,
    cancellation: &Cancellation,
    mut on_progress: F,
) -> Result<CompletedRender, RenderJobError>
where
    F: FnMut(RenderProgress) + Send + 'static,
{
    let stage_started = Instant::now();
    let RenderJob {
        id: job_id,
        composition,
        media,
        encoder,
        output,
        render_scale,
        sequence_limits,
        max_text_glyphs,
        assets,
        bindings,
        destination,
    } = job;
    tracing::info!(job_id, media_count = media.len(), "starting render request");
    let lut_only = lut_only_sources(&composition);
    let staged_media = tokio::select! {
        staged = stage_remote_media(media_client, media, &lut_only) => staged?,
        () = cancellation.cancelled() => return Err(RenderJobError::cancelled()),
    };
    let media_stage_ms = stage_started.elapsed().as_millis();
    tracing::info!(job_id, media_stage_ms, "staged render media");

    let staged_path = staged_media.path().to_path_buf();
    let options = RenderOptions {
        config: RenderConfig {
            render_scale,
            ..config.clone()
        },
        media_root: Some(staged_path.clone()),
        encoder,
        assets: Some(assets),
        bindings,
        max_text_glyphs: Some(max_text_glyphs),
        output: output.clone(),
        sequence_limits,
        cancel: cancellation.token(),
    };

    let output_size =
        lumen_engine::gpu::output_size(&composition, render_scale).map_err(|error| {
            RenderJobError::new(ApiErrorCode::InvalidOutput, &error.to_string(), false)
        })?;
    let (output_width, output_height) = (output_size.width, output_size.height);
    let total_frames = composition.timeline().duration_frames;
    let format = output.format;
    let render_started = Instant::now();
    tracing::info!(
        job_id,
        width = output_width,
        height = output_height,
        total_frames,
        ?format,
        "starting render"
    );
    let render_span = tracing::info_span!("render_job", job_id);
    let rendered = tokio::task::spawn_blocking(move || {
        let _render_span = render_span.enter();
        let mut frame_started = std::time::Instant::now();
        let mut progress_callback = |event: RenderProgress| {
            tracing::debug!(
                stage = event.stage,
                frame = event.frame,
                total_frames = event.total_frames,
                ratio = event.ratio,
                "render progress"
            );
            tracing::debug!(
                target: "lumen_frame_time",
                frame = event.frame,
                us = frame_started.elapsed().as_micros() as u64,
                "frame"
            );
            frame_started = std::time::Instant::now();
            on_progress(event);
        };

        let format =
            render_project_to_path(&composition, &options, &destination, &mut progress_callback)?;
        Ok((format, ArtifactFile::new(destination)))
    })
    .await
    .map_err(|err| {
        RenderJobError::new(
            ApiErrorCode::RenderWorkerFailed,
            &format!("render worker join failed: {err}"),
            true,
        )
    })?
    .map_err(|error| {
        let message = error_chain(&error);
        if error.code() == ErrorCode::Cancelled {
            tracing::info!(job_id, "render cancelled");
        } else {
            tracing::warn!(job_id, code = %error.code(), error = %message, "render failed");
        }
        RenderJobError {
            code: wire::error_code(error.code()),
            message: client_message(&error, &staged_path),
            retryable: error.retryable(),
            media: client_media_failure(&error, &staged_path),
        }
    })?;
    let (format, file) = rendered;
    let file = file.map_err(|error| {
        RenderJobError::new(
            ApiErrorCode::OutputIo,
            &format!("failed to read the finished render: {error}"),
            true,
        )
    })?;
    let render_ms = render_started.elapsed().as_millis() as u64;
    tracing::info!(
        job_id,
        render_ms,
        output_bytes = file.size(),
        "finished render"
    );

    tracing::info!(
        width = output_width,
        height = output_height,
        "completed self-hosted render"
    );

    Ok(CompletedRender {
        file,
        format,
        render_ms,
    })
}

/// What a client is told of `error`: the whole chain, without where the server keeps its files.
fn client_message(error: &render::Error, staged_path: &Path) -> String {
    let written = error
        .engine_error()
        .and_then(|engine| engine.media_failure())
        .map(|failure| failure.source.as_str());
    client_text(&error_chain(error), written, staged_path)
}

/// The engine's media failure behind `error`, if any, with its details shown as
/// [`client_text`] shows a message.
fn client_media_failure(error: &render::Error, staged_path: &Path) -> Option<serde_json::Value> {
    let failure = error.engine_error()?.media_failure()?;
    let mut value = serde_json::to_value(failure).ok()?;
    if let Some(details) = value.get_mut("details") {
        let shown = client_text(
            details.as_str().unwrap_or_default(),
            Some(&failure.source),
            staged_path,
        );
        *details = shown.into();
    }
    Some(value)
}

/// `message`, a render's error chain, as a client sees it. A media failure, which names `written`
/// as the composition wrote it, is shown without any path of the server, wherever it keeps the
/// file.
fn client_text(message: &str, written: Option<&str>, staged_path: &Path) -> String {
    let message = without_staging_path(message, staged_path);
    sanitize_error_message(&match written {
        Some(written) => hide_server_paths(&message, written),
        None => message,
    })
}

/// Leaves file names relative to the job's media, since clients know those and not where it's staged.
fn without_staging_path(message: &str, staged_path: &Path) -> String {
    let canonical = staged_path.canonicalize().ok();
    [Some(staged_path), canonical.as_deref()]
        .into_iter()
        .flatten()
        .fold(message.to_string(), |message, root| {
            message
                .replace(&format!("{}/", root.display()), "")
                .replace(&root.display().to_string(), ".")
        })
}

/// `error` and each error that caused it, as `outer: inner`.
fn error_chain(error: &render::Error) -> String {
    let mut message = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_media_failure_shows_no_server_path_to_a_client() {
        let staged = Path::new("/var/tmp/lumen-job-1");
        let asset = "audio `asset:voice` failed: avformat_open_input: /srv/lumen/assets/ab12/voice: No such file";
        let plain = "failed to render: audio `tone.wav` failed: /data/media/tone.wav: Invalid data";
        let own = "failed to render: video `/var/tmp/lumen-job-1/clip.mp4` failed";
        for (message, shown) in [
            (
                asset,
                "audio `asset:voice` failed: avformat_open_input: <path>: No such file",
            ),
            (
                plain,
                "failed to render: audio `tone.wav` failed: <path>: Invalid data",
            ),
            (own, "failed to render: video `clip.mp4` failed"),
        ] {
            assert_eq!(client_text(message, Some(""), staged), shown);
        }
        // Text that is not a media failure is kept, as a diagnostic pointer is not a path.
        assert_eq!(
            client_text("bad value at /nodes/1/params", None, staged),
            "bad value at /nodes/1/params"
        );
    }
}
