//! The composition a node is evaluated in, and how traversal moves between frames and
//! compositions.
//!
//! Recording and media prediction read a node's inputs through [`route`] and what it calls, so
//! time remaps, switches and clips route frames the same way everywhere.

use std::{collections::BTreeMap, sync::Arc};

use crate::{
    composition::{Composition, Scene, SceneId, TemplateRef},
    error::{At, LumenError, RenderError},
    expr::{ExpressionContext, ExpressionValue},
    fraction::{cancel, fraction},
    media::MediaStore,
    node::{
        DelegateEvalContext, DelegateEvaluable, Node, NodeId, NodeKind, OutputRef,
        processing::{
            motion_blur::MotionBlur,
            time_remap::{TimeRemap, remap_frame},
        },
        required_input,
    },
};

/// How far a computed time may sit from a whole frame and still be that frame.
///
/// Times meant to land on a frame, like seconds times a frame rate, miss it by a few `f64`
/// rounding steps, each about 1e-10 of a frame or less over the first million frames (over nine
/// hours at 30 fps).
const FRAME_SNAP: f64 = 1e-9;

/// `frame`, or the whole frame it is within [`FRAME_SNAP`] of. Only for a time that arithmetic
/// may have rounded: a time given just below a whole frame stays there.
pub(crate) fn snap_frame(frame: f64) -> f64 {
    let whole = frame.round();
    if (frame - whole).abs() <= FRAME_SNAP {
        whole
    } else {
        frame
    }
}

/// A point in a composition's time, in its frames, as `num / den`.
///
/// A clip converts time between frame rates by multiplying numerators and denominators, so
/// whole frames stay exact through any depth of nested clips and are divided once, where the
/// time is used.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameTime {
    num: f64,
    den: f64,
}

impl FrameTime {
    /// `f64` represents integers up to this exactly.
    const EXACT_LIMIT: f64 = 9_007_199_254_740_992.0;

    /// `num / den`. Parts too large to stay exact are divided out.
    pub fn new(num: f64, den: f64) -> Self {
        if num.abs() <= Self::EXACT_LIMIT && den <= Self::EXACT_LIMIT {
            Self { num, den }
        } else {
            Self::from(num / den)
        }
    }

    pub fn num(self) -> f64 {
        self.num
    }

    /// The time in frames.
    pub fn value(self) -> f64 {
        self.num / self.den
    }

    /// This time multiplied by `num / den`.
    pub(crate) fn times(self, (num, den): (f64, f64)) -> Self {
        let scaled = Self {
            num: self.num * num,
            den: self.den * den,
        };
        if scaled.num.abs() <= Self::EXACT_LIMIT && scaled.den <= Self::EXACT_LIMIT {
            return scaled;
        }
        // The common factors of both sides may be all that makes the parts too large.
        let (self_num, den) = cancel(self.num, den);
        let (num, self_den) = cancel(num, self.den);
        Self::new(self_num * num, self_den * den)
    }

    /// The time `frames` worked out by an expression stands for: the fraction it is within rounding
    /// of, such as 30000/1001 for a second at 29.97 fps. One just below a whole frame stays there.
    pub(crate) fn nearest(frames: f64) -> Self {
        match fraction(frames) {
            (_, 1.0) => frames.into(),
            (num, den) => Self::new(num, den),
        }
    }

    /// This time plus the time `frames` stands for.
    pub(crate) fn plus(self, frames: f64) -> Self {
        let Self { num, den } = Self::nearest(frames);
        Self::new(self.num * den + num * self.den, self.den * den)
    }

    pub(crate) fn is_before(self, other: Self) -> bool {
        self.num * other.den < other.num * self.den
    }

    /// This time wrapped into `[0, length)`.
    pub(crate) fn wrapped(self, length: Self) -> Self {
        Self::new(
            (self.num * length.den).rem_euclid(length.num * self.den),
            self.den * length.den,
        )
    }

    /// This time moved by `frames`.
    pub fn offset(self, frames: f64) -> Self {
        Self::new(self.num + frames * self.den, self.den)
    }
}

impl From<f64> for FrameTime {
    fn from(frame: f64) -> Self {
        Self {
            num: frame,
            den: 1.0,
        }
    }
}

/// Most nodes a walk of the graph may be inside at once, counting from the output through clips
/// and the compositions they play. Recording and media prediction recurse once per node, so this
/// bounds their stack, with room on a 2 MiB thread in a debug build for the costliest expression
/// the evaluator allows at the bottom of the heaviest chain.
pub(crate) const MAX_GRAPH_DEPTH: u32 = 48;

/// The props a template instance was given, by name.
pub type PropValues = BTreeMap<String, ExpressionValue>;

/// The root composition or a template instance: the graph a node id is looked up in, and the
/// timeline, canvas and props its expressions see.
#[derive(Debug, Clone)]
pub struct Scope<'a> {
    pub root: &'a Composition,
    pub scene: &'a Scene,
    pub id: SceneId,
    /// The graph's `media_output` node.
    pub output: NodeId,
    /// `None` at the root.
    pub props: Option<Arc<PropValues>>,
}

impl<'a> Scope<'a> {
    pub fn root(composition: &'a Composition) -> Self {
        Self {
            root: composition,
            scene: composition.scene(),
            id: SceneId::Root,
            output: composition.output(),
            props: None,
        }
    }

    pub(crate) fn template(
        root: &'a Composition,
        template: TemplateRef<'a>,
        props: PropValues,
    ) -> Self {
        Self {
            root,
            scene: &template.template.scene,
            id: template.id,
            output: template.output,
            props: Some(Arc::new(props)),
        }
    }

    pub fn node(&self, id: NodeId) -> Option<&'a NodeKind> {
        self.scene.graph.nodes.get(&id)
    }

    /// The name of the template this scope instances, or `None` at the root.
    pub(crate) fn template_name(&self) -> Option<&'a str> {
        self.root.template_name(self.id)
    }

    /// Node `node_id` of this scope.
    pub(crate) fn at(&self, node_id: NodeId) -> At {
        At::node(node_id).in_template(self.template_name())
    }

    /// The error for a walk reaching node `node_id` of this scope inside [`MAX_GRAPH_DEPTH`] nodes.
    pub(crate) fn too_deep(&self, node_id: NodeId) -> LumenError {
        RenderError::TooDeeplyNested {
            at: self.at(node_id),
            limit: MAX_GRAPH_DEPTH,
        }
        .into()
    }

    /// The context expressions of this scope are evaluated in at `frame`.
    pub fn expr_context<'s>(
        &'s self,
        frame: FrameTime,
        media: Option<&'s dyn MediaStore>,
    ) -> ExpressionContext<'s> {
        ExpressionContext {
            frame: frame.value(),
            fps: self.scene.timeline.fps,
            width: self.scene.render_settings.width,
            height: self.scene.render_settings.height,
            graph: Some(&self.scene.graph),
            media,
            glyph: None,
            instance: None,
            props: self.props.as_deref(),
            held: None,
        }
    }
}

/// An input a node reads, with the frame and scope it is read in.
#[derive(Debug, Clone)]
pub struct Routed<'a> {
    pub input: OutputRef,
    pub frame: FrameTime,
    pub scope: Scope<'a>,
    /// The time remap or clip that instances the input, which then records once per path of
    /// them from the root.
    pub instance: Option<NodeId>,
}

impl<'a> Routed<'a> {
    fn same(scope: &Scope<'a>, input: OutputRef, frame: FrameTime) -> Self {
        Self {
            input,
            frame,
            scope: scope.clone(),
            instance: None,
        }
    }
}

/// The inputs `node` of `scope` reads at `frame`: a time remap's source at the remapped frame,
/// a switch's selected layer, a clip's content in its own time while it shows, a `motion_blur`'s
/// source at each frame it samples, nothing of a `merge_3d` that isn't visible, and every other
/// node's inputs as they are. A `motion_blur`
/// inside one that samples renders its source once, which `sampling` says.
pub fn route<'a>(
    scope: &Scope<'a>,
    node: &NodeKind,
    frame: FrameTime,
    media: Option<&dyn MediaStore>,
    sampling: bool,
) -> crate::Result<Vec<Routed<'a>>> {
    Ok(match node {
        NodeKind::TimeRemap(node) => vec![route_time_remap(scope, node, frame, media)?],
        NodeKind::MotionBlur(node) if !sampling => route_motion_blur(scope, node, frame, media)?,
        NodeKind::Switch(node) => {
            let ctx = scope.expr_context(frame, media);
            crate::node::compositing::switch::selected_layer_for_frame(node, &ctx)?
                .and_then(|index| node.layers.get(index))
                .map(|&layer| vec![Routed::same(scope, layer, frame)])
                .unwrap_or_default()
        }
        NodeKind::Switch2d(node) => {
            let ctx = scope.expr_context(frame, media);
            crate::node::compositing::switch::selected_layer(
                &node.params,
                &crate::node::DelegateEvalContext::new(node.id, &ctx),
            )?
            .and_then(|index| node.drawings.get(index))
            .map(|&drawing| vec![Routed::same(scope, drawing, frame)])
            .unwrap_or_default()
        }
        NodeKind::Clip(node) => node.route(scope, frame, media)?.into_iter().collect(),
        #[cfg(feature = "3d")]
        NodeKind::Merge3d(node) if !node.visible(&scope.expr_context(frame, media))? => Vec::new(),
        _ => node
            .input_ports()
            .into_iter()
            .flatten()
            .map(|input| Routed::same(scope, input, frame))
            .collect(),
    })
}

/// A `motion_blur`'s source at each frame it samples, or at `frame` when it renders it once.
fn route_motion_blur<'a>(
    scope: &Scope<'a>,
    node: &MotionBlur,
    frame: FrameTime,
    media: Option<&dyn MediaStore>,
) -> crate::Result<Vec<Routed<'a>>> {
    let source = required_input(node.id, "source", node.source)?;
    Ok(
        match node.sample_offsets(&scope.expr_context(frame, media))? {
            None => vec![Routed::same(scope, source, frame)],
            Some(offsets) => offsets
                .into_iter()
                .map(|offset| Routed {
                    instance: Some(node.id),
                    ..Routed::same(scope, source, frame.offset(offset))
                })
                .collect(),
        },
    )
}

/// A time remap's source at the frame it maps `frame` to.
pub(crate) fn route_time_remap<'a>(
    scope: &Scope<'a>,
    node: &TimeRemap,
    frame: FrameTime,
    media: Option<&dyn MediaStore>,
) -> crate::Result<Routed<'a>> {
    let params = node.params.eval(&DelegateEvalContext::new(
        node.id,
        &scope.expr_context(frame, media),
    ))?;
    let target = remap_frame(node.id, &params)?;
    // A target equal to `frame`'s value keeps `frame` exact, so a clip that converts it back to
    // whole frames still lands on them.
    let target = if target == frame.value() {
        frame
    } else {
        FrameTime::nearest(target)
    };
    Ok(Routed {
        instance: Some(node.id),
        ..Routed::same(
            scope,
            required_input(node.id, "source", node.source)?,
            target,
        )
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{FrameTime, Scope, route_time_remap};
    use crate::node::{NodeId, NodeKind};

    #[test]
    fn an_identity_time_remap_keeps_the_exact_time() {
        let composition = crate::json::parse_value(&json!({
            "timeline": { "fps": 15, "duration_frames": 2 },
            "render_settings": { "width": 1, "height": 1 },
            "nodes": [
                { "id": 1, "type": "background" },
                { "id": 2, "type": "time_remap", "params": { "frame": "=frame" } },
                { "id": 3, "type": "media_output" },
            ],
            "connections": [
                { "from_node": 1, "to_node": 2, "to_port": "source" },
                { "from_node": 2, "to_node": 3, "to_port": "source" },
            ],
        }))
        .unwrap();
        let scope = Scope::root(&composition);
        let Some(NodeKind::TimeRemap(remap)) = scope.node(NodeId::new(2)) else {
            panic!("expected a time remap");
        };
        // Frame 1 of an 11 fps parent, which a clip at speed 11 turns back into frame 15, and a
        // fraction over a tiny denominator.
        for frame in [FrameTime::new(15.0, 11.0), FrameTime::new(2.5e-10, 1e-9)] {
            let routed = route_time_remap(&scope, remap, frame, None).unwrap();
            assert_eq!(routed.frame, frame);
        }
    }
}
