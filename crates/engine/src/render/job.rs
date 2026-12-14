use std::ops::{Deref, DerefMut};

use anyhow::Context;
use lumen_ffmpeg::EncoderFamily;
use lumen_gpu::wgpu::TextureFormat;

use crate::{
    composition::Composition,
    gpu::{GpuCompositionRenderer, OutputAlpha, RenderTarget, RenderedFrame},
    media::MediaStore,
};

use super::{
    CancelToken, Error, RenderReport, RenderTiming,
    device_budget::{DeviceReservation, reserve_devices},
    encode_target::{gpu_renderer_failed, timed},
    media::LocalMediaStore,
    session::RenderSession,
};

/// The frames after each one a frame reads that a video starts decoding ahead.
const MEDIA_PREFETCH_LOOKAHEAD_FRAMES: u32 = 30;

/// The device of a renderer that video decoders share, when hardware decode runs on it.
#[cfg(all(target_os = "linux", feature = "vulkan"))]
pub(super) type DecodeDevice = Option<lumen_ffmpeg::VulkanDevice>;
#[cfg(not(all(target_os = "linux", feature = "vulkan")))]
pub(super) type DecodeDevice = ();

/// A renderer, the device decoders share with it, and the room its devices hold in the device
/// budget. Its fields drop in order, so the room is given back after both devices close.
pub(super) struct HeldRenderer {
    renderer: GpuCompositionRenderer,
    decode_device: DecodeDevice,
    pub(super) devices: DeviceReservation<'static>,
}

impl HeldRenderer {
    pub(super) fn new(
        renderer: GpuCompositionRenderer,
        decode_device: DecodeDevice,
        devices: DeviceReservation<'static>,
    ) -> Self {
        Self {
            renderer,
            decode_device,
            devices,
        }
    }

    /// Waits for room for the devices of a renderer that draws for an encoder of `family`, then
    /// opens one as [`Self::create`] does. Cancelling `cancel` ends the wait.
    pub(super) fn open(
        family: EncoderFamily,
        media: &LocalMediaStore,
        cancel: &CancelToken,
    ) -> Result<Self, Error> {
        let hardware_decode = media.video_options.prefer_hardware_decode;
        Self::create(media, reserve_devices(family, hardware_decode, cancel)?)
    }

    /// A renderer for `media`, as [`Self::renderer_for`] opens it, holding `devices`.
    pub(super) fn create(
        media: &LocalMediaStore,
        devices: DeviceReservation<'static>,
    ) -> Result<Self, Error> {
        let (renderer, decode_device) = Self::renderer_for(media).map_err(gpu_renderer_failed)?;
        Ok(Self::new(renderer, decode_device, devices))
    }

    /// A renderer at the media's render scale, with the media's GPU settings, and the device
    /// hardware decode shares with it when the media asks for hardware decode and the hardware
    /// has it.
    pub(super) fn renderer_for(
        media: &LocalMediaStore,
    ) -> anyhow::Result<(GpuCompositionRenderer, DecodeDevice)> {
        #[cfg(all(target_os = "linux", feature = "vulkan"))]
        if media.video_options.prefer_hardware_decode {
            match pollster::block_on(GpuCompositionRenderer::new_vulkan_decode_with_settings(
                &media.gpu,
            )) {
                Ok((mut renderer, device)) => {
                    renderer.set_render_scale(media.render_scale)?;
                    return Ok((renderer, Some(device)));
                }
                Err(error) => tracing::info!(%error, "renderer has no Vulkan decode device"),
            }
        }
        let mut renderer =
            pollster::block_on(GpuCompositionRenderer::new_with_settings(&media.gpu))
                .context("failed to initialize wgpu renderer")?;
        renderer.set_render_scale(media.render_scale)?;
        Ok((renderer, DecodeDevice::default()))
    }
}

impl Deref for HeldRenderer {
    type Target = GpuCompositionRenderer;

    fn deref(&self) -> &GpuCompositionRenderer {
        &self.renderer
    }
}

impl DerefMut for HeldRenderer {
    fn deref_mut(&mut self) -> &mut GpuCompositionRenderer {
        &mut self.renderer
    }
}

/// What one render holds besides its output: the composition, the media it reads, the renderer it
/// draws with, and the session the renderer goes back to once the render ends well. Its fields
/// drop in order, so the media's decoders close before the renderer and its room do, whether the
/// render ends well, fails or is cancelled.
pub(super) struct Job<'a> {
    pub(super) composition: &'a Composition,
    pub(super) media: LocalMediaStore,
    pub(super) cancel: CancelToken,
    session: Option<&'a mut RenderSession>,
    pub(super) renderer: HeldRenderer,
}

impl<'a> Job<'a> {
    /// A job drawing with the renderer `open` returns, given the media, the renderer `session`
    /// lends if it lends one, and `cancel`, along with whatever else `open` opened with it. A
    /// render that may encode on a GPU, or decodes on one, closes the session's renderer first, so
    /// it waits for its own devices' room with none held there, and keeps no session. Decoders
    /// share the renderer's device once it opens.
    pub(super) fn open<T>(
        composition: &'a Composition,
        mut media: LocalMediaStore,
        cancel: CancelToken,
        mut session: Option<&'a mut RenderSession>,
        gpu_encoder: bool,
        open: impl FnOnce(
            &LocalMediaStore,
            Option<HeldRenderer>,
            &CancelToken,
        ) -> Result<(HeldRenderer, T), Error>,
    ) -> Result<(Self, T), Error> {
        if (gpu_encoder || media.video_options.prefer_hardware_decode)
            && let Some(session) = session.take()
        {
            session.release();
        }
        let lent = match session.as_deref_mut() {
            Some(session) => session.lend(&mut media)?,
            None => None,
        };
        let (renderer, opened) = open(&media, lent, &cancel)?;
        media.decode_on(&renderer.decode_device);
        let job = Self {
            composition,
            media,
            cancel,
            session,
            renderer,
        };
        Ok((job, opened))
    }

    /// Compiles the composition to render frames in `format`, with `alpha`.
    pub(super) fn compile(
        &mut self,
        alpha: OutputAlpha,
        format: TextureFormat,
    ) -> Result<(), Error> {
        self.renderer.set_output_alpha(alpha);
        self.renderer
            .compile_with_output_format(self.composition, format)
            .map_err(|err| Error::engine("failed to compile composition", err))
    }

    /// Starts decoding the video frames `frame` reads, and the frames that follow them, and lets
    /// each video drop the rest.
    pub(super) fn prefetch(&self, frame: u32) {
        let Ok(requirements) =
            crate::media::collect_frame_requirements(self.composition, &self.media, frame)
        else {
            return;
        };
        for video in requirements.videos {
            let Ok((_, resolver)) = self.media.video(&video.stream_id) else {
                continue;
            };
            let mut frames = video.frames;
            for required_frame in frames.clone() {
                for offset in 1..=MEDIA_PREFETCH_LOOKAHEAD_FRAMES {
                    frames.push(required_frame.saturating_add(offset));
                }
            }
            frames.sort_unstable();
            frames.dedup();
            for frame in &frames {
                let _ = resolver.enqueue_frame(*frame);
            }
            resolver.retain_frames(&frames);
        }
    }

    /// Binds, uploads and submits frame `frame` to the renderer's own output texture.
    pub(super) fn render_raster(
        &mut self,
        frame: u32,
        timing: &mut RenderTiming,
    ) -> Result<RenderedFrame, Error> {
        let failed = |err: crate::error::LumenError| {
            Error::engine(format!("render failed at frame {frame}"), err)
        };
        let bound = timed(&mut timing.bind, || {
            self.renderer
                .bind_frame(self.composition, frame, &self.media, RenderTarget::Owned)
        })
        .map_err(failed)?;
        let uploaded = timed(&mut timing.upload, || bound.upload()).map_err(failed)?;
        timed(&mut timing.render, || uploaded.submit()).map_err(failed)
    }

    /// What the job did over `frames` frames that took `timing`. The media closes, then the
    /// renderer goes back to the session or closes too.
    pub(super) fn finish(self, frames: u32, timing: RenderTiming) -> RenderReport {
        let Self {
            media,
            session,
            mut renderer,
            ..
        } = self;
        let report = RenderReport::finish(&mut renderer, frames, timing);
        drop(media);
        if let Some(session) = session {
            session.keep(renderer);
        }
        report
    }
}
