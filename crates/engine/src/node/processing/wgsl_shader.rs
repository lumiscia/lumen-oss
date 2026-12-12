//! Custom WGSL compute shaders.
//!
//! The engine appends [`PRELUDE`] to the user's source. It declares, in bind group 0:
//!
//! | binding | name            | type                                       |
//! |---------|-----------------|--------------------------------------------|
//! | 0       | `input0`        | `texture_2d<f32>`                          |
//! | 1       | (user uniform)  | the shader's own `var<uniform>` struct     |
//! | 2       | `output`        | `texture_storage_2d<rgba16float, write>`   |
//! | 3       | `lumen`         | `LumenGlobals`                             |
//! | 4       | `input_sampler` | linear, clamp-to-edge `sampler`            |
//! | 4 + i   | `input{i}`      | `texture_2d<f32>`, for `i` in `1..N`       |
//!
//! `LumenGlobals` holds `resolution` (`vec2<f32>`, the output's size in device pixels: the first
//! source's, or the canvas's with no source),
//! `render_scale` (device pixels per composition pixel, which a shader counting in composition
//! pixels multiplies its distances by), `time` (seconds), `frame`, and the `camera` input's camera: `view` (world to view), `projection` (view to clip,
//! for the output's aspect ratio) and `camera_position`. Without a `camera` the matrices are the
//! identity and the position is zero.
//!
//! A shader may declare bindings 0 and 2 itself under its own names, and the prelude then leaves
//! them out; bindings 3 and up belong to the prelude. The entry point must be named `cs_main`,
//! with `@workgroup_size(8, 8, 1)`, and is dispatched over input0's size. A shader with no `source` is
//! dispatched over the composition's canvas instead, and its `input0` is a transparent texture,
//! so a shader can generate its picture from nothing and still declare or read `input0`.
//!
//! Every input holds the working space with premultiplied alpha, and the output is read the same
//! way: linear light, or sRGB-encoded colour when the composition's `blend_space` is `srgb`, which
//! the prelude's `LUMEN_SRGB_WORKING` says. Values above 1 are brighter than SDR white and are
//! kept. The engine clamps the output's alpha to `0..=1` and its colour to the half-float range,
//! and makes a NaN channel 0. The prelude converts straight `vec3<f32>` colour:
//! `lumen_working_to_srgb` and `lumen_srgb_to_working` for a shader that works on sRGB-encoded
//! colour, `lumen_working_to_linear` and `lumen_linear_to_working` for one that works on light,
//! and `lumen_srgb_to_linear` and `lumen_linear_to_srgb` between the two whatever the working
//! space. `lumen_premultiplied_working_to_linear` and `lumen_premultiplied_linear_to_working`
//! convert premultiplied colour, taking its alpha. A shader that declares `output` itself must
//! declare it `rgba16float`.
//!
//! Uniform fields are read from the struct behind the shader's single `var<uniform>`, laid out
//! with WGSL's uniform rules, and set by name through `uniforms`. Unset fields are zero. Colour
//! values (`#rrggbb`, `rgb(...)`) arrive in the working space, premultiplied by their alpha;
//! numbers and vectors arrive as written.
//!
//! A field may be a fixed-size array, `array<vec3<f32>, N>` or `array<vec4<f32>, N>` (of any
//! scalar), with `N` an integer literal of 1 or more. WGSL's uniform layout gives array elements a
//! 16-byte stride, so only `vec3` and `vec4` elements are accepted; pack scalars into a `vec4`.
//! Its value is a list of at most `N` element values, each anything the element type takes: a list
//! of components, a `#rrggbb` colour or an `=expression`. Elements left out are zero.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::{
    composition::{BlendSpace, Composition, CompositionBuilder},
    error::{At, DocumentError, LumenError, RenderError},
    expr::{Expression, ExpressionContext, ExpressionValue},
    node::{
        Deferred, DelegateEvalContext, NodeId, NodeKind, NodeParams, OutputRef, ShaderUniformValue,
        ShaderUniforms,
    },
};

use crate::gpu::frame_graph::{ComputeProgram, ShaderKey, Staticness, dispatch_for};

/// What a `shader` value starts with to name an entry of the composition's `shaders`.
pub(crate) const SHADER_PREFIX: &str = "shader:";

/// The longest `wgsl_shader` source, in bytes, a composition may hold: in a `shader` param, a
/// `shaders` entry, or a source an expression picks.
pub(crate) const MAX_SHADER_SOURCE_BYTES: usize = 256 * 1024;

/// WebGPU's default `maxSampledTexturesPerShaderStage`, guaranteed on every adapter.
pub const MAX_INPUTS: usize = 16;

const OUTPUT_BINDING: u32 = 2;

pub const PRELUDE: &str = concat!(
    "
// wgsl_shader prelude
// Every input is the working space with premultiplied alpha, and `output` is read the same way.
",
    include_str!("../../gpu/shaders/color.wgsl"),
    "struct LumenGlobals {
    // World to view. The identity without a `camera` input.
    view: mat4x4<f32>,
    // View to clip, for the output's aspect ratio. The identity without a `camera` input.
    projection: mat4x4<f32>,
    // World-space position of the camera. Zero without a `camera` input.
    camera_position: vec3<f32>,
    // Seconds since the start of the composition: frame / fps.
    time: f32,
    // Output size in pixels.
    resolution: vec2<f32>,
    // Composition frame index, rounded down at fractional frame times.
    frame: u32,
    // Device pixels per composition pixel: 1 unless the host renders at another scale.
    render_scale: f32,
}
@group(0) @binding(3) var<uniform> lumen: LumenGlobals;
@group(0) @binding(4) var input_sampler: sampler;
"
);

/// Keeps a shader's output in the working space, as the module documentation describes.
const SANITISE_SHADER: &str = concat!(
    include_str!("../../gpu/shaders/color.wgsl"),
    "
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var output: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(output);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let texel = lumen_finite(textureLoad(source, vec2<i32>(id.xy), 0));
    textureStore(output, vec2<i32>(id.xy), vec4<f32>(texel.rgb, clamp(texel.a, 0.0, 1.0)));
}
"
);

const SANITISE_LAYOUT: &[lumen_gpu::LayoutEntry] = &[
    lumen_gpu::LayoutEntry::compute(0, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(1, crate::gpu::frame_graph::RECORD_STORAGE_TEXTURE),
];
const SANITISE: ComputeProgram = ComputeProgram {
    label: "wgsl-shader-sanitise",
    shader: SANITISE_SHADER,
    entry: "cs_main",
    layout: SANITISE_LAYOUT,
};

const DEFAULT_SHADER: &str = concat!(
    include_str!("../../gpu/shaders/alpha.wgsl"),
    include_str!("wgsl_shader.wgsl")
);

/// `source`, or `DEFAULT_SHADER` for a blank one.
fn source_or_default(source: &str) -> &str {
    if source.trim().is_empty() {
        DEFAULT_SHADER
    } else {
        source
    }
}

/// Runs a custom WGSL compute shader over one or more rasters.
#[derive(Debug, Clone, Default, lumen_macros::Delegate)]
pub struct WgslShaderParams {
    /// WGSL compute shader, or `shader:<name>` for the composition's `shaders` entry of that name.
    /// Its entry point must be `@compute @workgroup_size(8, 8, 1) fn cs_main(...)`. The prelude
    /// provides inputs, `input_sampler`, `output` and `lumen`, which holds `resolution`,
    /// `render_scale`, `time`, `frame`, and from the `camera` input `view`, `projection` and
    /// `camera_position`. A source is at most 262144 bytes (256 KiB).
    #[meta(
        name = "Shader source",
        format = "wgsl",
        multiline,
        recommended_rows = 10
    )]
    pub shader: String,
    /// Uniform struct field values by name; unset fields are zero. A field of type
    /// `array<vec3<f32>, N>` or `array<vec4<f32>, N>` (WGSL's uniform layout has a 16-byte element
    /// stride, so pack scalars into a `vec4`) takes a list of at most `N` values, each anything the
    /// element type takes; elements left out are zero.
    #[meta(name = "Shader uniforms")]
    pub uniforms: ShaderUniforms,
}

/// Runs a custom WGSL compute shader over zero or more rasters. With none, it runs over the
/// composition's canvas, and `input0` reads as transparent.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "wgsl_shader", name = "WGSL Shader", category = "processing")]
pub struct WgslShader {
    pub id: NodeId,
    #[params]
    pub params: WgslShaderParamsDelegate,
    /// Bound as `input0..inputN` in connection order, and the shader runs over the first one's
    /// size. With none, the shader runs over the composition's canvas and `input0` is a
    /// transparent texture.
    #[input(name = "source", optional, variadic)]
    pub sources: Vec<OutputRef>,
    /// A scene whose camera the shader reads as `lumen.view`, `lumen.projection` and
    /// `lumen.camera_position`, chosen as `render_3d` would choose it. Without one they are the
    /// identity and zero.
    #[input(scene, optional)]
    pub camera: Option<OutputRef>,
    /// The shader a literal `shader` stands for, set when the composition is built. The `shader`
    /// param and the composition's `shaders` identify it.
    #[structural_hash(skip)]
    pub(crate) shared: Option<Arc<SharedShader>>,
}

/// A shader source the composition holds once, checked when the composition is built.
#[derive(Debug)]
pub(crate) struct SharedShader {
    /// Unique in the process, so recording finds the shader without hashing its source.
    id: u64,
    source: Arc<str>,
    interface: Arc<ShaderInterface>,
}

impl SharedShader {
    /// Why the shader doesn't compile as a node with `inputs` inputs records it. Only a native
    /// build compiles it here; the browser's WebGPU compiles it when it renders.
    fn compile_problem(&self, inputs: usize) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        return super::wgsl_compile::problem(
            &self.interface.assemble(&self.source, inputs),
            &self.source,
        );
        #[cfg(target_arch = "wasm32")]
        {
            let _ = inputs;
            None
        }
    }

    fn new(source: Arc<str>, interface: ShaderInterface) -> Arc<Self> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        Arc::new(Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            source,
            interface: Arc::new(interface),
        })
    }
}

/// The composition's `shaders` by name.
pub(crate) type ShaderTable = BTreeMap<String, Arc<SharedShader>>;

/// The composition's checked shaders by their exact source.
pub(crate) type ShaderSources = HashMap<Arc<str>, Arc<SharedShader>>;

/// Checks the composition's `shaders` and every distinct literal `shader` source once each, and
/// gives each `wgsl_shader` with a literal `shader` the shader it stands for. A broken shader is
/// one error, which lists the nodes using it.
pub(crate) fn resolve_shaders(
    parts: &mut CompositionBuilder,
) -> Result<(ShaderTable, ShaderSources), Vec<LumenError>> {
    let CompositionBuilder {
        scene,
        compositions,
        shaders,
        ..
    } = parts;
    let mut errors = Vec::new();
    let mut table = ShaderTable::new();
    // The error of each broken entry, and the nodes naming it.
    let mut broken: BTreeMap<&str, (String, Vec<At>)> = BTreeMap::new();
    for (name, source) in shaders.iter() {
        if !is_identifier(name) {
            errors.push(shader_entry_error(
                name,
                "a shader name must be letters, digits and `_`, not starting with a digit",
            ));
            continue;
        }
        match ShaderInterface::load(source) {
            Ok(interface) => {
                table.insert(
                    name.clone(),
                    SharedShader::new(source.as_str().into(), interface),
                );
            }
            Err(details) => {
                broken.insert(name, (details, Vec::new()));
            }
        }
    }

    // Each distinct inline source, or the index of its error in `broken_inline`.
    let mut inline: HashMap<Arc<str>, Result<Arc<SharedShader>, usize>> = HashMap::new();
    let mut broken_inline: Vec<(String, Vec<At>)> = Vec::new();
    let graphs = std::iter::once((None, &mut scene.graph)).chain(
        compositions
            .iter_mut()
            .map(|(name, template)| (Some(name.as_str()), &mut template.scene.graph)),
    );
    for (template, graph) in graphs {
        let mut ids: Vec<(Option<usize>, NodeId)> = graph
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node, NodeKind::WgslShader(_)))
            .map(|(&id, _)| (graph.position(id), id))
            .collect();
        ids.sort_unstable();
        for (_, id) in ids {
            let Some(NodeKind::WgslShader(node)) = graph.nodes.get_mut(&id) else {
                continue;
            };
            node.shared = None;
            let Deferred::Value(literal) = &node.params.shader else {
                continue;
            };
            let at = At::param(id, "shader").in_template(template);
            if let Some(name) = literal.strip_prefix(SHADER_PREFIX) {
                if let Some(shared) = table.get(name) {
                    node.shared = Some(shared.clone());
                    check_literal_uniforms(node, template, &mut errors);
                } else if let Some((_, users)) = broken.get_mut(name) {
                    users.push(at);
                } else {
                    errors.push(
                        DocumentError::InvalidParam {
                            at,
                            details: format!("shader: no shader named `{name}` in `shaders`"),
                        }
                        .into(),
                    );
                }
                continue;
            }
            let source = source_or_default(literal);
            match inline.get(source) {
                Some(Ok(shared)) => {
                    node.shared = Some(shared.clone());
                    check_literal_uniforms(node, template, &mut errors);
                }
                Some(Err(index)) => broken_inline[*index].1.push(at),
                None => match ShaderInterface::load(source) {
                    Ok(interface) => {
                        let shared = SharedShader::new(source.into(), interface);
                        inline.insert(shared.source.clone(), Ok(shared.clone()));
                        node.shared = Some(shared);
                        check_literal_uniforms(node, template, &mut errors);
                    }
                    Err(details) => {
                        inline.insert(source.into(), Err(broken_inline.len()));
                        broken_inline.push((details, vec![at]));
                    }
                },
            }
        }
    }

    for (name, (details, users)) in broken {
        let used_by = if users.is_empty() {
            String::new()
        } else {
            format!("; used by {}", node_list(&users))
        };
        errors.push(shader_entry_error(name, &format!("{details}{used_by}")));
    }
    for (details, users) in broken_inline {
        errors.push(inline_shader_error(&details, &users));
    }
    if errors.is_empty() {
        let mut sources = ShaderSources::new();
        for shared in table.values() {
            sources
                .entry(shared.source.clone())
                .or_insert_with(|| shared.clone());
        }
        for (source, shared) in inline {
            if let Ok(shared) = shared {
                sources.entry(source).or_insert(shared);
            }
        }
        Ok((table, sources))
    } else {
        Err(errors)
    }
}

/// Compiles each literal shader a frame of `composition` may record, as the renderer prepares
/// it, so a shader that doesn't compile fails to load. A shader no frame reaches isn't compiled,
/// as rendering doesn't compile it either.
pub(crate) fn compile_recorded_shaders(composition: &Composition) -> Result<(), Vec<LumenError>> {
    let mut compiles = Compiles::default();
    let _ = composition.try_for_each_recorded_node(|template, _, node| {
        if let NodeKind::WgslShader(node) = node
            && let (Deferred::Value(literal), Some(shared)) = (&node.params.shader, &node.shared)
        {
            let at = At::param(node.id, "shader").in_template(template);
            let name = literal.strip_prefix(SHADER_PREFIX);
            compiles.check(shared, name, node.sources.len().max(1), at);
        }
        Ok::<_, std::convert::Infallible>(())
    });
    if compiles.broken.is_empty() {
        return Ok(());
    }
    Err(compiles
        .broken
        .into_iter()
        .map(|mut broken| {
            broken
                .users
                .sort_by(|a, b| (&a.template, a.node).cmp(&(&b.template, b.node)));
            broken
        })
        .map(|broken| match broken.name {
            Some(name) => shader_entry_error(
                name,
                &format!("{}; used by {}", broken.details, node_list(&broken.users)),
            ),
            None => inline_shader_error(&broken.details, &broken.users),
        })
        .collect())
}

/// Each shader compiled once for each number of inputs a node gives it, since the engine declares
/// an input binding per input.
#[derive(Default)]
struct Compiles<'a> {
    /// Whether the shader compiled for that many inputs, or the index of its failure in `broken`.
    done: HashMap<(u64, usize), Option<usize>>,
    broken: Vec<BrokenCompile<'a>>,
}

/// A shader that doesn't compile, the `shaders` entry it's from if any, and the nodes it fails
/// for.
struct BrokenCompile<'a> {
    shader: u64,
    name: Option<&'a str>,
    details: String,
    users: Vec<At>,
}

impl<'a> Compiles<'a> {
    fn check(&mut self, shared: &SharedShader, name: Option<&'a str>, inputs: usize, at: At) {
        let key = (shared.id, inputs);
        let failure = match self.done.get(&key) {
            Some(failure) => *failure,
            None => {
                // The same failure for another number of inputs is one error.
                let failure = shared.compile_problem(inputs).map(|details| {
                    self.broken
                        .iter()
                        .position(|broken| broken.shader == shared.id && broken.details == details)
                        .unwrap_or_else(|| {
                            self.broken.push(BrokenCompile {
                                shader: shared.id,
                                name,
                                details,
                                users: Vec::new(),
                            });
                            self.broken.len() - 1
                        })
                });
                self.done.insert(key, failure);
                failure
            }
        };
        if let Some(index) = failure {
            self.broken[index].users.push(at);
        }
    }
}

/// The error of an inline shader source, at its first user's `shader`, naming the others.
fn inline_shader_error(details: &str, users: &[At]) -> LumenError {
    let also = match &users[1..] {
        [] => String::new(),
        others => format!("; the same source is in {}", node_list(others)),
    };
    DocumentError::InvalidParam {
        at: users[0].clone(),
        details: format!("shader: {details}{also}"),
    }
    .into()
}

/// Checks the uniform values of a node whose shader is known against the shader's struct, each
/// failure located at its `uniforms.<field>`.
fn check_literal_uniforms(node: &WgslShader, template: Option<&str>, errors: &mut Vec<LumenError>) {
    let (Some(shared), Deferred::Value(uniforms)) = (&node.shared, &node.params.uniforms) else {
        return;
    };
    for (name, value) in &uniforms.0 {
        if let Err(error) = shared.interface.check_uniform(node.id, name, value) {
            let details = match error {
                LumenError::Render(RenderError::NodeEvaluation { details, .. }) => details,
                error => error.to_string(),
            };
            errors.push(
                DocumentError::InvalidParam {
                    at: At::param(node.id, format!("uniforms.{name}")).in_template(template),
                    details,
                }
                .into(),
            );
        }
    }
}

/// Whether `name` is an identifier, as shader function names and `instance_2d` data names are: a
/// letter or `_`, then letters, digits and `_`.
pub(crate) fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|char| char.is_ascii_alphanumeric() || char == '_')
}

fn shader_entry_error(name: &str, details: &str) -> LumenError {
    DocumentError::Invalid {
        at: At::default(),
        pointer: format!("/shaders/{}", crate::diagnostic::escape(name)),
        details: format!("`shaders.{name}`: {details}"),
    }
    .into()
}

/// The nodes `users` are in, such as `node 3, node 2 of composition `intro``.
fn node_list(users: &[At]) -> String {
    users
        .iter()
        .map(|at| {
            let node = at.node.expect("a shader's user is a node");
            match &at.template {
                Some(template) => format!("node {node} of composition `{template}`"),
                None => format!("node {node}"),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The shader a frame records a node with.
enum Picked {
    Shared(Arc<SharedShader>),
    /// Source an expression computed.
    Source(String),
}

const IDENTITY: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "LumenGlobals", source = PRELUDE)]
struct LumenGlobals {
    view: [[f32; 4]; 4],
    projection: [[f32; 4]; 4],
    camera_position: [f32; 3],
    time: f32,
    resolution: [f32; 2],
    frame: u32,
    render_scale: f32,
}

/// `input0` sits at binding 0; later inputs follow the prelude's sampler.
fn input_binding(index: usize) -> u32 {
    if index == 0 { 0 } else { 4 + index as u32 }
}

fn shader_error(node_id: NodeId, details: impl Into<String>) -> crate::error::LumenError {
    RenderError::evaluating::<WgslShader>(node_id, details.into()).into()
}

/// How far, relative to its size, a number may miss a whole number and still fill an integer field.
const INTEGER_TOLERANCE: f64 = 1e-9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scalar {
    F32,
    I32,
    U32,
}

#[derive(Debug, Clone)]
struct UniformField {
    name: String,
    /// The scalar of the field, or of an array field's elements.
    scalar: Scalar,
    /// The components of the field, or of an array field's elements.
    lanes: usize,
    /// The length of an array field.
    count: Option<usize>,
    offset: usize,
}

/// The stride of an array's elements in the uniform address space.
const ARRAY_STRIDE: usize = 16;

impl UniformField {
    /// The field's type, or an array field's element type.
    fn element_type(&self) -> String {
        let scalar = match self.scalar {
            Scalar::F32 => "f32",
            Scalar::I32 => "i32",
            Scalar::U32 => "u32",
        };
        match self.lanes {
            1 => scalar.to_string(),
            lanes => format!("vec{lanes}<{scalar}>"),
        }
    }

    fn wgsl_type(&self) -> String {
        match self.count {
            Some(count) => format!("array<{}, {count}>", self.element_type()),
            None => self.element_type(),
        }
    }
}

/// What the user's shader declares: the bindings it claims and its uniform struct layout.
#[derive(Debug, Clone)]
struct ShaderInterface {
    declares_input0: bool,
    declares_output: bool,
    struct_name: Option<String>,
    fields: Vec<UniformField>,
    uniform_size: usize,
}

impl ShaderInterface {
    /// [`Self::parse`], and a check that the shader declares the entry point the engine
    /// dispatches.
    fn load(source: &str) -> Result<Self, String> {
        if source.len() > MAX_SHADER_SOURCE_BYTES {
            return Err(format!(
                "the shader is {} bytes; a shader is limited to {MAX_SHADER_SOURCE_BYTES} bytes",
                source.len()
            ));
        }
        let interface = Self::parse(source)?;
        let stripped = strip_comments(source);
        let tokens = tokenize(&stripped);
        if tokens.windows(2).any(|pair| pair == ["fn", "cs_main"]) {
            return Ok(interface);
        }
        let compute = tokens
            .windows(2)
            .position(|pair| pair == ["@", "compute"])
            .and_then(|start| {
                let tail = &tokens[start..];
                let at = tail.iter().position(|&token| token == "fn")?;
                tail.get(at + 1)
            });
        Err(match compute {
            Some(name) => format!(
                "the entry point must be named `cs_main`, not `{name}`: \
                 `@compute @workgroup_size(8, 8, 1) fn cs_main(...)`"
            ),
            None => "the shader has no entry point; declare \
                     `@compute @workgroup_size(8, 8, 1) fn cs_main(...)`"
                .to_string(),
        })
    }

    fn parse(source: &str) -> Result<Self, String> {
        let source = strip_comments(source);
        let tokens = tokenize(&source);
        check_workgroup_sizes(&tokens)?;
        for group in attribute_values(&tokens, "group") {
            if group? != 0 {
                return Err("only `@group(0)` is available".to_string());
            }
        }
        check_storage_formats(&tokens)?;
        let mut bindings = Vec::new();
        for binding in attribute_values(&tokens, "binding") {
            let binding = binding?;
            if binding > OUTPUT_BINDING {
                return Err(format!(
                    "`@binding({binding})` is reserved for the prelude; declare only bindings 0-2"
                ));
            }
            bindings.push(binding);
        }

        let mut uniforms = (0..tokens.len())
            .filter(|&index| tokens[index..].starts_with(&["var", "<", "uniform", ">"]))
            .map(|index| &tokens[index + 4..]);
        let mut interface = Self {
            declares_input0: bindings.contains(&0),
            declares_output: bindings.contains(&OUTPUT_BINDING),
            struct_name: None,
            fields: Vec::new(),
            uniform_size: 16,
        };
        let Some(declaration) = uniforms.next() else {
            return Ok(interface);
        };
        if uniforms.next().is_some() {
            return Err("declare at most one `var<uniform>`".to_string());
        }
        let struct_name = match declaration {
            [_, ":", rest @ ..] => rest
                .iter()
                .take_while(|&&token| token != ";")
                .copied()
                .collect::<String>(),
            _ => String::new(),
        };
        if struct_name.is_empty() {
            return Err("malformed `var<uniform>` declaration".to_string());
        }
        let body = struct_body(&tokens, &struct_name).ok_or_else(|| {
            format!(
                "the `var<uniform>` type `{struct_name}` must be a struct declared in the shader"
            )
        })?;

        let mut end = 0usize;
        for member in split_members(body) {
            let (name, ty) = match member {
                ["@", attribute, ..] => {
                    return Err(format!(
                        "uniform field attributes are not supported (`@{attribute}`)"
                    ));
                }
                [name, ":", ty @ ..] if !ty.is_empty() => (*name, ty.concat()),
                _ => return Err(format!("malformed uniform field `{}`", member.join(" "))),
            };
            let (scalar, lanes, count) = parse_field_type(name, &ty)?;
            let (align, size) = match count {
                Some(count) => (ARRAY_STRIDE, count.saturating_mul(ARRAY_STRIDE)),
                None => (
                    match lanes {
                        1 => 4,
                        2 => 8,
                        _ => 16,
                    },
                    4 * lanes,
                ),
            };
            let offset = end.div_ceil(align).saturating_mul(align);
            end = offset.saturating_add(size);
            interface.fields.push(UniformField {
                name: name.to_string(),
                scalar,
                lanes,
                count,
                offset,
            });
        }
        interface.uniform_size = end.div_ceil(16).saturating_mul(16).max(16);
        interface.struct_name = Some(struct_name);
        Ok(interface)
    }

    fn check_uniform_size(&self, max_size: u64) -> Result<(), String> {
        match &self.struct_name {
            Some(name) if self.uniform_size as u64 > max_size => Err(format!(
                "`{name}` is {} bytes; uniform buffers are limited to {max_size} bytes",
                self.uniform_size
            )),
            _ => Ok(()),
        }
    }

    /// The user's source followed by the prelude, which declares every binding the shader left out.
    fn assemble(&self, source: &str, inputs: usize) -> String {
        let mut shader = format!("{source}\n{PRELUDE}");
        if !self.declares_input0 {
            shader.push_str("@group(0) @binding(0) var input0: texture_2d<f32>;\n");
        }
        if !self.declares_output {
            shader.push_str(
                "@group(0) @binding(2) var output: texture_storage_2d<rgba16float, write>;\n",
            );
        }
        for index in 1..inputs {
            shader.push_str(&format!(
                "@group(0) @binding({}) var input{index}: texture_2d<f32>;\n",
                input_binding(index)
            ));
        }
        shader
    }

    fn uniform_bytes(
        &self,
        node_id: NodeId,
        uniforms: &ShaderUniforms,
        ctx: &ExpressionContext<'_>,
        space: BlendSpace,
    ) -> crate::Result<Vec<u8>> {
        let mut bytes = vec![0; self.uniform_size];
        for (name, value) in &uniforms.0 {
            let field = self.field(node_id, name)?;
            for (lane, value) in uniform_components(node_id, field, value, Some(ctx), space)?
                .into_iter()
                .enumerate()
            {
                let raw = match field.scalar {
                    Scalar::F32 => (value as f32).to_le_bytes(),
                    Scalar::I32 => (value as i32).to_le_bytes(),
                    Scalar::U32 => (value as u32).to_le_bytes(),
                };
                let at = field.offset + lane * 4;
                bytes[at..at + 4].copy_from_slice(&raw);
            }
        }
        Ok(bytes)
    }

    /// Checks what uniform `name`'s value fixes whatever the frame: that it names a field, and that
    /// what isn't an expression fits it.
    fn check_uniform(
        &self,
        node_id: NodeId,
        name: &str,
        value: &ShaderUniformValue,
    ) -> crate::Result<()> {
        uniform_components(
            node_id,
            self.field(node_id, name)?,
            value,
            None,
            BlendSpace::default(),
        )
        .map(drop)
    }

    fn field(&self, node_id: NodeId, name: &str) -> crate::Result<&UniformField> {
        self.fields
            .iter()
            .find(|field| field.name == name)
            .ok_or_else(|| {
                let details = match &self.struct_name {
                    Some(struct_name) => format!(
                        "`{struct_name}` has no such field; it declares: {}",
                        self.fields
                            .iter()
                            .map(|field| field.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    None => "the shader declares no `var<uniform>`".to_string(),
                };
                shader_error(node_id, format!("uniforms.{name}: {details}"))
            })
    }
}

/// Resolves one uniform value into the components that fit `field`: exactly `field.lanes` of
/// `field.scalar`, or for an array field, `ARRAY_STRIDE / 4` for each element given. Without `ctx`
/// no expression is evaluated: a whole-value expression is left unchecked and has no components,
/// and a vector's expression components count as zero, which fits every field. Colours are given in
/// the working space of `space`.
fn uniform_components(
    node_id: NodeId,
    field: &UniformField,
    value: &ShaderUniformValue,
    ctx: Option<&ExpressionContext<'_>>,
    space: BlendSpace,
) -> crate::Result<Vec<f64>> {
    let slot = |index| Slot {
        node_id,
        field,
        index,
        space,
    };
    let Some(count) = field.count else {
        return slot(None).components(value, ctx);
    };
    let whole = slot(None);
    let given = match value {
        ShaderUniformValue::List(items) => items.len(),
        ShaderUniformValue::Vector(components) => components.len(),
        _ => {
            return Err(whole.invalid(format!(
                "{} takes a list of at most {count} elements",
                field.wgsl_type()
            )));
        }
    };
    if given > count {
        return Err(whole.invalid(format!(
            "{} takes at most {count} elements, got {given}",
            field.wgsl_type()
        )));
    }
    let elements = match value {
        ShaderUniformValue::List(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| slot(Some(index)).components(item, ctx))
            .collect::<crate::Result<Vec<_>>>()?,
        ShaderUniformValue::Vector(components) => components
            .iter()
            .enumerate()
            .map(|(index, component)| match (component, ctx) {
                (Deferred::Value(value), _) => slot(Some(index)).fit(vec![*value]),
                (Deferred::Expr(expr), Some(ctx)) => {
                    let slot = slot(Some(index));
                    slot.fit(slot.expression(expr, ctx)?)
                }
                (Deferred::Expr(_), None) => Ok(Vec::new()),
            })
            .collect::<crate::Result<Vec<_>>>()?,
        _ => unreachable!("only lists give elements"),
    };
    Ok(elements
        .into_iter()
        .flat_map(|mut element| {
            element.resize(ARRAY_STRIDE / 4, 0.0);
            element
        })
        .collect())
}

/// A field, or one element of an array field, that a value is resolved for.
struct Slot<'a> {
    node_id: NodeId,
    field: &'a UniformField,
    index: Option<usize>,
    space: BlendSpace,
}

impl Slot<'_> {
    fn path(&self) -> String {
        match self.index {
            Some(index) => format!("uniforms.{}[{index}]", self.field.name),
            None => format!("uniforms.{}", self.field.name),
        }
    }

    fn invalid(&self, details: String) -> LumenError {
        shader_error(self.node_id, format!("{}: {details}", self.path()))
    }

    fn colour_field(&self) -> crate::Result<()> {
        let field = self.field;
        if field.scalar != Scalar::F32 || field.lanes < 3 {
            return Err(self.invalid(format!(
                "colours need a vec3<f32> or vec4<f32> field, not {}",
                field.element_type()
            )));
        }
        Ok(())
    }

    fn number(&self, value: ExpressionValue) -> crate::Result<f64> {
        value.as_f64().ok_or_else(|| {
            self.invalid(format!(
                "expression returned a {}, expected a number",
                value.type_name()
            ))
        })
    }

    fn expression(
        &self,
        expr: &Expression,
        ctx: &ExpressionContext<'_>,
    ) -> crate::Result<Vec<f64>> {
        let lanes = self.field.lanes;
        Ok(
            match expr
                .evaluate(ctx)
                .map_err(|error| error.located(self.node_id, &self.path()))?
            {
                ExpressionValue::Vec2((x, y)) => vec![x, y],
                ExpressionValue::Vec3(vector) => vector.to_vec(),
                ExpressionValue::Color(rgba) => {
                    self.colour_field()?;
                    if lanes == 3 && rgba[3] != 1.0 {
                        return Err(self.invalid("vec3<f32> colours must be opaque".to_string()));
                    }
                    working_color(rgba, lanes, self.space)
                }
                value => vec![self.number(value)?],
            },
        )
    }

    fn components(
        &self,
        value: &ShaderUniformValue,
        ctx: Option<&ExpressionContext<'_>>,
    ) -> crate::Result<Vec<f64>> {
        let values = match value {
            ShaderUniformValue::Number(value) => vec![*value],
            ShaderUniformValue::Expr(expr) => {
                let Some(ctx) = ctx else {
                    return Ok(Vec::new());
                };
                self.expression(expr, ctx)?
            }
            ShaderUniformValue::Vector(components) => components
                .iter()
                .map(|component| match component {
                    Deferred::Value(value) => Ok(*value),
                    Deferred::Expr(expr) => match ctx {
                        Some(ctx) => self.number(
                            expr.evaluate(ctx)
                                .map_err(|error| error.located(self.node_id, &self.path()))?,
                        ),
                        None => Ok(0.0),
                    },
                })
                .collect::<crate::Result<_>>()?,
            ShaderUniformValue::Color { rgb, alpha } => {
                self.colour_field()?;
                if alpha.is_some() && self.field.lanes == 3 {
                    return Err(
                        self.invalid("vec3<f32> colours take `#rrggbb`, without alpha".to_string())
                    );
                }
                let [r, g, b] = rgb.map(|channel| f64::from(channel) / 255.0);
                let a = alpha.map_or(1.0, |alpha| f64::from(alpha) / 255.0);
                working_color([r, g, b, a], self.field.lanes, self.space)
            }
            ShaderUniformValue::List(_) => {
                return Err(self.invalid(format!(
                    "{} takes components, not a list of values; only array fields take those",
                    self.field.element_type()
                )));
            }
        };
        self.fit(values)
    }

    /// `values` if they are exactly the field's components and fit its scalar.
    fn fit(&self, mut values: Vec<f64>) -> crate::Result<Vec<f64>> {
        let field = self.field;
        if values.len() != field.lanes {
            return Err(self.invalid(format!(
                "{} needs {} components, got {}",
                field.element_type(),
                field.lanes,
                values.len()
            )));
        }
        for value in &mut values {
            // Integer fields take the nearest whole number, so arithmetic such as `3 - 1e-16` that
            // misses one by a rounding error still counts.
            if field.scalar != Scalar::F32 {
                let whole = value.round();
                if (*value - whole).abs() <= INTEGER_TOLERANCE * whole.abs().max(1.0) {
                    *value = whole;
                }
            }
            let value = *value;
            let fits = match field.scalar {
                Scalar::F32 => (value as f32).is_finite(),
                Scalar::I32 => {
                    value.fract() == 0.0
                        && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&value)
                }
                Scalar::U32 => value.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&value),
            };
            if !fits {
                return Err(self.invalid(format!(
                    "{value} is not a valid {} component",
                    field.element_type()
                )));
            }
        }
        Ok(values)
    }
}

/// A straight sRGB-encoded colour as `lanes` components in the working space, premultiplied by
/// its alpha.
fn working_color(rgba: [f64; 4], lanes: usize, space: BlendSpace) -> Vec<f64> {
    let alpha = rgba[3];
    let mut values: Vec<f64> = rgba[..3]
        .iter()
        .map(|&channel| f64::from(space.working_channel(channel as f32)) * alpha)
        .collect();
    if lanes == 4 {
        values.push(alpha);
    }
    values
}

/// The scalar, lanes and array length of a uniform field's `ty`, which has no whitespace.
fn parse_field_type(name: &str, ty: &str) -> Result<(Scalar, usize, Option<usize>), String> {
    let unsupported = || {
        format!(
            "uniform field `{name}` has unsupported type `{ty}`; use f32, i32, u32, vec2/vec3/vec4 \
             of them, or an array of vec3 or vec4"
        )
    };
    let Some(inner) = ty
        .strip_prefix("array<")
        .and_then(|rest| rest.strip_suffix('>'))
    else {
        return parse_type(ty)
            .map(|(scalar, lanes)| (scalar, lanes, None))
            .ok_or_else(unsupported);
    };
    let (element, count) = inner.rsplit_once(',').ok_or_else(unsupported)?;
    let (scalar, lanes) = parse_type(element).ok_or_else(unsupported)?;
    let count = integer_literal(count)
        .filter(|&count| count > 0)
        .ok_or_else(|| {
            format!(
                "uniform field `{name}`: an array length must be an integer literal of 1 or more"
            )
        })?;
    if lanes < 3 {
        return Err(format!(
            "uniform field `{name}`: uniform arrays need vec3 or vec4 elements in WGSL's uniform \
             layout; pack scalars into vec4"
        ));
    }
    Ok((scalar, lanes, Some(count as usize)))
}

fn parse_type(ty: &str) -> Option<(Scalar, usize)> {
    let scalar = |name: &str| match name {
        "f32" => Some(Scalar::F32),
        "i32" => Some(Scalar::I32),
        "u32" => Some(Scalar::U32),
        _ => None,
    };
    if let Some(scalar) = scalar(ty) {
        return Some((scalar, 1));
    }
    let rest = ty.strip_prefix("vec")?;
    let lanes = match rest.get(..1)? {
        "2" => 2,
        "3" => 3,
        "4" => 4,
        _ => return None,
    };
    let scalar = match &rest[1..] {
        "f" => Scalar::F32,
        "i" => Scalar::I32,
        "u" => Scalar::U32,
        rest => scalar(rest.strip_prefix('<')?.strip_suffix('>')?)?,
    };
    Some((scalar, lanes))
}

/// Splits comment-free WGSL into words (identifiers and literals) and single punctuation
/// characters, so declarations match regardless of whitespace.
fn tokenize(source: &str) -> Vec<&str> {
    let is_word = |char: char| char.is_alphanumeric() || char == '_';
    let mut tokens = Vec::new();
    let mut chars = source.char_indices().peekable();
    while let Some((start, char)) = chars.next() {
        if is_blank(char) {
            continue;
        }
        let mut end = start + char.len_utf8();
        if is_word(char) {
            while let Some((index, next)) = chars.next_if(|&(_, next)| is_word(next)) {
                end = index + next.len_utf8();
            }
        }
        tokens.push(&source[start..end]);
    }
    tokens
}

/// The tokens between the parentheses of every `@name(...)` attribute.
fn attribute_args<'a>(
    tokens: &'a [&'a str],
    name: &'a str,
) -> impl Iterator<Item = &'a [&'a str]> + 'a {
    tokens
        .windows(3)
        .enumerate()
        .filter_map(move |(index, window)| {
            if window != ["@", name, "("] {
                return None;
            }
            let args = &tokens[index + 3..];
            Some(&args[..args.iter().position(|&token| token == ")")?])
        })
}

fn integer_literal(token: &str) -> Option<u32> {
    token.trim_end_matches(['u', 'i']).parse().ok()
}

/// Integer literals of every `@name(...)` attribute; non-literal arguments are errors.
fn attribute_values<'a>(
    tokens: &'a [&'a str],
    name: &'a str,
) -> impl Iterator<Item = Result<u32, String>> + 'a {
    attribute_args(tokens, name).map(move |args| {
        match args {
            [literal] => integer_literal(literal),
            _ => None,
        }
        .ok_or_else(|| format!("`@{name}({})` must use an integer literal", args.concat()))
    })
}

/// Errors unless every storage texture is `rgba16float`, the format of the rasters the engine binds.
fn check_storage_formats(tokens: &[&str]) -> Result<(), String> {
    for window in tokens.windows(3) {
        if let ["texture_storage_2d", "<", format] = window
            && *format != "rgba16float"
        {
            return Err(format!(
                "`texture_storage_2d<{format}, ...>` is not supported; declare \
                 `texture_storage_2d<rgba16float, write>`, the format of every raster"
            ));
        }
    }
    Ok(())
}

/// Errors unless every `@workgroup_size(...)` is 8, 8, 1, the size the engine dispatches for.
fn check_workgroup_sizes(tokens: &[&str]) -> Result<(), String> {
    for args in attribute_args(tokens, "workgroup_size") {
        let sizes = args
            .split(|&token| token == ",")
            .filter(|size| !size.is_empty())
            .map(|size| match size {
                [literal] => integer_literal(literal),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .filter(|sizes| (1..=3).contains(&sizes.len()))
            .ok_or_else(|| {
                format!(
                    "`@workgroup_size({})` must use integer literals",
                    args.concat()
                )
            })?;
        let size = |axis: usize| sizes.get(axis).copied().unwrap_or(1);
        if [size(0), size(1), size(2)] != [8, 8, 1] {
            return Err(format!(
                "`@workgroup_size({})` must be `@workgroup_size(8, 8, 1)`; the engine dispatches \
                 one thread per pixel in 8x8 groups",
                args.concat()
            ));
        }
    }
    Ok(())
}

fn struct_body<'a>(tokens: &'a [&'a str], name: &str) -> Option<&'a [&'a str]> {
    let start =
        (0..tokens.len()).find(|&index| tokens[index..].starts_with(&["struct", name, "{"]))? + 3;
    let len = tokens[start..].iter().position(|&token| token == "}")?;
    Some(&tokens[start..start + len])
}

/// Struct members, split on commas outside `<...>` template arguments.
fn split_members<'a>(body: &'a [&'a str]) -> impl Iterator<Item = &'a [&'a str]> {
    let mut depth = 0i32;
    body.split(move |&token| {
        match token {
            "<" => depth += 1,
            ">" => depth -= 1,
            _ => {}
        }
        token == "," && depth == 0
    })
    .filter(|member| !member.is_empty())
}

/// WGSL's blankspace, which separates tokens.
fn is_blank(char: char) -> bool {
    matches!(char, ' ' | '\t' | '\u{200E}' | '\u{200F}') || is_line_break(char)
}

/// The characters WGSL ends a line, and so a `//` comment, at.
fn is_line_break(char: char) -> bool {
    matches!(
        char,
        '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// Replaces `//` and (nested) `/* */` comments with a space each.
fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    let mut depth = 0;
    while let Some(char) = chars.next() {
        let next = chars.peek().copied();
        match (char, next) {
            ('/', Some('*')) => {
                chars.next();
                if depth == 0 {
                    out.push(' ');
                }
                depth += 1;
            }
            ('*', Some('/')) if depth > 0 => {
                chars.next();
                depth -= 1;
            }
            ('/', Some('/')) if depth == 0 => {
                out.push(' ');
                while chars.next_if(|&char| !is_line_break(char)).is_some() {}
            }
            _ if depth > 0 => {}
            _ => out.push(char),
        }
    }
    out
}

/// The parts a recorded frame caches the shader `source`, of `interface`, as with `inputs` inputs.
fn record_parts(
    node_id: NodeId,
    interface: Arc<ShaderInterface>,
    source: &str,
    inputs: usize,
    max_uniform_size: u64,
) -> crate::Result<crate::gpu::frame_graph::ShaderParts> {
    use lumen_gpu::{LayoutEntry, LayoutKind};

    interface
        .check_uniform_size(max_uniform_size)
        .map_err(|details| shader_error(node_id, format!("shader: {details}")))?;
    let assembled = interface.assemble(source, inputs);
    let mut layout = vec![
        LayoutEntry::compute(1, LayoutKind::Uniform),
        LayoutEntry::compute(
            OUTPUT_BINDING,
            crate::gpu::frame_graph::RECORD_STORAGE_TEXTURE,
        ),
        LayoutEntry::compute(3, LayoutKind::Uniform),
        LayoutEntry::compute(4, LayoutKind::Sampler),
    ];
    layout.extend(
        (0..inputs).map(|index| LayoutEntry::compute(input_binding(index), LayoutKind::Texture)),
    );
    Ok((interface as _, assembled, layout))
}

impl WgslShader {
    fn label(&self) -> String {
        format!("wgsl-shader:{}", self.id.0)
    }

    /// The shader of a frame: the literal's, or the entry or source the expression picks.
    fn pick(&self, cx: &crate::gpu::frame_graph::FrameCx<'_>) -> crate::Result<Picked> {
        if let (Deferred::Value(_), Some(shared)) = (&self.params.shader, &self.shared) {
            return Ok(Picked::Shared(shared.clone()));
        }
        let source: String = DelegateEvalContext {
            node_id: self.id,
            expr: &cx.expr(),
            pixel_scale: cx.pixel_scale(),
        }
        .eval_field("shader", &self.params.shader)?;
        let Some(name) = source.strip_prefix(SHADER_PREFIX) else {
            return Ok(
                match cx
                    .composition()
                    .shader_with_source(source_or_default(&source))
                {
                    Some(shared) => Picked::Shared(shared.clone()),
                    None => Picked::Source(source),
                },
            );
        };
        cx.composition()
            .shader(name)
            .map(|shared| Picked::Shared(shared.clone()))
            .ok_or_else(|| {
                shader_error(
                    self.id,
                    format!("shader: no shader named `{name}` in `shaders`"),
                )
            })
    }

    /// The parsed and assembled shader of `picked`, with `inputs` inputs.
    fn cached_shader(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
        picked: &Picked,
        inputs: usize,
    ) -> crate::Result<crate::gpu::frame_graph::CachedShader> {
        let max_uniform_size = cx.rec.device().limits().max_uniform_buffer_binding_size;
        match picked {
            Picked::Shared(shared) => {
                cx.cached_shader(ShaderKey::Shared(shared.id, &shared.source), inputs, || {
                    let interface = shared.interface.clone();
                    record_parts(self.id, interface, &shared.source, inputs, max_uniform_size)
                })
            }
            Picked::Source(source) => {
                let source = source_or_default(source);
                cx.cached_shader(ShaderKey::Source(source), inputs, || {
                    let interface = ShaderInterface::load(source)
                        .map_err(|details| shader_error(self.id, format!("shader: {details}")))?;
                    record_parts(self.id, interface.into(), source, inputs, max_uniform_size)
                })
            }
        }
    }

    /// The camera of the `camera` scene as the prelude holds it, for an output `size`.
    #[cfg_attr(not(feature = "3d"), allow(unused_variables))]
    fn camera_globals(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
        size: lumen_gpu::Size,
    ) -> crate::Result<CameraGlobals> {
        #[cfg(feature = "3d")]
        if let Some(scene) = self.camera {
            let camera = crate::node::scene::collect::find_camera::<Self>(cx, self.id, scene.node)?
                .unwrap_or_default();
            let aspect = size.width as f32 / size.height as f32;
            return Ok(CameraGlobals {
                view: camera.view().to_cols_array_2d(),
                projection: camera.projection_matrix(aspect).to_cols_array_2d(),
                position: camera.position().into(),
            });
        }
        Ok(CameraGlobals::default())
    }
}

/// What the prelude holds of a camera.
struct CameraGlobals {
    view: [[f32; 4]; 4],
    projection: [[f32; 4]; 4],
    position: [f32; 3],
}

impl Default for CameraGlobals {
    fn default() -> Self {
        Self {
            view: IDENTITY,
            projection: IDENTITY,
            position: [0.0; 3],
        }
    }
}

impl crate::gpu::frame_graph::RecordNode for WgslShader {
    /// A source that an expression picks builds when a frame first picks it.
    fn programs(&self, programs: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        let inputs = self.sources.len().max(1);
        programs.compute(&SANITISE)?;
        let (Deferred::Value(_), Some(shared)) = (&self.params.shader, &self.shared) else {
            return Ok(());
        };
        let max_uniform_size = programs.limits().max_uniform_buffer_binding_size;
        let key = ShaderKey::Shared(shared.id, &shared.source);
        programs.dynamic(self.id, &self.label(), key, inputs, || {
            let interface = shared.interface.clone();
            record_parts(self.id, interface, &shared.source, inputs, max_uniform_size)
        })?;
        Ok(())
    }

    fn record(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
    ) -> crate::Result<crate::gpu::frame_graph::Raster> {
        use lumen_gpu::Res;

        let picked = self.pick(cx)?;
        // A literal is borrowed; evaluating an expression reports that `uniforms` can't be one.
        let evaluated;
        let uniform_values = match &self.params.uniforms {
            Deferred::Value(uniforms) => uniforms,
            uniforms => {
                evaluated = DelegateEvalContext {
                    node_id: self.id,
                    expr: &cx.expr(),
                    pixel_scale: cx.pixel_scale(),
                }
                .eval_field("uniforms", uniforms)?;
                &evaluated
            }
        };
        let inputs = self
            .sources
            .iter()
            .map(|&source| cx.input_full(source))
            .collect::<crate::Result<Vec<_>>>()?;
        let (size, domain) = match inputs.first() {
            Some(first) => (first.domain.storage_size, first.domain),
            None => {
                let size = cx.canvas_size();
                (size, lumen_gpu::TextureDomain::full_frame(size))
            }
        };
        let textures: Vec<_> = if inputs.is_empty() {
            vec![cx.transparent(size).tex]
        } else {
            inputs.iter().map(|input| input.tex).collect()
        };
        let shader = self.cached_shader(cx, &picked, textures.len())?;
        let interface = shader
            .interface
            .downcast_ref::<ShaderInterface>()
            .expect("shader interface");
        let camera = self.camera_globals(cx, size)?;
        let (uniforms, globals) = {
            let expr = cx.expr();
            (
                interface.uniform_bytes(
                    self.id,
                    uniform_values,
                    &expr,
                    cx.composition().blend_space(),
                )?,
                LumenGlobals {
                    view: camera.view,
                    projection: camera.projection,
                    camera_position: camera.position,
                    time: expr.time_seconds() as f32,
                    resolution: [size.width as f32, size.height as f32],
                    frame: expr.frame as u32,
                    render_scale: cx.pixel_scale() as f32,
                },
            )
        };
        // A shader need not write every pixel, and what it leaves must not be another node's.
        let tex = cx.cleared_storage_target(size);
        let program = cx.dynamic_program(self.id, &self.label(), &shader)?;
        let uniform = cx.rec.uniform_bytes(&uniforms);
        let globals = cx.rec.uniform(&globals);
        let sampler = cx.sampler(4, || lumen_gpu::wgpu::SamplerDescriptor {
            address_mode_u: lumen_gpu::wgpu::AddressMode::ClampToEdge,
            address_mode_v: lumen_gpu::wgpu::AddressMode::ClampToEdge,
            address_mode_w: lumen_gpu::wgpu::AddressMode::ClampToEdge,
            mag_filter: lumen_gpu::wgpu::FilterMode::Linear,
            min_filter: lumen_gpu::wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let mut bindings = vec![
            (1, uniform),
            (OUTPUT_BINDING, Res::Tex(tex)),
            (3, globals),
            (4, Res::Sampler(sampler)),
        ];
        for (index, &tex) in textures.iter().enumerate() {
            bindings.push((input_binding(index), Res::Tex(tex)));
        }
        cx.dispatch(program, &bindings, dispatch_for(size));
        let sanitise = cx.program(&SANITISE)?;
        let sanitised = cx.storage_target(size);
        cx.dispatch(
            sanitise,
            &[(0, Res::Tex(tex)), (1, Res::Tex(sanitised))],
            dispatch_for(size),
        );
        Ok(crate::gpu::frame_graph::Raster {
            tex: sanitised,
            domain,
            bounds: None,
            reduced: None,
        })
    }

    // Shaders see the built-in time.
    fn staticness(&self, _: bool) -> Staticness {
        Staticness::Never
    }

    fn unwired_input_param_errors(&self) -> Vec<(&'static str, String)> {
        if self.sources.len() <= MAX_INPUTS {
            return Vec::new();
        }
        vec![(
            "shader",
            format!(
                "has {} `source` inputs; WebGPU allows at most {MAX_INPUTS}",
                self.sources.len()
            ),
        )]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn context() -> ExpressionContext<'static> {
        ExpressionContext {
            frame: 0.0,
            fps: 30.0,
            width: 1,
            height: 1,
            graph: None,
            media: None,
            assets: None,
            metadata: None,
            glyph: None,
            instance: None,
            props: None,
            held: None,
        }
    }

    const SHADER: &str = "
        struct Params {
            amount: f32,   // offset 0
            tint: vec3<f32>, /* offset 16 */
            count: u32,    // offset 28
            offset: vec2f, // offset 32
        }
        @group(0) @binding(1) var<uniform> params: Params;
    ";

    #[test]
    fn uniform_struct_follows_wgsl_layout() {
        let interface = ShaderInterface::parse(SHADER).unwrap();
        let offsets: Vec<_> = interface
            .fields
            .iter()
            .map(|field| (field.name.as_str(), field.offset))
            .collect();
        assert_eq!(
            offsets,
            [("amount", 0), ("tint", 16), ("count", 28), ("offset", 32)]
        );
        assert_eq!(interface.uniform_size, 48);
        assert!(!interface.declares_input0 && !interface.declares_output);
    }

    #[test]
    fn uniform_arrays_have_a_16_byte_stride() {
        let interface = ShaderInterface::parse(
            "struct P { amount: f32, points: array<vec3<f32>, 3>, offset: vec2<f32> }
             @group(0) @binding(1) var<uniform> p: P;",
        )
        .unwrap();
        let offsets: Vec<_> = interface
            .fields
            .iter()
            .map(|field| (field.name.as_str(), field.offset))
            .collect();
        assert_eq!(offsets, [("amount", 0), ("points", 16), ("offset", 64)]);
        assert_eq!(interface.uniform_size, 80);

        let bytes = interface
            .uniform_bytes(
                NodeId::new(1),
                &uniforms(json!({ "points": [[1, 2, 3], "=vec3(4, 5, 6)"] })),
                &context(),
                BlendSpace::Linear,
            )
            .unwrap();
        let floats: &[f32] = bytemuck::cast_slice(&bytes);
        assert_eq!(&floats[4..12], [1.0, 2.0, 3.0, 0.0, 4.0, 5.0, 6.0, 0.0]);
        assert_eq!(&floats[12..16], [0.0; 4], "elements left out are zero");

        for (value, expected) in [
            (
                json!({ "points": [[1, 2, 3], [1, 2, 3], [1, 2, 3], [1, 2, 3]] }),
                "array<vec3<f32>, 3> takes at most 3 elements, got 4",
            ),
            (
                json!({ "points": [[1, 2, 3], [1, 2]] }),
                "uniforms.points[1]: vec3<f32> needs 3 components, got 2",
            ),
            (
                json!({ "points": [1, 2, 3] }),
                "uniforms.points[0]: vec3<f32> needs 3 components, got 1",
            ),
            (json!({ "points": 1 }), "takes a list of at most 3 elements"),
        ] {
            let error = interface
                .uniform_bytes(
                    NodeId::new(1),
                    &uniforms(value.clone()),
                    &context(),
                    BlendSpace::Linear,
                )
                .unwrap_err()
                .to_string();
            assert!(error.contains(expected), "{value}: {error}");
        }
    }

    #[test]
    fn uniform_arrays_need_vec3_or_vec4_elements() {
        for (ty, expected) in [
            ("array<f32, 4>", "pack scalars into vec4"),
            ("array<vec2<f32>, 4>", "pack scalars into vec4"),
            ("array<array<vec4<f32>, 2>, 2>", "unsupported type"),
            ("array<vec4<f32>, 0>", "integer literal of 1 or more"),
            ("array<vec4<f32>>", "unsupported type"),
        ] {
            let error = ShaderInterface::parse(&format!(
                "struct P {{ a: {ty} }} @group(0) @binding(1) var<uniform> p: P;"
            ))
            .unwrap_err();
            assert!(error.contains(expected), "{ty}: {error}");
        }
    }

    #[test]
    fn uniform_size_is_checked_against_the_device_limit() {
        let interface = ShaderInterface::parse(SHADER).unwrap();
        assert!(interface.check_uniform_size(48).is_ok());
        let error = interface.check_uniform_size(32).unwrap_err();
        assert!(error.contains("`Params` is 48 bytes; uniform buffers are limited to 32 bytes"));
    }

    #[test]
    fn declarations_parse_with_any_whitespace() {
        let interface = ShaderInterface::parse(
            "struct  Params{ tint :vec3 < f32 > ,alpha : f32 }\n\
             @ group( 0 ) @binding( 1u ) var< uniform > params : Params ;",
        )
        .unwrap();
        let offsets: Vec<_> = interface
            .fields
            .iter()
            .map(|field| (field.name.as_str(), field.offset))
            .collect();
        assert_eq!(offsets, [("tint", 0), ("alpha", 12)]);
        assert_eq!(interface.uniform_size, 16);
        let bytes = interface
            .uniform_bytes(
                NodeId::new(1),
                &uniforms(json!({ "tint": [0.5, 0.25, 1], "alpha": 1 })),
                &context(),
                BlendSpace::Linear,
            )
            .unwrap();
        assert_eq!(
            bytemuck::cast_slice::<u8, f32>(&bytes),
            [0.5, 0.25, 1.0, 1.0]
        );
    }

    fn uniforms(value: serde_json::Value) -> ShaderUniforms {
        ShaderUniforms::from_json_value(&value, "uniforms").unwrap()
    }

    #[test]
    fn uniform_values_are_strict() {
        let node_id = NodeId::new(7);
        let ctx = context();
        let interface = ShaderInterface::parse(SHADER).unwrap();
        let bytes = interface
            .uniform_bytes(
                node_id,
                &uniforms(json!({ "tint": "#ff0033", "count": 3, "offset": ["=1 + 1", 0.5] })),
                &ctx,
                BlendSpace::Linear,
            )
            .unwrap();
        let floats: &[f32] = bytemuck::cast_slice(&bytes);
        assert_eq!(floats[0], 0.0, "unset fields stay zero");
        let blue = crate::gpu::color::srgb_to_linear(0.2);
        assert_eq!(&floats[4..7], &[1.0, 0.0, blue]);
        assert_eq!(floats[8..10], [2.0, 0.5]);
        assert_eq!(bytemuck::cast_slice::<u8, u32>(&bytes)[7], 3);
        let bytes = interface
            .uniform_bytes(
                node_id,
                &uniforms(json!({ "amount": "=frame + 0.5", "offset": "=vec2(3, 4)" })),
                &ctx,
                BlendSpace::Linear,
            )
            .unwrap();
        let floats: &[f32] = bytemuck::cast_slice(&bytes);
        assert_eq!((floats[0], &floats[8..10]), (0.5, &[3.0, 4.0][..]));
        let bytes = interface
            .uniform_bytes(
                node_id,
                &uniforms(json!({ "tint": "=rgb(255, 0, 51)" })),
                &ctx,
                BlendSpace::Linear,
            )
            .unwrap();
        let floats: &[f32] = bytemuck::cast_slice(&bytes);
        assert_eq!(&floats[4..7], &[1.0, 0.0, blue]);
        let bytes = interface
            .uniform_bytes(
                node_id,
                &uniforms(json!({ "tint": "=vec3(0.5, 0.25, 2)" })),
                &ctx,
                BlendSpace::Linear,
            )
            .unwrap();
        let floats: &[f32] = bytemuck::cast_slice(&bytes);
        assert_eq!(&floats[4..7], &[0.5, 0.25, 2.0]);
        // A number a rounding error off a whole one fills an integer field with that whole one.
        let bytes_for = |value| {
            interface
                .uniform_bytes(
                    node_id,
                    &uniforms(json!({ "count": value })),
                    &ctx,
                    BlendSpace::Linear,
                )
                .unwrap()
        };
        assert_eq!(
            bytes_for(json!("=3 - 0.0000000000000004")),
            bytes_for(json!(3))
        );
        assert_eq!(
            bytes_for(json!("=3 + 0.0000000000000004")),
            bytes_for(json!(3))
        );

        for (value, expected) in [
            (
                json!({ "tint": [1, 0] }),
                "uniforms.tint: vec3<f32> needs 3 components, got 2",
            ),
            (json!({ "tint": "=frame" }), "needs 3 components, got 1"),
            (
                json!({ "offset": 1 }),
                "vec2<f32> needs 2 components, got 1",
            ),
            (json!({ "amount": 1e39 }), "uniforms.amount: 1"),
            (json!({ "amount": "=pow(10, 40)" }), "not a valid f32"),
            (json!({ "amount": "=pow(-1, 0.5)" }), "uniforms.amount"),
            (
                json!({ "amount": "='abc'" }),
                "uniforms.amount: expression returned a string, expected a number",
            ),
            (
                json!({ "offset": ["=vec2(1, 2)", 0] }),
                "uniforms.offset: expression returned a vec2",
            ),
            (
                json!({ "count": 1.5 }),
                "uniforms.count: 1.5 is not a valid u32 component",
            ),
            (
                json!({ "count": -1 }),
                "uniforms.count: -1 is not a valid u32",
            ),
            (
                json!({ "amount": "#ff0000" }),
                "uniforms.amount: colours need a vec3<f32> or vec4<f32> field, not f32",
            ),
            (
                json!({ "tint": "#ff000080" }),
                "uniforms.tint: vec3<f32> colours take `#rrggbb`, without alpha",
            ),
            (
                json!({ "tint": "=rgba(255, 0, 0, 128)" }),
                "uniforms.tint: vec3<f32> colours must be opaque",
            ),
            (
                json!({ "amount": "=rgb(255, 0, 0)" }),
                "uniforms.amount: colours need a vec3<f32> or vec4<f32> field, not f32",
            ),
            (
                json!({ "missing": 1 }),
                "uniforms.missing: `Params` has no such field; it declares: amount, tint, count, \
                 offset",
            ),
        ] {
            let error = interface
                .uniform_bytes(node_id, &uniforms(value.clone()), &ctx, BlendSpace::Linear)
                .unwrap_err()
                .to_string();
            assert!(error.contains(expected), "{value}: {error}");
        }

        let error = ShaderInterface::parse("")
            .unwrap()
            .uniform_bytes(
                node_id,
                &uniforms(json!({ "amount": 1 })),
                &ctx,
                BlendSpace::Linear,
            )
            .unwrap_err()
            .to_string();
        assert!(error.contains("declares no `var<uniform>`"), "{error}");
    }

    #[test]
    fn shader_interface_rejects_unsupported_declarations() {
        for (shader, expected) in [
            (
                "struct P { m: mat4x4<f32> } @group(0) @binding(1) var<uniform> p: P;",
                "unsupported type `mat4x4<f32>`",
            ),
            (
                "struct P { @align(16) a: f32 } @group(0) @binding(1) var<uniform> p: P;",
                "attributes are not supported",
            ),
            ("@group(0) @binding(5) var t: texture_2d<f32>;", "reserved"),
            ("@group(1) @binding(0) var t: texture_2d<f32>;", "@group(0)"),
            (
                "@group(0) @binding(1) var<uniform> p: Missing;",
                "`Missing`",
            ),
            (
                "@group(0) @binding(2) var out: texture_storage_2d<rgba8unorm, write>;",
                "declare `texture_storage_2d<rgba16float, write>`",
            ),
            (
                "@compute @workgroup_size(16) fn cs_main() {}",
                "must be `@workgroup_size(8, 8, 1)`",
            ),
            (
                "@compute @workgroup_size(8, 8) @workgroup_size(8, 4, 2) fn cs_main() {}",
                "@workgroup_size(8,4,2)",
            ),
        ] {
            let error = ShaderInterface::parse(shader).unwrap_err();
            assert!(error.contains(expected), "{shader}: {error}");
        }
        // Shaders may declare their own input and output; commented-out bindings are ignored.
        let interface = ShaderInterface::parse(
            "@group(0) @binding(0) var input_tex: texture_2d<f32>;
             // @group(0) @binding(9) var nope: sampler;
             @group(0) @binding(2) var output_tex: texture_storage_2d<rgba16float, write>;",
        )
        .unwrap();
        assert!(interface.declares_input0 && interface.declares_output);
        for separator in [" ", "// entry\r", "/* entry */", "\u{2028}", "\u{200E}"] {
            let shader = format!("@compute @workgroup_size(8, 8) fn{separator}cs_main() {{}}");
            assert!(ShaderInterface::load(&shader).is_ok(), "{shader:?}");
        }
        for (shader, expected) in [
            (
                "@compute @workgroup_size(8, 8) fn main() {}",
                "must be named `cs_main`, not `main`",
            ),
            ("// fn cs_main() {}", "has no entry point"),
        ] {
            let error = ShaderInterface::load(shader).unwrap_err();
            assert!(error.contains(expected), "{shader}: {error}");
        }
    }
}
