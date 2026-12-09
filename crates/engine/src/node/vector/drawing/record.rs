//! How the frame graph records the 2D vector nodes. `render_2d` reads its drawing without
//! recording it, and validation keeps geometry and drawings out of every raster input, so
//! recording one fails.

use bytemuck::{Pod, Zeroable};
use foldhash::HashMap;

use super::build::{DRAWING_SHADER, Keeping, build};
use super::collect::{Source, collect};
use super::text::{literal_text_errors, shape_text};
use super::tiles::tile_lists;
use super::{
    Fill2d, Instance2d, Merge2d, Offset2d, Path2d, Render2d, Shadow2d, Shape2d, Stroke2d, Switch2d,
    Text2d,
};
use crate::error::{LumenError, RenderError};
use crate::gpu::frame_graph::{
    ComputeProgram, FrameCx, Programs, Raster, RecordNode, Staticness, held,
};
use crate::node::{
    Deferred, DelegateEvalContext, DelegateEvaluable, JsonNode, Node, motion, required_input,
};

fn not_a_raster<N: JsonNode>(node_id: crate::node::NodeId, outputs: &str) -> LumenError {
    RenderError::evaluating::<N>(
        node_id,
        format!("this node outputs {outputs}, not a raster"),
    )
    .into()
}

macro_rules! vector_nodes {
    ($($node:ty => $outputs:literal),* $(,)?) => {
        $(
            impl RecordNode for $node {
                fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
                    Ok(())
                }

                fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
                    Err(not_a_raster::<$node>(self.id, $outputs))
                }
            }
        )*
    };
}

vector_nodes! {
    Shape2d => "geometry",
    Offset2d => "geometry",
    Fill2d => "a drawing",
    Stroke2d => "a drawing",
    Shadow2d => "a drawing",
    Switch2d => "a drawing",
}

impl RecordNode for Path2d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Path2d>(self.id, "geometry"))
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        match &self.params.data {
            Deferred::Value(data) => super::build_lyon_path(data)
                .err()
                .map(|details| ("data", format!("`data` {details}")))
                .into_iter()
                .collect(),
            Deferred::Expr(_) => Vec::new(),
        }
    }
}

impl RecordNode for Merge2d {
    fn programs(&self, programs: &mut Programs<'_>) -> crate::Result<()> {
        if self.clip.is_some() {
            programs.compute(&RENDER_2D_CLIPPED)?;
        }
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Merge2d>(self.id, "a drawing"))
    }
}

impl RecordNode for Instance2d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Instance2d>(self.id, "a drawing"))
    }

    // Per-copy params are evaluated in a scope of their own, which `frame_values` doesn't
    // evaluate them in.
    fn staticness(&self, reads_frame: bool) -> Staticness {
        if reads_frame {
            Staticness::Never
        } else {
            held(reads_frame)
        }
    }
}

impl RecordNode for Text2d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Text2d>(self.id, "geometry"))
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        let params = &self.params;
        let lengths = [
            ("font_size", &params.font_size, false),
            ("max_width", &params.max_width, false),
            ("letter_spacing", &params.letter_spacing, true),
            ("line_height", &params.line_height, false),
        ];
        literal_text_errors(Some(&params.font_weight), &lengths, "pixels")
    }

    fn literal_font_families(&self) -> Vec<(String, &str)> {
        match &self.params.font_family {
            Deferred::Value(family) => vec![("font_family".to_string(), family.as_str())],
            Deferred::Expr(_) => Vec::new(),
        }
    }
}

const RENDER_2D_LAYOUT: &[lumen_gpu::LayoutEntry] = &[
    lumen_gpu::LayoutEntry::compute(0, lumen_gpu::LayoutKind::Uniform),
    lumen_gpu::LayoutEntry::compute(1, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(2, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(3, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(4, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(5, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(6, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(7, crate::gpu::frame_graph::RECORD_STORAGE_TEXTURE),
];
/// `RENDER_2D_LAYOUT` and the clips, which only drawings with clips bind.
const RENDER_2D_CLIPPED_LAYOUT: &[lumen_gpu::LayoutEntry] = &[
    lumen_gpu::LayoutEntry::compute(0, lumen_gpu::LayoutKind::Uniform),
    lumen_gpu::LayoutEntry::compute(1, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(2, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(3, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(4, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(5, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(6, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(7, crate::gpu::frame_graph::RECORD_STORAGE_TEXTURE),
    lumen_gpu::LayoutEntry::compute(8, lumen_gpu::LayoutKind::Storage),
    lumen_gpu::LayoutEntry::compute(9, lumen_gpu::LayoutKind::Storage),
];
/// Side in texels of the square a workgroup of `drawing.wgsl` draws, a quarter of a tile; keep in
/// sync with it.
const GROUP_SIZE: u32 = 8;
const RENDER_2D: ComputeProgram = ComputeProgram {
    label: "render_2d",
    shader: DRAWING_SHADER,
    entry: "cs_main",
    layout: RENDER_2D_LAYOUT,
};
/// `RENDER_2D` for drawings with clips, built for compositions with a clipped `merge_2d`.
const RENDER_2D_CLIPPED: ComputeProgram = ComputeProgram {
    label: "render_2d_clipped",
    shader: DRAWING_SHADER,
    entry: "cs_main_clipped",
    layout: RENDER_2D_CLIPPED_LAYOUT,
};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "DrawingParams", source = DRAWING_SHADER)]
struct DrawingParams {
    /// Canvas pixel of the output's first texel.
    origin: [i32; 2],
    tile_columns: u32,
    /// Index in the copies buffer of the first tap, which follow the drawing's copies.
    taps_start: u32,
}

/// A storage buffer holding `items`, or one zeroed item when there are none, as a binding may
/// not be empty.
fn storage<T: Pod>(cx: &mut FrameCx<'_>, items: &[T]) -> lumen_gpu::Res {
    let zero = [T::zeroed()];
    let items = if items.is_empty() { &zero[..] } else { items };
    cx.rec.storage_parts(&[bytemuck::cast_slice(items)])
}

impl RecordNode for Render2d {
    fn programs(&self, programs: &mut Programs<'_>) -> crate::Result<()> {
        programs.compute(&RENDER_2D)
    }

    fn record(&self, cx: &mut FrameCx<'_>) -> crate::Result<Raster> {
        let root = required_input(self.id, "drawing", self.drawing)?;
        let shutter = if self.blurs_motion() && cx.analytic_motion_blur() {
            let params = self
                .params
                .eval(&DelegateEvalContext::new(self.id, &cx.expr()))?;
            motion::shutter_offset(params.motion_blur)
        } else {
            None
        };
        let record = collect(cx, self.id, root.node, shutter)?;
        let mut texts = HashMap::default();
        for geometry in &record.geometries {
            if let Source::Text { node, params } = &geometry.source
                && !texts.contains_key(node)
            {
                texts.insert(*node, shape_text(cx, *node, params)?);
            }
        }
        let canvas = cx.canvas_size();
        let canvas = [canvas.width as f32, canvas.height as f32];
        let paths: HashMap<_, _> = record
            .geometries
            .iter()
            .filter_map(|geometry| {
                let node = geometry.source.path_node()?;
                Some((node, cx.node(node)?))
            })
            .collect();
        let (scene, tick, cache, times) = cx.drawing_cache();
        let drawing = build(
            &record,
            &texts,
            &|node| {
                paths
                    .get(&node)
                    .is_some_and(|path| !path.is_frame_dependent())
            },
            &|node| times.time(paths[&node]),
            canvas,
            &mut Keeping {
                cache,
                scene,
                render: self.id,
                tick,
            },
        )?;
        if drawing.copies.is_empty() {
            return Ok(cx.transparent(cx.canvas_size()));
        }
        let bounds = cx.bounds_of(Some(drawing.bounds()));
        let domain = cx.source_domain(bounds);
        let size = domain.storage_size;
        let origin = [domain.data_rect.x, domain.data_rect.y];
        let (tile_columns, tiles) = tile_lists(&drawing, origin, [size.width, size.height]);
        let tex = cx.storage_target(size);
        let params = cx.rec.uniform(&DrawingParams {
            origin,
            tile_columns,
            taps_start: drawing.copies.len() as u32,
        });
        let bindings = [
            (0, params),
            (1, storage(cx, &drawing.drawables)),
            (
                2,
                cx.rec.storage_parts(&[
                    bytemuck::cast_slice(&drawing.copies),
                    bytemuck::cast_slice(&drawing.taps),
                ]),
            ),
            (3, storage(cx, &drawing.points)),
            (4, storage(cx, &drawing.bands)),
            (5, storage(cx, &drawing.paints)),
            (6, storage(cx, &tiles)),
            (7, lumen_gpu::Res::Tex(tex)),
        ];
        let groups = lumen_gpu::Dispatch {
            x: size.width.div_ceil(GROUP_SIZE),
            y: size.height.div_ceil(GROUP_SIZE),
            z: 1,
        };
        if drawing.clips.is_empty() {
            let program = cx.program(&RENDER_2D)?;
            cx.dispatch(program, &bindings, groups);
        } else {
            let mut bindings = bindings.to_vec();
            bindings.extend([
                (8, storage(cx, &drawing.clips)),
                (9, storage(cx, &drawing.copy_clips)),
            ]);
            let program = cx.program(&RENDER_2D_CLIPPED)?;
            cx.dispatch(program, &bindings, groups);
        }
        Ok(Raster {
            tex,
            domain,
            bounds: None,
            reduced: None,
        })
    }
}
