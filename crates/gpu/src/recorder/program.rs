use std::borrow::Cow;

use super::{FrameError, MAX_DYNAMIC_PROGRAMS, ProgramRef, Recorder, Result};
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
    module: wgpu::ShaderModule,
    programs: foldhash::HashMap<StaticProgramKey, ProgramRef>,
}

/// What a `'static` shader's program is built from beside the shader, by value, since equal
/// layouts and overrides needn't share an address.
#[derive(PartialEq, Eq, Hash)]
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
        self.compute_with_key(key, label, || Cow::Borrowed(shader), layout)
    }

    /// A program built from a shader source only known at runtime, cached by a hash of what
    /// varies it, so an expression-selected source compiles once per distinct source.
    pub fn dynamic_compute_program(
        &mut self,
        label: &str,
        source_hash: u64,
        shader: impl FnOnce() -> String,
        entry: &'static str,
        layout: &[LayoutEntry],
    ) -> Result<ProgramRef> {
        let key = ProgramKey {
            shader: (0, source_hash),
            entry,
            layout: (0, layout.len()),
            render: None,
            overrides: self.overrides_key(),
        };
        self.compute_with_key(key, label, || Cow::Owned(shader()), layout)
    }

    fn compute_with_key(
        &mut self,
        key: ProgramKey,
        label: &str,
        shader: impl FnOnce() -> Cow<'static, str>,
        layout: &[LayoutEntry],
    ) -> Result<ProgramRef> {
        if let Some(&program) = self.program_keys.get(&key) {
            self.pin_program(program);
            return Ok(program);
        }
        let source = shader();
        let constants = self.declared_overrides(&source);
        let shared = match &source {
            Cow::Borrowed(shader) => {
                Some((*shader, StaticProgramKey::new(&key, layout, &constants)))
            }
            Cow::Owned(_) => None,
        };
        let dynamic = shared.is_none();
        let mut module = None;
        if let Some((shader, parts)) = &shared
            && let Some(cached) = self.static_shaders.get(shader)
        {
            if let Some(&program) = cached.programs.get(parts) {
                self.program_keys.insert(key, program);
                return Ok(program);
            }
            module = Some(cached.module.clone());
        }
        let created = module.is_none();
        let device = &self.device;
        let cache = if dynamic { None } else { self.pipeline_cache() };
        let build = || {
            let scope = if dynamic {
                ValidationScope::push_for_user_shader(device)
            } else {
                ValidationScope::push(device)
            };
            let group = Self::bind_group_layout(device, layout);
            let module = module.unwrap_or_else(|| {
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Wgsl(source),
                })
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(&group)],
                immediate_size: 0,
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(key.entry),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &constants,
                    ..Default::default()
                },
                cache,
            });
            scope.finish().map(|()| (pipeline, group, module))
        };
        // A runtime source is a user's shader.
        let (pipeline, group, module) = if dynamic {
            crate::on_shader_compile_stack(build).map_err(|error| {
                FrameError::Device(format!("could not start compiling the shader: {error}"))
            })??
        } else {
            build()?
        };
        let program = self.insert_program(key, RuntimeProgram::Compute(pipeline, group), dynamic);
        self.stats.shader_modules_created += u64::from(created);
        if let Some((shader, parts)) = shared {
            self.share_program(shader, module, parts, program);
        }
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
        let module = shared.map(|shared| shared.module.clone());
        let created = module.is_none();
        let scope = ValidationScope::push(&self.device);
        let module = module.unwrap_or_else(|| {
            self.device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Wgsl(shader.into()),
                })
        });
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
        let group = Self::bind_group_layout(&self.device, layout);
        let pipeline_layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(&group)],
                immediate_size: 0,
            });
        let pipeline = self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants,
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
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants,
                        ..Default::default()
                    },
                    targets: &color_targets,
                }),
                multiview_mask: None,
                cache: self.pipeline_cache(),
            });
        scope.finish()?;
        let program = self.insert_program(key, RuntimeProgram::Render(pipeline, group), false);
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
        self.static_shaders
            .entry(shader)
            .or_insert_with(|| StaticShader {
                module,
                programs: foldhash::HashMap::default(),
            })
            .programs
            .insert(parts, program);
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
        let id = match self.programs.iter().position(Option::is_none) {
            Some(slot) => {
                self.programs[slot] = Some(entry);
                ProgramRef(slot as u32)
            }
            None => {
                self.programs.push(Some(entry));
                ProgramRef(self.programs.len() as u32 - 1)
            }
        };
        self.program_keys.insert(key, id);
        id
    }

    /// Keeps runtime programs to `keep`, least recently used out first, so a source that changes
    /// every frame cannot grow memory without limit. What the current frame has used is pinned:
    /// a recorded pass names its program by slot, so a frame using more than the limit holds them
    /// all, and the excess goes once later frames stop using it.
    pub(super) fn evict_dynamic_programs(&mut self, keep: usize) {
        let mut dynamic = self.programs.iter().flatten().filter(|p| p.dynamic).count();
        while dynamic > keep {
            let oldest = self
                .programs
                .iter()
                .enumerate()
                .filter_map(|(slot, program)| Some((slot, program.as_ref()?)))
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
        if let Some(entry) = &mut self.programs[program.0 as usize] {
            entry.last_used = self.frame;
        }
    }
}
