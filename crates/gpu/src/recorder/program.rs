use std::borrow::Cow;

use super::{FrameError, MAX_DYNAMIC_PROGRAMS, ProgramError, ProgramRef, Recorder, Result};
use crate::renderer::ValidationScope;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LayoutKind {
    Texture,
    /// A filterable float texture of three dimensions.
    Texture3d,
    /// A float texture read with `textureLoad`, such as `R32Float`, which can't be filtered.
    UnfilterableTexture,
    /// An unsigned-integer texture, read with `textureLoad`.
    UintTexture,
    /// A depth texture, read with a comparison sampler.
    DepthTexture,
    StorageTexture(wgpu::TextureFormat),
    /// Bound with a dynamic offset into the uniform bump buffer.
    Uniform,
    Storage,
    /// A storage buffer the shader may write, for compute passes.
    StorageReadWrite,
    Sampler,
    /// A sampler that compares depth, made with a `compare` function.
    ComparisonSampler,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayoutEntry {
    pub binding: u32,
    pub visibility: wgpu::ShaderStages,
    pub kind: LayoutKind,
}

impl LayoutEntry {
    pub const fn compute(binding: u32, kind: LayoutKind) -> Self {
        Self {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            kind,
        }
    }

    pub const fn staged(binding: u32, visibility: wgpu::ShaderStages, kind: LayoutKind) -> Self {
        Self {
            binding,
            visibility,
            kind,
        }
    }
}

pub(super) enum RuntimeProgram {
    Compute(wgpu::ComputePipeline, wgpu::BindGroupLayout),
    Render(wgpu::RenderPipeline, wgpu::BindGroupLayout),
}

/// The programs built from one `'static` shader, which share its validated module, by what else
/// they're built from.
pub(super) struct StaticShader {
    module: Option<wgpu::ShaderModule>,
    programs: foldhash::HashMap<StaticProgramKey, ProgramRef>,
}

/// A slot in [`Recorder::programs`]: either compiled and ready to bind, or reserved by a program
/// batch waiting to compile in parallel.
pub(super) enum ProgramSlot {
    Ready(ProgramEntry),
    Pending,
}

/// A program queued during a batch (`begin_program_batch`..`finish_program_batch`).
pub(super) struct PendingProgram {
    id: ProgramRef,
    label: String,
    constants: Vec<(&'static str, f64)>,
    source: PendingSource,
}

enum PendingSource {
    /// A `'static` shader, whose module its programs share.
    Static {
        shader: &'static str,
        parts: StaticProgramKey,
        layout: &'static [LayoutEntry],
        kind: PendingKind,
    },
    /// A user's shader from runtime source, with the caller's tag for its errors.
    Dynamic {
        source: String,
        entry: &'static str,
        layout: Box<[LayoutEntry]>,
        tag: u64,
    },
}

enum PendingKind {
    Compute {
        entry: &'static str,
    },
    Render {
        vertex: &'static str,
        fragment: &'static str,
        target: RenderTargetSpec,
    },
}

/// What a `'static` shader's program is built from beside the shader, by value, since equal
/// layouts and overrides needn't share an address.
#[derive(Clone, PartialEq, Eq, Hash)]
struct StaticProgramKey {
    entry: &'static str,
    render: Option<(&'static str, u64, RenderTargetSpec)>,
    layout: Box<[LayoutEntry]>,
    /// The declared overrides, with each value's bits.
    constants: Box<[(&'static str, u64)]>,
}

impl StaticProgramKey {
    fn new(key: &ProgramKey, layout: &[LayoutEntry], constants: &[(&'static str, f64)]) -> Self {
        Self {
            entry: key.entry,
            render: key.render,
            layout: layout.into(),
            constants: constants
                .iter()
                .map(|&(name, value)| (name, value.to_bits()))
                .collect(),
        }
    }
}

pub(super) struct ProgramEntry {
    pub(super) program: RuntimeProgram,
    last_used: u64,
    pub(super) dynamic: bool,
}

/// Values of pipeline-overridable constants by name. A program is built with those its shader
/// declares, and one that declares none of them is the same program under every set.
pub type PipelineOverrides = &'static [(&'static str, f64)];

/// What a program is cached by: a static shader's identity, which needs no hashing per pass, or
/// the hash of a runtime source, plus entry points and whatever else varies its pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct ProgramKey {
    shader: (usize, u64),
    entry: &'static str,
    layout: (usize, usize),
    render: Option<(&'static str, u64, RenderTargetSpec)>,
    overrides: (usize, usize),
}

/// The format of every depth attachment a render pass draws with.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// How a render program uses its pass's depth attachment, testing closer-than.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DepthTest {
    /// Tests and writes depth, for opaque geometry.
    Write,
    /// Tests without writing, for blended geometry drawn after the opaque.
    Read,
}

/// How a program's pipeline draws, for render programs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RenderTargetSpec {
    /// The colour target's format, or `None` for a program that only draws depth.
    pub format: Option<wgpu::TextureFormat>,
    pub blend: wgpu::BlendState,
    /// Set for programs drawn into a pass with a depth attachment.
    pub depth: Option<DepthTest>,
    pub cull: Option<wgpu::Face>,
    /// Colour targets after the first, up to [`MAX_EXTRA_TARGETS`], of the same format and
    /// blending, which the fragment shader writes at the locations after 0.
    pub extra_targets: u32,
}

/// The most colour targets a draw writes beside its first.
pub const MAX_EXTRA_TARGETS: usize = 2;

impl RenderTargetSpec {
    /// A target without depth or culling.
    pub const fn flat(format: wgpu::TextureFormat, blend: wgpu::BlendState) -> Self {
        Self {
            format: Some(format),
            blend,
            depth: None,
            cull: None,
            extra_targets: 0,
        }
    }

    /// A program drawing only into a depth attachment, for `draw_depth`.
    pub const fn depth_only(depth: DepthTest, cull: Option<wgpu::Face>) -> Self {
        Self {
            format: None,
            blend: wgpu::BlendState::REPLACE,
            depth: Some(depth),
            cull,
            extra_targets: 0,
        }
    }
}

impl Recorder {
    /// Sets the values later programs are built with for the pipeline-overridable constants their
    /// shaders declare. Programs built with other values stay cached.
    pub fn set_overrides(&mut self, overrides: PipelineOverrides) {
        self.overrides = overrides;
    }

    fn overrides_key(&self) -> (usize, usize) {
        (self.overrides.as_ptr() as usize, self.overrides.len())
    }

    /// The overrides `source` declares, which its pipeline must be given and no others.
    fn declared_overrides(&self, source: &str) -> Vec<(&'static str, f64)> {
        self.overrides
            .iter()
            .filter(|(name, _)| source.contains(&format!("override {name}")))
            .copied()
            .collect()
    }

    /// Queues program misses until [`Self::finish_program_batch`], so their shader modules and
    /// pipelines can compile in parallel across CPU cores on native builds. No-op on WebAssembly,
    /// where compilation is single-threaded.
    pub fn begin_program_batch(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.batching_programs = true;
        }
    }

    /// Discards any uncompiled programs queued since [`Self::begin_program_batch`] and leaves
    /// batching mode.
    pub fn abort_program_batch(&mut self) {
        self.batching_programs = false;
        if self.pending_programs.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending_programs);
        self.passes.clear();
        for item in &pending {
            self.forget_pending(item);
        }
        self.forget_dropped_keys();
    }

    /// Compiles every program queued since [`Self::begin_program_batch`] (in parallel on native
    /// when more than one is queued) and leaves batching mode. The programs that build are kept
    /// even when others fail; the error is that of the first queued program that failed, and the
    /// recorded passes, which may name a failed one, are dropped.
    pub fn finish_program_batch(&mut self) -> Result<()> {
        self.finish_program_batch_tagged().map_err(Into::into)
    }

    /// [`Self::finish_program_batch`], keeping the `tag` a failed dynamic program was queued with
    /// via [`Self::dynamic_compute_program_tagged`].
    pub fn finish_program_batch_tagged(&mut self) -> Result<(), ProgramError> {
        self.batching_programs = false;
        if self.pending_programs.is_empty() {
            return Ok(());
        }
        let pending = std::mem::take(&mut self.pending_programs);
        self.compile_pending(&pending)
    }

    /// Frees a queued program's slot and its share of a `'static` shader's entry.
    fn forget_pending(&mut self, item: &PendingProgram) {
        self.programs[item.id.0 as usize] = None;
        if let PendingSource::Static { shader, parts, .. } = &item.source
            && let Some(shared) = self.static_shaders.get_mut(shader)
        {
            shared.programs.remove(parts);
            if shared.module.is_none() && shared.programs.is_empty() {
                self.static_shaders.remove(shader);
            }
        }
    }

    /// Drops the keys of programs whose slots were freed.
    fn forget_dropped_keys(&mut self) {
        let programs = &self.programs;
        self.program_keys
            .retain(|_, program| programs[program.0 as usize].is_some());
    }

    fn compile_pending(&mut self, pending: &[PendingProgram]) -> Result<(), ProgramError> {
        // Pass 1: compile each uncached static shader module once, in parallel.
        let mut needed_shaders: Vec<(&'static str, &str)> = Vec::new();
        let mut seen_shaders = foldhash::HashSet::default();
        for item in pending {
            if let PendingSource::Static { shader, .. } = item.source
                && self
                    .static_shaders
                    .get(shader)
                    .is_none_or(|shared| shared.module.is_none())
                && seen_shaders.insert(shader)
            {
                needed_shaders.push((shader, item.label.as_str()));
            }
        }
        let device = &self.device;
        let compiled = run_parallel(&needed_shaders, |&(shader, label)| {
            let scope = ValidationScope::push(device);
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(shader)),
            });
            scope.finish().map(|()| module)
        });
        let new_modules: foldhash::HashMap<&'static str, Result<wgpu::ShaderModule>> =
            needed_shaders
                .iter()
                .map(|&(shader, _)| shader)
                .zip(compiled)
                .collect();

        // Pass 2: compile every queued pipeline in parallel, a user's shader whole on its own
        // stack.
        let cache = self.pipeline_cache();
        let static_shaders = &self.static_shaders;
        let built = run_parallel(pending, |item| match &item.source {
            PendingSource::Static {
                shader,
                layout,
                kind,
                ..
            } => {
                let module = match new_modules.get(shader) {
                    Some(Ok(module)) => module,
                    Some(Err(error)) => return Err(error.clone()),
                    None => static_shaders
                        .get(shader)
                        .and_then(|shared| shared.module.as_ref())
                        .expect("compiled static shader module"),
                };
                match *kind {
                    PendingKind::Compute { entry } => Self::build_compute_pipeline(
                        device,
                        cache,
                        &item.label,
                        module,
                        entry,
                        layout,
                        &item.constants,
                    ),
                    PendingKind::Render {
                        vertex,
                        fragment,
                        target,
                    } => Self::build_render_pipeline(
                        device,
                        cache,
                        &item.label,
                        module,
                        vertex,
                        fragment,
                        layout,
                        target,
                        &item.constants,
                    ),
                }
            }
            PendingSource::Dynamic {
                source,
                entry,
                layout,
                ..
            } => Self::build_user_compute_pipeline(
                device,
                &item.label,
                source,
                entry,
                layout,
                &item.constants,
            ),
        });

        let mut failure = None;
        let mut used_modules = foldhash::HashSet::default();
        for (item, outcome) in pending.iter().zip(built) {
            match outcome {
                Ok(program) => {
                    let dynamic = match item.source {
                        PendingSource::Static { shader, .. } => {
                            used_modules.insert(shader);
                            false
                        }
                        PendingSource::Dynamic { .. } => {
                            self.evict_dynamic_programs(MAX_DYNAMIC_PROGRAMS - 1);
                            self.stats.shader_modules_created += 1;
                            true
                        }
                    };
                    self.programs[item.id.0 as usize] = Some(ProgramSlot::Ready(ProgramEntry {
                        program,
                        last_used: self.frame,
                        dynamic,
                    }));
                    self.stats.programs_created += 1;
                }
                Err(error) => {
                    self.forget_pending(item);
                    failure.get_or_insert(ProgramError {
                        tag: match item.source {
                            PendingSource::Dynamic { tag, .. } => Some(tag),
                            PendingSource::Static { .. } => None,
                        },
                        error,
                    });
                }
            }
        }
        // A module is kept for the programs built from it, and left to compile again otherwise.
        for (shader, module) in new_modules {
            if let Ok(module) = module
                && used_modules.contains(shader)
            {
                self.static_shaders
                    .get_mut(shader)
                    .expect("queued static shader entry")
                    .module = Some(module);
                self.stats.shader_modules_created += 1;
            }
        }
        match failure {
            None => Ok(()),
            Some(failure) => {
                self.passes.clear();
                self.forget_dropped_keys();
                Err(failure)
            }
        }
    }

    fn create_compute_pipeline(
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
        label: &str,
        module: &wgpu::ShaderModule,
        entry: &str,
        layout: &[LayoutEntry],
        constants: &[(&str, f64)],
    ) -> RuntimeProgram {
        let group = Self::bind_group_layout(device, layout);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(&group)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            module,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..Default::default()
            },
            cache,
        });
        RuntimeProgram::Compute(pipeline, group)
    }

    fn build_compute_pipeline(
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
        label: &str,
        module: &wgpu::ShaderModule,
        entry: &str,
        layout: &[LayoutEntry],
        constants: &[(&str, f64)],
    ) -> Result<RuntimeProgram> {
        let scope = ValidationScope::push(device);
        let built =
            Self::create_compute_pipeline(device, cache, label, module, entry, layout, constants);
        scope.finish().map(|()| built)
    }

    /// Builds a user's shader from runtime source on a thread with a stack deep enough for the
    /// compiler, in an error scope of that thread's own, and never with the pipeline cache.
    fn build_user_compute_pipeline(
        device: &wgpu::Device,
        label: &str,
        source: &str,
        entry: &str,
        layout: &[LayoutEntry],
        constants: &[(&str, f64)],
    ) -> Result<RuntimeProgram> {
        crate::on_shader_compile_stack(|| {
            let scope = ValidationScope::push_for_user_shader(device);
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(source)),
            });
            let built = Self::create_compute_pipeline(
                device, None, label, &module, entry, layout, constants,
            );
            scope.finish().map(|()| built)
        })
        .map_err(|error| {
            FrameError::Device(format!("could not start compiling the shader: {error}"))
        })?
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "a render pipeline's parts, compiled together"
    )]
    fn build_render_pipeline(
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
        label: &str,
        module: &wgpu::ShaderModule,
        vertex: &str,
        fragment: &str,
        layout: &[LayoutEntry],
        target: RenderTargetSpec,
        constants: &[(&str, f64)],
    ) -> Result<RuntimeProgram> {
        let scope = ValidationScope::push(device);
        let color_target = target.format.map(|format| wgpu::ColorTargetState {
            format,
            // Replacing is the same as not blending, which unblendable formats need.
            blend: (target.blend != wgpu::BlendState::REPLACE).then_some(target.blend),
            write_mask: wgpu::ColorWrites::ALL,
        });
        let color_targets: Vec<_> = match color_target {
            Some(_) => vec![color_target; 1 + target.extra_targets as usize],
            None => Vec::new(),
        };
        let group = Self::bind_group_layout(device, layout);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(&group)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some(vertex),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants,
                    ..Default::default()
                },
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: target.cull,
                ..Default::default()
            },
            depth_stencil: target.depth.map(|depth| wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(depth == DepthTest::Write),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(fragment),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants,
                    ..Default::default()
                },
                targets: &color_targets,
            }),
            multiview_mask: None,
            cache,
        });
        scope
            .finish()
            .map(|()| RuntimeProgram::Render(pipeline, group))
    }

    /// Reserves a slot for a program compiled at [`Self::finish_program_batch`], found by `key`
    /// until then.
    fn queue_program(
        &mut self,
        key: ProgramKey,
        label: &str,
        constants: Vec<(&'static str, f64)>,
        source: PendingSource,
    ) -> ProgramRef {
        let id = self.allocate_program_slot(ProgramSlot::Pending);
        self.program_keys.insert(key, id);
        if let PendingSource::Static { shader, parts, .. } = &source {
            self.static_shaders
                .entry(shader)
                .or_insert_with(|| StaticShader {
                    module: None,
                    programs: foldhash::HashMap::default(),
                })
                .programs
                .insert(parts.clone(), id);
        }
        self.pending_programs.push(PendingProgram {
            id,
            label: label.to_owned(),
            constants,
            source,
        });
        id
    }

    /// A program built from a `'static` shader, cached by that shader's identity.
    pub fn compute_program(
        &mut self,
        label: &str,
        shader: &'static str,
        entry: &'static str,
        layout: &'static [LayoutEntry],
    ) -> Result<ProgramRef> {
        let key = ProgramKey {
            shader: (shader.as_ptr() as usize, shader.len() as u64),
            entry,
            layout: (layout.as_ptr() as usize, layout.len()),
            render: None,
            overrides: self.overrides_key(),
        };
        if let Some(&program) = self.program_keys.get(&key) {
            self.pin_program(program);
            return Ok(program);
        }
        if self.batching_programs {
            let constants = self.declared_overrides(shader);
            let parts = StaticProgramKey::new(&key, layout, &constants);
            if let Some(&program) = self
                .static_shaders
                .get(shader)
                .and_then(|shared| shared.programs.get(&parts))
            {
                self.program_keys.insert(key, program);
                return Ok(program);
            }
            return Ok(self.queue_program(
                key,
                label,
                constants,
                PendingSource::Static {
                    shader,
                    parts,
                    layout,
                    kind: PendingKind::Compute { entry },
                },
            ));
        }
        self.static_compute(key, label, shader, layout)
    }

    /// A program built from a shader source only known at runtime, cached by a hash of what
    /// varies it, so an expression-selected source compiles once per distinct source. In a batch
    /// it compiles with the rest.
    pub fn dynamic_compute_program(
        &mut self,
        label: &str,
        source_hash: u64,
        shader: impl FnOnce() -> String,
        entry: &'static str,
        layout: &[LayoutEntry],
    ) -> Result<ProgramRef> {
        self.dynamic_compute_program_tagged(label, source_hash, shader, entry, layout, 0)
    }

    /// [`Self::dynamic_compute_program`], tagging a queued build so
    /// [`Self::finish_program_batch_tagged`] reports `tag` if compiling it fails.
    pub fn dynamic_compute_program_tagged(
        &mut self,
        label: &str,
        source_hash: u64,
        shader: impl FnOnce() -> String,
        entry: &'static str,
        layout: &[LayoutEntry],
        tag: u64,
    ) -> Result<ProgramRef> {
        let key = ProgramKey {
            shader: (0, source_hash),
            entry,
            layout: (0, layout.len()),
            render: None,
            overrides: self.overrides_key(),
        };
        if let Some(&program) = self.program_keys.get(&key) {
            self.pin_program(program);
            return Ok(program);
        }
        let source = shader();
        let constants = self.declared_overrides(&source);
        if self.batching_programs {
            return Ok(self.queue_program(
                key,
                label,
                constants,
                PendingSource::Dynamic {
                    source,
                    entry,
                    layout: layout.into(),
                    tag,
                },
            ));
        }
        let built = Self::build_user_compute_pipeline(
            &self.device,
            label,
            &source,
            entry,
            layout,
            &constants,
        )?;
        self.stats.shader_modules_created += 1;
        Ok(self.insert_program(key, built, true))
    }

    fn static_compute(
        &mut self,
        key: ProgramKey,
        label: &str,
        shader: &'static str,
        layout: &[LayoutEntry],
    ) -> Result<ProgramRef> {
        if let Some(&program) = self.program_keys.get(&key) {
            self.pin_program(program);
            return Ok(program);
        }
        let constants = self.declared_overrides(shader);
        let parts = StaticProgramKey::new(&key, layout, &constants);
        let mut module = None;
        if let Some(cached) = self.static_shaders.get(shader) {
            if let Some(&program) = cached.programs.get(&parts) {
                self.program_keys.insert(key, program);
                return Ok(program);
            }
            module = cached.module.clone();
        }
        let created = module.is_none();
        let module = match module {
            Some(module) => module,
            None => {
                let scope = ValidationScope::push(&self.device);
                let module = self
                    .device
                    .create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some(label),
                        source: wgpu::ShaderSource::Wgsl(shader.into()),
                    });
                scope.finish()?;
                module
            }
        };
        let built = Self::build_compute_pipeline(
            &self.device,
            self.pipeline_cache(),
            label,
            &module,
            key.entry,
            layout,
            &constants,
        )?;
        let program = self.insert_program(key, built, false);
        self.stats.shader_modules_created += u64::from(created);
        self.share_program(shader, module, parts, program);
        Ok(program)
    }

    /// A render program built from a `'static` shader, cached by that shader's identity and
    /// `variant`, which names its blend and target format. Its layout can't hold a storage
    /// texture: draws share a render pass, where a texture written by one and read by another
    /// would conflict.
    #[allow(
        clippy::too_many_arguments,
        reason = "a render program's parts, cached together"
    )]
    pub fn render_program(
        &mut self,
        label: &str,
        shader: &'static str,
        vertex: &'static str,
        fragment: &'static str,
        layout: &'static [LayoutEntry],
        target: RenderTargetSpec,
        variant: u64,
    ) -> Result<ProgramRef> {
        let key = ProgramKey {
            shader: (shader.as_ptr() as usize, shader.len() as u64),
            entry: fragment,
            layout: (layout.as_ptr() as usize, layout.len()),
            render: Some((vertex, variant, target)),
            overrides: self.overrides_key(),
        };
        if let Some(&program) = self.program_keys.get(&key) {
            return Ok(program);
        }
        if layout
            .iter()
            .any(|entry| matches!(entry.kind, LayoutKind::StorageTexture(_)))
        {
            return Err(FrameError::Misuse(format!(
                "render program `{label}` binds a storage texture"
            )));
        }
        if target.extra_targets as usize > MAX_EXTRA_TARGETS
            || (target.extra_targets > 0 && target.format.is_none())
        {
            return Err(FrameError::Misuse(format!(
                "render program `{label}` asks for {} colour targets beside its first",
                target.extra_targets
            )));
        }
        let constants = self.declared_overrides(shader);
        let parts = StaticProgramKey::new(&key, layout, &constants);
        let shared = self.static_shaders.get(shader);
        if let Some(&program) = shared.and_then(|shared| shared.programs.get(&parts)) {
            self.program_keys.insert(key, program);
            return Ok(program);
        }
        if self.batching_programs {
            return Ok(self.queue_program(
                key,
                label,
                constants,
                PendingSource::Static {
                    shader,
                    parts,
                    layout,
                    kind: PendingKind::Render {
                        vertex,
                        fragment,
                        target,
                    },
                },
            ));
        }
        let module = shared.and_then(|shared| shared.module.clone());
        let created = module.is_none();
        let module = match module {
            Some(module) => module,
            None => {
                let scope = ValidationScope::push(&self.device);
                let module = self
                    .device
                    .create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some(label),
                        source: wgpu::ShaderSource::Wgsl(shader.into()),
                    });
                scope.finish()?;
                module
            }
        };
        let built = Self::build_render_pipeline(
            &self.device,
            self.pipeline_cache(),
            label,
            &module,
            vertex,
            fragment,
            layout,
            target,
            &constants,
        )?;
        let program = self.insert_program(key, built, false);
        self.stats.shader_modules_created += u64::from(created);
        self.share_program(shader, module, parts, program);
        Ok(program)
    }

    /// Records `program`, built from `parts` with `shader`'s `module`, for later programs of the
    /// same shader to find or build from.
    fn share_program(
        &mut self,
        shader: &'static str,
        module: wgpu::ShaderModule,
        parts: StaticProgramKey,
        program: ProgramRef,
    ) {
        let entry = self
            .static_shaders
            .entry(shader)
            .or_insert_with(|| StaticShader {
                module: Some(module.clone()),
                programs: foldhash::HashMap::default(),
            });
        if entry.module.is_none() {
            entry.module = Some(module);
        }
        entry.programs.insert(parts, program);
    }

    fn bind_group_layout(device: &wgpu::Device, layout: &[LayoutEntry]) -> wgpu::BindGroupLayout {
        let entries: Vec<_> = layout
            .iter()
            .map(|entry| wgpu::BindGroupLayoutEntry {
                binding: entry.binding,
                visibility: entry.visibility,
                ty: match entry.kind {
                    LayoutKind::Texture => wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    LayoutKind::Texture3d => wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    LayoutKind::UnfilterableTexture => wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    LayoutKind::UintTexture => wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    LayoutKind::DepthTexture => wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    LayoutKind::StorageTexture(format) => wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    LayoutKind::Uniform => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: None,
                    },
                    LayoutKind::Storage => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    LayoutKind::StorageReadWrite => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    LayoutKind::Sampler => {
                        wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)
                    }
                    LayoutKind::ComparisonSampler => {
                        wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)
                    }
                },
                count: None,
            })
            .collect();
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &entries,
        })
    }

    fn allocate_program_slot(&mut self, slot_value: ProgramSlot) -> ProgramRef {
        match self.programs.iter().position(Option::is_none) {
            Some(slot) => {
                self.programs[slot] = Some(slot_value);
                ProgramRef(slot as u32)
            }
            None => {
                self.programs.push(Some(slot_value));
                ProgramRef(self.programs.len() as u32 - 1)
            }
        }
    }

    fn insert_program(
        &mut self,
        key: ProgramKey,
        program: RuntimeProgram,
        dynamic: bool,
    ) -> ProgramRef {
        self.stats.programs_created += 1;
        if dynamic {
            self.evict_dynamic_programs(MAX_DYNAMIC_PROGRAMS - 1);
        }
        let entry = ProgramEntry {
            program,
            last_used: self.frame,
            dynamic,
        };
        let id = self.allocate_program_slot(ProgramSlot::Ready(entry));
        self.program_keys.insert(key, id);
        id
    }

    /// Keeps runtime programs to `keep`, least recently used out first, so a source that changes
    /// every frame cannot grow memory without limit. What the current frame has used is pinned:
    /// a recorded pass names its program by slot, so a frame using more than the limit holds them
    /// all, and the excess goes once later frames stop using it.
    pub(super) fn evict_dynamic_programs(&mut self, keep: usize) {
        let mut dynamic = self
            .programs
            .iter()
            .filter(|slot| matches!(slot, Some(ProgramSlot::Ready(p)) if p.dynamic))
            .count();
        while dynamic > keep {
            let oldest = self
                .programs
                .iter()
                .enumerate()
                .filter_map(|(slot, program)| match program {
                    Some(ProgramSlot::Ready(entry)) => Some((slot, entry)),
                    _ => None,
                })
                .filter(|(_, program)| program.dynamic && program.last_used < self.frame)
                .min_by_key(|(_, program)| program.last_used)
                .map(|(slot, _)| ProgramRef(slot as u32));
            let Some(oldest) = oldest else {
                return;
            };
            self.programs[oldest.0 as usize] = None;
            self.program_keys.retain(|_, program| *program != oldest);
            self.purge_group_keys(|key| key.program == oldest);
            dynamic -= 1;
        }
    }

    pub(super) fn pin_program(&mut self, program: ProgramRef) {
        if let Some(ProgramSlot::Ready(entry)) = &mut self.programs[program.0 as usize] {
            entry.last_used = self.frame;
        }
    }
}

/// Runs `f` over `items` in parallel across CPU cores on native targets, giving each item's
/// outcome in order.
#[cfg(not(target_arch = "wasm32"))]
fn run_parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(items.len())
        .min(8);
    if workers <= 1 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let work = || {
        let mut local = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= items.len() {
                break;
            }
            local.push((index, f(&items[index])));
        }
        local
    };
    let mut out: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    std::thread::scope(|scope| {
        // A worker that can't start leaves its share to the others and the calling thread.
        let handles: Vec<_> = (1..workers)
            .filter_map(|_| std::thread::Builder::new().spawn_scoped(scope, work).ok())
            .collect();
        let joined = handles
            .into_iter()
            .flat_map(|handle| handle.join().expect("pipeline compiler thread panicked"));
        for (index, outcome) in work().into_iter().chain(joined) {
            out[index] = Some(outcome);
        }
    });
    out.into_iter()
        .map(|outcome| outcome.expect("every item compiled"))
        .collect()
}

#[cfg(target_arch = "wasm32")]
fn run_parallel<T, R>(items: &[T], f: impl Fn(&T) -> R) -> Vec<R> {
    items.iter().map(f).collect()
}
