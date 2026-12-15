use std::path::Path;

use crate::{
    composition::Composition,
    gpu::{CudaNvencTarget, CudaNvencTargetPool, RenderTarget},
};
use anyhow::anyhow;
use lumen_ffmpeg::{AudioPacketEncoder, BitDepth, EncoderCandidate, GpuBackend, MuxedEncoder};

use super::{Error, RenderTiming, encode_failed, gpu_texture_encoder, poll, timed};
use crate::render::{
    device_budget::DeviceReservation,
    job::{FrameJob, HeldRenderer, RendererOpen},
};

pub(in crate::render) struct CudaTarget {
    target: CudaNvencTarget,
    _pool: CudaNvencTargetPool,
    encoder: MuxedEncoder,
}

impl CudaTarget {
    /// Opens a renderer holding `devices`, and NVENC on frames it draws into memory CUDA imports.
    pub(super) fn open(
        composition: &Composition,
        renderer: RendererOpen<'_>,
        devices: DeviceReservation<'static>,
        output: &Path,
        candidate: &EncoderCandidate,
        depth: BitDepth,
    ) -> anyhow::Result<(HeldRenderer, Self)> {
        let held = renderer.held(devices)?;
        let gpu = held.renderer.gpu_renderer();
        held.renderer.check_output_size(composition)?;
        let size = held.renderer.output_size(composition);
        let pool = CudaNvencTargetPool::new(gpu, size, depth.into(), true)
            .map_err(|err| anyhow!("failed to create CUDA/NVENC target pool: {err}"))?;
        let target = pool
            .acquire(gpu)
            .map_err(|err| anyhow!("failed to create CUDA/NVENC target: {err}"))?;
        tracing::info!(
            cuda_ordinal = pool.cuda_ordinal(),
            vulkan_device = %pool.vulkan_device().name,
            "created CUDA primary context for Vulkan device"
        );
        let encoder = gpu_texture_encoder(
            composition,
            output,
            size,
            candidate,
            depth,
            GpuBackend::Cuda,
            &renderer.timing.encoder_open,
            |config| config.cuda_ordinal = Some(pool.cuda_ordinal()),
        )?;
        Ok((
            held,
            Self {
                target,
                _pool: pool,
                encoder,
            },
        ))
    }

    pub(super) fn write_frame(
        &mut self,
        job: &mut FrameJob,
        frame: u32,
        pts: u32,
        timing: &mut RenderTiming,
    ) -> Result<(), Error> {
        let renderer = &mut *job.renderer;
        timed(&mut timing.render, || {
            renderer.render(
                job.composition,
                frame,
                job.media,
                RenderTarget::External(self.target.external_texture()),
            )
        })
        .map_err(|err| Error::engine(format!("render failed at frame {frame}"), err))?;
        let converted = timed(&mut timing.render, || {
            self.target.convert(renderer.gpu_renderer())
        });
        poll(renderer, frame, timing, Some(converted))?;
        timed(&mut timing.encode_send, || {
            let frame_ref = self
                .target
                .video_frame(Some(i64::from(pts)))
                .map_err(|err| {
                    encode_failed(format!("CUDA frame failed at frame {frame}: {err}"))
                })?;
            self.encoder
                .write_gpu_frame(&self.target.video_input(&frame_ref))
                .map_err(|err| encode_failed(format!("encode failed at frame {frame}: {err}")))
        })
    }

    pub(super) fn take_audio_encoder(&mut self) -> Option<AudioPacketEncoder> {
        self.encoder.take_audio_encoder()
    }

    pub(super) fn into_encoder(self) -> MuxedEncoder {
        self.encoder
    }
}
