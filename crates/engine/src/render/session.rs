use std::path::Path;

use crate::composition::Composition;
use lumen_gpu::GpuSettings;

use super::{
    Error, OutputFormat, RenderOptions, RenderProgress, RenderedOutput,
    gpu::render_to_path,
    job::{HeldRenderer, RendererConfig},
};

/// Reuses a GPU device and static shader programs across sequential renders. Each job
/// opens its own media, fonts and encoder and starts its output at time zero. Every job opens its
/// renderer with the session's [`GpuSettings`] in place of `options.config.gpu`.
///
/// Stills, image sequences and videos with only eligible software encoders draw with the session's
/// renderer. Hardware decode or an eligible hardware encoder closes it and opens a renderer of the
/// job's own, including encoder fallbacks, which the session doesn't keep.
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

    /// Closes the kept renderer and gives its room in the device budget back. The next render
    /// opens another.
    pub fn release(&mut self) {
        self.kept = None;
    }

    /// Whether a renderer is kept for the next render.
    pub fn is_open(&self) -> bool {
        self.kept.is_some()
    }

    /// The kept renderer, set up for a job with `config`. While another render waits for room it
    /// closes instead, and the job opens one in its turn.
    pub(super) fn lend(&mut self, config: &RendererConfig) -> Result<Option<HeldRenderer>, Error> {
        let Some(mut kept) = self.kept.take() else {
            return Ok(None);
        };
        if !kept.devices.wake() {
            return Ok(None);
        }
        config
            .apply(&mut kept.renderer)
            .map_err(|err| Error::engine("failed to set up the kept renderer", err))?;
        Ok(Some(kept))
    }

    /// Keeps `held` for the next render with only the programs of its own shaders, or closes it
    /// when the budget has too little room to spare for it.
    pub(super) fn keep(&mut self, mut held: HeldRenderer) {
        held.renderer.release_keeping_programs();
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
}
