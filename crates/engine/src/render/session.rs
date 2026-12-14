use std::path::Path;

use crate::{composition::Composition, gpu::DEFAULT_MAX_TEXT_GLYPHS};
use lumen_gpu::GpuSettings;

use super::{
    Error, OutputFormat, RenderOptions, RenderProgress, RenderedOutput, job::HeldRenderer,
    media::LocalMediaStore,
};

/// Reuses a GPU device and static shader programs across sequential renders. Each job
/// opens its own media, fonts and encoder and starts its output at time zero.
///
/// Stills, image sequences and videos with only eligible software encoders use the
/// session's [`GpuSettings`] in place of `options.config.gpu`. Hardware decode or an
/// eligible hardware encoder closes the session's renderer and uses the ordinary
/// per-job path, including encoder fallbacks.
///
/// An idle session retains the text atlas and one device reservation. The device
/// allocator can retain roughly the peak GPU memory of the largest job. Call
/// [`release`](Self::release) when idle memory matters. A failed or cancelled job
/// releases the renderer. The session also gives it up to respect the device budget
/// and the order of waiting renders.
pub struct RenderSession {
    gpu: GpuSettings,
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
        let rendered = RenderedOutput::from_temp_file(options, |path| {
            Self::render_with(Some(&mut *self), composition, options, path, on_progress)
        });
        self.release_on_error(rendered)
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
        let format = Self::render_with(Some(&mut *self), composition, options, path, on_progress);
        self.release_on_error(format)
    }

    /// `result`, closing the kept renderer when it is an error, as a render that kept its renderer
    /// may still fail or be cancelled before its output is in place.
    fn release_on_error<T>(&mut self, result: Result<T, Error>) -> Result<T, Error> {
        if result.is_err() {
            self.release();
        }
        result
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

    /// The kept renderer, for a render that draws with `media_store` on neither a GPU encoder nor
    /// hardware decode. The render opens its renderer, if none is kept, with the session's settings,
    /// and puts it back with [`Self::keep`] once it ends well. While another render waits for room,
    /// the kept renderer closes, and the render opens one in its turn.
    pub(super) fn lend(
        &mut self,
        media_store: &mut LocalMediaStore,
    ) -> Result<Option<HeldRenderer>, Error> {
        media_store.gpu = self.gpu.clone();
        let Some(mut kept) = self.kept.take() else {
            return Ok(None);
        };
        if !kept.devices.wake() {
            return Ok(None);
        }
        kept.set_render_scale(media_store.render_scale)
            .map_err(|err| Error::engine("failed to set the render scale", err))?;
        kept.set_max_text_glyphs(DEFAULT_MAX_TEXT_GLYPHS);
        Ok(Some(kept))
    }

    /// Keeps `held` for the next render with only the programs of its own shaders, or closes it
    /// when the budget has too little room to spare for it.
    pub(super) fn keep(&mut self, mut held: HeldRenderer) {
        held.release_keeping_programs();
        if held.devices.idle() {
            self.kept = Some(held);
        }
    }

    /// The programs the kept renderer has built, when there is one.
    #[cfg(test)]
    pub(super) fn created_programs(&self) -> Option<u64> {
        let kept = self.kept.as_ref()?;
        Some(kept.created_program_count())
    }
}
