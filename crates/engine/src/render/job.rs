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

const MEDIA_PREFETCH_LOOKAHEAD_FRAMES: u32 = 30;

#[cfg(all(target_os = "linux", feature = "vulkan"))]
pub(super) type DecodeDevice = Option<lumen_ffmpeg::VulkanDevice>;
#[cfg(not(all(target_os = "linux", feature = "vulkan")))]
pub(super) type DecodeDevice = ();

/// Keep the reservation last so the renderer and decode device drop before another job can start.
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

    pub(super) fn open(
        family: EncoderFamily,
        media: &LocalMediaStore,
        cancel: &CancelToken,
    ) -> Result<Self, Error> {
        let hardware_decode = media.video_options.prefer_hardware_decode;
        Self::create(media, reserve_devices(family, hardware_decode, cancel)?)
    }

    pub(super) fn create(
        media: &LocalMediaStore,
        devices: DeviceReservation<'static>,
    ) -> Result<Self, Error> {
        let (renderer, decode_device) = Self::renderer_for(media).map_err(gpu_renderer_failed)?;
        Ok(Self::new(renderer, decode_device, devices))
    }

    /// Try to share the render device with hardware decoders when requested.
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

/// Per-render state. On failure or cancellation the media decoders must close before the renderer.
pub(super) struct Job<'a> {
    pub(super) composition: &'a Composition,
    pub(super) media: LocalMediaStore,
    pub(super) cancel: CancelToken,
    session: Option<&'a mut RenderSession>,
    pub(super) renderer: HeldRenderer,
}

impl<'a> Job<'a> {
    /// Hardware codecs need their own devices. Release the session before waiting for capacity.
    /// Attach decoders only after encoder fallback has selected the final renderer.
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

    /// Keep a lookahead window for each source frame the composition reads.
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
