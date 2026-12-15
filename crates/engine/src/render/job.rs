use std::{cell::Cell, time::Instant};

use anyhow::Context;
use lumen_ffmpeg::EncoderFamily;
use lumen_gpu::{GpuSettings, wgpu::TextureFormat};

use crate::{
    composition::Composition,
    gpu::{
        DEFAULT_MAX_TEXT_GLYPHS, GpuCompositionRenderer, OutputAlpha, RenderTarget, RenderedFrame,
    },
    media::MediaStore,
};

use super::{
    CancelToken, Error, RenderReport, RenderTiming,
    device_budget::{DeviceReservation, renderer_contexts, reserve_devices},
    encode_target::{gpu_renderer_failed, timed, timed_cell},
    media::LocalMediaStore,
    session::RenderSession,
};

const MEDIA_PREFETCH_LOOKAHEAD_FRAMES: u32 = 30;

/// The FFmpeg Vulkan device on a renderer's own device, which video decoders and encoders share.
#[cfg(all(target_os = "linux", feature = "vulkan"))]
pub(super) type VideoDevice = Option<lumen_ffmpeg::VulkanDevice>;
#[cfg(not(all(target_os = "linux", feature = "vulkan")))]
pub(super) type VideoDevice = ();

/// The hardware encoders a render may open, by how they find a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GpuEncoder {
    /// Only software encoders.
    None,
    /// Vulkan Video encoders, which share the renderer's device.
    Vulkan,
    /// NVENC, VideoToolbox or another encoder that opens devices of its own.
    Other,
}

/// What a render needs its renderer's device to do besides drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DeviceNeeds {
    /// Decoders share the device.
    pub decode: bool,
    /// A Vulkan Video encoder shares the device.
    pub vulkan_encode: bool,
}

/// How a render opens its renderer, and what it sets on it.
#[derive(Debug, Clone)]
pub struct RendererConfig {
    /// How the GPU instance and adapter are chosen.
    pub gpu: GpuSettings,
    /// Device pixels each canvas pixel renders at, as
    /// [`GpuCompositionRenderer::set_render_scale`] takes it.
    pub render_scale: f32,
    /// The most glyph, stroke and decoration instances one text node may draw, as
    /// [`GpuCompositionRenderer::set_max_text_glyphs`] takes it.
    pub max_text_glyphs: usize,
    /// Times each node's own bind, as [`GpuCompositionRenderer::set_profile_nodes`] does, and
    /// reports it in [`RenderReport::node_timing`].
    pub profile_nodes: bool,
}

impl Default for RendererConfig {
    fn default() -> Self {
        Self {
            gpu: GpuSettings::default(),
            render_scale: 1.0,
            max_text_glyphs: DEFAULT_MAX_TEXT_GLYPHS,
            profile_nodes: false,
        }
    }
}

impl RendererConfig {
    /// Sets every per-render setting on `renderer`, so one kept from an earlier render starts as a
    /// new one would. The render sets its output alpha when it compiles.
    pub(super) fn apply(&self, renderer: &mut GpuCompositionRenderer) -> crate::Result<()> {
        renderer.set_render_scale(self.render_scale)?;
        renderer.set_max_text_glyphs(self.max_text_glyphs);
        renderer.set_profile_nodes(self.profile_nodes);
        Ok(())
    }
}

/// What a render opens renderers with: `config`, on a device hardware decoders share when
/// `hardware_decode` is set and the hardware has one. Time spent waiting for device room and
/// creating renderers adds up in `timing`.
#[derive(Clone, Copy)]
pub(super) struct RendererOpen<'a> {
    pub config: &'a RendererConfig,
    pub hardware_decode: bool,
    pub timing: &'a OpenTiming,
}

/// Where the time opening a render went before its encoder started, counted as it is spent.
#[derive(Default)]
pub(super) struct OpenTiming {
    /// Waiting for room in the device budget.
    pub device_wait: Cell<std::time::Duration>,
    /// Creating renderers and their devices.
    pub device_open: Cell<std::time::Duration>,
}

impl RendererOpen<'_> {
    /// Waits for room for the devices of a render encoding with `family`, then opens a renderer
    /// holding it.
    pub(super) fn reserve(
        self,
        family: EncoderFamily,
        cancel: &CancelToken,
    ) -> Result<HeldRenderer, Error> {
        let devices = timed_cell(&self.timing.device_wait, || {
            reserve_devices(family, self.hardware_decode, cancel)
        })?;
        self.held(devices)
    }

    /// A renderer holding `devices`.
    pub(super) fn held(self, devices: DeviceReservation<'static>) -> Result<HeldRenderer, Error> {
        let (renderer, video) = timed_cell(&self.timing.device_open, || self.renderer())
            .map_err(gpu_renderer_failed)?;
        Ok(HeldRenderer {
            renderer,
            video,
            devices,
        })
    }

    /// A renderer holding `devices` on a device with Vulkan Video encode queues, which decoders
    /// share too where the hardware has them.
    #[cfg(all(target_os = "linux", feature = "vulkan"))]
    pub(super) fn vulkan_video(
        self,
        devices: DeviceReservation<'static>,
    ) -> anyhow::Result<HeldRenderer> {
        let (mut renderer, device) = timed_cell(&self.timing.device_open, || {
            pollster::block_on(GpuCompositionRenderer::new_vulkan_video_with_settings(
                &self.config.gpu,
            ))
        })?;
        self.config.apply(&mut renderer)?;
        Ok(HeldRenderer {
            renderer,
            video: Some(device),
            devices,
        })
    }

    pub(super) fn renderer(self) -> anyhow::Result<(GpuCompositionRenderer, VideoDevice)> {
        #[cfg(all(target_os = "linux", feature = "vulkan"))]
        if self.hardware_decode {
            match pollster::block_on(GpuCompositionRenderer::new_vulkan_decode_with_settings(
                &self.config.gpu,
            )) {
                Ok((mut renderer, device)) => {
                    self.config.apply(&mut renderer)?;
                    return Ok((renderer, Some(device)));
                }
                Err(error) => tracing::info!(%error, "renderer has no Vulkan decode device"),
            }
        }
        let mut renderer =
            pollster::block_on(GpuCompositionRenderer::new_with_settings(&self.config.gpu))
                .context("failed to initialize wgpu renderer")?;
        self.config.apply(&mut renderer)?;
        Ok((renderer, VideoDevice::default()))
    }
}

/// A renderer between renders, or on its way into one. The reservation is last, so the renderer
/// and video device drop before another render can start.
pub(super) struct HeldRenderer {
    pub(super) renderer: GpuCompositionRenderer,
    /// The FFmpeg device on the renderer's device, kept whether or not this render decodes on it,
    /// so a later render can.
    pub(super) video: VideoDevice,
    pub(super) devices: DeviceReservation<'static>,
}

impl HeldRenderer {
    /// Whether the device can do what `needs` asks of it.
    pub(super) fn covers(&self, needs: DeviceNeeds) -> bool {
        let (decodes, encodes) = self.video_queues();
        (decodes || !needs.decode) && (encodes || !needs.vulkan_encode)
    }

    /// Whether the device has video decode and video encode queues FFmpeg can use.
    fn video_queues(&self) -> (bool, bool) {
        #[cfg(all(target_os = "linux", feature = "vulkan"))]
        if let Some(device) = &self.video {
            return (device.can_decode(), device.can_encode());
        }
        (false, false)
    }

    /// Gives back any room past what the renderer's device takes alone, such as an encoder's
    /// device that has closed.
    pub(super) fn reserve_only_renderer(&mut self) {
        #[cfg(all(target_os = "linux", feature = "vulkan"))]
        let shares_video = self.video.is_some();
        #[cfg(not(all(target_os = "linux", feature = "vulkan")))]
        let shares_video = false;
        self.devices.shrink(renderer_contexts(shares_video));
    }
}

/// Per-render state. Fields drop in order: the media decoders close before the renderer, and the
/// reservation goes last.
pub(super) struct Job<'a> {
    pub(super) composition: &'a Composition,
    pub(super) media: LocalMediaStore,
    pub(super) cancel: CancelToken,
    pub(super) renderer: GpuCompositionRenderer,
    video: VideoDevice,
    devices: DeviceReservation<'static>,
    /// Whether a session may keep the renderer: the render opens no encoder with devices of its
    /// own.
    reusable: bool,
    /// The time opening the render and compiling the composition took, which the report adds to
    /// the run's.
    pub(super) open_timing: RenderTiming,
}

/// What rendering a frame uses of a [`Job`]: the renderer, mutably, and the rest shared, so audio
/// can mix from the same composition and media while frames render.
pub(super) struct FrameJob<'j> {
    pub(super) composition: &'j Composition,
    pub(super) media: &'j LocalMediaStore,
    pub(super) cancel: &'j CancelToken,
    pub(super) renderer: &'j mut GpuCompositionRenderer,
}

impl<'a> Job<'a> {
    /// Opens the render's renderer with `open`, which is given `session`'s renderer, set up for
    /// `config`, when its device decodes on hardware and shares a Vulkan Video encoder as far as
    /// the render may need. Otherwise, or when `encoder` is [`GpuEncoder::Other`], whose encoders
    /// open devices of their own, the session closes its renderer before the render waits for
    /// room. Decoders attach only after encoder fallback has chosen the final renderer.
    pub(super) fn open<T>(
        composition: &'a Composition,
        mut media: LocalMediaStore,
        config: &RendererConfig,
        cancel: CancelToken,
        session: Option<&mut RenderSession>,
        encoder: GpuEncoder,
        open: impl FnOnce(
            RendererOpen<'_>,
            Option<HeldRenderer>,
            &CancelToken,
        ) -> Result<(HeldRenderer, T), Error>,
    ) -> Result<(Self, T), Error> {
        let hardware_decode = media.video_options.prefer_hardware_decode;
        let needs = (encoder != GpuEncoder::Other).then_some(DeviceNeeds {
            decode: hardware_decode,
            vulkan_encode: encoder == GpuEncoder::Vulkan,
        });
        let reusable = needs.is_some();
        let lent = match session {
            Some(session) => session.lend(config, needs)?,
            None => None,
        };
        let timing = OpenTiming::default();
        let renderer = RendererOpen {
            config,
            hardware_decode,
            timing: &timing,
        };
        let started = Instant::now();
        let (held, opened) = open(renderer, lent, &cancel)?;
        let (device_wait, device_open) = (timing.device_wait.get(), timing.device_open.get());
        let open_timing = RenderTiming {
            device_wait,
            device_open,
            encoder_open: started
                .elapsed()
                .saturating_sub(device_wait)
                .saturating_sub(device_open),
            ..RenderTiming::default()
        };
        let HeldRenderer {
            renderer,
            video,
            devices,
        } = held;
        media.decode_on(&video);
        let job = Self {
            composition,
            media,
            cancel,
            renderer,
            video,
            devices,
            reusable,
            open_timing,
        };
        Ok((job, opened))
    }

    pub(super) fn compile(
        &mut self,
        alpha: OutputAlpha,
        format: TextureFormat,
    ) -> Result<(), Error> {
        self.renderer.set_output_alpha(alpha);
        timed(&mut self.open_timing.compile, || {
            self.renderer
                .compile_with_output_format(self.composition, format)
        })
        .map_err(|err| Error::engine("failed to compile composition", err))
    }

    /// The parts of the job rendering a frame uses.
    pub(super) fn frame_job(&mut self) -> FrameJob<'_> {
        FrameJob {
            composition: self.composition,
            media: &self.media,
            cancel: &self.cancel,
            renderer: &mut self.renderer,
        }
    }

    /// Keep a lookahead window for each source frame the composition reads.
    pub(super) fn prefetch(&mut self, frame: u32) {
        self.frame_job().prefetch(frame);
    }

    pub(super) fn render_raster(
        &mut self,
        frame: u32,
        timing: &mut RenderTiming,
    ) -> Result<RenderedFrame, Error> {
        self.frame_job().render_raster(frame, timing)
    }

    /// What the render did, and its renderer when a session may keep it. The media closes first.
    pub(super) fn finish(
        self,
        frames: u32,
        timing: RenderTiming,
    ) -> (RenderReport, Option<HeldRenderer>) {
        let Self {
            media,
            mut renderer,
            video,
            devices,
            reusable,
            ..
        } = self;
        let report = RenderReport::finish(&mut renderer, frames, timing);
        drop(media);
        let held = HeldRenderer {
            renderer,
            video,
            devices,
        };
        (report, reusable.then_some(held))
    }
}

impl FrameJob<'_> {
    /// Keep a lookahead window for each source frame the composition reads.
    pub(super) fn prefetch(&self, frame: u32) {
        let Ok(requirements) =
            crate::media::collect_frame_requirements(self.composition, self.media, frame)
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
                .bind_frame(self.composition, frame, self.media, RenderTarget::Owned)
        })
        .map_err(failed)?;
        let uploaded = timed(&mut timing.upload, || bound.upload()).map_err(failed)?;
        timed(&mut timing.render, || uploaded.submit()).map_err(failed)
    }
}
