use std::path::Path;

use crate::composition::Composition;
use lumen_ffmpeg::VideoEncoderChoice;
use lumen_gpu::GpuSettings;

use super::{
    CancelToken, Error, ImageRender, OutputFormat, RenderOptions, RenderOutput, RenderProgress,
    RenderedOutput, VideoRender,
    gpu::render_to_path,
    job::{DeviceNeeds, HeldRenderer, RendererConfig},
    media::LocalMediaStore,
};

/// Reuses a GPU device and static shader programs across sequential renders. Each job
/// opens its own media, fonts and encoder and starts its output at time zero. Every job opens its
/// renderer with the session's [`GpuSettings`] in place of `options.config.gpu`.
///
/// A job draws with the session's renderer when its device does what the job may need: decode
/// video on hardware, and share it with a Vulkan Video encoder such as `h264_vulkan`. Otherwise the
/// session closes it and the job opens a renderer that does, which the session keeps afterwards.
/// A Vulkan Video encoder that won't start on the session's device closes it, and the encoders
/// after it fall back to a renderer of their own. A job that may encode with NVENC, VideoToolbox
/// or another encoder that opens devices of its own closes the session's renderer, and the session
/// doesn't keep that job's.
///
/// An idle session retains the text atlas and one device reservation. The device
/// allocator can retain roughly the peak GPU memory of the largest job. Call
/// [`release`](Self::release) when idle memory matters. The session keeps a renderer only once its
/// job's output is in place, so a failed or cancelled job closes it. The session also gives it up
/// to respect the device budget and the order of waiting renders.
pub struct RenderSession {
    pub(super) gpu: GpuSettings,
    kept: Option<HeldRenderer>,
}

impl RenderSession {
    /// A session that opens its renderer with `gpu` at its first render.
    pub fn new(gpu: GpuSettings) -> Self {
        Self { gpu, kept: None }
    }

    /// Renders as [`render_project`](super::render_project) does, with the session's renderer
    /// where it can.
    pub fn render(
        &mut self,
        composition: &Composition,
        options: &RenderOptions,
        on_progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<RenderedOutput, Error> {
        RenderedOutput::from_temp_file(options, |path| {
            self.render_to_path(composition, options, path, on_progress)
        })
    }

    /// Renders as [`render_project_to_path`](super::render_project_to_path) does, with the
    /// session's renderer where it can.
    pub fn render_to_path(
        &mut self,
        composition: &Composition,
        options: &RenderOptions,
        path: &Path,
        on_progress: &mut dyn FnMut(RenderProgress),
    ) -> Result<OutputFormat, Error> {
        render_to_path(Some(self), composition, options, path, on_progress)
    }

    /// Opens a render as [`VideoRender::open`] does, with the session's renderer where it can and
    /// the session's [`GpuSettings`] in place of `renderer.gpu`. [`VideoRender::run`] gives the
    /// renderer back to the session once the output is complete.
    #[allow(
        clippy::too_many_arguments,
        reason = "what `VideoRender::open` takes, on the session"
    )]
    pub fn open_video<'a>(
        &'a mut self,
        composition: &'a Composition,
        media_store: LocalMediaStore,
        renderer: &RendererConfig,
        choice: VideoEncoderChoice,
        output: &Path,
        render: &RenderOutput,
        cancel: CancelToken,
    ) -> Result<VideoRender<'a>, Error> {
        let renderer = self.renderer_config(renderer);
        let video = VideoRender::open_with(
            composition,
            media_store,
            &renderer,
            choice,
            output,
            render,
            cancel,
            Some(&mut *self),
        )?;
        Ok(video.kept_by(self))
    }

    /// Opens a render as [`ImageRender::open`] does, with the session's renderer where it can and
    /// the session's [`GpuSettings`] in place of `renderer.gpu`. [`ImageRender::run`] gives the
    /// renderer back to the session once it has handed over every frame.
    pub fn open_image<'a>(
        &'a mut self,
        composition: &'a Composition,
        media_store: LocalMediaStore,
        renderer: &RendererConfig,
        output: &RenderOutput,
        cancel: CancelToken,
    ) -> Result<ImageRender<'a>, Error> {
        let renderer = self.renderer_config(renderer);
        let image = ImageRender::open_with(
            composition,
            media_store,
            &renderer,
            output,
            cancel,
            Some(&mut *self),
        )?;
        Ok(image.kept_by(self))
    }

    /// Closes the kept renderer and gives its room in the device budget back. The next render
    /// opens another.
    pub fn release(&mut self) {
        self.kept = None;
    }

    /// Whether a renderer is kept for the next render.
    pub fn is_open(&self) -> bool {
        self.kept.is_some()
    }

    /// `config` with the session's GPU settings.
    fn renderer_config(&self, config: &RendererConfig) -> RendererConfig {
        RendererConfig {
            gpu: self.gpu.clone(),
            ..config.clone()
        }
    }

    /// The kept renderer, set up for a job with `config`, when its device covers the job's
    /// `needs`. It closes instead when it doesn't, when the job has no `needs` it can meet because
    /// its encoders open devices of their own, or while another render waits for room, and the job
    /// opens one in its turn.
    pub(super) fn lend(
        &mut self,
        config: &RendererConfig,
        needs: Option<DeviceNeeds>,
    ) -> Result<Option<HeldRenderer>, Error> {
        let Some(mut kept) = self.kept.take() else {
            return Ok(None);
        };
        if !needs.is_some_and(|needs| kept.covers(needs)) || !kept.devices.wake() {
            return Ok(None);
        }
        config
            .apply(&mut kept.renderer)
            .map_err(|err| Error::engine("failed to set up the kept renderer", err))?;
        Ok(Some(kept))
    }

    /// Keeps `held` for the next render with only the programs of its own shaders and the room its
    /// device takes, or closes it when the budget has too little room to spare for it.
    pub(super) fn keep(&mut self, mut held: HeldRenderer) {
        held.renderer.release_keeping_programs();
        // Lets wgpu free the pipelines of dropped runtime shaders now rather than at the next use.
        let _ = held
            .renderer
            .gpu_renderer()
            .device
            .poll(lumen_gpu::wgpu::PollType::Poll);
        held.reserve_only_renderer();
        if held.devices.idle() {
            self.kept = Some(held);
        }
    }

    /// The programs the kept renderer has built, when there is one.
    #[cfg(test)]
    pub(super) fn created_programs(&self) -> Option<u64> {
        let kept = self.kept.as_ref()?;
        Some(kept.renderer.created_program_count())
    }

    /// Whether the kept renderer's device covers `needs`, when there is one.
    #[cfg(test)]
    pub(super) fn kept_covers(&self, needs: DeviceNeeds) -> Option<bool> {
        Some(self.kept.as_ref()?.covers(needs))
    }
}
