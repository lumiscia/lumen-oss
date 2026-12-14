mod archive;
mod device_budget;
mod encode_target;
mod encoder;
mod error;
mod fonts;
mod gpu;
mod image_render;
mod job;
mod media;
mod output;
mod plan;
mod readback;
mod session;

use std::{
    cell::LazyCell,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{
    composition::Composition,
    diagnostic::Diagnostic,
    error::MediaFailure,
    media::{AssetResolver, BoundSources, MediaBindings, MediaMetadata},
};
use lumen_ffmpeg::{
    AudioEncoderConfig, QualityConfig, QualityRequest, VideoEncoderChoice, check_audio_encoder,
};

pub use crate::gpu::NodeTiming;
pub use error::{Error, ErrorCode};
pub use fonts::{FONT_DIR_ENV, FontCatalog, ResolvedFont, existing_font_dir};
pub use gpu::{
    RenderReport, RenderTiming, RenderedOutput, VideoRender, create_gpu_renderer, render_project,
    render_project_to_path,
};
pub use image_render::{EncodedImage, ImageRender};
pub use job::RendererConfig;
pub use lumen_gpu::GpuSettings;
pub use media::{HARDWARE_DECODE_ENV, LocalMediaStore, is_enabled_flag};
pub use output::{
    DEFAULT_JPEG_QUALITY, FrameRange, MAX_ARCHIVE_FRAMES, OutputFormat, RenderOutput,
    SequenceLimits, check_video, frame_number_width, video_codecs,
};
pub use plan::{CheckReport, RenderPlan, RenderRequest, plan};
pub use session::RenderSession;

/// What renders take from their host. The library reads no environment variables: a binary reads
/// [`FONT_DIR_ENV`], [`HARDWARE_DECODE_ENV`] and [`GpuSettings::from_env`], or its flags, and builds
/// this, with [`std::env::temp_dir`] as `temp_dir`. The default has no font directory, decodes
/// video on the CPU, picks the GPU with [`GpuSettings::default`], leaves the temporary directory
/// to the system and renders at the composition's size.
#[derive(Debug, Clone)]
pub struct RenderConfig {
    /// Fonts looked up before the media root's `assets/fonts` and the system fonts. A render fails
    /// with [`ErrorCode::InvalidConfig`] if it isn't a directory.
    pub font_dir: Option<PathBuf>,
    /// Look font families up among the fonts installed on the system, after the other places.
    pub system_fonts: bool,
    /// Decode video on the GPU where the hardware supports it.
    pub hardware_decode: bool,
    /// How the GPU instance and adapter are chosen. The default reads no environment variables.
    pub gpu: GpuSettings,
    /// Where [`render_project`] keeps its output while encoding, in a directory of its own that it
    /// removes. [`render_project_to_path`] writes beside its destination instead.
    /// `None` is the system temporary directory, which the standard library takes from `TMPDIR`.
    pub temp_dir: Option<PathBuf>,
    /// Device pixels each canvas pixel renders at, as
    /// [`GpuCompositionRenderer::set_render_scale`](crate::gpu::GpuCompositionRenderer::set_render_scale)
    /// takes it: the output is `ceil(width * render_scale)` by `ceil(height * render_scale)`. A
    /// render fails with [`ErrorCode::InvalidConfig`] unless it is finite and above 0.
    pub render_scale: f32,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            font_dir: None,
            system_fonts: true,
            hardware_decode: false,
            gpu: GpuSettings::default(),
            temp_dir: None,
            render_scale: 1.0,
        }
    }
}

impl RenderConfig {
    pub(crate) fn font_dir(&self) -> Option<&Path> {
        self.font_dir.as_deref()
    }
}

#[derive(Debug, Clone)]
pub struct RenderProgress {
    pub stage: &'static str,
    pub frame: u32,
    pub total_frames: u32,
    pub ratio: f32,
}

/// Stops the renders that hold a clone of it. A render checks it before each frame and, once it is
/// cancelled, ends with [`ErrorCode::Cancelled`] after releasing its encoder, output and media.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    /// The cancelled error once the token is cancelled.
    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.is_cancelled() {
            return Err(Error::cancelled());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
pub struct RenderOptions {
    pub config: RenderConfig,
    /// The directory media sources must stay inside. Without one, the current directory.
    pub media_root: Option<PathBuf>,
    /// The encoders to try, for a video output only. `None` resolves the built-in presets with
    /// [`resolve_encoder`].
    pub encoder: Option<VideoEncoderChoice>,
    /// Where names `bindings` binds to stored media resolve. Without one, they don't.
    pub assets: Option<Arc<dyn AssetResolver>>,
    /// The files and assets names the composition uses as sources are bound to.
    pub bindings: MediaBindings,
    /// The most glyph, stroke and decoration instances one text node may draw. `None` keeps
    /// [`crate::gpu::DEFAULT_MAX_TEXT_GLYPHS`].
    pub max_text_glyphs: Option<usize>,
    /// What to render: the format and the frames. The default is an MP4 of the whole timeline.
    pub output: RenderOutput,
    /// What an image sequence may add up to, which [`render_project`] enforces.
    pub sequence_limits: SequenceLimits,
    /// Cancels the render when [`CancelToken::cancel`] is called on a clone of it.
    pub cancel: CancelToken,
}

/// The encoders a render of `composition` to `format` tries: `request`'s preset, codec, bit depth
/// and alpha where it names them, then the codec a MOV or WebM holds, then `config`'s defaults. A
/// codec or alpha `format` can't hold, or audio in a composition with audio when this FFmpeg has no
/// encoder for `format`'s audio (Opus in WebM, AAC otherwise), is [`ErrorCode::InvalidOutput`], and
/// anything else no encoder here can write is [`ErrorCode::InvalidQuality`].
pub fn resolve_encoder(
    config: &QualityConfig,
    composition: &Composition,
    format: OutputFormat,
    request: QualityRequest,
) -> Result<VideoEncoderChoice, Error> {
    resolve_encoder_with(config, composition, format, request, &check_audio_encoder)
}

/// [`resolve_encoder`], with `audio_encoder` saying whether this FFmpeg can encode an audio
/// config.
fn resolve_encoder_with(
    config: &QualityConfig,
    composition: &Composition,
    format: OutputFormat,
    mut request: QualityRequest,
    audio_encoder: &dyn Fn(&AudioEncoderConfig) -> Result<(), String>,
) -> Result<VideoEncoderChoice, Error> {
    if format != OutputFormat::Mp4 {
        request.codec = request
            .codec
            .or(output::video_codecs(format).first().copied());
    }
    let codec = request.codec.or_else(|| config.codec(&request));
    output::check_video(format, codec, request.alpha.unwrap_or(false))
        .map_err(|message| Error::new(ErrorCode::InvalidOutput, message, false))?;
    if encoder::has_audio(composition) {
        audio_encoder(&encoder::audio_config(format == OutputFormat::Webm))
            .map_err(|message| Error::new(ErrorCode::InvalidOutput, message, false))?;
    }
    let choice = config
        .resolve(&request)
        .map_err(|message| Error::new(ErrorCode::InvalidQuality, message, false))?;
    if codec.is_none() {
        // Only FFmpeg knows what an encoder the host pins encodes.
        let encodes = lumen_ffmpeg::encoder_info(&choice.first().encoder)
            .ok()
            .and_then(|info| lumen_ffmpeg::EncodeCodec::of(info.codec));
        if let Some(encodes) = encodes {
            output::check_video(format, Some(encodes), request.alpha.unwrap_or(false))
                .map_err(|message| Error::new(ErrorCode::InvalidOutput, message, false))?;
        }
    }
    Ok(choice)
}

/// What [`crate::json::check`] finds in `payload`, with the metadata its `media_*` calls read from
/// the uploaded media `bindings` binds, and fonts as a render with `config` resolves them:
/// from its font directory, the system, or the media `staged` says the render will stage under
/// that name. Names `bindings` binds to stored media resolve in `assets`, and a source neither
/// bound nor staged is missing.
pub fn check_composition(
    payload: &serde_json::Value,
    staged: &(dyn Fn(&str) -> bool + Sync),
    assets: Arc<dyn AssetResolver>,
    bindings: &MediaBindings,
    config: &RenderConfig,
) -> CheckReport {
    let checked = checked_composition(payload, staged, assets, bindings, config);
    CheckReport::new(match checked {
        Ok((_, diagnostics)) => diagnostics,
        Err(error) => error.into_diagnostics(),
    })
}

/// The composition `payload` describes, with what [`check_composition`] finds in it, or the
/// diagnostics of a payload that isn't one.
pub fn checked_composition(
    payload: &serde_json::Value,
    staged: &(dyn Fn(&str) -> bool + Sync),
    assets: Arc<dyn AssetResolver>,
    bindings: &MediaBindings,
    config: &RenderConfig,
) -> Result<(Composition, Vec<Diagnostic>), crate::json::ParseError> {
    // Only timing expressions need to open an uploaded file before the render starts.
    let store = LazyCell::new(|| {
        LocalMediaStore::with_fonts(
            PathBuf::new(),
            FontCatalog::without_media(None, false),
            &RenderConfig::default(),
        )
        .with_assets(Arc::clone(&assets))
        .with_bindings(bindings.clone())
    });
    let composition = crate::json::parse_value_with_metadata(payload, &mut move |name, kind| {
        let details = if staged(name) {
            "media from the manifest is fetched when the render starts, after its timing is \
             read; upload it as an asset to read it in a timing expression"
        } else if bindings.asset(name).is_none() {
            "only uploaded assets can be read before the render starts"
        } else {
            return MediaMetadata::read(&*store, name, kind);
        };
        Err(MediaFailure::not_found(name, details)
            .wanting(&[kind])
            .into())
    })?;
    let fonts =
        LazyCell::new(|| FontCatalog::without_media(config.font_dir(), config.system_fonts));
    let known_font = |family: &str| staged(family) || fonts.resolve(family, || None).is_some();
    let diagnostics = crate::json::check_composition(
        &composition,
        payload,
        Some(&known_font),
        Some(&BoundSources {
            assets: assets.as_ref(),
            bindings,
            staged,
        }),
    );
    Ok((composition, diagnostics))
}

/// The composition `payload` describes. A payload that isn't one fails with
/// [`ErrorCode::InvalidProjectPayload`], caused by the [`crate::json::ParseError`] that
/// holds its diagnostics.
pub fn parse_composition(payload: &serde_json::Value) -> Result<Composition, Error> {
    crate::json::parse_value(payload).map_err(|err| {
        Error::new(
            ErrorCode::InvalidProjectPayload,
            "the payload is not a composition",
            false,
        )
        .caused_by(err)
    })
}

/// Held by a test while it opens GPU devices. Several of the library's tests doing so at once
/// crash some Vulkan drivers inside `vkSetDebugUtilsObjectNameEXT`.
#[cfg(test)]
pub(crate) fn gpu_test_guard() -> std::sync::MutexGuard<'static, ()> {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    GPU.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod output_tests;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ErrorCode, parse_composition};

    #[test]
    fn invalid_payload_message_includes_the_nested_cause() {
        let payload = json!({
            "timeline": { "fps": 24, "duration_frames": 120 },
            "render_settings": { "width": 64, "height": 64 },
            "compositions": {
                "card": {
                    "nodes": [{ "id": 1, "type": "merge", "params": { "blend_mode": "not_real" } }],
                    "connections": []
                }
            },
            "nodes": [],
            "connections": []
        });

        let Err(error) = parse_composition(&payload) else {
            panic!("the payload should be rejected");
        };
        assert_eq!(error.code(), ErrorCode::InvalidProjectPayload);
        let message = format!("{:#}", anyhow::Error::new(error));
        assert!(message.contains("composition `card`"), "{message}");
        assert!(message.contains("not_real"), "{message}");
    }
}
