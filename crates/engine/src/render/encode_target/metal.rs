use std::{collections::VecDeque, path::Path};

use crate::{
    composition::Composition,
    gpu::{
        GpuCompositionRenderer, MetalVideoToolboxTarget, MetalVideoToolboxTargetPool, RenderTarget,
        RenderedFrame,
    },
};
use lumen_ffmpeg::{AudioPacketEncoder, BitDepth, EncoderCandidate, GpuBackend, MuxedEncoder};

use super::{Error, RenderTiming, encode_failed, gpu_texture_encoder, poll_failed, timed};
use crate::render::{
    device_budget::DeviceReservation,
    job::{FrameJob, HeldRenderer, Job, RendererOpen},
};

const FRAMES_IN_FLIGHT: usize = 3;

struct PendingFrame {
    frame: u32,
    target: MetalVideoToolboxTarget,
    submitted: RenderedFrame,
}

pub(in crate::render) struct MetalTarget {
    pool: MetalVideoToolboxTargetPool,
    pending: VecDeque<PendingFrame>,
    encoder: MuxedEncoder,
}

impl MetalTarget {
    /// Opens a renderer holding `devices`, and VideoToolbox on frames it draws into textures the
    /// encoder reads.
    pub(super) fn open(
        composition: &Composition,
        renderer: RendererOpen<'_>,
        devices: DeviceReservation<'static>,
        output: &Path,
        candidate: &EncoderCandidate,
        depth: BitDepth,
    ) -> anyhow::Result<(HeldRenderer, Self)> {
        let held = renderer.held(devices)?;
        held.renderer.check_output_size(composition)?;
        let size = held.renderer.output_size(composition);
        let pool = MetalVideoToolboxTargetPool::bgra8(held.renderer.gpu_renderer(), size)?;
        let encoder = gpu_texture_encoder(
            composition,
            output,
            size,
            candidate,
            depth,
            GpuBackend::Metal,
            &renderer.timing.encoder_open,
            |_| {},
        )?;
        Ok((
            held,
            Self {
                pool,
                pending: VecDeque::new(),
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
        let target = self
            .pool
            .acquire(renderer.gpu_renderer(), pts)
            .map_err(|err| Error::engine(format!("failed to acquire frame {frame}"), err))?;
        let submitted = timed(&mut timing.render, || {
            renderer.render(
                job.composition,
                frame,
                job.media,
                RenderTarget::External(target.external_texture()),
            )
        })
        .map_err(|err| Error::engine(format!("render failed at frame {frame}"), err))?;
        self.pending.push_back(PendingFrame {
            frame,
            target,
            submitted,
        });
        if self.pending.len() >= FRAMES_IN_FLIGHT {
            self.encode_oldest(renderer, timing)?;
        }
        Ok(())
    }

    pub(super) fn take_audio_encoder(&mut self) -> Option<AudioPacketEncoder> {
        self.encoder.take_audio_encoder()
    }

    /// Encodes the frames still in flight and returns the encoder, stopping early once the job is
    /// cancelled.
    pub(super) fn drain(
        mut self,
        job: &Job,
        timing: &mut RenderTiming,
    ) -> Result<MuxedEncoder, Error> {
        while !self.pending.is_empty() {
            job.cancel.check()?;
            self.encode_oldest(&job.renderer, timing)?;
        }
        Ok(self.encoder)
    }

    fn encode_oldest(
        &mut self,
        renderer: &GpuCompositionRenderer,
        timing: &mut RenderTiming,
    ) -> Result<(), Error> {
        let Some(PendingFrame {
            frame,
            target,
            submitted,
        }) = self.pending.pop_front()
        else {
            return Ok(());
        };
        timed(&mut timing.gpu, || {
            submitted.wait(&renderer.gpu_renderer().device)
        })
        .map_err(|err| poll_failed(frame, err))?;
        timed(&mut timing.encode_send, || {
            self.encoder.write_gpu_frame(&target.video_input())
        })
        .map_err(|err| encode_failed(format!("encode failed at frame {frame}: {err}")))
    }
}
