//! Records `render_3d`: the scene's shadow maps, depth-tested draws of its objects into a
//! supersampled float target, and into targets beside it for their mattes when those are read,
//! the environment map behind them if it shows, then resolves into the node's rasters. Depth,
//! normal, light and albedo output draw the objects once at the output's size, straight into the
//! raster, but for depth, which stores what it drew over opaque white.

use bytemuck::{Pod, Zeroable};
use lumen_3d::{
    Blending, Bounds, Camera, DrawKey, Draws, Filter, LightKind, Lighting, MAP_SLOTS,
    MAX_PROJECTORS, Map, MapUv, Object, Projection, Projector, Row, Sampler, ShadowAtlas, Wrap,
};
use lumen_gpu::{
    DEPTH_FORMAT, DepthTest, LayoutEntry, LayoutKind, RenderTargetSpec, Res, Size, TargetLoad,
    TexRef, TextureDomain, wgpu,
};

use super::collect::{Collected, CopySource, GpuMesh, linear_color};
use super::{Light3d, Render3d, Render3dOutput, Render3dOutputDelegate};
use crate::error::{LumenError, RenderError};
use crate::gpu::frame_graph::{
    ComputeProgram, FrameCx, Programs, Raster, RecordNode, RenderProgram,
};
use crate::node::OutputPort;
use crate::node::{Deferred, DelegateEvalContext, DelegateEvaluable, required_input};
use std::borrow::Cow;

pub(crate) const SHADER: &str = concat!(
    include_str!("../../gpu/shaders/color.wgsl"),
    include_str!("scene.wgsl")
);
const RESOLVE_SHADER: &str = concat!(
    include_str!("../../gpu/shaders/color.wgsl"),
    include_str!("resolve.wgsl")
);
const DEPTH_SHADER: &str = include_str!("depth.wgsl");
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// What the views through the lens are summed in, so that adding many loses no precision.
const SUM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
/// The most views `render_3d` draws through a lens.
const MAX_DOF_SAMPLES: u32 = 64;

const VERTEX_FRAGMENT: wgpu::ShaderStages =
    wgpu::ShaderStages::VERTEX.union(wgpu::ShaderStages::FRAGMENT);
const LAYOUT: &[LayoutEntry] = &[
    LayoutEntry::staged(0, VERTEX_FRAGMENT, LayoutKind::Uniform),
    LayoutEntry::staged(1, VERTEX_FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(2, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(3, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(4, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(5, wgpu::ShaderStages::VERTEX, LayoutKind::Uniform),
    LayoutEntry::staged(6, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(7, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(8, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(9, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(10, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(11, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(12, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(13, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(14, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(15, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(16, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(17, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(18, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(19, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(20, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(21, wgpu::ShaderStages::FRAGMENT, LayoutKind::DepthTexture),
    LayoutEntry::staged(
        22,
        wgpu::ShaderStages::FRAGMENT,
        LayoutKind::ComparisonSampler,
    ),
    LayoutEntry::staged(23, wgpu::ShaderStages::FRAGMENT, LayoutKind::Uniform),
    LayoutEntry::staged(24, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(26, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(27, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(28, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(29, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(30, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(31, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(32, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(33, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(34, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(35, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
];
/// What drawing depth or normals binds: the vertices, what colours the surfaces, and the normal map.
const DATA_LAYOUT: &[LayoutEntry] = &[
    LayoutEntry::staged(0, VERTEX_FRAGMENT, LayoutKind::Uniform),
    LayoutEntry::staged(1, VERTEX_FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(2, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(3, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(5, wgpu::ShaderStages::VERTEX, LayoutKind::Uniform),
    LayoutEntry::staged(6, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(7, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(8, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(9, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(10, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(12, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(15, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(17, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(28, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(29, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(30, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(31, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
];
/// What drawing depth or normals of masked and blended surfaces binds: what opaque ones do, and the
/// shadow views that hide what projectors can't see.
const CUTOUT_DATA_LAYOUT: &[LayoutEntry] = &[
    LayoutEntry::staged(0, VERTEX_FRAGMENT, LayoutKind::Uniform),
    LayoutEntry::staged(1, VERTEX_FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(2, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(3, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(5, wgpu::ShaderStages::VERTEX, LayoutKind::Uniform),
    LayoutEntry::staged(6, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(7, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(8, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(9, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(10, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(12, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(15, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(17, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(20, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(21, wgpu::ShaderStages::FRAGMENT, LayoutKind::DepthTexture),
    LayoutEntry::staged(
        22,
        wgpu::ShaderStages::FRAGMENT,
        LayoutKind::ComparisonSampler,
    ),
    LayoutEntry::staged(28, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(29, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(30, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(31, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
];
/// What drawing light or albedo binds: what drawing the lit scene does, but for the environment.
const SHADED_DATA_LAYOUT: &[LayoutEntry] = &[
    LayoutEntry::staged(0, VERTEX_FRAGMENT, LayoutKind::Uniform),
    LayoutEntry::staged(1, VERTEX_FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(2, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(3, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(4, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(5, wgpu::ShaderStages::VERTEX, LayoutKind::Uniform),
    LayoutEntry::staged(6, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(7, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(8, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(9, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(10, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(11, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(12, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(13, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(14, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(15, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(16, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(17, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(18, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(19, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(20, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(21, wgpu::ShaderStages::FRAGMENT, LayoutKind::DepthTexture),
    LayoutEntry::staged(
        22,
        wgpu::ShaderStages::FRAGMENT,
        LayoutKind::ComparisonSampler,
    ),
    LayoutEntry::staged(28, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(29, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(30, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(31, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
];
/// What resolving the mattes binds: the first matte target, the params, the output and the second
/// target.
const MATTE_LAYOUT: &[LayoutEntry] = &[
    LayoutEntry::compute(0, LayoutKind::Texture),
    LayoutEntry::compute(1, LayoutKind::Uniform),
    LayoutEntry::compute(
        2,
        LayoutKind::StorageTexture(crate::gpu::WORKING_COLOR_FORMAT),
    ),
    LayoutEntry::compute(3, LayoutKind::Texture),
];
/// What adding a view through the lens to the sums binds: the view's colour or first matte target,
/// the params, its second matte target, the sum before it and the sum written.
const LENS_ADD_LAYOUT: &[LayoutEntry] = &[
    LayoutEntry::compute(0, LayoutKind::Texture),
    LayoutEntry::compute(1, LayoutKind::Uniform),
    LayoutEntry::compute(3, LayoutKind::Texture),
    LayoutEntry::compute(4, LayoutKind::UnfilterableTexture),
    LayoutEntry::compute(5, LayoutKind::StorageTexture(SUM_FORMAT)),
];
/// What adding the last view binds: the add's bindings, but for the output in place of the sum
/// written.
const LENS_LAST_LAYOUT: &[LayoutEntry] = &[
    LayoutEntry::compute(0, LayoutKind::Texture),
    LayoutEntry::compute(1, LayoutKind::Uniform),
    LayoutEntry::compute(
        2,
        LayoutKind::StorageTexture(crate::gpu::WORKING_COLOR_FORMAT),
    ),
    LayoutEntry::compute(3, LayoutKind::Texture),
    LayoutEntry::compute(4, LayoutKind::UnfilterableTexture),
];
/// What drawing the environment behind the scene binds.
const BACKGROUND_LAYOUT: &[LayoutEntry] = &[
    LayoutEntry::staged(0, wgpu::ShaderStages::FRAGMENT, LayoutKind::Uniform),
    LayoutEntry::staged(23, wgpu::ShaderStages::FRAGMENT, LayoutKind::Uniform),
    LayoutEntry::staged(24, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(25, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(26, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
];
/// What drawing into the shadow atlas binds: the vertices, what cuts out masked and blended
/// surfaces, and the views.
const SHADOW_LAYOUT: &[LayoutEntry] = &[
    LayoutEntry::staged(1, VERTEX_FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(2, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(3, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(5, wgpu::ShaderStages::VERTEX, LayoutKind::Uniform),
    LayoutEntry::staged(6, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(7, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(8, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(9, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(10, wgpu::ShaderStages::FRAGMENT, LayoutKind::Texture),
    LayoutEntry::staged(15, wgpu::ShaderStages::FRAGMENT, LayoutKind::Sampler),
    LayoutEntry::staged(20, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(28, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(29, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
    LayoutEntry::staged(30, wgpu::ShaderStages::VERTEX, LayoutKind::Storage),
    LayoutEntry::staged(31, wgpu::ShaderStages::FRAGMENT, LayoutKind::Storage),
];

const SCENE_3D: RenderProgram = RenderProgram {
    label: "scene-3d",
    shader: SHADER,
    vertex: "vs_main",
    fragment: "fs_main",
    layout: LAYOUT,
};
const SCENE_3D_MASKED: RenderProgram = RenderProgram {
    label: "scene-3d-masked",
    fragment: "fs_masked",
    ..SCENE_3D
};
/// The lit scene with up to three mattes in a second target, and with four in a third as well.
const SCENE_3D_MATTE: RenderProgram = RenderProgram {
    label: "scene-3d-matte",
    fragment: "fs_matte",
    ..SCENE_3D
};
const SCENE_3D_MATTES: RenderProgram = RenderProgram {
    label: "scene-3d-mattes",
    fragment: "fs_mattes",
    ..SCENE_3D
};
const SCENE_3D_MASKED_MATTE: RenderProgram = RenderProgram {
    label: "scene-3d-masked-matte",
    fragment: "fs_masked_matte",
    ..SCENE_3D
};
const SCENE_3D_MASKED_MATTES: RenderProgram = RenderProgram {
    label: "scene-3d-masked-mattes",
    fragment: "fs_masked_mattes",
    ..SCENE_3D
};
/// The lit programs above for surfaces with a sheen, which only they pay for.
const SCENE_3D_SHEEN: RenderProgram = RenderProgram {
    label: "scene-3d-sheen",
    fragment: "fs_sheen",
    ..SCENE_3D
};
const SCENE_3D_MASKED_SHEEN: RenderProgram = RenderProgram {
    label: "scene-3d-masked-sheen",
    fragment: "fs_masked_sheen",
    ..SCENE_3D
};
const SCENE_3D_MATTE_SHEEN: RenderProgram = RenderProgram {
    label: "scene-3d-matte-sheen",
    fragment: "fs_matte_sheen",
    ..SCENE_3D
};
const SCENE_3D_MATTES_SHEEN: RenderProgram = RenderProgram {
    label: "scene-3d-mattes-sheen",
    fragment: "fs_mattes_sheen",
    ..SCENE_3D
};
const SCENE_3D_MASKED_MATTE_SHEEN: RenderProgram = RenderProgram {
    label: "scene-3d-masked-matte-sheen",
    fragment: "fs_masked_matte_sheen",
    ..SCENE_3D
};
const SCENE_3D_MASKED_MATTES_SHEEN: RenderProgram = RenderProgram {
    label: "scene-3d-masked-mattes-sheen",
    fragment: "fs_masked_mattes_sheen",
    ..SCENE_3D
};
const SCENE_3D_SHADOW: RenderProgram = RenderProgram {
    label: "scene-3d-shadow",
    shader: SHADER,
    vertex: "vs_shadow",
    fragment: "fs_shadow",
    layout: SHADOW_LAYOUT,
};
const SCENE_3D_BACKGROUND: RenderProgram = RenderProgram {
    label: "scene-3d-background",
    shader: SHADER,
    vertex: "vs_background",
    fragment: "fs_background",
    layout: BACKGROUND_LAYOUT,
};
const SCENE_3D_DEPTH: RenderProgram = RenderProgram {
    label: "scene-3d-depth",
    shader: SHADER,
    vertex: "vs_main",
    fragment: "fs_depth",
    layout: DATA_LAYOUT,
};
const SCENE_3D_NORMAL: RenderProgram = RenderProgram {
    label: "scene-3d-normal",
    shader: SHADER,
    vertex: "vs_main",
    fragment: "fs_normal",
    layout: DATA_LAYOUT,
};
const SCENE_3D_LIGHT: RenderProgram = RenderProgram {
    label: "scene-3d-light",
    shader: SHADER,
    vertex: "vs_main",
    fragment: "fs_light",
    layout: SHADED_DATA_LAYOUT,
};
const SCENE_3D_ALBEDO: RenderProgram = RenderProgram {
    label: "scene-3d-albedo",
    fragment: "fs_albedo",
    ..SCENE_3D_LIGHT
};
/// The data programs above for masked and blended surfaces, which only they pay for.
const SCENE_3D_DEPTH_CUTOUT: RenderProgram = RenderProgram {
    label: "scene-3d-depth-cutout",
    fragment: "fs_depth_cutout",
    layout: CUTOUT_DATA_LAYOUT,
    ..SCENE_3D_DEPTH
};
const SCENE_3D_NORMAL_CUTOUT: RenderProgram = RenderProgram {
    label: "scene-3d-normal-cutout",
    fragment: "fs_normal_cutout",
    layout: CUTOUT_DATA_LAYOUT,
    ..SCENE_3D_NORMAL
};
const SCENE_3D_LIGHT_CUTOUT: RenderProgram = RenderProgram {
    label: "scene-3d-light-cutout",
    fragment: "fs_light_cutout",
    ..SCENE_3D_LIGHT
};
const SCENE_3D_ALBEDO_CUTOUT: RenderProgram = RenderProgram {
    label: "scene-3d-albedo-cutout",
    fragment: "fs_albedo_cutout",
    ..SCENE_3D_ALBEDO
};
const SCENE_3D_DEPTH_STORE: ComputeProgram =
    ComputeProgram::spatial("scene-3d-depth-store", DEPTH_SHADER);
const SCENE_3D_RESOLVE: ComputeProgram = ComputeProgram {
    entry: "cs_color",
    ..ComputeProgram::spatial("scene-3d-resolve", RESOLVE_SHADER)
};
const SCENE_3D_MATTE_RESOLVE: ComputeProgram = ComputeProgram {
    label: "scene-3d-matte-resolve",
    shader: RESOLVE_SHADER,
    entry: "cs_matte",
    layout: MATTE_LAYOUT,
};
/// Adding a view through the lens to the sums, and adding the last into the output, for colour and
/// for mattes.
const LENS_COLOR: [ComputeProgram; 2] = [
    ComputeProgram {
        label: "scene-3d-lens-color-add",
        shader: RESOLVE_SHADER,
        entry: "cs_color_add",
        layout: LENS_ADD_LAYOUT,
    },
    ComputeProgram {
        label: "scene-3d-lens-color-last",
        shader: RESOLVE_SHADER,
        entry: "cs_color_last",
        layout: LENS_LAST_LAYOUT,
    },
];
const LENS_MATTE: [ComputeProgram; 2] = [
    ComputeProgram {
        label: "scene-3d-lens-matte-add",
        entry: "cs_matte_add",
        ..LENS_COLOR[0]
    },
    ComputeProgram {
        label: "scene-3d-lens-matte-last",
        entry: "cs_matte_last",
        ..LENS_COLOR[1]
    },
];

const CLAMP_SAMPLER: u64 = 0x3d00_0001;
const NEAREST_SAMPLER: u64 = 0x3d00_0006;
const SHADOW_SAMPLER: u64 = 0x3d00_0002;
const ENVIRONMENT_SAMPLER: u64 = 0x3d00_0003;
/// Map samplers' keys are this with their settings in the low byte.
const MAP_SAMPLERS: u64 = 0x3d01_0000;

pub(crate) const FLAG_UNLIT: u32 = 1;
pub(crate) const FLAG_BLEND: u32 = 2;
pub(crate) const FLAG_MIRRORED: u32 = 4;
/// The bound texture is the object's raster.
pub(crate) const FLAG_RASTER: u32 = 8;
pub(crate) const FLAG_MASK: u32 = 16;
pub(crate) const FLAG_SKINNED: u32 = 32;
pub(crate) const FLAG_FLAT_NORMALS: u32 = 64;
pub(crate) const FLAG_BASE_COLOR_MAP: u32 = 128;
pub(crate) const FLAG_METALLIC_ROUGHNESS_MAP: u32 = 256;
pub(crate) const FLAG_NORMAL_MAP: u32 = 512;
pub(crate) const FLAG_EMISSIVE_MAP: u32 = 1024;
pub(crate) const FLAG_OCCLUSION_MAP: u32 = 2048;
pub(crate) const FLAG_RECEIVE_SHADOWS: u32 = 4096;
pub(crate) const FLAG_SHADOW_CATCHER: u32 = 8192;
pub(crate) const FLAG_VERTEX_COLORS: u32 = 16384;
/// The object's maps read through its rows of the map coordinates table.
pub(crate) const FLAG_MAP_UVS: u32 = 32768;
/// The object draws only its `part` of the textured quad.
pub(crate) const FLAG_PART: u32 = 65536;
/// The object's raster is projected from its row of the projector table.
pub(crate) const FLAG_PROJECTED: u32 = 131072;
pub(crate) const FLAG_SHEEN_COLOR_MAP: u32 = 262144;
pub(crate) const FLAG_SHEEN_ROUGHNESS_MAP: u32 = 524288;
/// The object is drawn with the textured quad.
pub(crate) const FLAG_QUAD: u32 = 1048576;
pub(crate) const LIGHT_DIRECTIONAL: u32 = 0;
pub(crate) const LIGHT_POINT: u32 = 1;
pub(crate) const LIGHT_SPOT: u32 = 2;

/// Keep in sync with `Globals` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "Globals", source = SHADER)]
pub(crate) struct GpuGlobals {
    pub(crate) view_proj: [[f32; 4]; 4],
    pub(crate) camera_position: [f32; 3],
    pub(crate) light_count: u32,
    pub(crate) camera_back: [f32; 3],
    pub(crate) orthographic: u32,
    pub(crate) ambient: [f32; 3],
    pub(crate) environment: f32,
    pub(crate) fog_color: [f32; 3],
    pub(crate) fog_density: f32,
    pub(crate) tone_mapping: u32,
    pub(crate) exposure: f32,
    pub(crate) supersample: u32,
    pub(crate) color_supersample: u32,
    pub(crate) camera_right: [f32; 3],
    pub(crate) depth_near: f32,
    pub(crate) camera_up: [f32; 3],
    pub(crate) depth_far: f32,
}

/// Keep in sync with `Environment` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "Environment", source = SHADER)]
pub(crate) struct GpuEnvironment {
    pub(crate) irradiance: [[f32; 4]; 9],
    pub(crate) clip_to_world: [[f32; 4]; 4],
    pub(crate) turn: [f32; 2],
    pub(crate) roughest: f32,
    pub(crate) background_blur: f32,
    pub(crate) map: u32,
    _pad: [u32; 3],
}

/// Keep in sync with `Light` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "Light", source = SHADER)]
pub(crate) struct GpuLight {
    pub(crate) position: [f32; 3],
    pub(crate) kind: u32,
    pub(crate) direction: [f32; 3],
    pub(crate) range: f32,
    pub(crate) radiance: [f32; 3],
    pub(crate) cos_outer: f32,
    pub(crate) cos_inner: f32,
    /// The light's first view in the shadow views, or -1 for a light without shadows.
    pub(crate) shadow: i32,
    pub(crate) shadow_softness: f32,
    pub(crate) shadow_distance: f32,
}

/// Keep in sync with `ShadowView` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "ShadowView", source = SHADER)]
pub(crate) struct GpuShadowView {
    pub(crate) view_proj: [[f32; 4]; 4],
    pub(crate) depth: [f32; 4],
    /// The view's tile as fractions of the atlas: left, top, right and bottom.
    pub(crate) tile: [f32; 4],
    pub(crate) texel: f32,
    pub(crate) perspective: u32,
    _pad: [u32; 2],
}

/// One row of the object table; keep in sync with `Object` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "Object", source = SHADER)]
pub(crate) struct GpuObject {
    pub(crate) model: [[f32; 4]; 4],
    /// The columns of the normal matrix, each padded to four floats.
    pub(crate) normal: [[f32; 4]; 3],
    pub(crate) base_color: [f32; 4],
    pub(crate) emissive: [f32; 3],
    pub(crate) metallic: f32,
    pub(crate) roughness: f32,
    pub(crate) flags: u32,
    pub(crate) first_vertex: u32,
    pub(crate) first_index: u32,
    pub(crate) first_joint: u32,
    pub(crate) alpha_cutoff: f32,
    pub(crate) normal_scale: f32,
    pub(crate) occlusion_strength: f32,
    /// Where the mesh's vertex extras start in its vertex data, in words, or `u32::MAX` for a
    /// mesh without any.
    pub(crate) extras: u32,
    /// Where the object's morph target displacements start in its mesh's vertex data, in words.
    pub(crate) first_delta: u32,
    /// The mesh vertex whose displacements come first.
    pub(crate) morph_vertex: u32,
    /// 0 for an object without morph targets.
    pub(crate) morph_targets: u32,
    pub(crate) first_weight: u32,
    /// Where the object's seven rows of the map coordinates table start.
    pub(crate) first_map_uv: u32,
    pub(crate) unlit_shadows: f32,
    /// The channel of the mattes the object's coverage goes to, or [`NO_MATTE`].
    pub(crate) matte: u32,
    /// The object's row of the projector table, with [`FLAG_PROJECTED`]; 0 otherwise.
    pub(crate) projector: u32,
    _pad: [u32; 3],
    /// [`Object::part`]'s edges, or the whole quad's.
    pub(crate) part: [f32; 4],
    /// The sheen's colour, then its roughness.
    pub(crate) sheen: [f32; 4],
}

/// One row of the projector table; keep in sync with `Projector` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "Projector", source = SHADER)]
pub(crate) struct GpuProjector {
    /// World to the projector's clip space, whose X and Y span its texture from -1 to 1.
    pub(crate) view_proj: [[f32; 4]; 4],
    pub(crate) position: [f32; 3],
    pub(crate) orthographic: u32,
    /// The projector's +Z axis in world space, back towards it.
    pub(crate) back: [f32; 3],
    /// The projector's view in the shadow views, or -1 for a projector without occlusion.
    pub(crate) shadow: i32,
}

/// One map's row of the map coordinates table; keep in sync with `MapUv` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "MapUv", source = SHADER)]
pub(crate) struct GpuMapUv {
    /// The transform's first row, then the set of texture coordinates it reads.
    pub(crate) first: [f32; 4],
    pub(crate) second: [f32; 4],
}

/// Keep in sync with `Run` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "Run", source = SHADER)]
pub(crate) struct GpuRun {
    pub(crate) first: u32,
    pub(crate) count: u32,
    pub(crate) base: u32,
    /// Where the run's copies start in the instance buffer, or [`NO_INSTANCES`] for a run of
    /// objects drawn once.
    pub(crate) first_instance: u32,
    /// What places a run's copies.
    pub(crate) parent: [[f32; 4]; 4],
    /// The shadow views each object or copy is drawn into, one draw instance each.
    pub(crate) views: u32,
    _pad: [u32; 3],
}

pub(crate) const NO_INSTANCES: u32 = u32::MAX;
pub(crate) const NO_MATTE: u32 = u32::MAX;

/// One copy's row of an instance buffer, 64 bytes; keep in sync with `Instance` in `scene.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "Instance", source = SHADER)]
pub(crate) struct GpuInstance {
    /// The rows of the copy's placement, which is affine.
    pub(crate) rows: [[f32; 4]; 3],
    /// The linear colour that multiplies the copy's base colour and emissive light; white leaves
    /// them as they are. The shader ignores its alpha.
    pub(crate) tint: [f32; 4],
}

/// The rows of `placements`' instance buffer.
fn gpu_instances(placements: &super::collect::Placements) -> Vec<GpuInstance> {
    placements
        .matrices()
        .iter()
        .enumerate()
        .map(|(index, placement)| {
            let rows = placement.transpose();
            let [r, g, b] = placements.tint(index);
            GpuInstance {
                rows: [rows.x_axis, rows.y_axis, rows.z_axis].map(Into::into),
                tint: [r, g, b, 1.0],
            }
        })
        .collect()
}

/// Keep in sync with `Params` in `resolve.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "Params", source = RESOLVE_SHADER)]
struct ResolveParams {
    supersample: u32,
    second: u32,
    first: u32,
    weight: f32,
}

impl ResolveParams {
    /// A pinhole's one view, with the `second` matte target when one is drawn.
    fn pinhole(supersample: u32, second: bool) -> Self {
        Self {
            supersample,
            second: u32::from(second),
            first: 1,
            weight: 1.0,
        }
    }
}

/// Keep in sync with `Params` in `depth.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "Params", source = DEPTH_SHADER)]
struct DepthParams {
    drawn: u32,
    _pad: [u32; 3],
}

fn spec(depth: DepthTest, cull: Option<wgpu::Face>) -> RenderTargetSpec {
    RenderTargetSpec {
        format: Some(COLOR_FORMAT),
        blend: wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        depth: Some(depth),
        cull,
        extra_targets: 0,
    }
}

/// The programs drawing the lit scene and its masked surfaces with `names` mattes, those of
/// surfaces with a sheen when `sheen` is set, and the matte targets they draw them into beside the
/// colour: one for up to three names, two for four.
fn lit_programs(
    names: usize,
    sheen: bool,
) -> (&'static RenderProgram, &'static RenderProgram, u32) {
    match (names, sheen) {
        (0, false) => (&SCENE_3D, &SCENE_3D_MASKED, 0),
        (0, true) => (&SCENE_3D_SHEEN, &SCENE_3D_MASKED_SHEEN, 0),
        (1..=3, false) => (&SCENE_3D_MATTE, &SCENE_3D_MASKED_MATTE, 1),
        (1..=3, true) => (&SCENE_3D_MATTE_SHEEN, &SCENE_3D_MASKED_MATTE_SHEEN, 1),
        (_, false) => (&SCENE_3D_MATTES, &SCENE_3D_MASKED_MATTES, 2),
        (_, true) => (&SCENE_3D_MATTES_SHEEN, &SCENE_3D_MASKED_MATTES_SHEEN, 2),
    }
}

/// The background goes under what the scene drew, showing through as much as it leaves
/// uncovered.
fn background_spec() -> RenderTargetSpec {
    let under = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    RenderTargetSpec::flat(
        COLOR_FORMAT,
        wgpu::BlendState {
            color: under,
            alpha: under,
        },
    )
}

/// The programs drawing `output`, of opaque surfaces and of cut-outs, unless it is drawn lit, as
/// colour and mattes are.
fn data_programs(output: Render3dOutput) -> Option<[&'static RenderProgram; 2]> {
    match output {
        Render3dOutput::Color | Render3dOutput::Matte => None,
        Render3dOutput::Depth => Some([&SCENE_3D_DEPTH, &SCENE_3D_DEPTH_CUTOUT]),
        Render3dOutput::Normal => Some([&SCENE_3D_NORMAL, &SCENE_3D_NORMAL_CUTOUT]),
        Render3dOutput::Light => Some([&SCENE_3D_LIGHT, &SCENE_3D_LIGHT_CUTOUT]),
        Render3dOutput::Albedo => Some([&SCENE_3D_ALBEDO, &SCENE_3D_ALBEDO_CUTOUT]),
    }
}

/// Whether `object` is a cut-out, which data output draws only where enough of it shows.
fn is_cutout(object: &Object<GpuMesh, TexRef>) -> bool {
    object.surface.blending != Blending::Opaque
}

/// The samples along each axis that the colour of a `size` output takes of a pixel: `supersample`,
/// or as many as fit in textures `max` a side.
fn color_supersample(supersample: u32, size: Size, max: u32) -> u32 {
    // The output fits, so a supersample of 1 always does.
    let side = size.width.max(size.height);
    (1..=supersample.clamp(1, 4))
        .rev()
        .find(|&samples| side.checked_mul(samples).is_some_and(|side| side <= max))
        .unwrap_or(1)
}

/// What lights `scene`: its lights, or none where an environment map lights a scene without
/// lights in place of the default ones, as `lit_by_map` says one does.
fn scene_lighting(scene: &lumen_3d::Scene<GpuMesh, TexRef>, lit_by_map: bool) -> Lighting {
    if lit_by_map && scene.lights.is_empty() {
        no_lighting()
    } else {
        Lighting::of(&scene.lights)
    }
}

fn no_lighting() -> Lighting {
    Lighting {
        direct: Vec::new(),
        ambient: lumen_3d::glam::Vec3::ZERO,
    }
}

/// Whether `object` is a cut-out whose projector hides what it can't see.
fn occluded_cutout(object: &Object<GpuMesh, TexRef>) -> bool {
    is_cutout(object)
        && object
            .surface
            .projector
            .is_some_and(|projector| projector.occlusion)
}

/// Whether drawing `scene` needs its objects' bounds in the world, which only the shadows of its
/// lights and projectors need.
fn needs_bounds(scene: &lumen_3d::Scene<GpuMesh, TexRef>) -> bool {
    scene.lights.iter().any(|light| light.shadow.is_some())
        || scene.objects.iter().any(|object| {
            object
                .surface
                .projector
                .is_some_and(|projector| projector.occlusion)
        })
}

/// Direct lights as the shaders read them, with the shadow atlas they cast into.
struct DirectLights {
    atlas: Option<ShadowAtlas>,
    /// One per light, or one unread for none, since a storage binding can't be empty.
    lights: Res,
    count: u32,
}

/// Draws that replace what is behind them, whatever the object's blending: depth and normals,
/// and shadow catchers, so the nearest of overlapping ones shows alone.
fn replace_spec(cull: Option<wgpu::Face>) -> RenderTargetSpec {
    RenderTargetSpec {
        blend: wgpu::BlendState::REPLACE,
        ..spec(DepthTest::Write, cull)
    }
}

/// The faces a run culls: none for a double-sided one, else those pointing away, which wind
/// clockwise, or counterclockwise once mirrored.
fn cull(key: &DrawKey<GpuMesh, TexRef>) -> Option<wgpu::Face> {
    match (key.double_sided, key.mirrored) {
        (true, _) => None,
        (false, false) => Some(wgpu::Face::Back),
        (false, true) => Some(wgpu::Face::Front),
    }
}

/// Programs differing only by blending need a variant apart.
const CATCHER_VARIANT: u64 = 1;

/// Opaque runs test and write depth, blended ones only test it. Single-sided runs cull the faces
/// that point away, which wind clockwise, or counterclockwise once mirrored.
const VARIANTS: [(DepthTest, Option<wgpu::Face>); 6] = [
    (DepthTest::Write, Some(wgpu::Face::Back)),
    (DepthTest::Write, Some(wgpu::Face::Front)),
    (DepthTest::Write, None),
    (DepthTest::Read, Some(wgpu::Face::Back)),
    (DepthTest::Read, Some(wgpu::Face::Front)),
    (DepthTest::Read, None),
];

/// `object`'s row of the object table, adding its maps' rows of the map coordinates table to
/// `map_uvs` when any moves its coordinates or reads the second set, and pointing at its row of
/// the projector table, which holds `projectors`. `quad` is the textured quad's mesh.
fn gpu_object(
    object: &Object<GpuMesh, TexRef>,
    row: &Row,
    map_uvs: &mut Vec<GpuMapUv>,
    projectors: &[Projector],
    quad: Option<GpuMesh>,
) -> GpuObject {
    let surface = &object.surface;
    let mut flags = 0;
    let projector = surface
        .projector
        .and_then(|projector| projectors.iter().position(|&listed| listed == projector));
    if projector.is_some() {
        flags |= FLAG_PROJECTED;
    }
    let first_map_uv = map_uvs.len() as u32;
    if surface.map_uvs != [MapUv::default(); MAP_SLOTS] {
        flags |= FLAG_MAP_UVS;
        map_uvs.extend(surface.map_uvs.iter().map(|uv| {
            let [first, second] = uv.transform;
            GpuMapUv {
                first: [first[0], first[1], first[2], f32::from(uv.set)],
                second: [second[0], second[1], second[2], 0.0],
            }
        }));
    }
    if surface.vertex_colors {
        flags |= FLAG_VERTEX_COLORS;
    }
    if surface.unlit {
        flags |= FLAG_UNLIT;
    }
    let mut alpha_cutoff = 0.0;
    match surface.blending {
        Blending::Opaque => {}
        Blending::Mask { cutoff } => {
            flags |= FLAG_MASK;
            alpha_cutoff = cutoff;
        }
        Blending::Blend => flags |= FLAG_BLEND,
    }
    if object.first_joint.is_some() {
        flags |= FLAG_SKINNED;
    }
    if surface.flat_normals {
        flags |= FLAG_FLAT_NORMALS;
    }
    let maps = &surface.maps;
    for (map, flag) in [
        (&maps.base_color, FLAG_BASE_COLOR_MAP),
        (&maps.metallic_roughness, FLAG_METALLIC_ROUGHNESS_MAP),
        (&maps.normal, FLAG_NORMAL_MAP),
        (&maps.emissive, FLAG_EMISSIVE_MAP),
        (&maps.occlusion, FLAG_OCCLUSION_MAP),
        (&maps.sheen_color, FLAG_SHEEN_COLOR_MAP),
        (&maps.sheen_roughness, FLAG_SHEEN_ROUGHNESS_MAP),
    ] {
        if map.is_some() {
            flags |= flag;
        }
    }
    if object.mirrored() {
        flags |= FLAG_MIRRORED;
    }
    if surface.receive_shadows {
        flags |= FLAG_RECEIVE_SHADOWS;
    }
    if surface.shadow_catcher {
        flags |= FLAG_SHADOW_CATCHER | FLAG_RECEIVE_SHADOWS;
    }
    if surface.texture.is_some() {
        flags |= FLAG_RASTER;
    }
    if object.part.is_some() {
        flags |= FLAG_PART;
    }
    if Some(object.mesh) == quad {
        flags |= FLAG_QUAD;
    }
    let normal = row.normal;
    GpuObject {
        model: object.world.to_cols_array_2d(),
        normal: [normal.x_axis, normal.y_axis, normal.z_axis].map(|axis| axis.extend(0.0).into()),
        base_color: surface.base_color,
        emissive: surface.emissive,
        metallic: surface.metallic,
        roughness: surface.roughness,
        flags,
        first_vertex: row.first_vertex,
        first_index: object.first_index,
        first_joint: object.first_joint.unwrap_or(0),
        alpha_cutoff,
        normal_scale: surface.normal_scale,
        occlusion_strength: surface.occlusion_strength,
        extras: object.mesh.extras.unwrap_or(u32::MAX),
        first_delta: object.morph.map_or(0, |(morph, _)| {
            object.mesh.morphs + morph.first_delta * MORPH_DELTA_WORDS
        }),
        morph_vertex: object.morph.map_or(0, |(morph, _)| morph.first_vertex),
        morph_targets: object.morph.map_or(0, |(morph, _)| morph.targets),
        first_weight: object.morph.map_or(0, |(_, weight)| weight),
        first_map_uv,
        unlit_shadows: surface.unlit_shadows,
        matte: object.matte.map_or(NO_MATTE, u32::from),
        projector: projector.unwrap_or(0) as u32,
        _pad: [0; 3],
        part: object.part.unwrap_or([0.0, 0.0, 1.0, 1.0]),
        sheen: [
            surface.sheen_color[0],
            surface.sheen_color[1],
            surface.sheen_color[2],
            surface.sheen_roughness,
        ],
    }
}

/// The distinct projectors of the objects `draws` draws, in the order they are first drawn.
fn projectors(
    objects: &[Object<GpuMesh, TexRef>],
    draws: &Draws<GpuMesh, TexRef>,
) -> Result<Vec<Projector>, String> {
    let mut projectors: Vec<Projector> = Vec::new();
    let projected = draws
        .rows
        .iter()
        .filter_map(|row| objects[row.object].surface.projector);
    for projector in projected {
        if projectors.contains(&projector) {
            continue;
        }
        if projectors.len() == MAX_PROJECTORS {
            return Err(format!(
                "the scene's materials project textures from more than {MAX_PROJECTORS} \
                 projectors"
            ));
        }
        projectors.push(projector);
    }
    Ok(projectors)
}

/// `projector`'s row of the projector table, whose occlusion reads shadow view `shadow`.
fn gpu_projector(projector: &Projector, shadow: Option<u32>) -> GpuProjector {
    let camera = &projector.camera;
    GpuProjector {
        view_proj: (camera.projection_matrix(projector.aspect) * camera.view()).to_cols_array_2d(),
        position: camera.position().into(),
        orthographic: u32::from(matches!(camera.projection, Projection::Orthographic { .. })),
        back: camera.back().into(),
        shadow: shadow.map_or(-1, |view| view as i32),
    }
}

/// The words of one [`lumen_3d::MorphDelta`].
pub(crate) const MORPH_DELTA_WORDS: u32 = (size_of::<lumen_3d::MorphDelta>() / 4) as u32;

fn sampler_key(sampler: &Sampler) -> u64 {
    let wrap = |wrap: Wrap| match wrap {
        Wrap::Repeat => 0,
        Wrap::MirroredRepeat => 1,
        Wrap::ClampToEdge => 2,
    };
    let filter = |filter: Filter| match filter {
        Filter::Nearest => 0,
        Filter::Linear => 1,
    };
    let mipmap = sampler.mipmap.map_or(0, |mipmap| 1 + filter(mipmap));
    MAP_SAMPLERS
        | wrap(sampler.wrap_u)
        | wrap(sampler.wrap_v) << 2
        | filter(sampler.mag) << 4
        | filter(sampler.min) << 5
        | mipmap << 6
}

fn sampler_descriptor(sampler: &Sampler) -> wgpu::SamplerDescriptor<'static> {
    let wrap = |wrap: Wrap| match wrap {
        Wrap::Repeat => wgpu::AddressMode::Repeat,
        Wrap::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
        Wrap::ClampToEdge => wgpu::AddressMode::ClampToEdge,
    };
    let filter = |filter: Filter| match filter {
        Filter::Nearest => wgpu::FilterMode::Nearest,
        Filter::Linear => wgpu::FilterMode::Linear,
    };
    wgpu::SamplerDescriptor {
        label: Some("lumen 3d map sampler"),
        address_mode_u: wrap(sampler.wrap_u),
        address_mode_v: wrap(sampler.wrap_v),
        mag_filter: filter(sampler.mag),
        min_filter: filter(sampler.min),
        mipmap_filter: match sampler.mipmap {
            Some(Filter::Linear) => wgpu::MipmapFilterMode::Linear,
            _ => wgpu::MipmapFilterMode::Nearest,
        },
        // Without mipmapping, only the full-size level is read.
        lod_max_clamp: if sampler.mipmap.is_some() { 32.0 } else { 0.0 },
        ..wgpu::SamplerDescriptor::default()
    }
}

/// `light`, whose shadows start at `shadow` among the shadow views, if it has any.
fn gpu_light(light: &lumen_3d::Light, shadow: Option<u32>) -> GpuLight {
    GpuLight {
        position: light.position.into(),
        kind: match light.kind {
            LightKind::Directional => LIGHT_DIRECTIONAL,
            LightKind::Point => LIGHT_POINT,
            LightKind::Spot => LIGHT_SPOT,
            LightKind::Ambient => unreachable!("ambient light is summed, not drawn"),
        },
        direction: light.direction.into(),
        range: light.range,
        radiance: light.radiance.into(),
        cos_outer: light.cos_outer,
        cos_inner: light.cos_inner,
        shadow: shadow.map_or(-1, |view| view as i32),
        shadow_softness: light.shadow.map_or(0.0, |shadow| shadow.softness),
        shadow_distance: light.shadow.map_or(0.0, |shadow| shadow.distance),
    }
}

fn gpu_shadow_views(atlas: &ShadowAtlas) -> Vec<GpuShadowView> {
    atlas
        .views
        .iter()
        .enumerate()
        .map(|(index, view)| GpuShadowView {
            view_proj: view.view_proj.to_cols_array_2d(),
            depth: view.depth.into(),
            tile: atlas.tile_rect(index),
            texel: view.texel,
            perspective: u32::from(view.perspective),
            _pad: [0; 2],
        })
        .collect()
}

/// The shadow views of `lights` and `projectors` over the objects `draws` draws, when any of them
/// casts shadows. Unlit surfaces that take no shadows of their own receive them when
/// `unlit_receive`, as in the light output, which shades every surface.
#[allow(clippy::too_many_arguments, reason = "what the atlas is fitted to")]
fn shadow_atlas(
    objects: &[Object<GpuMesh, TexRef>],
    draws: &Draws<GpuMesh, TexRef>,
    lights: &[lumen_3d::Light],
    projectors: &[Projector],
    camera: &Camera,
    aspect: f32,
    max_side: u32,
    unlit_receive: bool,
) -> Option<ShadowAtlas> {
    if !draws.runs.iter().any(|run| run.key.cast_shadows) {
        return None;
    }
    let (mut casters, mut receivers) = (Bounds::EMPTY, Bounds::EMPTY);
    for object in draws.rows.iter().map(|row| &objects[row.object]) {
        let surface = &object.surface;
        if surface.cast_shadows && !surface.shadow_catcher {
            casters = casters.union(object.bounds);
        }
        if (surface.receive_shadows
            && (!surface.unlit || unlit_receive || surface.unlit_shadows > 0.0))
            || surface.shadow_catcher
        {
            receivers = receivers.union(object.bounds);
        }
    }
    ShadowAtlas::plan(
        lights, projectors, camera, aspect, casters, receivers, max_side,
    )
}

pub(super) fn render_error(node_id: crate::node::NodeId, details: String) -> LumenError {
    RenderError::evaluating::<Render3d>(node_id, details).into()
}

/// Whether `flag` may be on at some frame.
fn may(flag: &Deferred<bool>) -> bool {
    !matches!(flag, Deferred::Value(false))
}

/// Builds the program drawing shadow maps, when `light` may cast shadows.
pub(crate) fn light_programs(light: &Light3d, programs: &mut Programs<'_>) -> crate::Result<()> {
    if may(&light.params.cast_shadows) {
        programs.render(
            &SCENE_3D_SHADOW,
            RenderTargetSpec::depth_only(DepthTest::Write, None),
            0,
        )?;
    }
    Ok(())
}

/// Builds the programs summing the views through `camera`'s lens, when its `f_stop` may be above 0.
pub(crate) fn lens_programs(
    camera: &super::Camera3d,
    programs: &mut Programs<'_>,
) -> crate::Result<()> {
    if !matches!(camera.params.f_stop, Deferred::Value(f_stop) if f_stop <= 0.0) {
        for program in LENS_COLOR.iter().chain(&LENS_MATTE) {
            programs.compute(program)?;
        }
    }
    Ok(())
}

/// Builds the programs drawing a surface as a shadow catcher, facing either way or both, when
/// `shadow_catcher` may be on.
pub(crate) fn catcher_programs(
    shadow_catcher: &Deferred<bool>,
    programs: &mut Programs<'_>,
) -> crate::Result<()> {
    if may(shadow_catcher) {
        for cull in [Some(wgpu::Face::Back), Some(wgpu::Face::Front), None] {
            programs.render(&SCENE_3D, replace_spec(cull), CATCHER_VARIANT)?;
        }
    }
    Ok(())
}

impl Render3d {
    /// What the default `output` is: the output the `output` param selects.
    fn default_output(&self) -> Render3dOutput {
        match self.params.output {
            Render3dOutputDelegate::Depth => Render3dOutput::Depth,
            Render3dOutputDelegate::Normal => Render3dOutput::Normal,
            Render3dOutputDelegate::Matte => Render3dOutput::Matte,
            Render3dOutputDelegate::Light => Render3dOutput::Light,
            Render3dOutputDelegate::Albedo => Render3dOutput::Albedo,
            _ => Render3dOutput::Color,
        }
    }

    /// Draws `data`, depth, normals, light or albedo, of `collected`'s objects at `size` with
    /// `programs`, from [`data_programs`]. Light and albedo are shaded as the lit scene is,
    /// light with its lights and shadows. Albedo and every output's cut-outs have the occlusion of
    /// their projectors. All but depth draw transparent where nothing is drawn, as the cleared
    /// raster is, and opaque elsewhere, so they draw straight into it.
    fn record_data(
        &self,
        cx: &mut FrameCx<'_>,
        params: &super::Render3dParams,
        collected: &Collected,
        size: Size,
        data: Render3dOutput,
        [opaque_program, cutout_program]: [&'static RenderProgram; 2],
    ) -> crate::Result<Raster> {
        let shaded = matches!(data, Render3dOutput::Light | Render3dOutput::Albedo);
        // Projectors hide what they can't see of the cut-outs of every output.
        let occluded = shaded || collected.scene.objects.iter().any(occluded_cutout);
        let placed;
        let collected = if (occluded && needs_bounds(&collected.scene))
            || mips_need_bounds(collected, is_cutout)
        {
            let mut owned = collected.clone();
            owned.place_bounds();
            placed = owned;
            &placed
        } else {
            collected
        };
        let scene = &collected.scene;
        let camera = scene.camera.unwrap_or_default();
        if data == Render3dOutput::Depth {
            let (near, far) =
                depth_range(&camera, params).map_err(|details| render_error(self.id, details))?;
            if far <= near {
                return Err(render_error(
                    self.id,
                    format!("depth_far ({far}) must be farther than depth_near ({near})"),
                ));
            }
        }
        let draws = Draws::new(&scene.objects, &camera.view())
            .map_err(|error| render_error(self.id, error.to_string()))?;
        let unread = cx.transparent(size).tex;
        let depth_output = data == Render3dOutput::Depth;
        if draws.runs.is_empty() {
            if !depth_output {
                return Ok(cx.transparent(size));
            }
            return store_depth(cx, unread, false, size);
        }
        let aspect = size.width as f32 / size.height.max(1) as f32;
        let max = cx.rec.device().limits().max_texture_dimension_2d;
        let supersample = color_supersample(params.supersample, size, max);
        let target_size = Size::new(size.width * supersample, size.height * supersample);
        let mipped = mip_rasters(cx, collected, &camera, aspect, target_size, is_cutout)?;
        let lighting = match data {
            Render3dOutput::Light => scene_lighting(scene, !params.environment_map.is_empty()),
            _ => no_lighting(),
        };
        let projectors =
            projectors(&scene.objects, &draws).map_err(|details| render_error(self.id, details))?;
        let direct = occluded.then(|| {
            self.direct_lights(
                cx,
                collected,
                &draws,
                &lighting,
                &projectors,
                &camera,
                aspect,
                data == Render3dOutput::Light,
            )
        });
        let light_count = direct.as_ref().map_or(0, |direct| direct.count);
        let atlas = direct.as_ref().and_then(|direct| direct.atlas.as_ref());
        let globals = cx.rec.uniform(&globals(
            &camera,
            aspect,
            light_count,
            &lighting,
            params,
            [0.0; 4],
            (1, supersample),
        ));
        let views = atlas.map_or(1, |atlas| atlas.views.len() as u32);
        let tables = Tables::new(cx, collected, &draws, views, (&projectors, atlas))?;
        let clamp = clamp_sampler(cx);
        let cutout = |run: &lumen_3d::Run<GpuMesh, TexRef>| run.key.masked || run.key.blend;
        let lights_binding = direct
            .as_ref()
            .filter(|_| shaded)
            .map(|direct| (4, direct.lights));
        let mut shadow_bindings = None;
        if shaded || draws.runs.iter().any(cutout) {
            let shadows = shadow_pass(cx, atlas, &draws, &tables, unread, clamp)?;
            shadow_bindings = Some([
                (20, shadows.views),
                (21, Res::Tex(shadows.map)),
                (22, Res::Sampler(shadows.sampler)),
            ]);
        }
        let target = match depth_output {
            true => cx.rec.acquire(
                size,
                COLOR_FORMAT,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            false => cx.storage_target(size),
        };
        let depth = cx
            .rec
            .acquire(size, DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        for (drawn, (run, &run_tables)) in draws.runs.iter().zip(&tables.runs).enumerate() {
            let cutout = cutout(run);
            let program = match cutout {
                true => cutout_program,
                false => opaque_program,
            };
            let program = cx.render_program(program, replace_spec(cull(&run.key)), 0)?;
            let raster = match cutout {
                true => raster_binding(cx, &run.key, &mipped, unread, clamp),
                false => plain_raster_binding(cx, &run.key, unread, clamp),
            };
            let mut bindings = vec![(0, globals)];
            bindings.extend(run_bindings(run, run_tables, &tables, raster));
            bindings.extend(lights_binding);
            if shaded || cutout {
                bindings.extend(shadow_bindings.into_iter().flatten());
            }
            let maps = &run.key.maps;
            let all_maps = [
                (0, maps.base_color),
                (1, maps.metallic_roughness),
                (2, maps.normal),
                (3, maps.emissive),
                (4, maps.occlusion),
            ];
            // Depth and normals read only the maps that cut surfaces out and tilt their normals.
            let read_maps = all_maps
                .into_iter()
                .filter(|&(slot, _)| shaded || slot == 0 || slot == 2);
            for (slot, map) in read_maps {
                let (tex, map_sampler) = map_binding(cx, map, unread, clamp);
                bindings.push((10 + slot, Res::Tex(tex)));
                bindings.push((15 + slot, Res::Sampler(map_sampler)));
            }
            let load = if drawn == 0 {
                TargetLoad::Clear
            } else {
                TargetLoad::Load
            };
            cx.rec.draw_with_depth(
                program,
                &bindings,
                target,
                load,
                depth,
                load,
                run.vertices,
                run.instances,
            );
        }
        if depth_output {
            return store_depth(cx, target, true, size);
        }
        Ok(Raster {
            tex: target,
            domain: TextureDomain::full_frame(size),
            bounds: None,
            reduced: None,
        })
    }

    /// Whether some frame may draw the environment map behind the scene.
    fn may_show_background(&self) -> bool {
        let params = &self.params;
        !matches!(params.environment_background, Deferred::Value(false))
            && !matches!(&params.environment_map, Deferred::Value(map) if map.is_empty())
    }

    /// The direct lights of `lighting`, and the atlas their shadows and those of `projectors`
    /// that hide what they can't see go into, fitted to what `camera` sees of `draws` at
    /// `aspect`, with unlit surfaces receiving them when `unlit_receive`. Warns of the lights the
    /// atlas has no room for.
    #[allow(clippy::too_many_arguments, reason = "what the atlas is fitted to")]
    fn direct_lights(
        &self,
        cx: &mut FrameCx<'_>,
        collected: &Collected,
        draws: &Draws<GpuMesh, TexRef>,
        lighting: &Lighting,
        projectors: &[Projector],
        camera: &Camera,
        aspect: f32,
        unlit_receive: bool,
    ) -> DirectLights {
        let max = cx.rec.device().limits().max_texture_dimension_2d;
        let atlas = shadow_atlas(
            &collected.scene.objects,
            draws,
            &lighting.direct,
            projectors,
            camera,
            aspect,
            max.min(lumen_3d::atlas_side(cx.pixel_scale())),
            unlit_receive,
        );
        if let Some(atlas) = &atlas
            && !atlas.dropped.is_empty()
        {
            self.warn_dropped_shadows(cx, collected, atlas);
        }
        let mut lights: Vec<GpuLight> = lighting
            .direct
            .iter()
            .enumerate()
            .map(|(index, light)| {
                gpu_light(
                    light,
                    atlas.as_ref().and_then(|atlas| atlas.first_view[index]),
                )
            })
            .collect();
        let count = lights.len() as u32;
        if lights.is_empty() {
            lights.push(GpuLight::zeroed());
        }
        DirectLights {
            atlas,
            lights: cx.rec.storage_parts(&[bytemuck::cast_slice(&lights)]),
            count,
        }
    }

    /// Warns that the shadow atlas had no room for the lights it dropped, naming each light's node
    /// once.
    fn warn_dropped_shadows(
        &self,
        cx: &mut FrameCx<'_>,
        collected: &Collected,
        atlas: &ShadowAtlas,
    ) {
        let scene = &collected.scene;
        // Lighting keeps direct lights in scene order.
        let direct_nodes: Vec<_> = scene
            .lights
            .iter()
            .zip(&collected.light_nodes)
            .filter(|(light, _)| light.kind != LightKind::Ambient)
            .map(|(_, &node)| node)
            .collect();
        let mut named = std::collections::HashSet::new();
        let dropped = atlas
            .dropped
            .iter()
            .map(|&index| direct_nodes[index])
            .filter(|&node| named.insert(node))
            .collect();
        cx.warn(
            self.id,
            crate::error::WarningKind::ShadowLimit { lights: dropped },
        );
    }
}

impl RecordNode for Render3d {
    /// Builds the programs scenes draw with, and the background's if the scene may show one, but
    /// for those drawing shadow maps and catchers, which the lights and surfaces asking for them
    /// build. Masked surfaces and those with a sheen build their programs when first drawn.
    fn programs(&self, programs: &mut Programs<'_>) -> crate::Result<()> {
        let reads: Vec<_> = Render3dOutput::of_ports(programs.reads()).collect();
        // Colour and mattes, read together or alone, draw from one lit draw.
        let mattes = match reads.contains(&Render3dOutput::Matte) {
            true => self.params.mattes.0.len(),
            false => 0,
        };
        let color = reads.contains(&Render3dOutput::Color);
        let mut lit = false;
        for output in reads {
            if let Some(data_programs) = data_programs(output) {
                for program in data_programs {
                    for cull in [Some(wgpu::Face::Back), Some(wgpu::Face::Front), None] {
                        programs.render(program, replace_spec(cull), 0)?;
                    }
                }
                crate::gpu::mips::programs(programs)?;
                if output == Render3dOutput::Depth {
                    programs.compute(&SCENE_3D_DEPTH_STORE)?;
                }
                continue;
            }
            if std::mem::replace(&mut lit, true) {
                continue;
            }
            let (shader, _, extra_targets) = lit_programs(mattes, false);
            for (depth, cull) in VARIANTS {
                let target = RenderTargetSpec {
                    extra_targets,
                    ..spec(depth, cull)
                };
                programs.render(shader, target, 0)?;
            }
            crate::gpu::mips::programs(programs)?;
            // Mattes read alone resolve no colour and draw no background.
            if color {
                if self.may_show_background() {
                    programs.render(&SCENE_3D_BACKGROUND, background_spec(), 0)?;
                }
                programs.compute(&SCENE_3D_RESOLVE)?;
            }
            if mattes > 0 {
                programs.compute(&SCENE_3D_MATTE_RESOLVE)?;
            }
        }
        Ok(())
    }

    /// Reads of `output` read what the `output` param selects.
    fn canonical_port(&self, port: OutputPort) -> OutputPort {
        match port.index() {
            None => self.default_output().port(),
            Some(_) => port,
        }
    }

    fn record(&self, cx: &mut FrameCx<'_>) -> crate::Result<Raster> {
        self.record_output(cx, OutputPort::DEFAULT)
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        [
            ("supersample", &self.params.supersample),
            ("dof_samples", &self.params.dof_samples),
        ]
        .into_iter()
        .filter(|(_, samples)| matches!(samples, Deferred::Value(0)))
        .map(|(param, _)| (param, format!("`{param}` must be at least 1, got 0")))
        .collect()
    }

    /// Draws `port`, from a walk of the scene the other outputs the graph reads share.
    fn record_output(&self, cx: &mut FrameCx<'_>, port: OutputPort) -> crate::Result<Raster> {
        let params = self.params.eval(&DelegateEvalContext {
            node_id: self.id,
            expr: &cx.expr(),
            pixel_scale: cx.pixel_scale(),
        })?;
        let canvas = cx.canvas_size();
        let pick = |value: u32, fallback: u32| match cx.explicit_extent(value) {
            0 => fallback,
            value => value,
        };
        let size = Size::new(
            pick(params.width, canvas.width),
            pick(params.height, canvas.height),
        );
        let max = cx.rec.device().limits().max_texture_dimension_2d;
        if size.width > max || size.height > max {
            return Err(render_error(
                self.id,
                format!(
                    "a {}x{} output is larger than this device's {max}-pixel texture limit",
                    size.width, size.height
                ),
            ));
        }
        if let Some(problem) = params.mattes.problem("mattes") {
            return Err(render_error(self.id, problem));
        }
        let scene = required_input(self.id, "scene", self.scene)?.node;
        let mattes = std::sync::Arc::new(params.mattes.clone());
        let walk = |cx: &mut FrameCx<'_>| {
            let mut collected = Collected::new(self.id, cx.scene_id(), mattes);
            collected.add(cx, scene)?;
            #[cfg(feature = "test-hooks")]
            cx.count_scene_walk();
            let composition = cx.composition();
            cx.capture_scene(self.id, || collected.captured(composition));
            if let Some(camera) = cx.camera_override() {
                collected.scene.camera = Some(super::collect::override_camera(&camera));
            }
            Ok(collected)
        };
        let reads: Vec<_> = Render3dOutput::of_ports(cx.outputs_read(self)).collect();
        // Outputs the graph reads more than one of share a walk of the scene.
        let shared;
        let collected = if reads.len() > 1 {
            shared = cx.shared_scene_walk(self.id, walk)?;
            Cow::Borrowed(&*shared)
        } else {
            Cow::Owned(walk(cx)?)
        };
        let output = Render3dOutput::of_port(port).unwrap_or(self.default_output());
        if let Some(programs) = data_programs(output) {
            return self.record_data(cx, &params, &collected, size, output, programs);
        }
        if output == Render3dOutput::Matte {
            for name in collected.unused_mattes() {
                let name = name.to_string();
                cx.warn(self.id, crate::error::WarningKind::MatteUnused { name });
            }
        }
        // Colour read with the mattes draws them both at once.
        let both = [Render3dOutput::Color, Render3dOutput::Matte]
            .iter()
            .all(|lit| reads.contains(lit));
        let mattes = match both || output == Render3dOutput::Matte {
            true => params.mattes.0.len(),
            false => 0,
        };
        let color = both || output != Render3dOutput::Matte;
        let draw = |cx: &mut FrameCx<'_>| {
            self.record_lit(cx, &params, collected.into_owned(), size, (color, mattes))
        };
        let (color, matte) = match both {
            true => cx.shared_scene_draw(self.id, draw)?,
            false => draw(cx)?,
        };
        Ok(match output {
            Render3dOutput::Matte => matte,
            _ => color,
        })
    }
}

impl Render3d {
    /// Draws the lit scene `collected` holds at `size`, with the mattes of its first `mattes`
    /// matte names beside it, and returns the colour and the mattes, transparent for none. The
    /// draws always write colour, but only `want_color` resolves it, or sums it through the lens,
    /// and draws the environment behind it; the colour returned without it is transparent.
    fn record_lit(
        &self,
        cx: &mut FrameCx<'_>,
        params: &super::Render3dParams,
        mut collected: Collected,
        size: Size,
        (want_color, mattes): (bool, usize),
    ) -> crate::Result<(Raster, Raster)> {
        let max = cx.rec.device().limits().max_texture_dimension_2d;
        if needs_bounds(&collected.scene) || mips_need_bounds(&collected, |_| true) {
            collected.place_bounds();
        }
        let background = params.environment_background && !params.environment_map.is_empty();
        let environment =
            super::environment::environment(cx, self.id, &params.environment_map, background)?;
        let camera = collected.scene.camera.unwrap_or_default();
        let supersample = color_supersample(params.supersample, size, max);
        let target_size = Size::new(size.width * supersample, size.height * supersample);
        let aspect = size.width as f32 / size.height.max(1) as f32;
        let mipped = mip_rasters(cx, &collected, &camera, aspect, target_size, |_| true)?;
        let scene = &collected.scene;
        let fog = linear_color(params.fog_color);
        let view = camera.view();
        let draws = Draws::new(&scene.objects, &view)
            .map_err(|error| render_error(self.id, error.to_string()))?;
        // The background shows only in the colour.
        let background = background && want_color;
        if draws.runs.is_empty() && !background {
            return Ok((cx.transparent(size), cx.transparent(size)));
        }

        let lighting = scene_lighting(scene, environment.is_some());
        let projectors =
            projectors(&scene.objects, &draws).map_err(|details| render_error(self.id, details))?;
        let DirectLights {
            atlas,
            lights,
            count: light_count,
        } = self.direct_lights(
            cx,
            &collected,
            &draws,
            &lighting,
            &projectors,
            &camera,
            aspect,
            false,
        );
        let centre = globals(
            &camera,
            aspect,
            light_count,
            &lighting,
            params,
            fog,
            (supersample, supersample),
        );
        let globals = cx.rec.uniform(&centre);
        let views = atlas.as_ref().map_or(1, |atlas| atlas.views.len() as u32);
        let tables = Tables::new(cx, &collected, &draws, views, (&projectors, atlas.as_ref()))?;

        let color = cx.rec.acquire(
            target_size,
            COLOR_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let depth = cx.rec.acquire(
            target_size,
            DEPTH_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let extra_targets = lit_programs(mattes, false).2;
        let mut targets = vec![color];
        for _ in 0..extra_targets {
            targets.push(cx.rec.acquire(
                target_size,
                COLOR_FORMAT,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            ));
        }
        let clamp = clamp_sampler(cx);
        // Objects without a raster or a map still bind a texture and sampler in its place, which
        // their shader doesn't read, as meshes without skins bind their vertices.
        let unread = cx.transparent(size).tex;
        let Shadows {
            views: shadow_views,
            map: shadow_map,
            sampler: shadow_sampler,
        } = shadow_pass(cx, atlas.as_ref(), &draws, &tables, unread, clamp)?;

        let environment_bindings = bind_environment(
            cx,
            environment.as_ref(),
            &gpu_environment(
                environment.as_ref(),
                camera.projection_matrix(aspect) * camera.view(),
                params,
            ),
            unread,
            lights,
            draws.runs.iter().any(|run| run.key.sheen),
        );
        let EnvironmentBindings {
            uniform: environment_uniform,
            map: environment_map,
            sampler: environment_sampler,
            brdf: environment_brdf,
        } = environment_bindings;

        let lens = lens_samples(&camera, params.dof_samples);
        // A pinhole records each run as it is built; a lens keeps them to record once per view.
        let mut lit_draws = Vec::with_capacity(if lens.is_empty() { 0 } else { draws.runs.len() });
        for (drawn, (run, &run_tables)) in draws.runs.iter().zip(&tables.runs).enumerate() {
            let depth_test = if run.key.blend {
                DepthTest::Read
            } else {
                DepthTest::Write
            };
            let cull = cull(&run.key);
            let (target, variant) = if run.key.shadow_catcher {
                (replace_spec(cull), CATCHER_VARIANT)
            } else {
                (spec(depth_test, cull), 0)
            };
            let target = RenderTargetSpec {
                extra_targets,
                ..target
            };
            let (lit, masked, _) = lit_programs(mattes, run.key.sheen);
            let shader = if run.key.masked && !run.key.shadow_catcher {
                masked
            } else {
                lit
            };
            let program = cx.render_program(shader, target, variant)?;
            let maps = &run.key.maps;
            let maps = [
                maps.base_color,
                maps.metallic_roughness,
                maps.normal,
                maps.emissive,
                maps.occlusion,
                maps.sheen_color,
                maps.sheen_roughness,
            ];
            let raster = raster_binding(cx, &run.key, &mipped, unread, clamp);
            let mut bindings = vec![
                (0, globals),
                (4, lights),
                (20, shadow_views),
                (21, Res::Tex(shadow_map)),
                (22, Res::Sampler(shadow_sampler)),
                (23, environment_uniform),
                (24, Res::Tex(environment_map)),
                (26, Res::Sampler(environment_sampler)),
                (27, environment_brdf),
            ];
            bindings.extend(run_bindings(run, run_tables, &tables, raster));
            // The first five maps bind their textures from 10 and samplers from 15, and the
            // sheen's from 32 and 34.
            for (slot, map) in (0..).zip(maps) {
                let (texture, sampler) = map_binding(cx, map, unread, clamp);
                let (texture_binding, sampler_binding) = match slot {
                    0..5 => (10 + slot, 15 + slot),
                    _ => (27 + slot, 29 + slot),
                };
                bindings.push((texture_binding, Res::Tex(texture)));
                bindings.push((sampler_binding, Res::Sampler(sampler)));
            }
            let draw = LitDraw {
                program,
                bindings,
                vertices: run.vertices,
                instances: run.instances,
            };
            if lens.is_empty() {
                record_lit(cx, &draw, drawn, &targets, depth);
            } else {
                lit_draws.push(draw);
            }
        }
        let background = environment.as_ref().filter(|_| background);
        if lens.is_empty() {
            if let Some(loaded) = background {
                background_pass(cx, loaded, globals, &environment_bindings, color, &draws)?;
            }
            let color = match want_color {
                true => resolve(cx, color, supersample, size)?,
                false => cx.transparent(size),
            };
            let matte = match targets[1..] {
                [first, ref second @ ..] if !draws.runs.is_empty() => {
                    resolve_mattes(cx, first, second.first().copied(), supersample, size)?
                }
                _ => cx.transparent(size),
            };
            return Ok((color, matte));
        }

        // Each view through the lens is drawn into the same targets and added to the sums.
        let drawn_mattes = !draws.runs.is_empty() && targets.len() > 1;
        let sums = LensSums::new(cx, size, want_color, drawn_mattes);
        let mut outputs = None;
        for (index, &offset) in lens.iter().enumerate() {
            let view_proj = camera.lens_view_projection(aspect, offset);
            let globals = cx.rec.uniform(&GpuGlobals {
                view_proj: view_proj.to_cols_array_2d(),
                camera_position: camera.lens_position(offset).into(),
                ..centre
            });
            let environment_uniform =
                cx.rec
                    .uniform(&gpu_environment(environment.as_ref(), view_proj, params));
            draw_lit(
                cx,
                &mut lit_draws,
                (globals, environment_uniform),
                &targets,
                depth,
            );
            if let Some(loaded) = background {
                let environment = EnvironmentBindings {
                    uniform: environment_uniform,
                    ..environment_bindings
                };
                background_pass(cx, loaded, globals, &environment, color, &draws)?;
            }
            outputs = sums.add(cx, &targets, supersample, (index, lens.len()))?;
        }
        Ok(outputs.unwrap_or_else(|| (cx.transparent(size), cx.transparent(size))))
    }
}

/// A run of the lit scene ready to draw, but for the globals and environment uniforms each view
/// binds.
struct LitDraw {
    program: lumen_gpu::ProgramRef,
    bindings: Vec<(u32, Res)>,
    vertices: u32,
    instances: u32,
}

/// Draws `lit_draws` with `globals` and `environment` uniforms into `targets`, depth tested
/// against `depth`, clearing both first.
fn draw_lit(
    cx: &mut FrameCx<'_>,
    lit_draws: &mut [LitDraw],
    (globals, environment): (Res, Res),
    targets: &[TexRef],
    depth: TexRef,
) {
    for (drawn, draw) in lit_draws.iter_mut().enumerate() {
        for (slot, res) in &mut draw.bindings {
            match slot {
                0 => *res = globals,
                23 => *res = environment,
                _ => {}
            }
        }
        record_lit(cx, draw, drawn, targets, depth);
    }
}

/// Records the run `draw`, the one numbered `drawn` of the scene, which clears the targets and
/// depth when it is the first.
fn record_lit(
    cx: &mut FrameCx<'_>,
    draw: &LitDraw,
    drawn: usize,
    targets: &[TexRef],
    depth: TexRef,
) {
    let load = if drawn == 0 {
        TargetLoad::Clear
    } else {
        TargetLoad::Load
    };
    cx.rec.draw_targets_with_depth(
        draw.program,
        &draw.bindings,
        targets,
        load,
        depth,
        load,
        draw.vertices,
        draw.instances,
    );
}

/// The places on `camera`'s lens that `render_3d` draws `samples` views from for its depth of
/// field, or none when it draws one view, through a pinhole.
fn lens_samples(camera: &Camera, samples: u32) -> Vec<lumen_3d::glam::Vec2> {
    let lensed = camera.lens.aperture > 0.0
        && matches!(camera.projection, Projection::Perspective { .. })
        && samples > 1;
    match lensed {
        true => camera.lens.samples(samples.min(MAX_DOF_SAMPLES)),
        false => Vec::new(),
    }
}

/// The sums of the views through the lens drawn so far, averaged down to the output: the colour's
/// and the mattes', each when it is wanted. Each pair takes turns holding the sum read and the sum
/// written.
struct LensSums {
    size: Size,
    color: Option<[TexRef; 2]>,
    mattes: Option<[TexRef; 2]>,
}

impl LensSums {
    fn new(cx: &mut FrameCx<'_>, size: Size, color: bool, mattes: bool) -> Self {
        let mut pair = || {
            [(); 2].map(|_| {
                cx.rec.acquire(
                    size,
                    SUM_FORMAT,
                    lumen_gpu::TextureDesc::storage(size, SUM_FORMAT).usage,
                )
            })
        };
        let color = color.then(&mut pair);
        let mattes = mattes.then(pair);
        Self {
            size,
            color,
            mattes,
        }
    }

    /// Adds the view numbered `index` of `count`, drawn into `targets`, colour first and then the
    /// matte targets. The last view returns the colour and matte outputs, transparent for a sum
    /// not kept.
    fn add(
        &self,
        cx: &mut FrameCx<'_>,
        targets: &[TexRef],
        supersample: u32,
        (index, count): (usize, usize),
    ) -> crate::Result<Option<(Raster, Raster)>> {
        let view = SummedView {
            params: cx.rec.uniform(&ResolveParams {
                supersample,
                second: u32::from(targets.len() > 2),
                first: u32::from(index == 0),
                weight: 1.0 / count as f32,
            }),
            index,
            last: index + 1 == count,
            size: self.size,
        };
        let color = match self.color {
            Some(sums) => view.add(cx, &LENS_COLOR, sums, (targets[0], targets[0]))?,
            None => None,
        };
        let matte = match (self.mattes, &targets[1..]) {
            (Some(sums), &[first, ref second @ ..]) => {
                let second = second.first().copied().unwrap_or(first);
                view.add(cx, &LENS_MATTE, sums, (first, second))?
            }
            _ => None,
        };
        if !view.last {
            return Ok(None);
        }
        let color = color.unwrap_or_else(|| cx.transparent(self.size));
        let matte = matte.unwrap_or_else(|| cx.transparent(self.size));
        Ok(Some((color, matte)))
    }
}

/// One view through the lens being added to the sums.
struct SummedView {
    params: Res,
    index: usize,
    last: bool,
    size: Size,
}

impl SummedView {
    /// Adds the view, drawn into `sample` and the `second` matte target, to `sums` with the add
    /// and last of `programs`, and returns the output on the last view.
    fn add(
        &self,
        cx: &mut FrameCx<'_>,
        programs: &[ComputeProgram; 2],
        sums: [TexRef; 2],
        (sample, second): (TexRef, TexRef),
    ) -> crate::Result<Option<Raster>> {
        // The first view reads no sum, so it binds the sample in its place.
        let previous = match self.index {
            0 => sample,
            index => sums[(index + 1) % 2],
        };
        let (program, store, target) = match self.last {
            true => (&programs[1], 2, cx.storage_target(self.size)),
            false => (&programs[0], 5, sums[self.index % 2]),
        };
        let program = cx.program(program)?;
        cx.dispatch(
            program,
            &[
                (0, Res::Tex(sample)),
                (1, self.params),
                (3, Res::Tex(second)),
                (4, Res::Tex(previous)),
                (store, Res::Tex(target)),
            ],
            crate::gpu::frame_graph::dispatch_for(self.size),
        );
        Ok(self.last.then(|| Raster {
            tex: target,
            domain: TextureDomain::full_frame(self.size),
            bounds: None,
            reduced: None,
        }))
    }
}

/// The shadow map the main pass samples, the views drawn into it, and its sampler.
#[derive(Clone, Copy)]
struct Shadows {
    views: Res,
    map: TexRef,
    sampler: lumen_gpu::SamplerRef,
}

/// Draws the shadow casters of `draws` into `atlas`'s views, or takes the empty shadow map when
/// no light casts one.
fn shadow_pass(
    cx: &mut FrameCx<'_>,
    atlas: Option<&ShadowAtlas>,
    draws: &Draws<GpuMesh, TexRef>,
    tables: &Tables,
    unread: TexRef,
    clamp: lumen_gpu::SamplerRef,
) -> crate::Result<Shadows> {
    let shadow_views = match &atlas {
        Some(atlas) => cx
            .rec
            .storage_parts(&[bytemuck::cast_slice(&gpu_shadow_views(atlas))]),
        None => cx
            .rec
            .storage_parts(&[bytemuck::bytes_of(&GpuShadowView::zeroed())]),
    };
    let shadow_map = match &atlas {
        Some(atlas) => {
            let (width, height) = atlas.size();
            let map = cx.rec.acquire(
                Size::new(width, height),
                DEPTH_FORMAT,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            );
            let program = cx.render_program(
                &SCENE_3D_SHADOW,
                RenderTargetSpec::depth_only(DepthTest::Write, None),
                0,
            )?;
            let views = atlas.views.len() as u32;
            let casting = draws.runs.iter().zip(&tables.runs);
            for (cast, (run, &run_tables)) in
                casting.filter(|(run, _)| run.key.cast_shadows).enumerate()
            {
                let (base_color, base_color_sampler) =
                    map_binding(cx, run.key.maps.base_color, unread, clamp);
                let raster = plain_raster_binding(cx, &run.key, unread, clamp);
                let mut bindings = vec![
                    (10, Res::Tex(base_color)),
                    (15, Res::Sampler(base_color_sampler)),
                    (20, shadow_views),
                ];
                bindings.extend(run_bindings(run, run_tables, tables, raster));
                let load = if cast == 0 {
                    TargetLoad::Clear
                } else {
                    TargetLoad::Load
                };
                cx.rec.draw_depth(
                    program,
                    &bindings,
                    map,
                    load,
                    run.vertices,
                    views * run.instances,
                );
            }
            map
        }
        None => {
            let (rec, cache) = cx.scene_cache();
            cache.no_shadows(rec)
        }
    };
    let shadow_sampler = cx.rec.sampler(SHADOW_SAMPLER, || wgpu::SamplerDescriptor {
        label: Some("lumen 3d shadow sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        compare: Some(wgpu::CompareFunction::LessEqual),
        ..wgpu::SamplerDescriptor::default()
    });
    Ok(Shadows {
        views: shadow_views,
        map: shadow_map,
        sampler: shadow_sampler,
    })
}

/// What the main and background passes bind of the environment.
#[derive(Clone, Copy)]
struct EnvironmentBindings {
    uniform: Res,
    map: TexRef,
    sampler: lumen_gpu::SamplerRef,
    brdf: Res,
}

/// Binds `environment`, seen as `gpu` describes, or `unread` and `lights` in place of its map
/// and table when there is none.
fn bind_environment(
    cx: &mut FrameCx<'_>,
    environment: Option<&super::environment::LoadedEnvironment>,
    gpu: &GpuEnvironment,
    unread: TexRef,
    lights: Res,
    sheen: bool,
) -> EnvironmentBindings {
    let environment_sampler = cx
        .rec
        .sampler(ENVIRONMENT_SAMPLER, || wgpu::SamplerDescriptor {
            label: Some("lumen 3d environment sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
    let environment_uniform = cx.rec.uniform(gpu);
    // Without a map, the shader reads none of these but the BRDF table, which a sheen reads.
    let environment_map = environment.map_or(unread, |loaded| loaded.reflections);
    let environment_brdf = if environment.is_some() || sheen {
        let (rec, cache) = cx.scene_cache();
        Res::Buffer(cache.environments.brdf(rec))
    } else {
        lights
    };
    EnvironmentBindings {
        uniform: environment_uniform,
        map: environment_map,
        sampler: environment_sampler,
        brdf: environment_brdf,
    }
}

/// Draws `loaded`'s background behind what the main pass drew into `color`.
fn background_pass(
    cx: &mut FrameCx<'_>,
    loaded: &super::environment::LoadedEnvironment,
    globals: Res,
    environment: &EnvironmentBindings,
    color: TexRef,
    draws: &Draws<GpuMesh, TexRef>,
) -> crate::Result<()> {
    let EnvironmentBindings {
        uniform: environment_uniform,
        sampler: environment_sampler,
        ..
    } = *environment;
    let program = cx.render_program(&SCENE_3D_BACKGROUND, background_spec(), 0)?;
    let bindings = [
        (0, globals),
        (23, environment_uniform),
        (24, Res::Tex(loaded.reflections)),
        (
            25,
            Res::Tex(loaded.background.unwrap_or(loaded.reflections)),
        ),
        (26, Res::Sampler(environment_sampler)),
    ];
    let load = if draws.runs.is_empty() {
        TargetLoad::Clear
    } else {
        TargetLoad::Load
    };
    cx.rec.draw(program, &bindings, color, load, 3, 1, None);
    Ok(())
}

/// Stores the depth drawn into `target`, or nothing when not `drawn`, over opaque white as the
/// depth output at `size`.
fn store_depth(
    cx: &mut FrameCx<'_>,
    target: TexRef,
    drawn: bool,
    size: Size,
) -> crate::Result<Raster> {
    let output = cx.storage_target(size);
    let params = DepthParams {
        drawn: u32::from(drawn),
        _pad: [0; 3],
    };
    cx.spatial_pass(&SCENE_3D_DEPTH_STORE, target, &params, output, size)?;
    Ok(Raster {
        tex: output,
        domain: TextureDomain::full_frame(size),
        bounds: None,
        reduced: None,
    })
}

/// Resolves the supersampled `color` into the output at `size`.
fn resolve(
    cx: &mut FrameCx<'_>,
    color: TexRef,
    supersample: u32,
    size: Size,
) -> crate::Result<Raster> {
    let output = cx.storage_target(size);
    cx.spatial_pass(
        &SCENE_3D_RESOLVE,
        color,
        &ResolveParams::pinhole(supersample, false),
        output,
        size,
    )?;
    Ok(Raster {
        tex: output,
        domain: TextureDomain::full_frame(size),
        bounds: None,
        reduced: None,
    })
}

/// Resolves the supersampled matte targets, `first` and the `second` a fourth name draws into, into
/// the matte output at `size`.
fn resolve_mattes(
    cx: &mut FrameCx<'_>,
    first: TexRef,
    second: Option<TexRef>,
    supersample: u32,
    size: Size,
) -> crate::Result<Raster> {
    let output = cx.storage_target(size);
    let program = cx.program(&SCENE_3D_MATTE_RESOLVE)?;
    let uniform = cx
        .rec
        .uniform(&ResolveParams::pinhole(supersample, second.is_some()));
    cx.dispatch(
        program,
        &[
            (0, Res::Tex(first)),
            (1, uniform),
            (2, Res::Tex(output)),
            (3, Res::Tex(second.unwrap_or(first))),
        ],
        crate::gpu::frame_graph::dispatch_for(size),
    );
    Ok(Raster {
        tex: output,
        domain: TextureDomain::full_frame(size),
        bounds: None,
        reduced: None,
    })
}

/// The storage both of `render_3d`'s ways of drawing `draws` bind: the object table and the
/// tables it points into, and each run's uniform with the instance buffer it draws copies from.
struct Tables {
    objects: Res,
    map_uvs: Res,
    weights: Res,
    joints: Res,
    projectors: Res,
    runs: Vec<(Res, Res)>,
}

impl Tables {
    /// The tables of `collected`'s objects that `draws` draws, into `views` shadow views when
    /// they are drawn into the shadow atlas, with the table of `projectors`, which take their
    /// views in `atlas`.
    fn new(
        cx: &mut FrameCx<'_>,
        collected: &Collected,
        draws: &Draws<GpuMesh, TexRef>,
        views: u32,
        (projectors, atlas): (&[Projector], Option<&ShadowAtlas>),
    ) -> crate::Result<Self> {
        let scene = &collected.scene;
        let mut map_uvs = Vec::new();
        let objects: Vec<GpuObject> = draws
            .rows
            .iter()
            .map(|row| {
                let object = &scene.objects[row.object];
                gpu_object(object, row, &mut map_uvs, projectors, collected.quad)
            })
            .collect();
        let objects = cx.rec.storage_parts(&[bytemuck::cast_slice(&objects)]);
        let mut projector_rows: Vec<GpuProjector> = projectors
            .iter()
            .enumerate()
            .map(|(index, projector)| {
                let view = atlas.and_then(|atlas| atlas.projector_view[index]);
                gpu_projector(projector, view)
            })
            .collect();
        if projector_rows.is_empty() {
            projector_rows.push(GpuProjector::zeroed());
        }
        let projectors = cx
            .rec
            .storage_parts(&[bytemuck::cast_slice(&projector_rows)]);
        // A storage binding can't be empty.
        if map_uvs.is_empty() {
            map_uvs.push(GpuMapUv::zeroed());
        }
        let map_uvs = cx.rec.storage_parts(&[bytemuck::cast_slice(&map_uvs)]);
        let mut weights = scene.weights.clone();
        if weights.is_empty() {
            weights.push(0.0);
        }
        let weights = cx.rec.storage_parts(&[bytemuck::cast_slice(&weights)]);
        let mut joints: Vec<[[f32; 4]; 4]> = scene
            .joints
            .iter()
            .map(|joint| joint.to_cols_array_2d())
            .collect();
        if joints.is_empty() {
            joints.push([[0.0; 4]; 4]);
        }
        let joints = cx.rec.storage_parts(&[bytemuck::cast_slice(&joints)]);
        let mut lists: Vec<Option<Res>> = vec![None; collected.lists.len()];
        let runs = draws
            .runs
            .iter()
            .map(|run| {
                let copies = scene.objects[draws.rows[run.first as usize].object].instanced;
                let instances = match copies {
                    // Runs drawn once read no copy, and bind the object table in place of one.
                    None => objects,
                    Some(copies) => match lists[copies.list as usize] {
                        Some(instances) => instances,
                        None => {
                            let instances =
                                instance_buffer(cx, &collected.lists[copies.list as usize])?;
                            *lists[copies.list as usize].insert(instances)
                        }
                    },
                };
                let uniform = cx.rec.uniform(&GpuRun {
                    first: run.first,
                    count: run.count,
                    base: run.base,
                    first_instance: copies.map_or(NO_INSTANCES, |copies| copies.first),
                    parent: copies
                        .map_or(lumen_3d::glam::Mat4::IDENTITY, |copies| copies.parent)
                        .to_cols_array_2d(),
                    views,
                    _pad: [0; 3],
                });
                Ok((uniform, instances))
            })
            .collect::<crate::Result<_>>()?;
        Ok(Self {
            objects,
            map_uvs,
            weights,
            joints,
            projectors,
            runs,
        })
    }
}

/// The instance buffer of `list`: kept on the GPU while frames draw the same placements, else
/// uploaded for this frame.
fn instance_buffer(cx: &mut FrameCx<'_>, list: &super::collect::CopyList) -> crate::Result<Res> {
    let placements = match &list.source {
        CopySource::Placements(placements) => placements,
        CopySource::Particles(system) => return super::collect::particle_buffer(cx, system),
    };
    if list.kept
        && let Some(buffer) = cx.copy_buffer(list.key, placements, || gpu_instances(placements))
    {
        return Ok(Res::Buffer(buffer));
    }
    let records = gpu_instances(placements);
    Ok(cx.rec.storage_parts(&[bytemuck::cast_slice(&records)]))
}

/// The bindings every pass drawing `run` shares: the object tables, `run`'s mesh, its uniform
/// `rows` and the `instances` it copies, and its `raster` with the sampler that reads it.
fn run_bindings(
    run: &lumen_3d::Run<GpuMesh, TexRef>,
    (rows, instances): (Res, Res),
    tables: &Tables,
    (raster, raster_sampler): (TexRef, lumen_gpu::SamplerRef),
) -> [(u32, Res); 12] {
    let mesh = &run.key.mesh;
    [
        (1, tables.objects),
        (2, Res::Buffer(mesh.vertices)),
        (3, Res::Buffer(mesh.indices)),
        (5, rows),
        (6, Res::Tex(raster)),
        (7, Res::Sampler(raster_sampler)),
        (8, tables.joints),
        (9, Res::Buffer(mesh.data.unwrap_or(mesh.vertices))),
        (28, tables.weights),
        (29, tables.map_uvs),
        (30, instances),
        (31, tables.projectors),
    ]
}

/// `map`'s texture and sampler, or `unread` and `clamp` in place of a missing map.
fn map_binding(
    cx: &mut FrameCx<'_>,
    map: Option<Map<TexRef>>,
    unread: TexRef,
    clamp: lumen_gpu::SamplerRef,
) -> (TexRef, lumen_gpu::SamplerRef) {
    match map {
        Some(Map { texture, sampler }) => (
            texture,
            cx.rec
                .sampler(sampler_key(&sampler), || sampler_descriptor(&sampler)),
        ),
        None => (unread, clamp),
    }
}

/// The texture and sampler a run reads its raster with where it is filtered over what a sample
/// shows of it: its chain of `mipped`, if it has one, or else its full-size level.
fn raster_binding(
    cx: &mut FrameCx<'_>,
    key: &DrawKey<GpuMesh, TexRef>,
    mipped: &Mipped,
    unread: TexRef,
    clamp: lumen_gpu::SamplerRef,
) -> (TexRef, lumen_gpu::SamplerRef) {
    match key.texture.and_then(|texture| mipped.get(&texture)) {
        Some(&chain) if !key.nearest => (
            chain,
            cx.rec
                .sampler(super::mips::RASTER_SAMPLER, super::mips::raster_sampler),
        ),
        _ => plain_raster_binding(cx, key, unread, clamp),
    }
}

/// The texture and sampler a run reads the full-size level of its raster with, at its nearest texel
/// for a raster shown unfiltered; or `unread` without a raster.
fn plain_raster_binding(
    cx: &mut FrameCx<'_>,
    key: &DrawKey<GpuMesh, TexRef>,
    unread: TexRef,
    clamp: lumen_gpu::SamplerRef,
) -> (TexRef, lumen_gpu::SamplerRef) {
    let sampler = if key.nearest {
        nearest_sampler(cx)
    } else {
        clamp
    };
    (key.texture.unwrap_or(unread), sampler)
}

/// Reads only a raster's full-size level, at its nearest texel.
fn nearest_sampler(cx: &mut FrameCx<'_>) -> lumen_gpu::SamplerRef {
    cx.rec.sampler(NEAREST_SAMPLER, || wgpu::SamplerDescriptor {
        label: Some("lumen 3d nearest raster sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        lod_max_clamp: 0.0,
        ..wgpu::SamplerDescriptor::default()
    })
}

fn clamp_sampler(cx: &mut FrameCx<'_>) -> lumen_gpu::SamplerRef {
    cx.rec.sampler(CLAMP_SAMPLER, || wgpu::SamplerDescriptor {
        label: Some("lumen 3d raster sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..wgpu::SamplerDescriptor::default()
    })
}

/// The distances along `camera`'s view that depth output maps to 0 and 1: `params`' own, or the
/// camera's near and far where they are 0. A distance that is negative, not a number or more than
/// a float holds is an error naming its param.
fn depth_range(camera: &Camera, params: &super::Render3dParams) -> Result<(f32, f32), String> {
    let pick = |name: &str, value: f64, fallback: f32| {
        if value == 0.0 {
            return Ok(fallback);
        }
        let distance = value as f32;
        if value > 0.0 && distance.is_finite() {
            Ok(distance)
        } else {
            Err(format!(
                "{name} ({value}) must be a distance of 0 or more that a float holds"
            ))
        }
    };
    Ok((
        pick("depth_near", params.depth_near, camera.near)?,
        pick("depth_far", params.depth_far, camera.far)?,
    ))
}

/// The mip chain of each raster that has one.
type Mipped = foldhash::HashMap<TexRef, TexRef>;

/// The raster `object` shows filtered, if it does.
fn filtered_raster(object: &Object<GpuMesh, TexRef>) -> Option<TexRef> {
    object.surface.texture.filter(|_| !object.surface.nearest)
}

/// Whether [`mip_rasters`] for the objects `filters` picks needs their bounds in the world.
fn mips_need_bounds(
    collected: &Collected,
    filters: impl Fn(&Object<GpuMesh, TexRef>) -> bool,
) -> bool {
    let objects = || {
        collected
            .scene
            .objects
            .iter()
            .filter(|object| filtered_raster(object).is_some())
    };
    objects().any(filters) && objects().any(|object| Some(object.mesh) != collected.quad)
}

/// Makes a mip chain for each raster that any of the objects `filters` picks shows, where objects
/// show it smaller than it is, so that it is filtered rather than sampled sparsely.
fn mip_rasters(
    cx: &mut FrameCx<'_>,
    collected: &Collected,
    camera: &Camera,
    aspect: f32,
    target: Size,
    filters: impl Fn(&Object<GpuMesh, TexRef>) -> bool,
) -> crate::Result<Mipped> {
    use super::mips;
    let mut made = Mipped::default();
    let objects = &collected.scene.objects;
    if collected.rasters.is_empty()
        || !objects
            .iter()
            .any(|object| filtered_raster(object).is_some() && filters(object))
    {
        return Ok(made);
    }
    let view_proj = camera.projection_matrix(aspect) * camera.view();
    let sizes: foldhash::HashMap<TexRef, Size> = collected
        .rasters
        .iter()
        .map(|&(_, raster)| (raster.tex, raster.domain.storage_size))
        .collect();
    // The most texels of each raster any object shows in a pixel, and whether `filters` picks one
    // that shows it. All objects count, so that every output of a render asks for the same chains.
    let mut worst: foldhash::HashMap<TexRef, (f32, bool)> = Default::default();
    for object in objects {
        let Some((tex, &size)) =
            filtered_raster(object).and_then(|tex| Some((tex, sizes.get(&tex)?)))
        else {
            continue;
        };
        // A shape's or model's surface can stretch a raster across any form, so a texel's
        // footprint isn't known from the object's bounds: its raster gets all its levels wherever
        // it is in view.
        let shown = if Some(object.mesh) == collected.quad {
            mips::plane_texels_per_pixel(&object.world, &view_proj, size, target)
        } else {
            (mips::model_raster_is_mipped(size) && mips::bounds_in_view(&object.bounds, &view_proj))
                .then_some(f32::INFINITY)
        };
        if let Some(shown) = shown {
            let (worst, picked) = worst.entry(tex).or_insert((shown, false));
            *worst = worst.max(shown);
            *picked |= filters(object);
        }
    }
    for &(node, raster) in &collected.rasters {
        let Some(&(shown, true)) = worst.get(&raster.tex) else {
            continue;
        };
        let levels = mips::levels_for(raster.domain.storage_size, shown);
        if mips::is_minified(shown) && levels > 1 && !made.contains_key(&raster.tex) {
            made.insert(
                raster.tex,
                crate::gpu::mips::mipped(cx, node, raster, None, levels)?,
            );
        }
    }
    Ok(made)
}

/// The environment `loaded` lights the scene with, if any, seen through `view_proj`, world to
/// clip space.
fn gpu_environment(
    loaded: Option<&super::environment::LoadedEnvironment>,
    view_proj: lumen_3d::glam::Mat4,
    params: &super::Render3dParams,
) -> GpuEnvironment {
    let (sin, cos) = (params.environment_rotation as f32).to_radians().sin_cos();
    GpuEnvironment {
        irradiance: loaded.map_or([[0.0; 4]; 9], |loaded| loaded.irradiance),
        clip_to_world: view_proj.inverse().to_cols_array_2d(),
        turn: [cos, sin],
        roughest: loaded.map_or(0.0, |loaded| loaded.levels.saturating_sub(1) as f32),
        background_blur: params.environment_background_blur.clamp(0.0, 1.0) as f32,
        map: u32::from(loaded.is_some()),
        _pad: [0; 3],
    }
}

fn globals(
    camera: &Camera,
    aspect: f32,
    light_count: u32,
    lighting: &Lighting,
    params: &super::Render3dParams,
    fog: [f32; 4],
    (supersample, color_supersample): (u32, u32),
) -> GpuGlobals {
    let axis = |axis: lumen_3d::glam::Vec3| camera.world.transform_vector3(axis).normalize_or(axis);
    // Only depth output reads the range, and it has refused a bad one by now.
    let (depth_near, depth_far) = depth_range(camera, params).unwrap_or((camera.near, camera.far));
    GpuGlobals {
        view_proj: (camera.projection_matrix(aspect) * camera.view()).to_cols_array_2d(),
        camera_position: camera.position().into(),
        light_count,
        camera_back: camera.back().into(),
        orthographic: u32::from(matches!(camera.projection, Projection::Orthographic { .. })),
        ambient: lighting.ambient.into(),
        environment: params.environment.max(0.0) as f32,
        fog_color: [fog[0], fog[1], fog[2]],
        fog_density: params.fog_density.max(0.0) as f32,
        tone_mapping: params.tone_mapping as u32,
        exposure: (params.exposure as f32).exp2(),
        supersample,
        color_supersample,
        camera_right: axis(lumen_3d::glam::Vec3::X).into(),
        depth_near,
        camera_up: axis(lumen_3d::glam::Vec3::Y).into(),
        depth_far,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_depth_distance_that_is_negative_not_a_number_or_past_a_float_names_its_param() {
        let camera = Camera::default();
        for (near, far, named) in [
            (-3.0, 11.0, "depth_near (-3)"),
            (f64::NAN, 11.0, "depth_near (NaN)"),
            (3.0, 1e40, "depth_far (1000000"),
        ] {
            let params = super::super::Render3dParams {
                depth_near: near,
                depth_far: far,
                ..Default::default()
            };
            let error = depth_range(&camera, &params).expect_err(named);
            assert!(error.contains(named), "{named}: {error}");
        }
    }
}
