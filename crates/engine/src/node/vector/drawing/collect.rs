//! Walks the nodes a `render_2d` reads into a record of what it draws: each outline once, as its
//! source and the offsets applied to it, and each drawable as an outline, a style and where the
//! merges around it place it.

use foldhash::HashMap;

use super::super::dash::GpuDash;
use super::super::drawable::{DrawableTransform, GpuDrawableTransform, MIN_SCALE};
use super::super::paint::GpuPaint;
use super::super::paint::Paint;
use super::build::{identity, scales, then};
use super::instance::MAX_NESTING;
use super::path::{MAX_PATH_COORDINATE, normalized_trim_range};
use super::{CastShadow, Fill2d, Instance2d, Offset2d, Render2d, Shadow2d, Stroke2d, Text2dParams};
use super::{ShapeGeometryKind, StrokeCap, StrokeJoin};
use crate::error::{At, RenderError};
use crate::expr::ExpressionContext;
use crate::node::{DelegateEvalContext, DelegateEvaluable, JsonNode, Node, NodeId, NodeKind};

/// Most nodes a drawing may reach, counting a node each time it is reached.
const MAX_DRAWING_NODES: usize = 4096;
/// Most drawables a drawing may hold, counting each shadow cast.
pub(super) const MAX_DRAWABLES: usize = 16384;

/// The error for a drawing that `render`, a `render_2d`, draws holding more than
/// [`MAX_DRAWABLES`] drawables.
pub(super) fn too_many_drawables(render: NodeId) -> crate::error::LumenError {
    RenderError::evaluating::<Render2d>(
        render,
        format!("the drawing holds more than {MAX_DRAWABLES} drawables"),
    )
    .into()
}
/// Width of a shadow's fade per sigma of the Gaussian it stands in for, at which the fade's
/// slope across a straight edge matches the Gaussian's: `1.5 * sqrt(2 * pi)`.
const SHADOW_FADE_PER_SIGMA: f64 = 3.7599;

/// What a drawing's outlines are drawn from.
#[derive(Clone)]
pub(crate) enum Source {
    Path {
        node: NodeId,
        data: String,
    },
    Shape {
        kind: ShapeGeometryKind,
        size: [f32; 2],
        border_radius: f32,
    },
    /// The glyphs of a `text_2d`, which its consumer shapes from `params`.
    Text {
        node: NodeId,
        params: Box<Text2dParams>,
    },
}

impl Source {
    /// The node whose path or text outline this is; `None` for a shape.
    pub(super) fn path_node(&self) -> Option<NodeId> {
        match self {
            Self::Path { node, .. } | Self::Text { node, .. } => Some(*node),
            Self::Shape { .. } => None,
        }
    }
}

/// An outline: its source, laid out from `position` and placed by `transform`, grown by
/// `offset` untransformed pixels.
pub(super) struct Geometry {
    pub(super) source: Source,
    pub(super) position: [f32; 2],
    pub(super) transform: Placement,
    pub(super) offset: f32,
}

/// Where something is placed at the frame, and the index in `Record::moves` of where it is at the
/// shutter's open, the frame and its close, while `render_2d`'s shutter is open and it moves
/// within it.
#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub(super) frame: GpuDrawableTransform,
    pub(super) moves: Option<u32>,
}

impl Placement {
    fn still(frame: GpuDrawableTransform) -> Self {
        Self { frame, moves: None }
    }
}

/// A canvas transform, and how far it turns what it places, in radians. The angle counts whole
/// turns, which the matrix can't, and turns the other way under a mirroring transform, as the
/// matrix does. Only the angles of one placement's poses are compared, so a still placement's is
/// 0.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Pose {
    pub(super) transform: GpuDrawableTransform,
    pub(super) angle: f64,
}

impl Pose {
    fn still(transform: GpuDrawableTransform) -> Self {
        Self {
            transform,
            angle: 0.0,
        }
    }

    /// `placed` mapped to the canvas by `gpu`, at `opacity` even where it scales to nothing.
    fn of(
        placed: DrawableTransform,
        opacity: f64,
        gpu: impl Fn(DrawableTransform) -> GpuDrawableTransform,
    ) -> Self {
        Self {
            transform: GpuDrawableTransform {
                opacity: opacity.clamp(0.0, 1.0) as f32,
                ..gpu(placed)
            },
            angle: placed.rotation.to_radians(),
        }
    }

    /// This pose, then `next`.
    fn then(self, next: Self) -> Self {
        Self {
            transform: then(self.transform, next.transform),
            angle: next.angle + handedness(&next.transform) * self.angle,
        }
    }

    fn inverse(self) -> Self {
        Self {
            transform: self.transform.inverse(),
            angle: -handedness(&self.transform) * self.angle,
        }
    }

    /// The pose halfway from this one to `other`, at this one's opacity, or `None` when it has
    /// no inverse.
    fn halfway(self, other: Self) -> Option<Self> {
        let [a, b] = [self.transform, other.transform];
        let middle = |a: [f32; 2], b: [f32; 2]| {
            [0, 1].map(|axis| (f64::from(a[axis]) + f64::from(b[axis])) * 0.5)
        };
        let transform = GpuDrawableTransform::affine(
            [0, 1].map(|column| middle(a.linear[column], b.linear[column])),
            middle(a.offset, b.offset),
        );
        (transform.opacity > 0.0).then_some(Self {
            transform: GpuDrawableTransform {
                opacity: a.opacity,
                ..transform
            },
            angle: (self.angle + other.angle) * 0.5,
        })
    }
}

/// -1 for a transform that mirrors, 1 otherwise.
fn handedness(transform: &GpuDrawableTransform) -> f64 {
    let [[a, b], [c, d]] = transform.linear.map(|column| column.map(f64::from));
    if a * d - b * c < 0.0 { -1.0 } else { 1.0 }
}

/// The canvas moves that carry a drawable from where it is drawn to the shutter's open and
/// close, and to the frame when it isn't drawn there. Moves are at full opacity.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Motion {
    pub(super) ends: [Pose; 2],
    pub(super) frame: Option<Pose>,
}

impl Motion {
    /// The motion of a drawable at `poses`, at the shutter's open, the frame and its close, from
    /// its `reference`.
    fn of(poses: &[Pose; 3]) -> Self {
        let from = reference(poses);
        let back = from.transform.inverse();
        let moved = |pose: &Pose| Pose {
            transform: GpuDrawableTransform {
                opacity: 1.0,
                ..then(back, pose.transform)
            },
            angle: pose.angle - from.angle,
        };
        Self {
            ends: [moved(&poses[0]), moved(&poses[2])],
            frame: (from != poses[1]).then(|| moved(&poses[1])),
        }
    }
}

/// The pose a drawable at `poses` is drawn at, which its taps are taken from: the frame's, or
/// when that scales it to nothing, the widest of the shutter's ends and the poses halfway from
/// the frame to them.
fn reference(poses: &[Pose; 3]) -> Pose {
    let narrowest = |pose: &Pose| scales(&pose.transform)[0];
    let [open, frame, close] = *poses;
    if narrowest(&frame) >= MIN_SCALE {
        return frame;
    }
    [
        Some(open),
        Some(close),
        frame.halfway(open),
        frame.halfway(close),
    ]
    .into_iter()
    .flatten()
    .max_by(|a, b| narrowest(a).total_cmp(&narrowest(b)))
    .expect("the ends are candidates")
}

/// What a chain of geometry nodes outputs: the outline of its source, placed by `transform`, and
/// the offset that its `offset_2d` nodes grow it by, in untransformed pixels.
pub(crate) struct Outline {
    /// The path, shape or text node the outline is drawn from.
    pub(crate) node: NodeId,
    pub(crate) source: Source,
    /// `position` is where the source is laid out from.
    pub(crate) transform: DrawableTransform,
    pub(crate) offset: f32,
    /// Whether the chain holds an `offset_2d`, whatever its offset.
    #[cfg_attr(not(feature = "3d"), expect(dead_code))]
    pub(crate) offsets: bool,
}

/// The outline the geometry node `node_id` outputs, following `offset_2d` nodes to their source.
/// `node_of` finds each node the walk reaches, along with a value that lives while it is
/// evaluated; a node of another kind fails as `N`.
pub(crate) fn resolve_outline<'e, N: JsonNode, G>(
    expr: &ExpressionContext<'_>,
    node_id: NodeId,
    mut node_of: impl FnMut(NodeId) -> crate::Result<(&'e NodeKind, G)>,
) -> crate::Result<Outline> {
    let mut offset = 0.0_f64;
    let mut offsets = false;
    let mut at = node_id;
    loop {
        let (node, _evaluating) = node_of(at)?;
        let ctx = DelegateEvalContext::new(at, expr);
        let (source, transform) = match node {
            NodeKind::Offset2d(node) => {
                let params = node.params.eval(&ctx)?;
                offset += f64::from(number::<Offset2d>(
                    at,
                    "offset",
                    params.offset,
                    -MAX_PATH_COORDINATE,
                )?);
                offsets = true;
                at = crate::node::required_input(at, "geometry", node.geometry)?.node;
                continue;
            }
            NodeKind::Path2d(path) => {
                let params = path.params.eval(&ctx)?;
                (
                    Source::Path {
                        node: at,
                        data: params.data,
                    },
                    params.transform.drawable(),
                )
            }
            NodeKind::Shape2d(shape) => {
                let params = shape.params.eval(&ctx)?;
                // A NaN side is 0, which draws nothing.
                let size = [params.width, params.height].map(|side| {
                    if side.is_nan() {
                        0.0
                    } else {
                        side.clamp(0.0, MAX_PATH_COORDINATE) as f32
                    }
                });
                (
                    Source::Shape {
                        kind: params.geometry_kind,
                        size,
                        border_radius: params.border_radius.max(0.0) as f32,
                    },
                    params.transform.drawable(),
                )
            }
            NodeKind::Text2d(text) => {
                let params = text.params.eval(&ctx)?;
                let transform = params.transform.drawable();
                (
                    Source::Text {
                        node: at,
                        params: Box::new(params),
                    },
                    transform,
                )
            }
            // Validation keeps other kinds out of geometry inputs.
            _ => {
                return Err(RenderError::evaluating::<N>(
                    at,
                    "a geometry input takes path_2d, shape_2d, text_2d and offset_2d nodes",
                )
                .into());
            }
        };
        return Ok(Outline {
            node: at,
            source,
            transform,
            offset: offset.clamp(-MAX_PATH_COORDINATE, MAX_PATH_COORDINATE) as f32,
            offsets,
        });
    }
}

#[derive(Clone, Copy)]
pub(super) struct FillStyle {
    pub(super) feather: f32,
    pub(super) edge_antialias: bool,
}

#[derive(Clone, Copy)]
pub(super) struct StrokeStyle {
    pub(super) width: f32,
    pub(super) trim: (f32, f32),
    pub(super) dash: GpuDash,
    pub(super) cap: StrokeCap,
    pub(super) join: StrokeJoin,
    pub(super) miter_limit: f32,
}

#[derive(Clone, Copy)]
pub(super) enum Style {
    Fill(FillStyle),
    Stroke(StrokeStyle),
}

/// A shadow's offset at the shutter's open, the frame and its close, in canvas pixels, and how
/// far the placement that maps it turns at each, in radians.
#[derive(Clone, Copy, Default)]
pub(super) struct Offset {
    pub(super) at: [[f32; 2]; 3],
    pub(super) angles: [f64; 3],
}

impl Offset {
    /// `offset` placed by `poses`.
    fn of(poses: &[Pose; 3], offset: [f64; 2]) -> Self {
        Self {
            at: poses.map(|pose| mapped(pose.transform.linear, offset)),
            angles: poses.map(|pose| pose.angle),
        }
    }

    /// This offset in a copy placed by `poses`.
    fn copied(self, poses: &[Pose; 3]) -> Self {
        Self {
            at: [0, 1, 2]
                .map(|time| mapped(poses[time].transform.linear, self.at[time].map(f64::from))),
            angles: [0, 1, 2].map(|time| {
                let pose = poses[time];
                pose.angle + handedness(&pose.transform) * self.angles[time]
            }),
        }
    }

    /// How far its placement turns from the frame at the shutter's open and close, all that moves
    /// it between them.
    fn turns(&self) -> [f64; 2] {
        [0, 2].map(|end| self.angles[end] - self.angles[1])
    }

    /// This offset and `other`, turning as this one does.
    fn plus(self, other: Offset) -> Self {
        Self {
            at: [0, 1, 2].map(|time| {
                let [a, b] = [self.at[time], other.at[time]];
                [a[0] + b[0], a[1] + b[1]]
            }),
            ..self
        }
    }
}

/// The offsets that move a shadow's drawable after the drawable's own pose. A shadow of a shadow
/// adds the offsets of both, and keeps the inner one apart when its placement turns by a different
/// amount within the shutter. Past two that turn differently, the outer ones add to the second and
/// turn with its placement, which is exact at the shutter's open, the frame and its close.
#[derive(Clone, Copy, Default)]
pub(super) struct Offsets {
    pub(super) first: Offset,
    pub(super) second: Option<Offset>,
}

impl Offsets {
    /// The offset these add up to at the frame.
    pub(super) fn frame(&self) -> [f32; 2] {
        let [x, y] = self.first.at[1];
        self.second.map_or([x, y], |second| {
            let [dx, dy] = second.at[1];
            [x + dx, y + dy]
        })
    }

    /// These offsets in a copy placed by `poses`.
    fn copied(self, poses: &[Pose; 3]) -> Self {
        Self {
            first: self.first.copied(poses),
            second: self.second.map(|second| second.copied(poses)),
        }
    }

    /// These offsets and `outer`'s.
    fn under(self, outer: Offsets) -> Self {
        let mut sum = self.with(outer.first);
        if let Some(second) = outer.second {
            sum = sum.with(second);
        }
        sum
    }

    fn with(self, offset: Offset) -> Self {
        if self.first.turns() == offset.turns() {
            return Self {
                first: self.first.plus(offset),
                ..self
            };
        }
        Self {
            second: Some(self.second.map_or(offset, |second| second.plus(offset))),
            ..self
        }
    }
}

/// A shadow cast of a drawable, in canvas pixels.
#[derive(Clone, Copy)]
pub(super) struct Cast {
    pub(super) color: [u8; 4],
    pub(super) opacity: f32,
    pub(super) offsets: Offsets,
    /// Sigma of the Gaussian the fade stands in for.
    pub(super) sigma: f64,
    pub(super) spread: f64,
}

impl Cast {
    /// Canvas width the shadow's edge fades over.
    pub(super) fn softness(&self) -> f64 {
        SHADOW_FADE_PER_SIGMA * self.sigma
    }

    /// This shadow in a copy placed by `poses`, at the shutter's open, the frame and its close,
    /// which scale its blur radius and spread by the frame's area scale and turn its offsets.
    fn copied(self, poses: &[Pose; 3], pixel_scale: f64) -> Cast {
        let scale = area_scale(poses[1].transform.linear);
        let radius = radius_of(self.sigma, pixel_scale);
        Cast {
            offsets: self.offsets.copied(poses),
            sigma: sigma_of(radius * scale, pixel_scale),
            spread: self.spread * scale,
            ..self
        }
    }

    /// The shadow `outer` casts of this one.
    fn under(self, outer: Cast) -> Cast {
        Cast {
            color: outer.color,
            opacity: self.opacity * outer.opacity,
            offsets: self.offsets.under(outer.offsets),
            sigma: self.sigma.hypot(outer.sigma),
            spread: self.spread + outer.spread,
        }
    }
}

/// One drawable: an outline in a style, placed by the merges around its style node, or a shadow
/// cast of one.
#[derive(Clone, Copy)]
pub(super) struct Use {
    pub(super) geometry: usize,
    pub(super) parent: Placement,
    pub(super) style: Style,
    /// Index in `Record::paints`.
    pub(super) paint: u32,
    pub(super) opacity: f32,
    /// Colour in the working space multiplying the paint, from the tints of the `instance_2d` nodes around it.
    pub(super) tint: [f32; 3],
    pub(super) shadow: Option<Cast>,
    /// Which fill or stroke node this draws, and which shadow cast of it, if any. Drawables of
    /// one origin differ only in their placement, their tint and their shadow's lengths and
    /// offset.
    pub(super) origin: u32,
    /// Index in `Record::uses` of the clip it shows through.
    pub(super) clip: Option<u32>,
}

/// The clip of a `merge_2d`, whose fill is drawn as a drawable that shows the drawables under it
/// where it covers.
#[derive(Clone, Copy)]
pub(super) struct Clip {
    pub(super) node: NodeId,
    /// Shows them where the fill doesn't cover instead.
    pub(super) invert: bool,
}

/// A drawing's outlines and its drawables: the fills of its clips first, each after the clip it
/// shows through, then what it draws, lowest first.
#[derive(Default)]
pub(super) struct Record {
    pub(super) geometries: Vec<Geometry>,
    pub(super) uses: Vec<Use>,
    /// The clip whose fill each of the first uses is.
    pub(super) clips: Vec<Clip>,
    /// The paint of each fill and stroke node, and the white of clips.
    pub(super) paints: Vec<GpuPaint>,
    /// Where each placement that moves within the shutter is at its open, the frame and its
    /// close.
    moves: Vec<[Pose; 3]>,
}

impl Record {
    /// Whether `drawable` moves within the shutter.
    pub(super) fn moves(&self, drawable: &Use) -> bool {
        self.geometries[drawable.geometry].transform.moves.is_some()
            || drawable.parent.moves.is_some()
    }

    /// Where `drawable`'s outline is placed at the frame.
    pub(super) fn at_frame(&self, drawable: &Use) -> GpuDrawableTransform {
        then(
            self.geometries[drawable.geometry].transform.frame,
            drawable.parent.frame,
        )
    }

    /// Where `drawable`'s outline is drawn: where it is placed at the frame, or while it moves
    /// within the shutter, the pose its taps are taken from.
    pub(super) fn drawn(&self, drawable: &Use) -> GpuDrawableTransform {
        let frame = self.at_frame(drawable);
        if !self.moves(drawable) || scales(&frame)[0] >= MIN_SCALE {
            return frame;
        }
        self.poses_of(drawable)
            .map_or(frame, |poses| reference(&poses).transform)
    }

    /// The canvas motion of `drawable` from where it is drawn, or `None` when it holds still over
    /// the shutter.
    pub(super) fn canvas_moves(&self, drawable: &Use) -> Option<Motion> {
        self.poses_of(drawable).map(|poses| Motion::of(&poses))
    }

    /// Where `drawable`'s outline is at the shutter's open, the frame and its close, or `None`
    /// when it holds still.
    fn poses_of(&self, drawable: &Use) -> Option<[Pose; 3]> {
        if !self.moves(drawable) {
            return None;
        }
        let geometry = &self.geometries[drawable.geometry].transform;
        let [outline, parent] = [geometry, &drawable.parent].map(|placed| self.poses(placed));
        Some([0, 1, 2].map(|time| outline[time].then(parent[time])))
    }

    fn poses(&self, placement: &Placement) -> [Pose; 3] {
        placement
            .moves
            .map_or([Pose::still(placement.frame); 3], |moves| {
                self.moves[moves as usize]
            })
    }

    /// `child` placed by `parent`.
    fn then(&mut self, child: &Placement, parent: &Placement) -> Placement {
        if child.moves.is_none() && parent.moves.is_none() {
            return Placement::still(then(child.frame, parent.frame));
        }
        let [child, parent] = [child, parent].map(|placed| self.poses(placed));
        self.place([0, 1, 2].map(|time| child[time].then(parent[time])))
    }

    /// What is at `poses` at the shutter's open, the frame and its close.
    fn place(&mut self, poses: [Pose; 3]) -> Placement {
        let frame = poses[1].transform;
        if poses[0] == poses[1] && poses[2] == poses[1] {
            return Placement::still(frame);
        }
        self.moves.push(poses);
        Placement {
            frame,
            moves: Some(self.moves.len() as u32 - 1),
        }
    }
}

enum Step {
    /// Draws a node under a placement, inside as many `instance_2d` nodes, through a clip.
    Draw(NodeId, Placement, u32, Option<u32>),
    /// Casts `node`'s shadows of the drawables from `start` on, under them, through moved copies
    /// of the clips from `clip_start` on.
    Cast {
        node: NodeId,
        parent: Placement,
        start: usize,
        clip_start: usize,
    },
    /// Replaces the drawables from `start` on and the clips from `clip_start` on with `count`
    /// copies of them, placed by `node`.
    Copy {
        node: NodeId,
        parent: Placement,
        start: usize,
        clip_start: usize,
        count: u32,
    },
}

struct Collector<'a, 'e> {
    cx: &'a crate::gpu::frame_graph::FrameCx<'e>,
    expr: ExpressionContext<'a>,
    /// The shutter's open and close, while it is open.
    ends: Option<[ExpressionContext<'a>; 2]>,
    render_id: NodeId,
    record: Record,
    geometries: HashMap<NodeId, usize>,
    /// The drawable each fill or stroke node draws, before the merges around it place it.
    styles: HashMap<NodeId, Use>,
    /// The next unused `Use::origin`.
    origins: u32,
    reached: usize,
    /// Each clip and its fill, which the record lists before its drawables once the walk ends.
    clips: Vec<(Clip, Use)>,
    /// Index in `Record::paints` of the white clips are filled with.
    clip_paint: Option<u32>,
}

/// Evaluates the drawing `root` outputs, walking its nodes depth first in input order so that
/// earlier inputs are drawn lower. Each node is evaluated once, however often it is reached. The
/// drawing is placed under the render scale, so its lengths are in canvas pixels. With a shutter
/// `shutter` frames either side of the frame, placements that read the frame are evaluated at
/// its open and close too.
pub(super) fn collect(
    cx: &crate::gpu::frame_graph::FrameCx<'_>,
    render_id: NodeId,
    root: NodeId,
    shutter: Option<f64>,
) -> crate::Result<Record> {
    let expr = cx.expr();
    let mut collector = Collector {
        cx,
        expr,
        ends: shutter.map(|offset| [expr.at_subframe(-offset), expr.at_subframe(offset)]),
        render_id,
        record: Record::default(),
        geometries: HashMap::default(),
        styles: HashMap::default(),
        origins: 0,
        reached: 0,
        clips: Vec::new(),
        clip_paint: None,
    };
    let scale = cx.pixel_scale();
    let placed = DrawableTransform {
        position: (0.0, 0.0),
        scale: (scale, scale),
        rotation: 0.0,
        anchor: (0.0, 0.0),
        opacity: 1.0,
    }
    .to_gpu();
    let mut pending = vec![Step::Draw(root, Placement::still(placed), 0, None)];
    while let Some(step) = pending.pop() {
        match step {
            Step::Draw(node_id, parent, nesting, clip) => {
                collector.draw(node_id, (parent, clip), nesting, &mut pending)?
            }
            Step::Cast {
                node,
                parent,
                start,
                clip_start,
            } => collector.cast(node, parent, start, clip_start)?,
            Step::Copy {
                node,
                parent,
                start,
                clip_start,
                count,
            } => collector.copy(node, parent, (start, clip_start), count)?,
        }
    }
    let mut record = collector.record;
    if !collector.clips.is_empty() {
        let (clips, fills): (Vec<Clip>, Vec<Use>) = collector.clips.into_iter().unzip();
        record.uses.splice(0..0, fills);
        record.clips = clips;
    }
    Ok(record)
}

/// Shifts the clips from `start` on, which moved to `base`, leaving those before it.
fn moved_clip(clip: Option<u32>, start: usize, base: usize) -> Option<u32> {
    clip.map(|clip| match (clip as usize).checked_sub(start) {
        Some(offset) => (base + offset) as u32,
        None => clip,
    })
}

/// `transform`, unless a param of `node` that places by it is NaN or infinite.
fn finite(node: &NodeKind, transform: DrawableTransform) -> crate::Result<DrawableTransform> {
    let DrawableTransform {
        position,
        scale,
        rotation,
        anchor,
        ..
    } = transform;
    let params = [
        ("position", [position.0, position.1]),
        ("scale", [scale.0, scale.1]),
        ("rotation", [rotation, 0.0]),
        ("anchor", [anchor.0, anchor.1]),
    ];
    match params
        .into_iter()
        .find(|(_, values)| !values.iter().all(|value| value.is_finite()))
    {
        Some((name, _)) => Err(RenderError::evaluating_node(
            node,
            format!("`{name}` is not a finite number"),
        )
        .into()),
        None => Ok(transform),
    }
}

fn number<N: JsonNode>(node_id: NodeId, name: &str, value: f64, min: f64) -> crate::Result<f32> {
    if value.is_nan() {
        return Err(
            RenderError::evaluating::<N>(node_id, format!("`{name}` is not a number")).into(),
        );
    }
    Ok(value.clamp(min, MAX_PATH_COORDINATE) as f32)
}

/// The node `node_id`, counted among the `reached` nodes of a drawing.
fn reach_node<'e>(
    cx: &crate::gpu::frame_graph::FrameCx<'e>,
    reached: &mut usize,
    render_id: NodeId,
    node_id: NodeId,
) -> crate::Result<&'e NodeKind> {
    *reached += 1;
    if *reached > MAX_DRAWING_NODES {
        return Err(RenderError::evaluating::<Render2d>(
            render_id,
            format!("the drawing reaches more than {MAX_DRAWING_NODES} nodes"),
        )
        .into());
    }
    cx.node(node_id).ok_or_else(|| {
        RenderError::MissingNode {
            at: At::node(node_id),
        }
        .into()
    })
}

impl<'e> Collector<'_, 'e> {
    fn reach(&mut self, node_id: NodeId) -> crate::Result<&'e NodeKind> {
        reach_node(self.cx, &mut self.reached, self.render_id, node_id)
    }

    /// Fails unless the drawing has room for `more` drawables and clip fills.
    fn check_room(&self, more: usize) -> crate::Result<()> {
        if self.held() + more > MAX_DRAWABLES {
            return Err(too_many_drawables(self.render_id));
        }
        Ok(())
    }

    /// `frame`, and while the shutter is open, `at` evaluated at its open and close, mapped to
    /// the canvas by `gpu`. A node that doesn't read the frame holds `frame` over the shutter.
    fn placement(
        &mut self,
        node: &NodeKind,
        frame: DrawableTransform,
        gpu: impl Fn(DrawableTransform) -> GpuDrawableTransform,
        at: impl Fn(&ExpressionContext<'_>) -> crate::Result<DrawableTransform>,
    ) -> crate::Result<Placement> {
        Ok(match &self.ends {
            Some([open, close]) if node.is_frame_dependent() => {
                let placed = [at(open)?, frame, at(close)?];
                self.record
                    .place(placed.map(|placed| Pose::of(placed, frame.opacity, &gpu)))
            }
            _ => Placement::still(gpu(frame)),
        })
    }

    fn draw(
        &mut self,
        node_id: NodeId,
        (parent, clip): (Placement, Option<u32>),
        nesting: u32,
        pending: &mut Vec<Step>,
    ) -> crate::Result<()> {
        let node = self.reach(node_id)?;
        let _timed = self.cx.node_times().time(node);
        match node {
            NodeKind::Merge2d(merge) => {
                let params = merge
                    .params
                    .eval(&DelegateEvalContext::new(node_id, &self.expr))?;
                let own = self.placement(
                    node,
                    finite(node, params.transform.drawable())?,
                    |placed| placed.to_gpu_from((0.0, 0.0)),
                    |expr| {
                        let transform = merge
                            .params
                            .transform
                            .eval(&DelegateEvalContext::new(node_id, expr))?;
                        finite(node, transform.drawable())
                    },
                )?;
                let world = self.record.then(&own, &parent);
                let clip = match merge.clip {
                    Some(input) => Some(self.clip(
                        Clip {
                            node: node_id,
                            invert: params.clip_invert,
                        },
                        input.node,
                        world,
                        clip,
                    )?),
                    None => clip,
                };
                pending.extend(
                    merge
                        .drawings
                        .iter()
                        .rev()
                        .map(|input| Step::Draw(input.node, world, nesting, clip)),
                );
            }
            NodeKind::Switch2d(switch) => {
                let selected = crate::node::compositing::switch::selected_layer(
                    &switch.params,
                    &DelegateEvalContext::new(node_id, &self.expr),
                )?;
                if let Some(input) = selected.and_then(|index| switch.drawings.get(index)) {
                    pending.push(Step::Draw(input.node, parent, nesting, clip));
                }
            }
            NodeKind::Shadow2d(shadow) => {
                let input = crate::node::required_input(node_id, "drawing", shadow.drawing)?;
                pending.push(Step::Cast {
                    node: node_id,
                    parent,
                    start: self.record.uses.len(),
                    clip_start: self.clips.len(),
                });
                pending.push(Step::Draw(input.node, parent, nesting, clip));
            }
            NodeKind::Instance2d(instance) => {
                let count = instance.count(&self.expr)?;
                if count == 0 {
                    return Ok(());
                }
                if nesting >= MAX_NESTING {
                    return Err(RenderError::evaluating::<Instance2d>(
                        node_id,
                        format!("instance_2d nodes are nested more than {MAX_NESTING} deep"),
                    )
                    .into());
                }
                let input = crate::node::required_input(node_id, "drawing", instance.drawing)?;
                pending.push(Step::Copy {
                    node: node_id,
                    parent,
                    start: self.record.uses.len(),
                    clip_start: self.clips.len(),
                    count,
                });
                pending.push(Step::Draw(input.node, parent, nesting + 1, clip));
            }
            NodeKind::Fill2d(_) | NodeKind::Stroke2d(_) => {
                let drawable = self.style(node_id)?;
                self.push(Use {
                    parent,
                    clip,
                    ..drawable
                })?;
            }
            // Validation keeps other kinds out of drawing inputs.
            _ => {
                return Err(RenderError::evaluating::<Render2d>(
                    node_id,
                    "a drawing input takes fill_2d, stroke_2d, shadow_2d, merge_2d, switch_2d and instance_2d nodes",
                )
                .into());
            }
        }
        Ok(())
    }

    /// The drawables and clip fills the drawing holds.
    fn held(&self) -> usize {
        self.record.uses.len() + self.clips.len()
    }

    fn push(&mut self, drawable: Use) -> crate::Result<()> {
        self.check_room(1)?;
        self.record.uses.push(drawable);
        Ok(())
    }

    /// Adds `clip`, a fill of the outline geometry node `node_id` outputs, placed by `parent`
    /// and shown through `inside`. Returns its index.
    fn clip(
        &mut self,
        clip: Clip,
        node_id: NodeId,
        parent: Placement,
        inside: Option<u32>,
    ) -> crate::Result<u32> {
        self.check_room(1)?;
        let geometry = self.geometry(node_id)?;
        let paints = &mut self.record.paints;
        let paint = *self.clip_paint.get_or_insert_with(|| {
            paints.push(Paint::solid([255; 4]).to_gpu());
            paints.len() as u32 - 1
        });
        let fill = Use {
            geometry,
            parent,
            style: Style::Fill(FillStyle {
                feather: 0.0,
                edge_antialias: true,
            }),
            paint,
            opacity: 1.0,
            tint: [1.0; 3],
            shadow: None,
            origin: self.origins,
            clip: inside,
        };
        self.origins += 1;
        self.clips.push((clip, fill));
        Ok(self.clips.len() as u32 - 1)
    }

    /// The drawable fill or stroke node `node_id` draws, before the merges around it place it.
    fn style(&mut self, node_id: NodeId) -> crate::Result<Use> {
        if let Some(drawable) = self.styles.get(&node_id) {
            return Ok(*drawable);
        }
        let ctx = DelegateEvalContext::new(node_id, &self.expr);
        let (input, style, paint, opacity) = match self.cx.node(node_id) {
            Some(NodeKind::Fill2d(fill)) => {
                let params = fill.params.eval(&ctx)?;
                let style = Style::Fill(FillStyle {
                    feather: number::<Fill2d>(node_id, "feather", params.feather, 0.0)?,
                    edge_antialias: params.edge_antialias,
                });
                (fill.geometry, style, params.paint, params.opacity)
            }
            Some(NodeKind::Stroke2d(stroke)) => {
                let params = stroke.params.eval(&ctx)?;
                let dash = GpuDash::new(&params.dash, params.dash_offset)
                    .map_err(|details| RenderError::evaluating::<Stroke2d>(node_id, details))?;
                let style = Style::Stroke(StrokeStyle {
                    width: number::<Stroke2d>(node_id, "width", params.width, 0.0)?,
                    trim: normalized_trim_range(params.trim_start, params.trim_end),
                    dash,
                    cap: params.cap,
                    join: params.join,
                    miter_limit: number::<Stroke2d>(
                        node_id,
                        "miter_limit",
                        params.miter_limit,
                        1.0,
                    )?,
                });
                (stroke.geometry, style, params.paint, params.opacity)
            }
            _ => unreachable!("only fill and stroke nodes have a style"),
        };
        let input = crate::node::required_input(node_id, "geometry", input)?;
        let geometry = self.geometry(input.node)?;
        let drawable = Use {
            geometry,
            parent: Placement::still(identity()),
            style,
            paint: self.record.paints.len() as u32,
            opacity: opacity.clamp(0.0, 1.0) as f32,
            tint: [1.0; 3],
            shadow: None,
            origin: self.origins,
            clip: None,
        };
        self.origins += 1;
        self.record.paints.push(paint.to_gpu());
        self.styles.insert(node_id, drawable);
        Ok(drawable)
    }

    /// The index of the outline `node_id` outputs, following offsets to their source.
    fn geometry(&mut self, node_id: NodeId) -> crate::Result<usize> {
        if let Some(&index) = self.geometries.get(&node_id) {
            return Ok(index);
        }
        let (cx, reached, render_id) = (self.cx, &mut self.reached, self.render_id);
        let outline = resolve_outline::<Render2d, _>(&self.expr, node_id, |at| {
            let node = reach_node(cx, reached, render_id, at)?;
            Ok((node, cx.node_times().time(node)))
        })?;
        let laid_out = outline.transform.position;
        // The outline is laid out at the frame's position, which the ends move it from.
        let source = self
            .cx
            .node(outline.node)
            .expect("the outline's source was reached");
        let transform = self.placement(
            source,
            finite(source, outline.transform)?,
            |placed| {
                if placed.position == laid_out {
                    placed.to_gpu()
                } else {
                    placed.to_gpu_from(laid_out)
                }
            },
            |expr| finite(source, source_transform(outline.node, self.cx, expr)?),
        )?;
        let index = self.record.geometries.len();
        self.record.geometries.push(Geometry {
            source: outline.source,
            position: [laid_out.0 as f32, laid_out.1 as f32],
            transform,
            offset: outline.offset,
        });
        self.geometries.insert(node_id, index);
        Ok(index)
    }

    /// Casts shadow node `node_id`'s shadows of the drawables from `start` on, beneath them. Each
    /// shadow shows through a cast of each clip from `clip_start` on, the clips made inside the
    /// shadow node: moved and softened with it, and grown by its spread, or shrunk when the clip
    /// is inverted.
    fn cast(
        &mut self,
        node_id: NodeId,
        parent: Placement,
        start: usize,
        clip_start: usize,
    ) -> crate::Result<()> {
        let Some(shadow @ NodeKind::Shadow2d(node)) = self.cx.node(node_id) else {
            unreachable!("only shadow nodes cast shadows")
        };
        let _timed = self.cx.node_times().time(shadow);
        let params = node
            .params
            .eval(&DelegateEvalContext::new(node_id, &self.expr))?;
        let poses = self.record.poses(&parent);
        let mut casts = Vec::with_capacity(params.shadows.0.len());
        for shadow in &params.shadows.0 {
            if let Some(cast) = canvas_cast(node_id, shadow, &poses, self.cx.pixel_scale())? {
                casts.push(cast);
            }
        }
        let drawn = self.record.uses.len() - start;
        let clips = self.clips.len() - clip_start;
        self.check_room(casts.len() * (drawn + clips))?;
        let mut origins: HashMap<(usize, u32), u32> = HashMap::default();
        let mut origin = |index: usize, of: u32| {
            *origins.entry((index, of)).or_insert_with(|| {
                self.origins += 1;
                self.origins - 1
            })
        };
        let mut cast_uses = Vec::with_capacity(casts.len() * drawn);
        for (index, &cast) in casts.iter().enumerate() {
            let base = self.clips.len();
            for at in clip_start..clip_start + clips {
                let (clip, fill) = self.clips[at];
                let cast = if clip.invert {
                    Cast {
                        spread: -cast.spread,
                        ..cast
                    }
                } else {
                    cast
                };
                let fill = Use {
                    shadow: Some(fill.shadow.map_or(cast, |inner| inner.under(cast))),
                    origin: origin(index, fill.origin),
                    clip: moved_clip(fill.clip, clip_start, base),
                    ..fill
                };
                self.clips.push((clip, fill));
            }
            for drawable in &self.record.uses[start..] {
                cast_uses.push(Use {
                    shadow: Some(drawable.shadow.map_or(cast, |inner| inner.under(cast))),
                    origin: origin(index, drawable.origin),
                    clip: moved_clip(drawable.clip, clip_start, base),
                    ..*drawable
                });
            }
        }
        self.record.uses.splice(start..start, cast_uses);
        Ok(())
    }
}

impl Collector<'_, '_> {
    /// Replaces the drawables from `start` on, drawn under `parent`, and the clips from
    /// `clip_start` on, made inside the instance node, with `count` copies of them, each placed
    /// by instance node `node_id` within `parent`'s pixels.
    fn copy(
        &mut self,
        node_id: NodeId,
        parent: Placement,
        (start, clip_start): (usize, usize),
        count: u32,
    ) -> crate::Result<()> {
        let Some(node @ NodeKind::Instance2d(instance)) = self.cx.node(node_id) else {
            unreachable!("only instance nodes copy drawables")
        };
        let _timed = self.cx.node_times().time(node);
        let drawn = self.record.uses.len() - start;
        if drawn == 0 {
            self.clips.truncate(clip_start);
            return Ok(());
        }
        let held = (self.record.uses.len() - start) + (self.clips.len() - clip_start);
        if start + clip_start + held * count as usize > MAX_DRAWABLES {
            return Err(RenderError::evaluating::<Instance2d>(
                node_id,
                format!(
                    "{count} copies of a drawing of {held} drawables make a drawing of more than \
                     {MAX_DRAWABLES} drawables"
                ),
            )
            .into());
        }
        let copies = instance.copies(&self.expr, count)?;
        let ends = match &self.ends {
            Some([open, close]) if instance.placement_reads_frame() => Some([
                instance.placements(open, count)?,
                instance.placements(close, count)?,
            ]),
            _ => None,
        };
        let inner: Vec<Use> = self.record.uses.drain(start..).collect();
        let inner_clips: Vec<(Clip, Use)> = self.clips.drain(clip_start..).collect();
        // Copies are placed in the pixels inside `parent`, which the drawables already include.
        let within =
            |parent: GpuDrawableTransform, local| then(then(parent.inverse(), local), parent);
        let parents = self.record.poses(&parent);
        let pixel_scale = self.cx.pixel_scale();
        let mut tints: HashMap<[u8; 3], [f32; 3]> = HashMap::default();
        let space = self.cx.composition().blend_space();
        for (index, (placed, [r, g, b, _])) in copies.into_iter().enumerate() {
            let world = if ends.is_some() || parent.moves.is_some() {
                let [open, close] =
                    [0, 1].map(|end| ends.as_ref().map_or(placed, |ends| ends[end][index]));
                let locals = [open, placed, close].map(|local| {
                    Pose::of(local, placed.opacity, |local| local.to_gpu_from((0.0, 0.0)))
                });
                let world = self.record.place([0, 1, 2].map(|time| {
                    let parent = parents[time];
                    parent.inverse().then(locals[time]).then(parent)
                }));
                if world.frame.opacity <= 0.0 {
                    continue;
                }
                world
            } else {
                let local = placed.to_gpu_from((0.0, 0.0));
                if local.opacity <= 0.0 {
                    continue;
                }
                Placement::still(within(parent.frame, local))
            };
            finite(node, placed)?;
            for end in ends.iter().flatten() {
                finite(node, end[index])?;
            }
            let tint = *tints.entry([r, g, b]).or_insert_with(|| {
                [r, g, b].map(|channel| space.working_channel(f32::from(channel) / 255.0))
            });
            let poses = self.record.poses(&world);
            let base = self.clips.len();
            for &(clip, fill) in &inner_clips {
                let parent = self.record.then(&fill.parent, &world);
                self.clips.push((
                    clip,
                    Use {
                        parent,
                        shadow: fill.shadow.map(|cast| cast.copied(&poses, pixel_scale)),
                        clip: moved_clip(fill.clip, clip_start, base),
                        ..fill
                    },
                ));
            }
            for drawable in &inner {
                let parent = self.record.then(&drawable.parent, &world);
                self.record.uses.push(Use {
                    parent,
                    tint: [0, 1, 2].map(|channel| drawable.tint[channel] * tint[channel]),
                    shadow: drawable.shadow.map(|cast| cast.copied(&poses, pixel_scale)),
                    clip: moved_clip(drawable.clip, clip_start, base),
                    ..*drawable
                });
            }
        }
        Ok(())
    }
}

/// The transform of the path, shape or text node `node_id` at `expr`.
fn source_transform(
    node_id: NodeId,
    cx: &crate::gpu::frame_graph::FrameCx<'_>,
    expr: &ExpressionContext<'_>,
) -> crate::Result<DrawableTransform> {
    let ctx = DelegateEvalContext::new(node_id, expr);
    let transform = match cx.node(node_id) {
        Some(NodeKind::Path2d(path)) => path.params.transform.eval(&ctx)?,
        Some(NodeKind::Shape2d(shape)) => shape.params.transform.eval(&ctx)?,
        Some(NodeKind::Text2d(text)) => text.params.transform.eval(&ctx)?,
        _ => unreachable!("outlines are drawn from paths, shapes and texts"),
    };
    Ok(transform.drawable())
}

/// The area scale of the canvas map `linear`.
fn area_scale(linear: [[f32; 2]; 2]) -> f64 {
    let [column_x, column_y] = linear.map(|column| column.map(f64::from));
    (column_x[0] * column_y[1] - column_x[1] * column_y[0])
        .abs()
        .sqrt()
}

/// `[x, y]` mapped through the canvas map `linear`.
fn mapped(linear: [[f32; 2]; 2], [x, y]: [f64; 2]) -> [f32; 2] {
    let [column_x, column_y] = linear.map(|column| column.map(f64::from));
    [
        column_x[0] * x + column_y[0] * y,
        column_x[1] * x + column_y[1] * y,
    ]
    .map(|value| value as f32)
}

/// `shadow`, whose lengths are in the pixels that `poses`, at the shutter's open, the frame and
/// its close, map to the device pixels of `pixel_scale`, in device pixels. `None` when
/// it is invisible. The radius softens as it would in canvas pixels, scaled to device pixels.
fn canvas_cast(
    node_id: NodeId,
    shadow: &CastShadow,
    poses: &[Pose; 3],
    pixel_scale: f64,
) -> crate::Result<Option<Cast>> {
    let [r, g, b, a] = shadow.color;
    let opacity = shadow.opacity.clamp(0.0, 1.0) as f32 * f32::from(a) / 255.0;
    if opacity <= 0.0 {
        return Ok(None);
    }
    // Lengths scale by the frame's area scale; offsets map through each pose.
    let length = area_scale(poses[1].transform.linear);
    let radius = f64::from(number::<Shadow2d>(
        node_id,
        "shadows.radius",
        shadow.radius,
        0.0,
    )?) * (length / pixel_scale);
    let spread = f64::from(number::<Shadow2d>(
        node_id,
        "shadows.spread",
        shadow.spread,
        -MAX_PATH_COORDINATE,
    )?) * length;
    if !(shadow.offset.0.is_finite() && shadow.offset.1.is_finite()) {
        return Err(RenderError::evaluating::<Shadow2d>(
            node_id,
            "`shadows.offset` is not a finite number",
        )
        .into());
    }
    let offset = [shadow.offset.0, shadow.offset.1]
        .map(|value| value.clamp(-MAX_PATH_COORDINATE, MAX_PATH_COORDINATE));
    Ok(Some(Cast {
        color: [r, g, b, 255],
        opacity,
        offsets: Offsets {
            first: Offset::of(poses, offset),
            second: None,
        },
        sigma: sigma_of(radius, pixel_scale),
        spread,
    }))
}

/// The sigma, in device pixels, of the shadow whose blur radius is `radius` canvas pixels.
fn sigma_of(radius: f64, pixel_scale: f64) -> f64 {
    (radius * (radius + 1.0) / 3.0).sqrt() * pixel_scale
}

/// The blur radius in canvas pixels whose sigma in device pixels is `sigma`.
fn radius_of(sigma: f64, pixel_scale: f64) -> f64 {
    let variance = (sigma / pixel_scale).powi(2);
    ((1.0 + 12.0 * variance).sqrt() - 1.0) / 2.0
}
