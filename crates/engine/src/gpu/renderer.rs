use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{Arc, Mutex},
};

use crate::{
    composition::Composition,
    error::RenderError,
    gpu::{
        BoundFrame, MediaTextureKey, RasterHandle, RenderTarget, RenderedFrame, TextUploads,
        UploadedFrame, frame_graph::FrameGraph, types::OpenFrame,
    },
    media::{CpuMediaFrame, MediaStore},
};

#[cfg(feature = "ffmpeg")]
use super::media::GpuMediaFrameImporter;

struct CachedMediaTexture {
    texture: Arc<lumen_gpu::wgpu::Texture>,
    last_used: u64,
    bytes: u64,
}

/// Image textures, which are never written once cached. Replaced images get new keys, so textures
/// nothing binds are freed least recently used first once they exceed the budget; textures something
/// binds don't count against it and always stay.
pub(crate) struct MediaTextureCache {
    textures: HashMap<MediaTextureKey, CachedMediaTexture>,
    budget: u64,
    clock: u64,
    upload_count: u64,
}

impl MediaTextureCache {
    fn new() -> Self {
        Self {
            textures: HashMap::new(),
            budget: super::CacheBudgets::default().image_textures,
            clock: 0,
            upload_count: 0,
        }
    }

    pub(super) fn get(&mut self, key: &MediaTextureKey) -> Option<Arc<lumen_gpu::wgpu::Texture>> {
        self.clock += 1;
        let cached = self.textures.get_mut(key)?;
        cached.last_used = self.clock;
        Some(Arc::clone(&cached.texture))
    }

    pub(super) fn insert(&mut self, key: MediaTextureKey, texture: Arc<lumen_gpu::wgpu::Texture>) {
        self.upload_count += 1;
        self.clock += 1;
        let bytes = u64::from(texture.width())
            * u64::from(texture.height())
            * u64::from(texture.format().block_copy_size(None).unwrap_or(4));
        self.textures.insert(
            key,
            CachedMediaTexture {
                texture,
                last_used: self.clock,
                bytes,
            },
        );
    }

    /// Frees unbound textures, least recently used first, until those left fit the budget. Call
    /// after anything that may have released a binding.
    fn evict(&mut self) {
        let mut unbound: Vec<_> = self
            .textures
            .iter()
            .filter(|(_, cached)| Arc::strong_count(&cached.texture) == 1)
            .map(|(key, cached)| (cached.last_used, cached.bytes, key.clone()))
            .collect();
        let mut held: u64 = unbound.iter().map(|(_, bytes, _)| bytes).sum();
        unbound.sort_unstable_by_key(|(last_used, ..)| std::cmp::Reverse(*last_used));
        while held > self.budget {
            let Some((_, bytes, key)) = unbound.pop() else {
                return;
            };
            if let Some(evicted) = self.textures.remove(&key) {
                evicted.texture.destroy();
            }
            held -= bytes;
        }
    }

    fn held_bytes(&self) -> u64 {
        self.textures.values().map(|cached| cached.bytes).sum()
    }

    fn destroy_all(&mut self) {
        for cached in self.textures.values() {
            cached.texture.destroy();
        }
        self.textures.clear();
    }
}

pub(super) fn create_media_texture(
    device: &lumen_gpu::wgpu::Device,
    size: lumen_gpu::Size,
    format: lumen_gpu::wgpu::TextureFormat,
) -> Arc<lumen_gpu::wgpu::Texture> {
    Arc::new(device.create_texture(&lumen_gpu::wgpu::TextureDescriptor {
        label: Some("lumen media frame"),
        size: size.as_extent(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: lumen_gpu::wgpu::TextureDimension::D2,
        format,
        usage: lumen_gpu::wgpu::TextureUsages::TEXTURE_BINDING
            | lumen_gpu::wgpu::TextureUsages::COPY_DST
            | lumen_gpu::wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    }))
}

/// How an output holds alpha. Float outputs take premultiplied linear light, whichever the
/// composition's blend space; with [`OutputAlpha::Opaque`] they take the frame over black,
/// composited in the blend space, with alpha 1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OutputAlpha {
    /// sRGB-encoded colour multiplied by alpha, as canvases and compositors take it. No channel is
    /// above alpha, and a pixel of alpha 0 is transparent black.
    #[default]
    Premultiplied,
    /// sRGB-encoded colour apart from its alpha, as PNG holds it. A pixel of alpha 0 is
    /// transparent black.
    Straight,
    /// Shown over black at full alpha, for encoders and formats without alpha.
    Opaque,
}

/// How `media_output` writes a frame's output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OutputEncoding {
    pub(crate) alpha: OutputAlpha,
    /// Dithers the quantisation to 8 bits.
    pub(crate) dither: bool,
}

/// What recording has cost, across every frame so far.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameGraphStats {
    /// Bytes of textures the graph adopted, such as external targets and images.
    pub adopted_bytes: u64,
    pub recorder: lumen_gpu::RecorderStats,
    pub held_bytes: u64,
    pub retained_bytes: u64,
    pub bind_groups: usize,
    pub programs: usize,
}

/// Most glyph, stroke and decoration instances one text node draws unless the host sets another
/// limit: a full 1920 × 1080 frame of 16 px monospace text.
pub const DEFAULT_MAX_TEXT_GLYPHS: usize = 16_384;

/// Largest text limit a host can set. The instances of a text node are bound as one storage
/// buffer, and this many fill the 128 MiB that WebGPU guarantees a binding.
pub const MAX_TEXT_GLYPHS_CEILING: usize = 1 << 20;

pub struct GpuCompositionRenderer {
    renderer: lumen_gpu::Renderer,
    graph: FrameGraph,
    text_atlas: Arc<Mutex<lumen_text::GlyphAtlas>>,
    text_atlas_texture: Option<Arc<lumen_gpu::wgpu::Texture>>,
    output_format: lumen_gpu::wgpu::TextureFormat,
    output_encoding: OutputEncoding,
    reuse_static_output: bool,
    full_frame_sources: bool,
    max_text_glyphs: usize,
    max_image_side: u32,
    profile_nodes: bool,
    capture_scenes: bool,
    camera_override: Option<super::SceneCamera>,
    /// What [`Self::set_render_scale`] set, and the device pixels per canvas pixel it stands for.
    render_scale: (f32, f64),
    cache_budgets: super::CacheBudgets,
    media_texture_cache: MediaTextureCache,
    /// Whether a frame is bound and not yet submitted or abandoned. Its guard abandons it when
    /// dropped, and the next bind or reset abandons one a panic or a leak left behind.
    frame_open: bool,
    #[cfg(feature = "ffmpeg")]
    gpu_media_importer: GpuMediaFrameImporter,
}

impl GpuCompositionRenderer {
    /// Creates a renderer with [`lumen_gpu::GpuSettings::from_env`].
    pub async fn new() -> crate::Result<Self> {
        Self::new_with_settings(&lumen_gpu::GpuSettings::from_env()).await
    }

    /// Creates a renderer that reads no environment variables.
    pub async fn new_with_settings(settings: &lumen_gpu::GpuSettings) -> crate::Result<Self> {
        let renderer = lumen_gpu::Renderer::new_with_settings(settings)
            .await
            .map_err(|error| RenderError::Gpu {
                details: error.to_string(),
            })?;
        tracing::debug!(target: "lumen_render", "created gpu composition renderer");
        Ok(Self::from_renderer(renderer))
    }

    pub fn from_device(device: lumen_gpu::wgpu::Device, queue: lumen_gpu::wgpu::Queue) -> Self {
        Self::from_renderer(lumen_gpu::Renderer::from_device(device, queue))
    }

    pub fn from_renderer(renderer: lumen_gpu::Renderer) -> Self {
        Self {
            graph: FrameGraph::new(&renderer),
            renderer,
            text_atlas: Arc::new(Mutex::new(lumen_text::GlyphAtlas::new(
                super::types::TEXT_ATLAS_SIZE,
            ))),
            text_atlas_texture: None,
            output_format: lumen_gpu::wgpu::TextureFormat::Rgba8Unorm,
            output_encoding: OutputEncoding {
                alpha: OutputAlpha::Premultiplied,
                dither: true,
            },
            reuse_static_output: true,
            full_frame_sources: false,
            max_text_glyphs: DEFAULT_MAX_TEXT_GLYPHS,
            max_image_side: u32::MAX,
            profile_nodes: false,
            capture_scenes: false,
            camera_override: None,
            render_scale: (1.0, 1.0),
            cache_budgets: super::CacheBudgets::default(),
            media_texture_cache: MediaTextureCache::new(),
            frame_open: false,
            #[cfg(feature = "ffmpeg")]
            gpu_media_importer: GpuMediaFrameImporter::default(),
        }
    }

    /// Sets the most glyph, stroke and decoration instances one text node may draw, which bounds
    /// the work a composition can ask of its text. A text over it is a render error. The default is
    /// [`DEFAULT_MAX_TEXT_GLYPHS`], and values are held to [`MAX_TEXT_GLYPHS_CEILING`]. Set it
    /// before rendering: frames kept from before are not checked again.
    pub fn set_max_text_glyphs(&mut self, glyphs: usize) {
        self.max_text_glyphs = glyphs.min(MAX_TEXT_GLYPHS_CEILING);
    }

    /// Times each node's own bind from now on, which [`take_node_timing`](Self::take_node_timing)
    /// returns. Off by default, and nothing is timed while it is off.
    pub fn set_profile_nodes(&mut self, profile: bool) {
        self.profile_nodes = profile;
    }

    /// The time nodes have spent binding since the last call, slowest first. A node's own time
    /// leaves out the nodes it evaluates inside it. Empty unless [`set_profile_nodes`](Self::set_profile_nodes)
    /// is on.
    pub fn take_node_timing(&mut self) -> Vec<super::NodeTiming> {
        self.graph.take_node_timing()
    }

    /// Reports what each `render_3d` places on the frames recorded from now on, which
    /// [`take_scene_captures`](Self::take_scene_captures) returns. Off by default. While it is
    /// on, no output is kept from earlier frames, so every frame places its scenes again.
    pub fn set_scene_capture(&mut self, capture: bool) {
        self.capture_scenes = capture;
    }

    /// The scenes `render_3d` nodes have placed since the last call, in the order frames recorded
    /// them: one capture for each `render_3d` and template instance of a frame, however many of
    /// its outputs the frame reads. Empty unless [`set_scene_capture`](Self::set_scene_capture)
    /// is on. Captures pile up until taken.
    pub fn take_scene_captures(&mut self) -> Vec<super::SceneCapture> {
        self.graph.take_scene_captures()
    }

    /// Draws every `render_3d` through `camera` instead of its scene's own, with the aspect of the
    /// `render_3d`'s output, until it is cleared with `None`. Needs no recompile, and
    /// [`take_scene_captures`](Self::take_scene_captures) still reports the scenes' own cameras.
    /// While it is set, no output is kept from earlier frames.
    pub fn set_camera_override(&mut self, camera: Option<super::SceneCamera>) {
        self.camera_override = camera;
    }

    /// Sets the longest side an image is decoded at where its uses let it be reduced (only
    /// `resize`, `transform` and `image_plane_3d` nodes read it). Such an image past it, or past
    /// the device's texture limit, is shown from a copy reduced to fit, with a
    /// `media.image_reduced` warning. Any other image keeps its own size. There is no limit but the device's by default. Drops what frames recorded so far
    /// when it changes.
    pub fn set_max_image_side(&mut self, pixels: u32) {
        let pixels = pixels.max(1);
        if self.max_image_side != pixels {
            self.max_image_side = pixels;
            self.reset_recorded(self.output_format);
        }
    }

    /// Sets how many device pixels each canvas pixel renders at, 1 by default. Output is
    /// `ceil(width * scale)` by `ceil(height * scale)` and looks like the full render, scaled:
    /// every raster a frame records is that much smaller or larger, while expressions still see
    /// the composition's own size. A change drops what frames recorded so far, but keeps programs
    /// and the text atlas. Fails unless `scale` is finite and above 0.
    pub fn set_render_scale(&mut self, scale: f32) -> crate::Result<()> {
        let device = super::render_scale::validate(scale)?;
        if self.render_scale.1 != device {
            self.render_scale = (scale, device);
            self.reset_recorded(self.output_format);
        }
        Ok(())
    }

    /// The scale [`Self::set_render_scale`] set.
    pub fn render_scale(&self) -> f32 {
        self.render_scale.0
    }

    /// The size of `composition`'s output at the render scale.
    pub fn output_size(&self, composition: &Composition) -> lumen_gpu::Size {
        let settings = composition.render_settings();
        super::render_scale::device_size(settings.width, settings.height, self.render_scale.1)
    }

    /// Sets the byte budget of each cache this renderer keeps media and derived GPU data in, which
    /// [`super::CacheBudgets`] lists with their defaults. Image textures past theirs are freed
    /// now; the rest are trimmed as frames finish.
    pub fn set_cache_budgets(&mut self, budgets: super::CacheBudgets) {
        self.cache_budgets = budgets;
        self.graph.set_budgets(budgets);
        self.media_texture_cache.budget = budgets.image_textures;
        self.media_texture_cache.evict();
    }

    pub fn cache_budgets(&self) -> super::CacheBudgets {
        self.cache_budgets
    }

    /// The bytes each cache holds now, what frames in use hold included.
    pub fn cache_stats(&self) -> super::CacheStats {
        let atlas = self.text_atlas_texture.as_ref().map_or(0, |texture| {
            let size = texture.size();
            u64::from(size.width) * u64::from(size.height) * 4
        });
        super::CacheStats {
            image_textures: self.media_texture_cache.held_bytes(),
            text_atlas: atlas,
            ..self.graph.cache_stats()
        }
    }

    /// Holds the bytes of storage a frame's data may bind and take in all below the device's.
    #[cfg(feature = "test-hooks")]
    pub fn limit_frame_storage(&mut self, max_binding: u64, max_buffer: u64) {
        self.graph.recorder.limit_storage(max_binding, max_buffer);
    }

    /// The size, format and usage of the output of the frame last rendered.
    pub fn output_desc(&self) -> Option<lumen_gpu::TextureDesc> {
        self.graph.output_desc()
    }

    /// The domain a node of the root graph had in the frame last recorded.
    #[cfg(feature = "test-hooks")]
    pub fn recorded_domain(
        &self,
        composition: &Composition,
        node: crate::node::NodeId,
    ) -> Option<lumen_gpu::TextureDomain> {
        self.graph.node_domain(composition, node)
    }

    /// How many texts `text_2d` nodes have been shaped as, counting each text, font and layout
    /// shaped again.
    #[cfg(feature = "test-hooks")]
    pub fn text_2d_shapes(&self) -> usize {
        self.graph.texts_shaped()
    }

    /// How many paths `render_2d` nodes have built from path and text outlines, counting each
    /// built again rather than kept from an earlier frame.
    #[cfg(feature = "test-hooks")]
    pub fn render_2d_paths_built(&self) -> usize {
        self.graph.paths_built()
    }

    /// The shared text atlas, once a frame has needed one.
    #[cfg(feature = "test-hooks")]
    pub fn text_atlas_texture(&self) -> Option<Arc<lumen_gpu::wgpu::Texture>> {
        self.text_atlas_texture.clone()
    }

    /// The walks `render_3d` nodes have made of their scenes, in every frame so far.
    #[cfg(feature = "test-hooks")]
    pub fn scene_walk_count(&self) -> u64 {
        self.graph.scene_walks()
    }

    /// The sources the outputs recorded in the last frame read while something kept recorded,
    /// counted once for each output.
    #[cfg(feature = "test-hooks")]
    pub fn recorded_source_reads(&self) -> usize {
        self.graph.recorded_source_reads()
    }

    /// The instance buffers kept on the GPU for placements frames draw again, one per list.
    #[cfg(all(feature = "test-hooks", feature = "3d"))]
    pub fn kept_instance_buffer_count(&self) -> usize {
        self.graph.kept_instance_buffers()
    }

    /// The passes the frame last recorded.
    #[cfg(feature = "test-hooks")]
    pub fn recorded_pass_count(&self) -> usize {
        self.graph.recorder.pass_count()
    }

    /// The runtime shader lookups so far that hashed a shader's source.
    #[cfg(feature = "test-hooks")]
    pub fn shader_source_lookups(&self) -> u64 {
        self.graph.shader_source_lookups()
    }

    /// What recording has cost so far.
    pub fn frame_graph_stats(&self) -> FrameGraphStats {
        let recorder = &self.graph.recorder;
        FrameGraphStats {
            recorder: recorder.stats(),
            held_bytes: recorder.held_bytes(),
            adopted_bytes: recorder.adopted_bytes(),
            retained_bytes: self.graph.retained_bytes(),
            bind_groups: recorder.bind_group_count(),
            programs: recorder.program_count(),
        }
    }

    /// Sets how the output holds alpha, [`OutputAlpha::Premultiplied`] by default. Drops what
    /// frames recorded so far when it changes.
    pub fn set_output_alpha(&mut self, alpha: OutputAlpha) {
        if self.output_encoding.alpha != alpha {
            self.output_encoding.alpha = alpha;
            self.reset_recorded(self.output_format);
        }
    }

    /// Sets whether quantising the output to 8 bits adds an ordered dither, which breaks up banding
    /// in smooth gradients and keeps the mean of flat areas. It is on by default. A value within a
    /// tenth of a code of one keeps it, so 8-bit content passes through exactly. Float outputs are
    /// never quantised. Drops what frames recorded so far when it changes.
    pub fn set_output_dither(&mut self, enabled: bool) {
        if self.output_encoding.dither != enabled {
            self.output_encoding.dither = enabled;
            self.reset_recorded(self.output_format);
        }
    }

    /// Builds every program `composition` may record with, so that a literal shader that doesn't
    /// compile fails here, before any frame renders.
    pub fn compile(&mut self, composition: &Composition) -> crate::Result<()> {
        self.compile_with_output_format(composition, lumen_gpu::wgpu::TextureFormat::Rgba8Unorm)
    }

    /// `compile`, for frames whose output is in `output_format`. An 8-bit format takes the output
    /// sRGB-encoded and quantised once, and an `*Srgb` format encodes it as it stores. A float
    /// format takes premultiplied linear light, for a converter that encodes and quantises it
    /// itself.
    pub fn compile_with_output_format(
        &mut self,
        composition: &Composition,
        output_format: lumen_gpu::wgpu::TextureFormat,
    ) -> crate::Result<()> {
        // Compiling the composition the frames are recorded for again keeps what they built, such
        // as its runtime shaders' programs.
        if self.output_format == output_format
            && self.graph.fingerprint() == Some(composition.fingerprint())
        {
            self.abandon_open_frame();
        } else {
            self.reset_recorded(output_format);
        }
        self.graph.prepare(composition, output_format)
    }

    /// Sets whether nodes without expressions or media keep their output from earlier frames
    /// instead of rendering it again, which is on by default. Turning it off disables that
    /// automatic reuse, as when measuring render cost. Drops what frames recorded so far when it
    /// changes.
    pub fn set_static_output_reuse(&mut self, enabled: bool) {
        if self.reuse_static_output != enabled {
            self.reuse_static_output = enabled;
            self.reset_recorded(self.output_format);
        }
    }

    /// Sets whether every source fills the canvas instead of being sized to its bounds, which
    /// gives tests a reference render for those bounds. Drops what frames recorded so far when it
    /// changes.
    #[cfg(feature = "test-hooks")]
    pub fn set_full_frame_sources(&mut self, enabled: bool) {
        if self.full_frame_sources != enabled {
            self.full_frame_sources = enabled;
            self.reset_recorded(self.output_format);
        }
    }

    /// Estimated GPU memory held by pooled textures, excluding the shared text atlas and media
    /// cache.
    pub fn held_bytes(&self) -> u64 {
        self.graph.recorder.held_bytes()
    }

    /// Number of programs built, rather than reused from an earlier frame or composition.
    pub fn created_program_count(&self) -> u64 {
        self.graph.recorder.stats().programs_created
    }

    /// Number of passes submitted frames recorded.
    pub fn submitted_pass_count(&self) -> u64 {
        self.graph.recorder.stats().passes
    }

    /// Number of passes frames skipped by reading output kept from an earlier frame: that of nodes
    /// without frame-dependent params.
    pub fn skipped_pass_count(&self) -> u64 {
        self.graph.skipped_passes()
    }

    /// The warnings frames have raised since the last call, each once per composition: a text
    /// family that fell back, for one. Their paths point at the root or the template the node is
    /// in.
    pub fn take_diagnostics(&mut self) -> Vec<crate::diagnostic::Diagnostic> {
        self.graph.take_diagnostics()
    }

    /// Number of image textures kept in the media cache.
    #[cfg(feature = "test-hooks")]
    pub fn cached_media_texture_count(&self) -> usize {
        self.media_texture_cache.textures.len()
    }

    /// Number of image textures created and uploaded, rather than reused from the cache.
    #[cfg(feature = "test-hooks")]
    pub fn media_texture_upload_count(&self) -> u64 {
        self.media_texture_cache.upload_count
    }

    /// Drops what frames recorded so far and the cached media textures, destroying the GPU
    /// textures this renderer exclusively owns instead of waiting for them to be garbage collected.
    /// Retains the shared text atlas (64 MiB once allocated) and cached glyphs.
    pub fn release_resources(&mut self) {
        self.abandon_open_frame();
        self.graph.release();
        self.media_texture_cache.destroy_all();
    }

    /// `release_resources`, keeping the programs of the renderer's own shaders, and dropping the
    /// warnings and node timing not yet taken, for a render of another composition whose media
    /// may differ under the same names.
    #[cfg(feature = "render")]
    pub(crate) fn release_keeping_programs(&mut self) {
        self.abandon_open_frame();
        self.graph.release_keeping_programs();
        self.graph.take_diagnostics();
        self.graph.take_node_timing();
        self.media_texture_cache.destroy_all();
    }

    /// `release_resources`, along with the text atlas and its cached glyphs.
    pub fn release_text_atlas(&mut self) {
        self.release_resources();
        if let Some(texture) = self.text_atlas_texture.take() {
            texture.destroy();
        }
        self.text_atlas = Arc::new(Mutex::new(lumen_text::GlyphAtlas::new(
            super::types::TEXT_ATLAS_SIZE,
        )));
    }

    fn reset_recorded(&mut self, output_format: lumen_gpu::wgpu::TextureFormat) {
        tracing::debug!(
            target: "lumen_render",
            ?output_format,
            media_textures = self.media_texture_cache.textures.len(),
            "reset recorded composition"
        );
        self.abandon_open_frame();
        self.graph.reset();
        self.output_format = output_format;
        self.media_texture_cache.evict();
    }

    /// Renders `frame` of `composition` into `target` and submits it. `frame` counts composition
    /// frames, not seconds; a fractional one renders the instant between two, where expressions
    /// see the fractional `frame`/`time` and video shows the source frame displayed then.
    pub fn render<M: MediaStore>(
        &mut self,
        composition: &Composition,
        frame: impl Into<f64>,
        media: &M,
        target: RenderTarget,
    ) -> crate::Result<RenderedFrame> {
        let frame = frame.into();
        let span = tracing::trace_span!(target: "lumen_render", "render frame", frame);
        let _entered = span.enter();
        self.bind_frame(composition, frame, media, target)?
            .upload()?
            .submit()
    }

    /// Records `frame` for `target`: the first of [`Self::render`]'s stages, which
    /// [`BoundFrame::upload`] and [`UploadedFrame::submit`] finish, for hosts that time them
    /// apart. The frame holds the renderer until it is submitted, and dropping it before then
    /// abandons it. A frame a panic or a leak left unsubmitted is abandoned here.
    pub fn bind_frame<M: MediaStore>(
        &mut self,
        composition: &Composition,
        frame: impl Into<f64>,
        media: &M,
        target: RenderTarget,
    ) -> crate::Result<BoundFrame<'_>> {
        self.abandon_open_frame();
        let frame = frame.into();
        if !(frame.is_finite() && frame >= 0.0) {
            return Err(RenderError::FrameOutOfRange {
                frame: frame.max(0.0) as u32,
                duration_frames: composition.timeline().duration_frames,
            }
            .into());
        }
        self.graph.set_external(match target {
            RenderTarget::Owned => None,
            RenderTarget::External(external) => Some(external),
        });
        self.frame_open = true;
        let open = OpenFrame(self);
        let text = open.0.record(composition, frame, media)?;
        Ok(BoundFrame { open, text })
    }

    /// Abandons the frame bound and not submitted, if there is one.
    fn abandon_open_frame(&mut self) {
        if std::mem::take(&mut self.frame_open) {
            self.graph.abandon_frame();
            self.media_texture_cache.evict();
        }
    }

    fn record<M: MediaStore>(
        &mut self,
        composition: &Composition,
        frame: f64,
        media: &M,
    ) -> crate::Result<TextUploads> {
        self.graph.record(super::frame_graph::RecordInput {
            composition,
            frame,
            media: Some(media),
            settings: super::frame_graph::RecordSettings {
                output_format: self.output_format,
                output_encoding: self.output_encoding,
                full_frame_sources: self.full_frame_sources,
                retain_static: self.reuse_static_output
                    && !self.capture_scenes
                    && self.camera_override.is_none(),
                max_rebinds: max_font_rebinds(composition),
                max_text_glyphs: self.max_text_glyphs,
                max_image_side: self.max_image_side,
                profile_nodes: self.profile_nodes,
                capture_scenes: self.capture_scenes,
                camera_override: self.camera_override,
                render_scale: self.render_scale.1,
            },
            media_cache: &mut self.media_texture_cache,
            text_atlas: &self.text_atlas,
            atlas_texture: &mut self.text_atlas_texture,
            #[cfg(feature = "ffmpeg")]
            renderer: &self.renderer,
            #[cfg(feature = "ffmpeg")]
            importer: &mut self.gpu_media_importer,
        })
    }

    /// Submits the frame recorded last, once it is uploaded.
    fn submit_recorded(&mut self) -> crate::Result<RenderedFrame> {
        let output = self.graph.output().ok_or_else(|| RenderError::Internal {
            details: "no recorded frame".to_string(),
        })?;
        let texture = match self.graph.external_texture() {
            Some(external) => external,
            None => Arc::clone(self.graph.recorder.texture(output.tex)),
        };
        let submission = self
            .graph
            .recorder
            .submit()
            .map_err(super::frame_graph::gpu_error)?;
        self.graph.finish_frame();
        self.frame_open = false;
        Ok(RenderedFrame {
            raster: RasterHandle {
                texture,
                domain: output.domain,
            },
            submission,
        })
    }

    pub fn gpu_renderer(&self) -> &lumen_gpu::Renderer {
        &self.renderer
    }

    /// Fails when the output of `composition`, at the render scale, is larger than the device's
    /// texture limit.
    pub fn check_output_size(&self, composition: &Composition) -> crate::Result<()> {
        let output = self.output_size(composition);
        let max = self.renderer.device.limits().max_texture_dimension_2d;
        if output.width <= max && output.height <= max {
            return Ok(());
        }
        let settings = composition.render_settings();
        let scaled = if self.render_scale.0 == 1.0 {
            String::new()
        } else {
            format!(
                " at scale {} ({}x{} at scale 1)",
                self.render_scale.0, settings.width, settings.height
            )
        };
        Err(RenderError::Limit {
            details: format!(
                "the composition is {}x{} pixels{scaled}, more than the {max} pixels a side this \
                 GPU can draw",
                output.width, output.height
            ),
        }
        .into())
    }
}

impl<'r> BoundFrame<'r> {
    /// Writes what the frame recorded to the GPU. A failure abandons the frame.
    pub fn upload(self) -> crate::Result<UploadedFrame<'r>> {
        let Self { open, text } = self;
        let renderer = &mut *open.0;
        let uploaded = renderer
            .graph
            .upload(&text, renderer.text_atlas_texture.as_deref());
        renderer.media_texture_cache.evict();
        uploaded?;
        Ok(UploadedFrame(open))
    }
}

impl UploadedFrame<'_> {
    /// Submits the frame. A failure abandons it.
    pub fn submit(self) -> crate::Result<RenderedFrame> {
        self.0.0.submit_recorded()
    }
}

impl Drop for OpenFrame<'_> {
    fn drop(&mut self) {
        // A panic leaves the frame open for the next bind to abandon, so cleanup can't panic again.
        if !std::thread::panicking() {
            self.0.abandon_open_frame();
        }
    }
}

/// Times a frame is bound again after fonts load during binding, before binding fails rather
/// than draw text past its bounds. A node loads all the fonts it names at once, and a bind can
/// stop at the first text they outgrow, so this allows each node a bind of its own, with a margin
/// for fonts other renderers load meanwhile. A node evaluated many times can name more fonts than
/// this allows, and its frame then fails, but the fonts stay loaded for the next render.
fn max_font_rebinds(composition: &Composition) -> usize {
    let templates: usize = composition
        .compositions()
        .values()
        .map(|template| template.scene.graph.nodes.len())
        .sum();
    composition.graph().nodes.len() + templates + 3
}

pub(super) fn fit_frame_to_rgba8(frame: &CpuMediaFrame, width: u32, height: u32) -> Cow<'_, [u8]> {
    if frame.width == width && frame.height == height && frame.row_bytes == width as usize * 4 {
        return Cow::Borrowed(frame.rgba.as_slice());
    }

    let mut out = vec![0; width as usize * height as usize * 4];
    for y in 0..height {
        let src_y = ((u64::from(y) * u64::from(frame.height)) / u64::from(height)) as usize;
        for x in 0..width {
            let src_x = ((u64::from(x) * u64::from(frame.width)) / u64::from(width)) as usize;
            let src = src_y
                .saturating_mul(frame.row_bytes)
                .saturating_add(src_x.saturating_mul(4));
            let dst = (y as usize)
                .saturating_mul(width as usize * 4)
                .saturating_add(x as usize * 4);
            out[dst..dst + 4].copy_from_slice(&frame.rgba[src..src + 4]);
        }
    }
    Cow::Owned(out)
}
