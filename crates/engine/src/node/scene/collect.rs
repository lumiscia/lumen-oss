//! Evaluates a scene's nodes at a frame into what `render_3d` draws.

mod camera;
mod capture;
mod instance;
mod particles;

pub(crate) use camera::find_camera;
pub(crate) use capture::override_camera;
pub(crate) use instance::Placements;
pub(super) use instance::{CopyList, CopySource};
pub(super) use particles::instance_buffer as particle_buffer;
pub(crate) use particles::{ParticleCache, particles_programs};

use std::ops::Range;
use std::sync::Arc;

use foldhash::HashMap;
use lumen_3d::glam::{Mat4, Vec3};
use lumen_3d::model::{
    Material, Model, ModelError, ModelScene, Playback, Reach, SkinBounds, Texture,
};
use lumen_3d::{
    Blending, Bounds, BoxFace, Camera, Light, LightKind, MAX_SCENE_NODES, Maps, Mesh, Object,
    Primitive, Projector, Scene, Shadow, Surface, Transform,
};
use lumen_gpu::{BufRef, Recorder, TexRef, wgpu};

use super::{
    Light3dKind, Material3dParams, MaterialAlphaMode, MatteNames, Model3d, Placement3d, Pose3d,
    Shape3d, Shape3dKind,
};
use crate::composition::SceneId;
use crate::error::{LumenError, MediaError, MediaFailure, RenderError};
use crate::gpu::evictions;
use crate::gpu::frame_graph::{FrameCx, Raster};
use crate::gpu::render_scale::device_rect;
use crate::media::{AssetKind, FileResolver, MediaIdentity, ModelFile, resolve_as};
use crate::node::processing::RasterSampling;
use crate::node::{
    DelegateEvalContext, DelegateEvaluable, Node, NodeId, NodeKind, OutputRef, required_input,
};

/// The most joint matrices one frame's scene may hold.
const MAX_SCENE_JOINTS: usize = 1 << 16;
/// The most morph target weights one frame's scene may hold.
const MAX_SCENE_WEIGHTS: usize = 1 << 20;
/// The shortest a directional light's shadows reach from the camera.
const MIN_SHADOW_DISTANCE: f32 = 0.01;

/// A mesh's vertices and indices on the GPU, which the scene shader pulls vertices from, and what
/// else a model's vertices hold, in 32-bit words: a skinned one's joints and weights from the
/// start, then its vertex extras from `extras`, then its morph targets' displacements from
/// `morphs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct GpuMesh {
    pub(crate) vertices: BufRef,
    pub(crate) indices: BufRef,
    pub(crate) data: Option<BufRef>,
    pub(crate) extras: Option<u32>,
    pub(crate) morphs: u32,
}

pub(crate) fn storage_buffer(rec: &mut Recorder, label: &str, contents: &[u8]) -> BufRef {
    let buffer = wgpu::util::DeviceExt::create_buffer_init(
        rec.device(),
        &wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents,
            usage: wgpu::BufferUsages::STORAGE,
        },
    );
    rec.adopt_buffer(Arc::new(buffer))
}

impl GpuMesh {
    pub(super) fn upload(rec: &mut Recorder, mesh: &Mesh) -> Self {
        Self {
            vertices: storage_buffer(
                rec,
                "lumen 3d vertices",
                bytemuck::cast_slice(&mesh.vertices),
            ),
            indices: storage_buffer(rec, "lumen 3d indices", bytemuck::cast_slice(&mesh.indices)),
            data: None,
            extras: None,
            morphs: 0,
        }
    }

    pub(super) fn forget(&self, rec: &mut Recorder) {
        for buffer in [self.vertices, self.indices].into_iter().chain(self.data) {
            rec.forget_buffer(buffer);
        }
    }
}

/// A model on the GPU.
#[derive(Clone)]
struct LoadedModel {
    scene: Arc<ModelScene>,
    mesh: GpuMesh,
    /// One per texture of the model, in its order.
    textures: Arc<[TexRef]>,
    /// The reach of each primitive's vertices, by its first index and index count.
    bounds: Arc<HashMap<(u32, u32), Reach>>,
    /// Each skin's bounds before posing.
    joint_bounds: Arc<Vec<SkinBounds>>,
}

struct CachedModel {
    model: LoadedModel,
    /// The source the model was first loaded from, to read it from again.
    source: String,
    bytes: u64,
    last_used: u64,
}

/// What scenes draw, uploaded once: the primitives' and the image plane's meshes with how many
/// indices each draws, and models by their identity.
#[derive(Default)]
pub(crate) struct SceneCache {
    shapes: HashMap<Shape3dKind, (GpuMesh, u32)>,
    quad: Option<(GpuMesh, u32)>,
    models: HashMap<String, CachedModel>,
    model_bytes: u64,
    /// A depth texture bound in place of a shadow atlas by scenes without shadows.
    no_shadows: Option<TexRef>,
    pub(super) environments: super::environment::EnvironmentCache,
    pub(super) texts: super::text_mesh::TextMeshes,
    pub(super) solids: super::solid_mesh::SolidMeshes,
}

impl SceneCache {
    pub(crate) fn release(&mut self, rec: &mut Recorder) {
        for (mesh, _) in self.shapes.values().chain(&self.quad) {
            mesh.forget(rec);
        }
        self.shapes.clear();
        self.quad = None;
        if let Some(texture) = self.no_shadows.take() {
            rec.forget(texture);
        }
        for (_, cached) in self.models.drain() {
            forget_model(rec, &cached.model);
        }
        self.model_bytes = 0;
        self.environments.release(rec);
        self.texts.release(rec);
        self.solids.release(rec);
    }

    /// The bytes of models, environment maps and extruded meshes held, which are those of text,
    /// extruded outlines and lathed profiles.
    pub(crate) fn held_bytes(&self) -> (u64, u64, u64) {
        (
            self.model_bytes,
            self.environments.bytes(),
            self.texts.bytes() + self.solids.bytes(),
        )
    }

    /// Frees environment maps as [`Self::trim`] frees models.
    pub(crate) fn trim_environments<'k>(
        &mut self,
        rec: &mut Recorder,
        tick: u64,
        kept: impl IntoIterator<Item = &'k String>,
        budget: u64,
    ) {
        self.environments
            .trim(rec, tick, &kept.into_iter().collect(), budget);
    }

    /// Frees models, least recently drawn first, while the cache holds more than the models'
    /// budget, keeping those frame `tick` drew and those `kept` names, and frees text meshes and
    /// the meshes of extruded and lathed outlines the same way, which share the text meshes'
    /// budget.
    pub(crate) fn trim<'k>(
        &mut self,
        rec: &mut Recorder,
        tick: u64,
        kept: impl IntoIterator<Item = &'k String>,
        budgets: &crate::gpu::CacheBudgets,
    ) {
        let kept: std::collections::HashSet<&String> = kept.into_iter().collect();
        // Each trims against what the other leaves of their shared budget, so meshes either
        // still draws don't keep the other's unused ones past it.
        let text_budget = budgets.text_meshes.saturating_sub(self.solids.bytes());
        self.texts.trim(rec, tick, &kept, text_budget);
        let solid_budget = budgets.text_meshes.saturating_sub(self.texts.bytes());
        self.solids.trim(rec, tick, &kept, solid_budget);
        if self.model_bytes <= budgets.models {
            return;
        }
        let freed = evictions(
            self.models.iter().map(|(id, cached)| {
                let protected = cached.last_used == tick || kept.contains(id);
                (id, cached.bytes, cached.last_used, protected)
            }),
            self.model_bytes,
            budgets.models,
        );
        let freed: Vec<String> = freed.into_iter().cloned().collect();
        for id in freed {
            if let Some(cached) = self.models.remove(&id) {
                forget_model(rec, &cached.model);
                self.model_bytes -= cached.bytes;
            }
        }
    }

    /// The model `resolver` serves as `identity`, loaded once per identity and marked drawn in
    /// `tick`.
    fn model(
        &mut self,
        rec: &mut Recorder,
        tick: u64,
        source: &str,
        (identity, resolver): (&MediaIdentity, &dyn FileResolver),
    ) -> Result<LoadedModel, MediaError> {
        if let Some(cached) = self.models.get_mut(identity.as_str()) {
            cached.last_used = tick;
            return Ok(cached.model.clone());
        }
        let bytes = resolver.data()?;
        let model =
            Model::from_glb(&bytes).map_err(|error| model_failure(source, &bytes, error))?;
        drop(bytes);
        let (loaded, size) = upload_model(rec, source, model)?;
        self.model_bytes += size;
        self.models.insert(
            identity.as_str().to_string(),
            CachedModel {
                model: loaded.clone(),
                source: source.to_string(),
                bytes: size,
                last_used: tick,
            },
        );
        Ok(loaded)
    }

    pub(super) fn no_shadows(&mut self, rec: &mut Recorder) -> TexRef {
        *self.no_shadows.get_or_insert_with(|| {
            let texture = rec.device().create_texture(&wgpu::TextureDescriptor {
                label: Some("lumen 3d no shadows"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: lumen_gpu::DEPTH_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            rec.adopt(Arc::new(texture))
        })
    }

    fn quad(&mut self, rec: &mut Recorder) -> (GpuMesh, u32) {
        *self.quad.get_or_insert_with(|| {
            let mesh = Mesh::textured_quad();
            (GpuMesh::upload(rec, &mesh), mesh.indices.len() as u32)
        })
    }

    fn shape(&mut self, rec: &mut Recorder, kind: Shape3dKind) -> (GpuMesh, u32) {
        *self.shapes.entry(kind).or_insert_with(|| {
            let mesh = Mesh::primitive(primitive(kind));
            (GpuMesh::upload(rec, &mesh), mesh.indices.len() as u32)
        })
    }
}

/// The primitive a `shape_3d` of `kind` draws.
fn primitive(kind: Shape3dKind) -> Primitive {
    match kind {
        Shape3dKind::Box => Primitive::Box,
        Shape3dKind::Sphere => Primitive::Sphere,
        Shape3dKind::Plane => Primitive::Plane,
        Shape3dKind::Cylinder => Primitive::Cylinder,
        Shape3dKind::Torus => Primitive::Torus,
        Shape3dKind::Cone => Primitive::Cone,
    }
}

/// The part of a raster that an image plane shows, in whole pixels: its left, top, right and bottom
/// edges within the raster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PlanePart([u32; 4]);

/// The part of a raster `display` in size that `region`, `[x, y, width, height]`, covers, cut off
/// at the raster's edges as `crop` cuts its region; `None` if it covers no pixel.
fn plane_part(display: lumen_gpu::Size, region: [i64; 4]) -> Option<PlanePart> {
    let [x, y, width, height] = region;
    let (across, down) = (i64::from(display.width), i64::from(display.height));
    let left = x.clamp(0, across);
    let top = y.clamp(0, down);
    let right = x.saturating_add(width.max(0)).clamp(left, across);
    let bottom = y.saturating_add(height.max(0)).clamp(top, down);
    (left < right && top < bottom)
        .then(|| PlanePart([left, top, right, bottom].map(|edge| edge as u32)))
}

impl PlanePart {
    /// The edges as fractions of the raster's width and height from its top left, as
    /// [`Object::part`] takes them, or `None` for the whole raster.
    fn fractions(&self, display: lumen_gpu::Size) -> Option<[f32; 4]> {
        let [left, top, right, bottom] = self.0;
        if self.0 == [0, 0, display.width, display.height] {
            return None;
        }
        let (across, down) = (display.width as f32, display.height as f32);
        Some([
            left as f32 / across,
            top as f32 / down,
            right as f32 / across,
            bottom as f32 / down,
        ])
    }
}

/// Why `bytes`, the file `source`, is not a model that can be read.
/// Reads `bytes` as the model `source` names, and fails as a render that draws it would.
pub fn check_model(source: &str, bytes: &[u8]) -> Result<(), MediaError> {
    Model::from_glb(bytes)
        .map(drop)
        .map_err(|error| model_failure(source, bytes, error))
}

fn model_failure(source: &str, bytes: &[u8], error: ModelError) -> MediaError {
    let wanted = [AssetKind::Model];
    let failure = match error {
        ModelError::Invalid(_) if !bytes.starts_with(b"glTF") => {
            match crate::media::sniff(bytes).other_than(AssetKind::Model) {
                Some(found) => MediaFailure::wrong_kind(
                    source,
                    &wanted,
                    found,
                    "the file is not a binary glTF (.glb)",
                ),
                None if lumen_3d::model::is_gltf_json(bytes) => MediaFailure::unsupported(
                    source,
                    "glTF JSON (.gltf) files are not read; use a binary glTF (.glb)",
                ),
                None => MediaFailure::decode(source, error.to_string()),
            }
        }
        ModelError::Invalid(details) => MediaFailure::decode(source, details),
        ModelError::Unsupported(details) => MediaFailure::unsupported(source, details),
        ModelError::TooLarge {
            details,
            limit,
            actual,
        } => MediaFailure::too_large(source, details, limit, actual),
    };
    failure.wanting(&wanted).into()
}

fn forget_model(rec: &mut Recorder, model: &LoadedModel) {
    model.mesh.forget(rec);
    for &texture in model.textures.iter() {
        rec.forget(texture);
    }
}

/// Uploads `model`'s geometry and textures, returning them with the bytes they take.
fn upload_model(
    rec: &mut Recorder,
    source: &str,
    model: Model,
) -> Result<(LoadedModel, u64), MediaError> {
    let limits = rec.device().limits();
    let geometry = &model.geometry;
    let data = [
        bytemuck::cast_slice::<_, u8>(&geometry.skin),
        bytemuck::cast_slice(&geometry.extras),
        bytemuck::cast_slice(&geometry.morphs),
    ]
    .concat();
    let words = |bytes: usize| (bytes / 4) as u32;
    let extras =
        (!geometry.extras.is_empty()).then(|| words(size_of_val(geometry.skin.as_slice())));
    let morphs =
        words(size_of_val(geometry.skin.as_slice()) + size_of_val(geometry.extras.as_slice()));
    let parts: [&[u8]; 3] = [
        bytemuck::cast_slice(&geometry.vertices),
        bytemuck::cast_slice(&geometry.indices),
        &data,
    ];
    let largest = parts
        .iter()
        .map(|part| part.len() as u64)
        .max()
        .unwrap_or(0);
    let bindable = limits
        .max_storage_buffer_binding_size
        .min(limits.max_buffer_size);
    if largest > bindable {
        return Err(MediaFailure::too_large(
            source,
            "the model's geometry is larger than this device can bind at once",
            bindable,
            Some(largest),
        )
        .wanting(&[AssetKind::Model])
        .into());
    }
    let max_side = limits.max_texture_dimension_2d;
    if let Some(side) = model
        .textures
        .iter()
        .map(|texture| texture.width.max(texture.height))
        .filter(|&side| side > max_side)
        .max()
    {
        return Err(MediaFailure::too_large(
            source,
            format!(
                "an image in the model is larger than this device's {max_side}-pixel texture limit"
            ),
            u64::from(max_side),
            Some(u64::from(side)),
        )
        .wanting(&[AssetKind::Model])
        .into());
    }
    let bounds = model.scene.primitive_bounds(&model.geometry);
    let joint_bounds = model.scene.joint_bounds(&model.geometry);
    let mut bytes = parts.iter().map(|part| part.len() as u64).sum::<u64>()
        + (bounds.len() * size_of::<((u32, u32), Reach)>()) as u64
        + joint_bounds
            .iter()
            .map(|skin| ((skin.joints.len() + 1) * size_of::<Reach>()) as u64)
            .sum::<u64>();
    let mesh = GpuMesh {
        vertices: storage_buffer(rec, "lumen 3d model vertices", parts[0]),
        indices: storage_buffer(rec, "lumen 3d model indices", parts[1]),
        data: (!data.is_empty()).then(|| storage_buffer(rec, "lumen 3d model vertex data", &data)),
        extras,
        morphs,
    };
    let textures = model
        .textures
        .iter()
        .map(|texture| {
            bytes += texture
                .levels
                .iter()
                .map(|level| level.len() as u64)
                .sum::<u64>();
            upload_texture(rec, texture)
        })
        .collect();
    let loaded = LoadedModel {
        scene: Arc::new(model.scene),
        mesh,
        textures,
        bounds: Arc::new(bounds.into_iter().collect()),
        joint_bounds: Arc::new(joint_bounds),
    };
    Ok((loaded, bytes))
}

/// What a unit primitive covers, centred on the origin.
const UNIT_BOUNDS: Bounds = Bounds {
    min: Vec3::splat(-0.5),
    max: Vec3::splat(0.5),
};

fn upload_texture(rec: &mut Recorder, texture: &Texture) -> TexRef {
    let texture = wgpu::util::DeviceExt::create_texture_with_data(
        rec.device(),
        rec.queue(),
        &wgpu::TextureDescriptor {
            label: Some("lumen 3d model texture"),
            size: wgpu::Extent3d {
                width: texture.width,
                height: texture.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: texture.levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: if texture.srgb {
                wgpu::TextureFormat::Rgba8UnormSrgb
            } else {
                wgpu::TextureFormat::Rgba8Unorm
            },
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &texture.levels.concat(),
    );
    rec.adopt(Arc::new(texture))
}

fn vec3(value: [f64; 3]) -> Vec3 {
    Vec3::new(value[0] as f32, value[1] as f32, value[2] as f32)
}

fn pose(pose: &Pose3d) -> Transform {
    Transform {
        position: vec3(pose.position),
        rotation: vec3(pose.rotation),
        scale: Vec3::ONE,
    }
}

fn placement(placement: &Placement3d) -> Transform {
    Transform {
        scale: vec3(placement.scale),
        ..pose(&placement.pose)
    }
}

/// `color` as linear colour with straight alpha.
pub(super) fn linear_color([r, g, b, a]: [u8; 4]) -> [f32; 4] {
    let [r, g, b] = [r, g, b].map(lumen_3d::srgb_to_linear);
    [r, g, b, f32::from(a) / 255.0]
}

fn surface<N: crate::node::JsonNode>(
    node_id: NodeId,
    material: &Material3dParams,
) -> crate::Result<Surface<TexRef>> {
    let mut base_color = linear_color(material.color);
    base_color[3] *= material.opacity.clamp(0.0, 1.0) as f32;
    let masked = material.alpha_mode == MaterialAlphaMode::Mask;
    if masked && material.shadow_catcher {
        return Err(RenderError::evaluating::<N>(node_id, super::MASKED_CATCHER).into());
    }
    let emissive = material.emissive.max(0.0) as f32;
    Ok(Surface {
        base_color,
        metallic: material.metallic.clamp(0.0, 1.0) as f32,
        roughness: material.roughness.clamp(0.0, 1.0) as f32,
        emissive: [0, 1, 2].map(|i| base_color[i] * emissive),
        // A catcher's alpha only scales how dark its shadows are.
        blending: if masked {
            Blending::Mask {
                cutoff: material.alpha_cutoff.clamp(0.0, 1.0) as f32,
            }
        } else if base_color[3] < 1.0 && !material.shadow_catcher {
            Blending::Blend
        } else {
            Blending::Opaque
        },
        unlit: material.unlit,
        double_sided: material.double_sided,
        cast_shadows: material.cast_shadows,
        receive_shadows: material.receive_shadows,
        unlit_shadows: material.unlit_shadows.clamp(0.0, 1.0) as f32,
        shadow_catcher: material.shadow_catcher,
        ..Surface::default()
    })
}

/// The `material_3d` wired into `object`'s `material` input as `material_id`, with its params
/// evaluated at the frame.
fn wired_material<'a, N: crate::node::JsonNode>(
    cx: &FrameCx<'a>,
    object: NodeId,
    material_id: NodeId,
) -> crate::Result<(&'a super::Material3d, Material3dParams)> {
    let Some(node @ NodeKind::Material3d(material)) = cx.node(material_id) else {
        return Err(RenderError::evaluating::<N>(
            object,
            format!("input `material` must be a material_3d, but node {material_id} is not one"),
        )
        .into());
    };
    let _timed = cx.node_times().time(node);
    let expr = cx.expr();
    let ctx = DelegateEvalContext::new(material_id, &expr);
    Ok((material, material.params.eval(&ctx)?))
}

/// Which of its material's textures an object shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shows {
    /// Through its texture coordinates, or from the material's projector.
    Texture,
    /// Only from the material's projector.
    Projected,
    /// None, as an image plane, which shows its own source.
    Source,
}

/// Why a `projector` input does nothing.
const PROJECTOR_WITHOUT_TEXTURE: &str = "a `projector` needs a `texture` to project";

/// The projector that the camera of the scene `projector` gives the node `node_id`, a node `N`,
/// for projecting `raster`, at the frame.
fn projector_of<N: crate::node::JsonNode>(
    cx: &mut FrameCx<'_>,
    node_id: NodeId,
    projector: OutputRef,
    occlusion: bool,
    raster: &Raster,
) -> crate::Result<Projector> {
    let camera = find_camera::<N>(cx, node_id, projector.node)?.unwrap_or_default();
    let size = raster.shown_size();
    Ok(Projector {
        camera,
        aspect: size.width.max(1) as f32 / size.height.max(1) as f32,
        occlusion,
    })
}

/// Part of an object's indices, and the `material_3d` that shades it, or `None` for the object's
/// default material.
type Face = (Range<u32>, Option<OutputRef>);

/// The runs of `faces`, in order, with neighbours that take the same material joined and faces
/// without indices left out.
fn runs(faces: impl IntoIterator<Item = Face>) -> Vec<Face> {
    let mut runs: Vec<Face> = Vec::new();
    for (indices, material) in faces {
        if indices.is_empty() {
            continue;
        }
        match runs.last_mut() {
            Some((run, last)) if *last == material => run.end = indices.end,
            _ => runs.push((indices, material)),
        }
    }
    runs
}

/// The faces of a box, in the order its indices draw them, with the material each takes: its own
/// input, or `material`. `None` when no face has an input of its own.
fn box_faces(shape: &Shape3d) -> Option<Vec<Face>> {
    let own = |face| match face {
        BoxFace::Top => shape.top_material,
        BoxFace::Bottom => shape.bottom_material,
        BoxFace::Left => shape.left_material,
        BoxFace::Right => shape.right_material,
        BoxFace::Front => shape.front_material,
        BoxFace::Back => shape.back_material,
    };
    BoxFace::ALL
        .iter()
        .any(|&face| own(face).is_some())
        .then(|| {
            BoxFace::ALL
                .iter()
                .map(|&face| (face.indices(), own(face).or(shape.material)))
                .collect()
        })
}

/// The runs of a solid whose indices draw its side walls up to `caps_start` and its caps after,
/// as shaded by `side_material`, or `material` where it has none, and `material`.
fn side_runs(
    material: Option<OutputRef>,
    side_material: Option<OutputRef>,
    caps_start: u32,
    index_count: u32,
) -> Vec<Face> {
    runs([
        (0..caps_start, side_material.or(material)),
        (caps_start..index_count, material),
    ])
}

/// The first of a shape's face inputs that is wired, by name.
fn wired_face_input(shape: &Shape3d) -> Option<&'static str> {
    [
        ("top_material", shape.top_material),
        ("bottom_material", shape.bottom_material),
        ("left_material", shape.left_material),
        ("right_material", shape.right_material),
        ("front_material", shape.front_material),
        ("back_material", shape.back_material),
    ]
    .into_iter()
    .find_map(|(name, material)| material.map(|_| name))
}

/// The frames, both ends included, around `frame` on which a model plays a clip that spans `span`
/// seconds as `params` say, at `fps`, and shows the same pose. A looping clip never does, and a
/// clip without a span, or a composition without a frame rate, always does.
fn held_frames(
    span: Option<(f32, f32)>,
    params: &super::Model3dParams,
    fps: f64,
    frame: f64,
) -> (f64, f64) {
    let everywhere = (f64::NEG_INFINITY, f64::INFINITY);
    let Some((start, end)) = span else {
        return everywhere;
    };
    if fps <= 0.0 {
        return everywhere;
    }
    if params.animation_loop || params.animation_speed == 0.0 {
        return (f64::INFINITY, f64::NEG_INFINITY);
    }
    // Where the clip's time is `time`, on the frame axis.
    let at = |time: f32| (f64::from(time) - params.animation_offset) / params.animation_speed * fps;
    // The pose holds from the frame the clip's end reaches, or its start when it plays backwards,
    // onwards, and up to the frame the other bound reaches.
    let (hold_from, hold_to) = if params.animation_speed > 0.0 {
        (at(end), at(start))
    } else {
        (at(start), at(end))
    };
    // A frame is held once its time is clear of the bounds' rounding to `f32`.
    let margin = |bound: f64| 1e-3 + 1e-6 * bound.abs();
    if frame >= hold_from + margin(hold_from) {
        (hold_from + margin(hold_from), f64::INFINITY)
    } else if frame <= hold_to - margin(hold_to) {
        (f64::NEG_INFINITY, hold_to - margin(hold_to))
    } else {
        (f64::INFINITY, f64::NEG_INFINITY)
    }
}

/// How a model's `material` shades `primitive`, reading the model's `textures`.
fn model_surface(
    material: &Material,
    textures: &[TexRef],
    primitive: &lumen_3d::model::Primitive,
    params: &super::Model3dParams,
) -> Surface<TexRef> {
    Surface {
        base_color: material.base_color,
        texture: None,
        projector: None,
        nearest: false,
        // Reading checked that every map names one of the model's textures.
        maps: material.maps.map(|&texture| textures[texture]),
        map_uvs: material.map_uvs,
        vertex_colors: primitive.vertex_colors,
        metallic: material.metallic,
        roughness: material.roughness,
        emissive: material.emissive,
        normal_scale: material.normal_scale,
        occlusion_strength: material.occlusion_strength,
        sheen_color: material.sheen_color,
        sheen_roughness: material.sheen_roughness,
        blending: material.blending,
        unlit: material.unlit,
        double_sided: material.double_sided,
        flat_normals: primitive.flat_normals,
        cast_shadows: params.cast_shadows,
        receive_shadows: params.receive_shadows,
        unlit_shadows: 0.0,
        shadow_catcher: false,
    }
}

/// How `wired`, the surface of the material wired into a model's `material`, shades `primitive`
/// in place of the model's own `material`, reading the model's `textures`: keeping that
/// material's colours as `params` say.
fn wired_model_surface(
    wired: Surface<TexRef>,
    material: &Material,
    textures: &[TexRef],
    primitive: &lumen_3d::model::Primitive,
    params: &super::Model3dParams,
) -> Surface<TexRef> {
    let mut surface = Surface {
        flat_normals: primitive.flat_normals,
        cast_shadows: wired.cast_shadows && params.cast_shadows,
        receive_shadows: wired.receive_shadows && params.receive_shadows,
        ..wired
    };
    if params.material_keep_color {
        let base = material.base_color;
        surface.base_color = [0, 1, 2, 3].map(|i| base[i] * wired.base_color[i]);
        surface.emissive = [0, 1, 2].map(|i| base[i] * wired.emissive[i]);
        surface.maps = Maps {
            base_color: material.maps.map(|&texture| textures[texture]).base_color,
            ..Maps::default()
        };
        surface.map_uvs = material.map_uvs;
        surface.vertex_colors = primitive.vertex_colors;
        if wired.blending == Blending::Opaque && !wired.shadow_catcher {
            surface.blending = material.blending;
        }
    }
    surface
}

fn model_error(node_id: NodeId, source: &str, details: impl std::fmt::Display) -> LumenError {
    RenderError::evaluating::<Model3d>(node_id, format!("model `{source}`: {details}")).into()
}

/// The object that draws all of `solid`, placed by `world`, and what it covers.
fn solid_object(
    world: Mat4,
    surface: Surface<TexRef>,
    solid: super::solid_mesh::SolidMesh,
) -> (Object<GpuMesh, TexRef>, Extent) {
    let local = solid.bounds;
    let object = Object {
        world,
        mesh: solid.mesh,
        first_index: 0,
        index_count: solid.index_count,
        surface,
        center: world.transform_point3((local.min + local.max) * 0.5),
        first_joint: None,
        morph: None,
        bounds: Bounds::EMPTY,
        part: None,
        instanced: None,
        matte: None,
    };
    (object, Extent::Local(local))
}

/// The model `source` names, loaded once and counted as drawn this frame, as the node `node_id`
/// reads it.
fn open_model(cx: &mut FrameCx<'_>, node_id: NodeId, source: &str) -> crate::Result<LoadedModel> {
    let at = cx.node_param(node_id, "source");
    let in_node = |error: MediaError| {
        LumenError::from(error).media_used_as(&[AssetKind::Model], || at.clone())
    };
    let media = cx.media().ok_or_else(|| {
        in_node(MediaError::source_not_found(
            source,
            "this render has no media store",
        ))
    })?;
    let (identity, resolver) = resolve_as::<ModelFile>(media, source).map_err(in_node)?;
    let tick = cx.tick();
    let (rec, cache) = cx.scene_cache();
    let model = cache
        .model(rec, tick, source, (&identity, &*resolver))
        .map_err(in_node)?;
    cx.drew_model(identity.as_str());
    cx.read_source(AssetKind::Model, source, Some(&identity));
    Ok(model)
}

/// The composition time in seconds that a model's clip plays from.
fn model_seconds(expr: &crate::expr::ExpressionContext<'_>) -> f64 {
    if expr.fps > 0.0 {
        expr.frame / f64::from(expr.fps)
    } else {
        0.0
    }
}

/// `clip` of a model played as `params` say, `seconds` into the composition.
fn model_playback(
    clip: Option<usize>,
    params: &super::Model3dParams,
    seconds: f64,
) -> Option<Playback> {
    clip.map(|clip| Playback {
        clip,
        seconds: (seconds * params.animation_speed + params.animation_offset) as f32,
        looped: params.animation_loop,
    })
}

/// What an object covers before it is placed in the world, or for an instanced object, before its
/// copies' placements and their parent place it.
#[derive(Clone, Copy)]
enum Extent {
    /// Bounds its world matrix places.
    Local(Bounds),
    /// Within the bounds of one of the scene's posed skins.
    Skin(usize),
}

/// Where a scene node is: the scene whose graph holds it, and the clips that play the templates
/// it is in, from the scene of the `render_3d` walking it inward.
pub(crate) struct Within {
    scene: SceneId,
    clips: Vec<NodeId>,
}

/// The node that made an object, and what the object covers.
#[derive(Clone)]
struct Origin {
    node: NodeId,
    within: Arc<Within>,
    extent: Extent,
    /// Whether the object is a part after the first of one its node draws in several, such as
    /// the face of a box that has its own material.
    extra_part: bool,
}

/// A skin posed in the scene: where its joint matrices start in the scene's joints, the model
/// matrix they are placed by, its joints' bounds before posing, and the largest size of the
/// weights morphing the primitives it moves.
#[derive(Clone)]
struct PosedSkin {
    first_joint: usize,
    root: Mat4,
    joint_bounds: Arc<Vec<SkinBounds>>,
    skin: usize,
    weight: f32,
}

/// The scene a `render_3d` draws, as far as its nodes have been walked.
#[derive(Clone)]
pub(crate) struct Collected {
    pub(super) scene: Scene<GpuMesh, TexRef>,
    /// The node of each of the scene's lights.
    pub(super) light_nodes: Vec<NodeId>,
    /// The lists of placements instanced objects draw their copies from.
    pub(super) lists: Vec<CopyList>,
    /// Objects the scene draws, counting each copy.
    drawn: usize,
    /// One per object, from which [`Self::place_bounds`] works out its bounds.
    origins: Vec<Origin>,
    /// Every camera the scene holds, in the order they are reached, with the node of each and
    /// where it is. The first is the scene's camera.
    pub(super) cameras: Vec<(NodeId, Arc<Within>, Camera)>,
    skins: Vec<PosedSkin>,
    render_id: NodeId,
    /// Scene nodes walked, counting a node each time it is reached.
    reached: usize,
    /// Indices the objects draw in all.
    indices: u64,
    /// The rasters objects show, each with the output it is.
    pub(super) rasters: Vec<(OutputRef, Raster)>,
    /// The mesh of image planes, once the scene has one.
    pub(super) quad: Option<GpuMesh>,
    /// How many `instance_3d` nodes hold the scene being collected.
    nesting: u32,
    /// The most objects an `instance_3d` may bring the scene to, which is what the nodes holding it
    /// leave room for once they have copied it.
    instance_room: usize,
    /// The names of the render's mattes, which objects' `matte` params pick a channel by.
    mattes: Arc<MatteNames>,
    /// The channel objects that name no matte of their own take, from the group holding the scene.
    inherited_matte: Option<u8>,
    /// Where the nodes being walked are.
    within: Arc<Within>,
}

impl Collected {
    /// An empty scene for `render_id`, a `render_3d` of the graph of `scene`.
    pub(super) fn new(render_id: NodeId, scene: SceneId, mattes: Arc<MatteNames>) -> Self {
        Self {
            scene: Scene::default(),
            light_nodes: Vec::new(),
            lists: Vec::new(),
            drawn: 0,
            origins: Vec::new(),
            cameras: Vec::new(),
            skins: Vec::new(),
            render_id,
            reached: 0,
            indices: 0,
            rasters: Vec::new(),
            quad: None,
            nesting: 0,
            instance_room: MAX_SCENE_NODES,
            mattes,
            inherited_matte: None,
            within: Arc::new(Within {
                scene,
                clips: Vec::new(),
            }),
        }
    }

    /// An empty scene for a node of this one to collect its input scene into, giving the objects
    /// that name no matte `matte`.
    pub(super) fn nested(&self, matte: Option<u8>) -> Self {
        let mut inner = Self::new(self.render_id, self.within.scene, self.mattes.clone());
        inner.reached = self.reached;
        inner.nesting = self.nesting + 1;
        inner.inherited_matte = matte;
        inner.within = self.within.clone();
        inner
    }

    /// The names of the render's mattes that no object takes.
    pub(super) fn unused_mattes(&self) -> impl Iterator<Item = &str> {
        self.mattes
            .0
            .iter()
            .enumerate()
            .filter_map(|(index, name)| {
                let used = self
                    .scene
                    .objects
                    .iter()
                    .any(|object| object.matte == u8::try_from(index).ok());
                (!used).then_some(name.as_str())
            })
    }

    /// Adds `object`, which `node` made.
    fn push(&mut self, node: NodeId, object: Object<GpuMesh, TexRef>, extent: Extent) {
        self.indices += u64::from(object.index_count);
        self.drawn += 1;
        self.scene.objects.push(object);
        self.origins.push(Origin {
            node,
            within: self.within.clone(),
            extent,
            extra_part: false,
        });
    }

    /// Adds the object that draws `solid`, placed by `world`.
    fn push_solid(
        &mut self,
        node: NodeId,
        world: Mat4,
        surface: Surface<TexRef>,
        solid: super::solid_mesh::SolidMesh,
    ) {
        let (object, extent) = solid_object(world, surface, solid);
        self.push(node, object, extent);
    }

    /// The surface the `material_3d` wired into `object`'s `material` input gives it, evaluated at
    /// the frame, or `unwired`, `object`'s material when none is, with the material's texture as
    /// `shows` allows; a texture it can't show fails. Errors in the params name the material node.
    fn material_surface<N: crate::node::JsonNode>(
        &mut self,
        cx: &mut FrameCx<'_>,
        object: NodeId,
        material: Option<OutputRef>,
        unwired: Material3dParams,
        shows: Shows,
    ) -> crate::Result<Surface<TexRef>> {
        let Some(material_id) = material.map(|material| material.node) else {
            return surface::<N>(object, &unwired);
        };
        let (material, params) = wired_material::<N>(cx, object, material_id)?;
        self.wired_surface::<N>(cx, object, material, &params, shows)
    }

    /// The surface `material`, wired into `object` and evaluated to `params`, gives it, with the
    /// material's texture as `shows` allows; a texture it can't show fails.
    fn wired_surface<N: crate::node::JsonNode>(
        &mut self,
        cx: &mut FrameCx<'_>,
        object: NodeId,
        material: &super::Material3d,
        params: &Material3dParams,
        shows: Shows,
    ) -> crate::Result<Surface<TexRef>> {
        let material_id = material.id;
        let mut surface = surface::<super::Material3d>(material_id, params)?;
        let Some(texture) = material.texture else {
            if material.projector.is_some() {
                return Err(RenderError::evaluating::<super::Material3d>(
                    material_id,
                    PROJECTOR_WITHOUT_TEXTURE,
                )
                .into());
            }
            return Ok(surface);
        };
        let refused = match (shows, material.projector) {
            (Shows::Source, _) => Some(format!(
                "{} shows its `source`, so it can't show the `texture` of material_3d node \
                 {material_id}",
                N::KIND
            )),
            (Shows::Projected, None) => Some(format!(
                "{} can't show the `texture` of material_3d node {material_id}; only a shape_3d \
                 or a model_3d shows one, or any object when the material has a `projector`",
                N::KIND
            )),
            _ => None,
        };
        if let Some(details) = refused {
            return Err(RenderError::evaluating::<N>(object, details).into());
        }
        let raster = cx.input_native(texture)?;
        self.rasters.push((texture, raster));
        surface.texture = Some(raster.tex);
        surface.nearest = params.sampling == RasterSampling::Nearest;
        if let Some(projector) = material.projector {
            surface.projector = Some(projector_of::<super::Material3d>(
                cx,
                material_id,
                projector,
                params.projector_occlusion,
                &raster,
            )?);
        }
        Ok(surface)
    }

    /// Adds `object` once for each of `runs`, drawing the indices the run covers with the run's
    /// material, or the node's default one where it has none.
    fn push_runs<N: crate::node::JsonNode>(
        &mut self,
        cx: &mut FrameCx<'_>,
        node_id: NodeId,
        object: Object<GpuMesh, TexRef>,
        extent: Extent,
        runs: Vec<Face>,
    ) -> crate::Result<()> {
        for (part, (indices, material)) in runs.into_iter().enumerate() {
            let surface = self.material_surface::<N>(
                cx,
                node_id,
                material,
                Material3dParams::default(),
                Shows::Projected,
            )?;
            self.push(
                node_id,
                Object {
                    first_index: indices.start,
                    index_count: indices.len() as u32,
                    surface,
                    ..object.clone()
                },
                extent,
            );
            self.origins.last_mut().expect("just pushed").extra_part = part > 0;
        }
        Ok(())
    }

    /// Sets every object's bounds in the world, which only shadows need: each skin's from the
    /// joints that move its vertices, once for every object it moves, and an instanced object's
    /// around all its copies.
    pub(super) fn place_bounds(&mut self) {
        let singles = self.single_bounds();
        for (object, bounds) in self.scene.objects.iter_mut().zip(singles) {
            object.bounds = match object.instanced {
                None => bounds,
                Some(copies) => self.lists[copies.list as usize]
                    .source
                    .bounds(bounds, (copies.first, copies.count))
                    .transformed(&copies.parent),
            };
        }
    }

    /// What each object covers in the world, an instanced object's before its copies place it.
    pub(super) fn single_bounds(&self) -> Vec<Bounds> {
        let joints = &self.scene.joints;
        let skins: Vec<Bounds> = self
            .skins
            .iter()
            .map(|skin| {
                let Some(bounds) = skin.joint_bounds.get(skin.skin) else {
                    return Bounds::EMPTY;
                };
                let posed = joints.get(skin.first_joint..).unwrap_or_default();
                bounds
                    .joints
                    .iter()
                    .zip(posed)
                    .filter(|(reach, _)| !reach.still.is_empty())
                    .fold(
                        bounds.unmoved.at(skin.weight).transformed(&skin.root),
                        |all, (reach, joint)| {
                            all.union(reach.at(skin.weight).transformed(&(skin.root * *joint)))
                        },
                    )
            })
            .collect();
        self.scene
            .objects
            .iter()
            .zip(&self.origins)
            .map(|(object, origin)| match origin.extent {
                Extent::Local(bounds) => bounds.transformed(&object.world),
                Extent::Skin(skin) => skins[skin],
            })
            .collect()
    }

    /// Adds the scene `node_id` outputs, walking its nodes depth first in input order. A scene
    /// that reaches more than [`MAX_SCENE_NODES`] nodes fails as soon as it does, before a node
    /// wired in many times over can expand much further.
    pub(super) fn add(&mut self, cx: &mut FrameCx<'_>, node_id: NodeId) -> crate::Result<()> {
        self.add_placed(cx, node_id, Mat4::IDENTITY, self.inherited_matte)
    }

    /// [`Self::add`] for a scene placed by `parent`, whose objects that name no matte take
    /// `matte`.
    fn add_placed(
        &mut self,
        cx: &mut FrameCx<'_>,
        node_id: NodeId,
        parent: Mat4,
        matte: Option<u8>,
    ) -> crate::Result<()> {
        // Each node still to walk, with the transform its parents place it by and the matte channel
        // they give objects that name none.
        let mut pending = vec![(node_id, parent, matte)];
        while let Some((node_id, parent, inherited)) = pending.pop() {
            self.reached += 1;
            if self.reached > MAX_SCENE_NODES {
                return Err(super::render::render_error(
                    self.render_id,
                    format!(
                        "the scene expands to more than {MAX_SCENE_NODES} nodes, counting a \
                         node each time it is reached"
                    ),
                ));
            }
            let node = cx.node(node_id).ok_or(RenderError::MissingNode {
                at: crate::error::At::node(node_id),
            })?;
            if let NodeKind::Merge3d(merge) = node
                && !merge.visible(&cx.expr())?
            {
                continue;
            }
            let matte = self.matte_of(cx, node)?.unwrap_or(inherited);
            let first = self.scene.objects.len();
            let children = cx.time_node(node, |cx| self.add_node(cx, node, parent, matte));
            if let Some(children) = children? {
                pending.extend(
                    children
                        .into_iter()
                        .rev()
                        .map(|(child, world)| (child, world, matte)),
                );
            }
            // A group's objects have taken their channels as their own nodes were walked.
            if !matches!(
                node,
                NodeKind::Instance3d(_) | NodeKind::Particles3d(_) | NodeKind::Clip(_)
            ) {
                for object in &mut self.scene.objects[first..] {
                    object.matte = matte;
                }
            }
        }
        Ok(())
    }

    /// The matte channel `node` gives its objects by its own `matte` param, `Some(None)` for a name
    /// the render doesn't list, or `None` when it names none.
    fn matte_of(&self, cx: &FrameCx<'_>, node: &NodeKind) -> crate::Result<Option<Option<u8>>> {
        let matte = match node {
            NodeKind::Shape3d(node) => &node.params.matte,
            NodeKind::ImagePlane3d(node) => &node.params.matte,
            NodeKind::Model3d(node) => &node.params.matte,
            NodeKind::Text3d(node) => &node.params.matte,
            NodeKind::Extrude3d(node) => &node.params.matte,
            NodeKind::Lathe3d(node) => &node.params.matte,
            NodeKind::Instance3d(node) => &node.params.matte,
            NodeKind::Particles3d(node) => &node.params.matte,
            NodeKind::Merge3d(node) => &node.params.matte,
            _ => return Ok(None),
        };
        let expr = cx.expr();
        let name = DelegateEvalContext::new(node.id(), &expr).eval_field("matte", matte)?;
        Ok((!name.is_empty()).then(|| self.mattes.channel(&name)))
    }

    /// Adds what `node_id`, placed by `parent`, outputs itself, and returns the nodes a group
    /// places, with the transform it places them by. A node holding a scene of its own gives the
    /// objects in it that name no matte `matte`.
    fn add_node(
        &mut self,
        cx: &mut FrameCx<'_>,
        node: &NodeKind,
        parent: Mat4,
        matte: Option<u8>,
    ) -> crate::Result<Option<Vec<(NodeId, Mat4)>>> {
        let node_id = node.id();
        let expr = cx.expr();
        let ctx = DelegateEvalContext::new(node_id, &expr);
        match node {
            NodeKind::Merge3d(merge) => {
                let world = parent * placement(&merge.params.placement.eval(&ctx)?).matrix();
                return Ok(Some(
                    merge
                        .objects
                        .iter()
                        .map(|object| (object.node, world))
                        .collect(),
                ));
            }
            NodeKind::Instance3d(instance) => self.add_instances(cx, instance, parent, matte)?,
            NodeKind::Particles3d(particles) => self.add_particles(cx, particles, parent, matte)?,
            NodeKind::Clip(clip) => {
                let clips = [self.within.clips.as_slice(), &[clip.id]].concat();
                cx.walk_clip(clip, |cx, output| {
                    let within = Within {
                        scene: cx.scene_id(),
                        clips,
                    };
                    let outer = std::mem::replace(&mut self.within, Arc::new(within));
                    let added = self.add_placed(cx, output, parent, matte);
                    self.within = outer;
                    added
                })?;
            }
            NodeKind::Shape3d(shape) => {
                let params = shape.params.eval(&ctx)?;
                let size = vec3(params.size).max(Vec3::ZERO);
                let world = parent * placement(&params.placement).matrix() * Mat4::from_scale(size);
                let faces = box_faces(shape);
                if params.shape != Shape3dKind::Box
                    && let Some(input) = wired_face_input(shape)
                {
                    return Err(RenderError::evaluating::<Shape3d>(
                        node_id,
                        format!(
                            "input `{input}` is for a box, but `shape` is {:?}",
                            params.shape
                        ),
                    )
                    .into());
                }
                let surface = match faces {
                    Some(_) => Surface::default(),
                    None => self.shape_surface(cx, node_id, shape.material)?,
                };
                let (rec, cache) = cx.scene_cache();
                let (mesh, index_count) = cache.shape(rec, params.shape);
                let object = Object {
                    world,
                    mesh,
                    first_index: 0,
                    index_count,
                    surface,
                    center: world.transform_point3(Vec3::ZERO),
                    first_joint: None,
                    morph: None,
                    bounds: Bounds::EMPTY,
                    part: None,
                    instanced: None,
                    matte: None,
                };
                match faces {
                    None => self.push(node_id, object, Extent::Local(UNIT_BOUNDS)),
                    Some(faces) => {
                        for (part, (indices, material)) in runs(faces).into_iter().enumerate() {
                            let surface = self.shape_surface(cx, node_id, material)?;
                            self.push(
                                node_id,
                                Object {
                                    first_index: indices.start,
                                    index_count: indices.len() as u32,
                                    surface,
                                    ..object.clone()
                                },
                                Extent::Local(UNIT_BOUNDS),
                            );
                            self.origins.last_mut().expect("just pushed").extra_part = part > 0;
                        }
                    }
                }
            }
            NodeKind::Text3d(text) => {
                let params = text.params.eval(&ctx)?;
                let world = parent * placement(&params.placement).matrix();
                let surface = match text.side_material {
                    Some(_) => Surface::default(),
                    None => self.material_surface::<super::Text3d>(
                        cx,
                        node_id,
                        text.material,
                        Material3dParams::default(),
                        Shows::Projected,
                    )?,
                };
                let mesh = super::text_mesh::text_mesh(cx, node_id, &params).map_err(|error| {
                    error
                        .media_used_as(&[AssetKind::Font], || cx.node_param(node_id, "font_family"))
                })?;
                if let Some(mesh) = mesh {
                    let local = mesh.bounds;
                    let object = Object {
                        world,
                        mesh: mesh.mesh,
                        first_index: 0,
                        index_count: mesh.index_count,
                        surface,
                        center: world.transform_point3((local.min + local.max) * 0.5),
                        first_joint: None,
                        morph: None,
                        bounds: Bounds::EMPTY,
                        part: None,
                        instanced: None,
                        matte: None,
                    };
                    match text.side_material {
                        None => self.push(node_id, object, Extent::Local(local)),
                        Some(_) => self.push_runs::<super::Text3d>(
                            cx,
                            node_id,
                            object,
                            Extent::Local(local),
                            side_runs(
                                text.material,
                                text.side_material,
                                mesh.caps_start,
                                mesh.index_count,
                            ),
                        )?,
                    }
                }
            }
            NodeKind::Extrude3d(extrude) => {
                let params = extrude.params.eval(&ctx)?;
                let geometry = required_input(node_id, "geometry", extrude.geometry)?;
                let world = parent * placement(&params.placement).matrix();
                let surface = match extrude.side_material {
                    Some(_) => Surface::default(),
                    None => self.material_surface::<super::Extrude3d>(
                        cx,
                        node_id,
                        extrude.material,
                        Material3dParams::default(),
                        Shows::Projected,
                    )?,
                };
                if let Some((solid, depth)) =
                    super::solid_mesh::extrude_mesh(cx, node_id, geometry.node, &params)?
                {
                    let world = world * Mat4::from_scale(Vec3::new(1.0, 1.0, depth));
                    match extrude.side_material {
                        None => self.push_solid(node_id, world, surface, solid),
                        Some(_) => {
                            let (object, extent) = solid_object(world, surface, solid);
                            self.push_runs::<super::Extrude3d>(
                                cx,
                                node_id,
                                object,
                                extent,
                                side_runs(
                                    extrude.material,
                                    extrude.side_material,
                                    solid.caps_start,
                                    solid.index_count,
                                ),
                            )?;
                        }
                    }
                }
            }
            NodeKind::Lathe3d(lathe) => {
                let params = lathe.params.eval(&ctx)?;
                let geometry = required_input(node_id, "geometry", lathe.geometry)?;
                let world = parent * placement(&params.placement).matrix();
                let surface = self.material_surface::<super::Lathe3d>(
                    cx,
                    node_id,
                    lathe.material,
                    Material3dParams::default(),
                    Shows::Projected,
                )?;
                if let Some(solid) =
                    super::solid_mesh::lathe_mesh(cx, node_id, geometry.node, &params)?
                {
                    self.push_solid(node_id, world, surface, solid);
                }
            }
            NodeKind::ImagePlane3d(plane) => {
                let params = plane.params.eval(&ctx)?;
                let source_node = required_input(node_id, "source", plane.source)?;
                let source = cx.input_native_reduced(source_node)?;
                let display = source.shown_size();
                let part = match params.region.0 {
                    Some(region) => {
                        match plane_part(display, device_rect(region, cx.pixel_scale())) {
                            Some(part) => part.fractions(display),
                            None => return Ok(None),
                        }
                    }
                    None => None,
                };
                self.rasters.push((source_node, source));
                let scale = lumen_3d::plane_scale(
                    params.width.max(0.0) as f32,
                    (display.width, display.height),
                );
                let world =
                    parent * placement(&params.placement).matrix() * Mat4::from_scale(scale);
                let mut surface = self.material_surface::<super::ImagePlane3d>(
                    cx,
                    node_id,
                    plane.material,
                    Material3dParams::flat(),
                    Shows::Source,
                )?;
                // A raster has transparent texels whatever its opacity, so a plane blends unless
                // told it has none or its material masks. A shadow catcher keeps its alpha, which
                // sets its coverage.
                if !matches!(surface.blending, Blending::Mask { .. }) {
                    surface.blending = if params.opaque && !surface.shadow_catcher {
                        Blending::Opaque
                    } else {
                        Blending::Blend
                    };
                }
                surface.texture = Some(source.tex);
                surface.nearest = params.sampling == RasterSampling::Nearest;
                let (rec, cache) = cx.scene_cache();
                let (mesh, index_count) = cache.quad(rec);
                self.quad = Some(mesh);
                let [left, top, right, bottom] = part.unwrap_or([0.0, 0.0, 1.0, 1.0]);
                let local = Bounds {
                    min: Vec3::new(left - 0.5, 0.5 - bottom, 0.0),
                    max: Vec3::new(right - 0.5, 0.5 - top, 0.0),
                };
                self.push(
                    node_id,
                    Object {
                        world,
                        mesh,
                        first_index: 0,
                        index_count,
                        surface,
                        center: world.transform_point3((local.min + local.max) * 0.5),
                        first_joint: None,
                        morph: None,
                        bounds: Bounds::EMPTY,
                        part,
                        instanced: None,
                        matte: None,
                    },
                    Extent::Local(local),
                );
            }
            NodeKind::Model3d(model) => {
                let params = model.params.eval(&ctx)?;
                self.add_model(cx, model, params, model_seconds(&expr), parent)?;
            }
            NodeKind::Camera3d(camera) => {
                let params = camera.params.eval(&ctx)?;
                let camera = camera::camera_3d(node_id, &params, parent)?;
                self.scene.camera.get_or_insert(camera);
                self.cameras.push((node_id, self.within.clone(), camera));
            }
            NodeKind::Light3d(light) => {
                let params = light.params.eval(&ctx)?;
                let [r, g, b, _] = linear_color(params.color);
                let light = Light::new(
                    match params.light {
                        Light3dKind::Directional => LightKind::Directional,
                        Light3dKind::Point => LightKind::Point,
                        Light3dKind::Spot => LightKind::Spot,
                        Light3dKind::Ambient => LightKind::Ambient,
                    },
                    Vec3::new(r, g, b) * params.intensity as f32,
                    parent * pose(&params.pose).matrix(),
                    params.range as f32,
                    params.spot_angle as f32,
                    params.spot_softness as f32,
                );
                self.scene.lights.push(Light {
                    shadow: params.cast_shadows.then(|| Shadow {
                        softness: (params.shadow_softness as f32).max(0.0),
                        distance: (params.shadow_distance as f32).max(MIN_SHADOW_DISTANCE),
                    }),
                    ..light
                });
                self.light_nodes.push(node_id);
            }
            // Validation keeps rasters out of scene inputs.
            _ => {
                return Err(LumenError::from(
                    RenderError::evaluating::<super::Render3d>(
                        node_id,
                        "a scene input takes scene nodes, not a raster",
                    ),
                ));
            }
        }
        Ok(None)
    }

    /// The surface of the `shape_3d` `node_id`, which shows its material's texture.
    fn shape_surface(
        &mut self,
        cx: &mut FrameCx<'_>,
        node_id: NodeId,
        material: Option<OutputRef>,
    ) -> crate::Result<Surface<TexRef>> {
        self.material_surface::<Shape3d>(
            cx,
            node_id,
            material,
            Material3dParams::default(),
            Shows::Texture,
        )
    }

    /// Adds the primitives of `node`'s model, posed `seconds` into the composition's clip.
    fn add_model(
        &mut self,
        cx: &mut FrameCx<'_>,
        node: &Model3d,
        params: super::Model3dParams,
        seconds: f64,
        parent: Mat4,
    ) -> crate::Result<()> {
        let source = params.source.as_str();
        let error = |details: String| model_error(node.id, source, details);
        let model = open_model(cx, node.id, source)?;
        let scene = &model.scene;
        if scene.skipped_primitives() > 0 {
            cx.warn(
                node.id,
                crate::error::WarningKind::ModelPrimitivesSkipped {
                    model: source.to_string(),
                    count: scene.skipped_primitives(),
                },
            );
        }
        let clip = scene.animation(&params.animation).map_err(error)?;
        let variant = scene.variant(&params.variant).unwrap_or_else(|details| {
            cx.warn(
                node.id,
                crate::error::WarningKind::ModelVariantUnknown {
                    model: source.to_string(),
                    details,
                },
            );
            None
        });
        let camera = scene.camera(&params.camera).map_err(error)?;
        if node.projector.is_some() && node.texture.is_none() {
            return Err(
                RenderError::evaluating::<Model3d>(node.id, PROJECTOR_WITHOUT_TEXTURE).into(),
            );
        }
        let replaced = match (params.texture_material.as_str(), node.texture) {
            ("", None) => None,
            ("", Some(_)) => {
                return Err(error(
                    "a `texture` input needs `texture_material` to name the material it shows on"
                        .to_string(),
                ));
            }
            (name, texture) => {
                let material = scene.material(name).map_err(error)?;
                match texture {
                    Some(texture) => {
                        let raster = cx.input_native(texture)?;
                        self.rasters.push((texture, raster));
                        let projector = node
                            .projector
                            .map(|projector| {
                                projector_of::<Model3d>(
                                    cx,
                                    node.id,
                                    projector,
                                    params.projector_occlusion,
                                    &raster,
                                )
                            })
                            .transpose()?;
                        Some((material, raster.tex, projector))
                    }
                    None => None,
                }
            }
        };
        let wired = match node.material {
            Some(material) => {
                let (material, mut wired) = wired_material::<Model3d>(cx, node.id, material.node)?;
                if params.material_keep_color {
                    wired.color = [255; 4];
                }
                Some(self.wired_surface::<Model3d>(
                    cx,
                    node.id,
                    material,
                    &wired,
                    Shows::Texture,
                )?)
            }
            None => None,
        };
        if self.drawn + scene.draw_count() > MAX_SCENE_NODES {
            return Err(super::render::render_error(
                self.render_id,
                format!("the scene draws more than {MAX_SCENE_NODES} objects"),
            ));
        }

        let playback = model_playback(clip, &params, seconds);
        if let Some(clip) = clip
            && node.animates()
        {
            cx.held_on(held_frames(
                scene.clip_span(clip),
                &params,
                f64::from(cx.expr().fps),
                cx.frame_time().value(),
            ));
        }
        let pose = scene.pose(playback);
        let first_joint = self.scene.joints.len();
        if first_joint + pose.joints.len() > MAX_SCENE_JOINTS {
            return Err(super::render::render_error(
                self.render_id,
                format!(
                    "the scene's skinned models have more than {MAX_SCENE_JOINTS} joints together"
                ),
            ));
        }
        let first_weight = self.scene.weights.len();
        if first_weight + pose.weights.len() > MAX_SCENE_WEIGHTS {
            return Err(super::render::render_error(
                self.render_id,
                format!(
                    "the scene's morphed models have more than {MAX_SCENE_WEIGHTS} morph target \
                     weights together"
                ),
            ));
        }
        self.scene.weights.extend_from_slice(&pose.weights);
        let root = parent * placement(&params.placement).matrix();
        if params.lights {
            self.scene
                .lights
                .extend(pose.lights.iter().map(|light| light.placed(&root)));
            self.light_nodes
                .extend(std::iter::repeat_n(node.id, pose.lights.len()));
        }
        if let Some(camera) = camera
            && let Some(camera) = camera::model_camera(scene, &pose, camera, root)
        {
            self.scene.camera.get_or_insert(camera);
            self.cameras.push((node.id, self.within.clone(), camera));
        }
        // Each skin's joint matrices start, in the pose, at the first joint of the primitives it
        // moves, and later skins' start later.
        let first_skin = self.skins.len();
        self.skins
            .extend(pose.skins.iter().map(|&(skin, start)| PosedSkin {
                first_joint: first_joint + start as usize,
                root,
                joint_bounds: model.joint_bounds.clone(),
                skin,
                weight: 0.0,
            }));
        let skin_of = |start: u32| {
            pose.skins
                .binary_search_by_key(&start, |&(_, first)| first)
                .ok()
                .map(|index| first_skin + index)
        };
        self.scene.joints.extend(pose.joints.iter().copied());
        let default = Material::default();
        for posed in &pose.primitives {
            let primitive = posed.primitive;
            let weight = pose.weight_scale(posed);
            let index = scene.material_of(&primitive, variant);
            let material = index
                .and_then(|index| scene.materials().get(index))
                .unwrap_or(&default);
            let mut surface = match wired {
                Some(wired) => {
                    wired_model_surface(wired, material, &model.textures, &primitive, &params)
                }
                None => model_surface(material, &model.textures, &primitive, &params),
            };
            if let Some((replaced, raster, projector)) = replaced
                && index == Some(replaced)
            {
                surface = Surface {
                    texture: Some(raster),
                    projector,
                    unlit: true,
                    blending: material.blending,
                    double_sided: material.double_sided,
                    cast_shadows: params.cast_shadows,
                    receive_shadows: params.receive_shadows,
                    ..Surface::default()
                };
            }
            let local = model
                .bounds
                .get(&(primitive.first_index, primitive.index_count))
                .map_or(Bounds::EMPTY, |reach| reach.at(weight));
            // A skinned primitive's joints place it within the model, so only the model is placed.
            let world = match posed.first_joint {
                Some(_) => root,
                None => root * posed.world,
            };
            let extent = match posed.first_joint.and_then(skin_of) {
                Some(skin) => {
                    let posed_skin = &mut self.skins[skin];
                    posed_skin.weight = posed_skin.weight.max(weight);
                    Extent::Skin(skin)
                }
                None => Extent::Local(local),
            };
            self.push(
                node.id,
                Object {
                    world,
                    mesh: model.mesh,
                    first_index: primitive.first_index,
                    index_count: primitive.index_count,
                    surface,
                    center: world.transform_point3(primitive.center),
                    first_joint: posed.first_joint.map(|joint| joint + first_joint as u32),
                    morph: primitive
                        .morph
                        .zip(posed.first_weight)
                        .map(|(morph, weight)| (morph, weight + first_weight as u32)),
                    bounds: Bounds::EMPTY,
                    part: None,
                    instanced: None,
                    matte: None,
                },
                extent,
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use lumen_3d::model::{Model, ModelError};

    use lumen_gpu::Size;

    use super::{PlanePart, held_frames, model_failure, plane_part};
    use crate::error::MediaReason;
    use crate::media::AssetKind;
    use crate::node::scene::Model3dParams;

    fn clip(speed: f64, offset: f64, looped: bool) -> Model3dParams {
        Model3dParams {
            animation_speed: speed,
            animation_offset: offset,
            animation_loop: looped,
            ..Model3dParams::default()
        }
    }

    #[test]
    fn a_region_is_cut_off_at_the_raster_as_a_crop_is() {
        let size = Size::new(100, 50);
        let part = |region| plane_part(size, region);
        assert_eq!(part([10, 5, 20, 10]), Some(PlanePart([10, 5, 30, 15])));
        assert_eq!(part([-10, -5, 30, 10]), Some(PlanePart([0, 0, 20, 5])));
        assert_eq!(part([90, 40, 100, 100]), Some(PlanePart([90, 40, 100, 50])));
        assert_eq!(
            part([0, 0, i64::MAX, i64::MAX]),
            Some(PlanePart([0, 0, 100, 50]))
        );
        assert_eq!(part([100, 0, 10, 10]), None);
        assert_eq!(part([-30, 0, 20, 10]), None);
        assert_eq!(part([10, 10, 0, 10]), None);
        assert_eq!(part([10, 10, -5, 10]), None);
    }

    #[test]
    fn a_region_covers_the_fractions_of_the_raster_it_names() {
        let size = Size::new(100, 50);
        let part = plane_part(size, [25, 10, 50, 20]).expect("a region");
        assert_eq!(part.fractions(size), Some([0.25, 0.2, 0.75, 0.6]));
        let whole = plane_part(size, [-5, 0, 200, 50]).expect("a region");
        assert_eq!(whole.fractions(size), None);
    }

    #[test]
    fn a_pose_is_held_on_the_frames_the_clip_is_clear_of_its_keys() {
        let span = Some((0.5, 2.0));
        let held = |params: &Model3dParams, frame: f64| held_frames(span, params, 10.0, frame);
        let contains = |(from, to): (f64, f64), frame: f64| from <= frame && frame <= to;
        // Playing forwards, the clip is over from frame 20 and not begun up to frame 5.
        let forwards = clip(1.0, 0.0, false);
        assert!(contains(held(&forwards, 30.0), 21.0));
        assert!(!contains(held(&forwards, 30.0), 19.0));
        assert!(contains(held(&forwards, 3.0), 4.0));
        assert!(!contains(held(&forwards, 3.0), 6.0));
        assert!(
            !contains(held(&forwards, 12.0), 12.0),
            "a playing clip holds nothing"
        );
        // Twice as fast, with an offset of a second: over from frame 5, not begun up to frame -2.5.
        let quick = clip(2.0, 1.0, false);
        assert!(contains(held(&quick, 8.0), 5.5));
        assert!(!contains(held(&quick, 8.0), 4.5));
        assert!(contains(held(&quick, -5.0), -3.0));
        assert!(!contains(held(&quick, -5.0), -2.0));
        // Backwards, the clip is at its first key from frame -5 on and at its last up to frame -20.
        let backwards = clip(-1.0, 0.0, false);
        assert!(contains(held(&backwards, 0.0), 1.0));
        assert!(!contains(held(&backwards, 0.0), -6.0));
        assert!(contains(held(&backwards, -30.0), -21.0));
        assert!(!contains(held(&backwards, -10.0), -10.0));
        // A looped clip is never held, and one without keys, or frames, always is.
        assert!(!contains(held(&clip(1.0, 0.0, true), 30.0), 30.0));
        let everywhere = held_frames(None, &forwards, 10.0, 7.0);
        assert!(contains(everywhere, -1e9) && contains(everywhere, 1e9));
        let timeless = held_frames(span, &forwards, 0.0, 7.0);
        assert!(contains(timeless, 7.0));
    }

    /// What reading `bytes` as a binary glTF fails with: its code and the kind found.
    fn read_as_model(bytes: &[u8]) -> (&'static str, Option<AssetKind>) {
        let error = Model::from_glb(bytes).expect_err("not a readable model");
        let failure = model_failure("scene.glb", bytes, error);
        let failure = failure.failure().expect("a media failure");
        assert_eq!(failure.wanted, [AssetKind::Model]);
        assert_eq!(failure.source, "scene.glb");
        (failure.code(), failure.found)
    }

    #[test]
    fn a_model_that_cant_be_read_fails_by_what_the_file_is() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&[0; 32]);
        assert_eq!(
            read_as_model(&png),
            ("media.wrong_kind", Some(AssetKind::Image))
        );
        assert_eq!(
            read_as_model(br#"  {"asset": {"version": "2.0"}}"#),
            ("media.unsupported", None)
        );
        assert_eq!(
            read_as_model(b"nothing like a model at all"),
            ("media.decode", None)
        );
        // A file that only starts like JSON is not taken for a glTF document.
        for json in [
            &b"{garbage"[..],
            br#"{"name": "a", "version": "1.0"}"#,
            b"{",
        ] {
            assert_eq!(read_as_model(json), ("media.decode", None));
        }
        // A video or audio container is not a model, whichever it holds.
        assert_eq!(
            read_as_model(b"\0\0\0\x18ftypmp42\0\0\0\0"),
            ("media.wrong_kind", None)
        );
        assert_eq!(
            read_as_model(b"glTF\x02\0\0\0\xff\xff\xff\x7f"),
            ("media.decode", None)
        );
    }

    #[test]
    fn a_model_over_a_limit_reports_the_limit_and_the_size() {
        let error = model_failure(
            "scene.glb",
            b"glTF",
            ModelError::TooLarge {
                details: "the file is larger than the 512 MiB limit".to_string(),
                limit: 512 << 20,
                actual: Some(600 << 20),
            },
        );
        let failure = error.failure().unwrap();
        assert_eq!(failure.code(), "media.too_large");
        assert!(matches!(
            failure.reason,
            MediaReason::TooLarge { limit, actual: Some(actual), .. }
                if limit == 512 << 20 && actual == 600 << 20
        ));
    }
}
