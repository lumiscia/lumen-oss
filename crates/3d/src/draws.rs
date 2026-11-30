//! The order a scene's objects draw in, and the runs of them one draw covers: consecutive objects
//! that bind the same mesh, textures and pipeline, laid out in one table whose rows a shader finds from the
//! vertex it is drawing.

use std::fmt;
use std::hash::Hash;

use foldhash::HashMap;
use glam::{Mat3, Mat4};

use crate::{Blending, MAX_SCENE_NODES, Maps, Object, normal_matrix};

/// What objects drawn together share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DrawKey<M, T> {
    pub blend: bool,
    pub masked: bool,
    pub shadow_catcher: bool,
    pub cast_shadows: bool,
    pub double_sided: bool,
    /// Whether the object's placement mirrors it, which turns the faces that point away.
    pub mirrored: bool,
    pub mesh: M,
    pub texture: Option<T>,
    pub nearest: bool,
    pub maps: Maps<T>,
    /// Drawn by a program with the sheen's shading, which other surfaces skip.
    pub sheen: bool,
}

impl<M: Copy, T: Copy> DrawKey<M, T> {
    fn of(object: &Object<M, T>) -> Self {
        Self {
            blend: object.surface.blending == Blending::Blend,
            masked: matches!(object.surface.blending, Blending::Mask { .. }),
            shadow_catcher: object.surface.shadow_catcher,
            cast_shadows: object.surface.cast_shadows && !object.surface.shadow_catcher,
            double_sided: object.surface.double_sided,
            mirrored: object.mirrored(),
            mesh: object.mesh,
            texture: object.surface.texture,
            nearest: object.surface.nearest,
            maps: object.surface.maps,
            sheen: object.surface.has_sheen(),
        }
    }
}

/// One row of the object table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    /// The object's index in the scene.
    pub object: usize,
    /// Where the object's vertices start among all the table's, one per index it draws.
    pub first_vertex: u32,
    /// The object's [`normal_matrix`].
    pub normal: Mat3,
}

/// One draw: `count` rows from `first`, whose `vertices` start at `base` among all the table's,
/// drawn `instances` times. A run of an instanced object holds its row alone, drawn once a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run<M, T> {
    pub key: DrawKey<M, T>,
    pub first: u32,
    pub count: u32,
    pub base: u32,
    pub vertices: u32,
    pub instances: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Draws<M, T> {
    pub rows: Vec<Row>,
    pub runs: Vec<Run<M, T>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawError {
    TooManyObjects,
    TooManyVertices,
}

impl fmt::Display for DrawError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyObjects => write!(f, "the scene has more than {MAX_SCENE_NODES} objects"),
            Self::TooManyVertices => write!(f, "the scene has too many vertices to draw"),
        }
    }
}

impl std::error::Error for DrawError {}

impl<M: Copy, T: Copy> DrawKey<M, T> {
    /// Shadow catchers draw first, then opaque objects, then blended ones.
    fn tier(&self) -> u8 {
        match (self.shadow_catcher, self.blend) {
            (true, _) => 0,
            (false, false) => 1,
            (false, true) => 2,
        }
    }
}

impl<M: Copy + Eq + Hash, T: Copy + Eq + Hash> Draws<M, T> {
    /// Shadow catchers first, then opaque objects, each grouped by what they bind and otherwise in
    /// scene order, then blended ones from back to front as `view` sees them. Objects that draw
    /// nothing are left out: those without indices or copies, and those whose world matrix, or
    /// copies' parent, has no [`normal_matrix`].
    pub fn new(objects: &[Object<M, T>], view: &Mat4) -> Result<Self, DrawError> {
        if objects.len() > MAX_SCENE_NODES {
            return Err(DrawError::TooManyObjects);
        }
        let keys: Vec<DrawKey<M, T>> = objects.iter().map(DrawKey::of).collect();
        // Masked objects stay in the group their other bindings put them in, so masking only splits
        // the runs and never moves an object in the order.
        let mut seen: HashMap<DrawKey<M, T>, usize> = HashMap::default();
        let groups: Vec<usize> = keys
            .iter()
            .map(|&key| {
                let next = seen.len();
                *seen
                    .entry(DrawKey {
                        masked: false,
                        ..key
                    })
                    .or_insert(next)
            })
            .collect();
        let depth = |index: usize| view.transform_point3(objects[index].center).z;
        let mut order: Vec<(usize, Mat3)> = objects
            .iter()
            .enumerate()
            .filter(|(_, object)| {
                object.index_count > 0
                    && object.instanced.is_none_or(|copies| {
                        copies.count > 0 && normal_matrix(&copies.parent).is_some()
                    })
            })
            .filter_map(|(index, object)| Some((index, normal_matrix(&object.world)?)))
            .collect();
        order.sort_by(|&(a, _), &(b, _)| {
            keys[a].tier().cmp(&keys[b].tier()).then_with(|| {
                if keys[a].tier() == 2 {
                    depth(a).total_cmp(&depth(b))
                } else {
                    groups[a].cmp(&groups[b])
                }
            })
        });

        let mut draws = Self {
            rows: Vec::with_capacity(order.len()),
            runs: Vec::new(),
        };
        let mut vertices = 0u32;
        for (row, (index, normal)) in order.into_iter().enumerate() {
            let count = objects[index].index_count;
            let first_vertex = vertices;
            vertices = vertices
                .checked_add(count)
                .ok_or(DrawError::TooManyVertices)?;
            draws.rows.push(Row {
                object: index,
                first_vertex,
                normal,
            });
            let instances = objects[index].instanced.map(|copies| copies.count);
            let alone = |run: &Run<M, T>| {
                instances.is_some()
                    || objects[draws.rows[run.first as usize].object]
                        .instanced
                        .is_some()
            };
            match draws.runs.last_mut() {
                Some(run) if run.key == keys[index] && !alone(run) => {
                    run.count += 1;
                    run.vertices += count;
                }
                _ => draws.runs.push(Run {
                    key: keys[index],
                    first: row as u32,
                    count: 1,
                    base: first_vertex,
                    vertices: count,
                    instances: instances.unwrap_or(1),
                }),
            }
        }
        Ok(draws)
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::Surface;

    fn object(mesh: u8, blending: Blending, z: f32) -> Object<u8, u8> {
        Object {
            world: Mat4::from_translation(Vec3::new(0.0, 0.0, z)),
            mesh,
            first_index: 0,
            index_count: 6,
            surface: Surface {
                blending,
                ..Surface::default()
            },
            center: Vec3::new(0.0, 0.0, z),
            first_joint: None,
            morph: None,
            bounds: crate::Bounds::EMPTY,
            part: None,
            instanced: None,
            matte: None,
        }
    }

    #[test]
    fn opaque_objects_group_by_mesh_and_blended_ones_follow_back_to_front() {
        let objects = [
            object(1, Blending::Blend, -1.0),
            object(1, Blending::Opaque, 0.0),
            object(2, Blending::Opaque, 0.0),
            object(1, Blending::Blend, -3.0),
            object(1, Blending::Opaque, 0.0),
            object(2, Blending::Blend, -2.0),
        ];
        let draws = Draws::new(&objects, &Mat4::IDENTITY).unwrap();
        let order: Vec<usize> = draws.rows.iter().map(|row| row.object).collect();
        assert_eq!(order, [1, 4, 2, 3, 5, 0]);
        let firsts: Vec<u32> = draws.rows.iter().map(|row| row.first_vertex).collect();
        assert_eq!(firsts, [0, 6, 12, 18, 24, 30]);
        let runs: Vec<(u8, bool, u32, u32, u32, u32)> = draws
            .runs
            .iter()
            .map(|run| {
                let Run {
                    key,
                    first,
                    count,
                    base,
                    vertices,
                    ..
                } = *run;
                (key.mesh, key.blend, first, count, base, vertices)
            })
            .collect();
        assert_eq!(
            runs,
            [
                (1, false, 0, 2, 0, 12),
                (2, false, 2, 1, 12, 6),
                (1, true, 3, 1, 18, 6),
                (2, true, 4, 1, 24, 6),
                (1, true, 5, 1, 30, 6),
            ]
        );
    }

    #[test]
    fn masked_objects_split_runs_without_leaving_their_place_in_the_order() {
        let objects = [
            object(1, Blending::Opaque, 0.0),
            object(1, Blending::Mask { cutoff: 0.5 }, 0.0),
            object(1, Blending::Opaque, 0.0),
        ];
        let draws = Draws::new(&objects, &Mat4::IDENTITY).unwrap();
        let order: Vec<usize> = draws.rows.iter().map(|row| row.object).collect();
        assert_eq!(order, [0, 1, 2]);
        let runs: Vec<(bool, u32)> = draws
            .runs
            .iter()
            .map(|run| (run.key.masked, run.count))
            .collect();
        assert_eq!(runs, [(false, 1), (true, 1), (false, 1)]);
    }

    #[test]
    fn shadow_catchers_draw_before_other_objects_and_cast_no_shadows() {
        let mut catcher = object(2, Blending::Opaque, 0.0);
        catcher.surface.shadow_catcher = true;
        let objects = [object(1, Blending::Opaque, 0.0), catcher];
        let draws = Draws::new(&objects, &Mat4::IDENTITY).unwrap();
        let runs: Vec<(u8, bool, bool)> = draws
            .runs
            .iter()
            .map(|run| (run.key.mesh, run.key.shadow_catcher, run.key.cast_shadows))
            .collect();
        assert_eq!(runs, [(2, true, false), (1, false, true)]);
    }

    #[test]
    fn objects_that_draw_nothing_are_left_out() {
        let mut empty = object(1, Blending::Opaque, 0.0);
        empty.index_count = 0;
        let mut flattened = object(1, Blending::Opaque, 0.0);
        flattened.world = Mat4::from_scale(Vec3::new(0.0, 0.0, 1.0));
        let objects = [empty, flattened, object(1, Blending::Opaque, 0.0)];
        let draws = Draws::new(&objects, &Mat4::IDENTITY).unwrap();
        let rows: Vec<(usize, u32)> = draws
            .rows
            .iter()
            .map(|row| (row.object, row.first_vertex))
            .collect();
        assert_eq!(rows, [(2, 0)]);
    }

    #[test]
    fn instanced_objects_draw_in_runs_of_their_own_once_a_copy() {
        let copies = |count, orientation| crate::Instanced {
            list: 0,
            first: 0,
            count,
            parent: Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)),
            orientation,
        };
        let mut upright = object(1, Blending::Opaque, 0.0);
        upright.instanced = Some(copies(5, crate::Orientation::Upright));
        let mut mirrored = upright.clone();
        mirrored.instanced = Some(copies(2, crate::Orientation::Mirrored));
        let mut none = upright.clone();
        none.instanced = Some(copies(0, crate::Orientation::Upright));
        let objects = [
            object(1, Blending::Opaque, 0.0),
            upright.clone(),
            object(1, Blending::Opaque, 0.0),
            upright,
            mirrored,
            none,
        ];
        let draws = Draws::new(&objects, &Mat4::IDENTITY).unwrap();
        let runs: Vec<(u32, u32, bool)> = draws
            .runs
            .iter()
            .map(|run| (run.count, run.instances, run.key.mirrored))
            .collect();
        // The parent mirrors the upright copies and turns the mirrored ones back, which group with
        // the objects drawn once.
        assert_eq!(
            runs,
            [(2, 1, false), (1, 2, false), (1, 5, true), (1, 5, true)]
        );
    }

    #[test]
    fn mirrored_objects_draw_apart_from_unmirrored_ones() {
        let mut mirrored = object(1, Blending::Opaque, 0.0);
        mirrored.world = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let objects = [object(1, Blending::Opaque, 0.0), mirrored];
        let draws = Draws::new(&objects, &Mat4::IDENTITY).unwrap();
        let runs: Vec<(bool, u32)> = draws
            .runs
            .iter()
            .map(|run| (run.key.mirrored, run.count))
            .collect();
        assert_eq!(runs, [(false, 1), (true, 1)]);
    }

    #[test]
    fn objects_with_different_textures_draw_apart_however_they_are_listed() {
        let textured = |texture| {
            let mut object = object(1, Blending::Opaque, 0.0);
            object.surface.texture = texture;
            object
        };
        let objects = [
            textured(Some(7)),
            textured(None),
            textured(Some(7)),
            textured(Some(8)),
        ];
        let draws = Draws::new(&objects, &Mat4::IDENTITY).unwrap();
        let order: Vec<usize> = draws.rows.iter().map(|row| row.object).collect();
        assert_eq!(order, [0, 2, 1, 3]);
        let runs: Vec<(Option<u8>, u32)> = draws
            .runs
            .iter()
            .map(|run| (run.key.texture, run.count))
            .collect();
        assert_eq!(runs, [(Some(7), 2), (None, 1), (Some(8), 1)]);
    }
}
