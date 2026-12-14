use std::path::Path;

use crate::{
    composition::Composition,
    gpu::{GpuCompositionRenderer, RenderedFrame, VulkanVideoTarget},
};
use anyhow::anyhow;
use lumen_ffmpeg::{BitDepth, EncoderCandidate, GpuBackend, GpuVideoInput, MuxedEncoder};
use lumen_gpu::wgpu::SubmissionIndex;

use super::{
    Error, RenderTiming, checked_size, encode_failed, gpu_texture_encoder, poll, render_failed,
    timed,
};
use crate::render::{
    device_budget::DeviceReservation,
    job::{HeldRenderer, Job, RendererOpen},
};

pub(in crate::render) struct VulkanTarget {
    target: VulkanVideoTarget,
    encoder: MuxedEncoder,
    previous_render: Option<SubmissionIndex>,
}

impl VulkanTarget {
    /// Opens a renderer holding `devices` and an encoder on one Vulkan device, so frames never
    /// leave the GPU. Decoders share the device too where the hardware has them.
    pub(super) fn open(
        composition: &Composition,
        renderer: RendererOpen<'_>,
        devices: DeviceReservation<'static>,
        output: &Path,
        candidate: &EncoderCandidate,
        depth: BitDepth,
    ) -> anyhow::Result<(HeldRenderer, Self)> {
        let (mut opened, device) = pollster::block_on(
            GpuCompositionRenderer::new_vulkan_video_with_settings(&renderer.config.gpu),
        )?;
        renderer.config.apply(&mut opened)?;
        let size = opened.output_size(composition);
        if !size.width.is_multiple_of(2) || !size.height.is_multiple_of(2) {
            return Err(anyhow!(
                "YUV 4:2:0 frames for Vulkan encode need even dimensions, got {}x{}",
                size.width,
                size.height
            ));
        }
        opened.check_output_size(composition)?;
        let target = VulkanVideoTarget::new(opened.gpu_renderer(), size, depth.into(), true);
        let encoder = gpu_texture_encoder(
            composition,
            output,
            size,
            candidate,
            depth,
            GpuBackend::Vulkan,
            |config| config.vulkan_device = Some(device.clone()),
        )?;
        let held = HeldRenderer {
            renderer: opened,
            decode_device: device.can_decode().then_some(device),
            devices,
        };
        Ok((
            held,
            Self {
                target,
                encoder,
                previous_render: None,
            },
        ))
    }

    pub(super) fn write_frame(
        &mut self,
        job: &mut Job,
        frame: u32,
        pts: u32,
        timing: &mut RenderTiming,
    ) -> Result<(), Error> {
        let RenderedFrame { raster, submission } = job.render_raster(frame, timing)?;
        let renderer = &job.renderer;
        checked_size(renderer.output_size(job.composition), &raster, frame)?;
        let video_frame = timed(&mut timing.render, || {
            self.target.convert(
                renderer.gpu_renderer(),
                &raster.texture,
                Some(i64::from(pts)),
            )
        })
        .map_err(|err| render_failed(format!("YUV conversion failed at frame {frame}: {err}")))?;
        // Holds the GPU to the frame before this one, so a frame waits for about one frame's work.
        // With the queue free to run ahead, that wait builds up in the encoder and lands on every
        // third frame, where B-frames make it take three at once.
        poll(
            renderer,
            frame,
            timing,
            self.previous_render.replace(submission),
        )?;
        timed(&mut timing.encode_send, || {
            self.encoder
                .write_gpu_frame(&GpuVideoInput::Vulkan(&video_frame))
        })
        .map_err(|err| encode_failed(format!("encode failed at frame {frame}: {err}")))
    }

    pub(super) fn into_encoder(self) -> MuxedEncoder {
        self.encoder
    }
}
