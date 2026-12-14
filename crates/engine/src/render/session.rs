use std::{
    ops::{Deref, DerefMut},
    path::Path,
};

use crate::{
    composition::Composition,
    gpu::{DEFAULT_MAX_TEXT_GLYPHS, GpuCompositionRenderer},
};
use lumen_gpu::GpuSettings;

use super::{
    Error, OutputFormat, RenderOptions, RenderProgress, RenderedOutput,
    device_budget::DeviceReservation, media::LocalMediaStore,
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

/// A renderer and the room its devices hold in the device budget, given back after it closes.
pub(super) struct HeldRenderer {
    renderer: GpuCompositionRenderer,
    devices: DeviceReservation<'static>,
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

    /// The kept renderer, for a render that draws with `media_store` and may encode on a GPU
    /// when `hardware_encoder` is set. A render the session lends to opens its renderer, if none is
    /// kept, with the session's settings, and puts it back with [`Self::keep`] once it ends well.
    /// For any other render the session closes the kept renderer, so that render waits for its own
    /// devices' room with none held here, and `session` becomes `None`. While another render waits
    /// for room, the kept renderer closes too, and the render opens one in its turn.
    pub(super) fn lend(
        session: &mut Option<&mut Self>,
        media_store: &mut LocalMediaStore,
        hardware_encoder: bool,
    ) -> Result<Option<HeldRenderer>, Error> {
        let Some(this) = session.as_deref_mut() else {
            return Ok(None);
        };
        let kept = this.kept.take();
        if hardware_encoder || media_store.video_options.prefer_hardware_decode {
            *session = None;
            return Ok(None);
        }
        media_store.gpu = this.gpu.clone();
        let Some(mut kept) = kept else {
            return Ok(None);
        };
        if !kept.devices.wake() {
            return Ok(None);
        }
        kept.renderer
            .set_render_scale(media_store.render_scale)
            .map_err(|err| Error::engine("failed to set the render scale", err))?;
        kept.renderer.set_max_text_glyphs(DEFAULT_MAX_TEXT_GLYPHS);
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

impl HeldRenderer {
    pub(super) fn new(
        renderer: GpuCompositionRenderer,
        devices: DeviceReservation<'static>,
    ) -> Self {
        Self { renderer, devices }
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
