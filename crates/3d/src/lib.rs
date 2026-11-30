//! Scene maths and mesh data for Lumen's 3D nodes, with nothing tied to a GPU: primitive meshes,
//! extruded outlines, lathed profiles, glTF models, environment maps, transforms, cameras, lights and their shadow maps, and the order and batches a frame's objects draw in.
//!
//! World units are metres, Y is up and cameras look down -Z.

mod bounds;
mod camera;
mod color;
mod draws;
pub mod environment;
mod extrude;
mod lathe;
mod light;
mod mesh;
pub mod model;
mod scene;
mod shadow;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod transform;

pub use bounds::Bounds;
pub use camera::{Camera, Lens, Projection, SENSOR_HEIGHT, focal_length};
pub use color::srgb_to_linear;
pub use draws::{DrawError, DrawKey, Draws, Row, Run};
pub use extrude::{ExtrudeLimit, ExtrudeLimits, Extruded, Extrusion, LimitExceeded, extrude};
pub use glam;
pub use lathe::{Lathe, LatheContour, LatheLimits, lathe};
pub use light::{Light, LightKind, Lighting, Shadow};
pub use mesh::{
    BoxFace, Mesh, MorphDelta, Primitive, SkinVertex, Vertex, VertexExtra, plane_scale,
};
pub use scene::{
    Blending, Filter, Instanced, MAP_SLOTS, MAX_PROJECTORS, MAX_SCENE_NODES, Map, MapUv, Maps,
    Morph, Object, Orientation, Projector, Sampler, Scene, Surface, Wrap,
};
pub use shadow::{MAX_FILTER_TEXELS, MAX_SHADOW_LIGHTS, ShadowAtlas, ShadowView, atlas_side};
pub use transform::{Transform, look_at, mirrors, normal_matrix, rotation};
