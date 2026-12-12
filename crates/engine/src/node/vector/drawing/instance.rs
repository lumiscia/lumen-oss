//! `instance_2d`: many placed copies of one drawing.

use std::sync::Arc;

use serde_json::{Map, Value};

use super::Transform2d;
use super::collect::MAX_DRAWABLES;
use crate::error::LumenError;
use crate::expr::{
    BinaryOp, BuiltinFn, DataList, ExprNode, Expression, ExpressionContext, ExpressionValue,
    InstanceEvaluator, InstanceScope,
};
use crate::json::{StringParam, classify_string, try_parse_color};
use crate::node::instance_count::{at_instance, copies_conflict};
use crate::node::processing::wgsl_shader::is_identifier;
use crate::node::vector::drawable::DrawableTransform;
use crate::node::{
    Deferred, Delegated, InstanceCount, MAX_INSTANCES, NodeId, NodeParamType, NodeParams,
    OutputRef, ParamTypeDef, ParamValue, PropertyKind,
};

/// Most copies an `instance_2d` may place, as a drawing holds at most that many drawables.
pub const MAX_INSTANCES_2D: u32 = MAX_DRAWABLES as u32;

/// How many `instance_2d` nodes may hold one another.
pub(super) const MAX_NESTING: u32 = 8;

#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct Instance2dParams {
    /// Copies to place, from 0 to 16384. 0 draws nothing. Takes an expression, evaluated once
    /// per frame for all copies: it can read `frame` but not `instance` or `data`, and is rounded
    /// down and clamped to 0..16384. Not set together with `copies`.
    #[meta(min = 0, enforced_min, max = 16384, enforced_max, step = 1)]
    pub count: InstanceCount<MAX_INSTANCES_2D>,
    #[meta(
        flatten,
        doc(
            position = "Origin in pixels of each copy, in the drawing's own pixels. Evaluated for every copy, and can read `instance`, `instance_count` and `data`.",
            scale = "Scale multiplier per axis of each copy, about its anchor. Evaluated for every copy, and can read `instance`, `instance_count` and `data`.",
            rotation = "Clockwise rotation in degrees of each copy, about its anchor. Evaluated for every copy, and can read `instance`, `instance_count` and `data`.",
            anchor = "Pivot for each copy's scale and rotation, in pixels relative to its `position`. Evaluated for every copy, and can read `instance`, `instance_count` and `data`."
        )
    )]
    pub transform: Transform2d,
    /// Opacity multiplier of each copy. Evaluated for every copy, and can read `instance`,
    /// `instance_count` and `data`. Opacities of nested `instance_2d` nodes multiply.
    #[meta(min = 0, max = 1, step = 0.01)]
    pub opacity: f64,
    /// Colour that multiplies the paint of every fill and stroke in each copy, gradients
    /// included. White leaves a copy as it is. Evaluated for every copy, and can read `instance`,
    /// `instance_count` and `data`. Its alpha is ignored, and shadows keep their own colour. Tints of
    /// nested `instance_2d` nodes multiply.
    #[meta()]
    pub tint: [u8; 4],
    /// Copies to place, each given literally as `{ position, scale, rotation, anchor, opacity,
    /// tint }` with any field left out taking the default of the param of that name. The list
    /// can't hold expressions and holds at most 16384 copies. An empty list places none of its
    /// own. When it has copies, `count`, `position`, `scale`, `rotation`, `anchor`, `opacity`,
    /// `tint` and `data` must not be set, and `check` fails if they are.
    #[meta()]
    pub copies: Instance2dCopies,
    /// Numbers for each copy, as named lists that the per-copy params read with
    /// `instance_data('name')`: `{ "height": [200, 254.2, 163.9] }` gives copy 1 an
    /// `instance_data('height')` of 254.2. Names are identifiers, and each list holds at most
    /// 100000 literal numbers. A copy past the end of a list it reads fails the render. Not set
    /// together with `copies`.
    #[meta()]
    pub data: Instance2dData,
}

impl Default for Instance2dParams {
    fn default() -> Self {
        Self {
            count: InstanceCount(1),
            transform: Transform2d::default(),
            opacity: 1.0,
            tint: [255; 4],
            copies: Instance2dCopies::default(),
            data: Instance2dData::default(),
        }
    }
}

/// Draws its input drawing `count` times, each copy placed by `position`, `scale`, `rotation` and
/// `anchor` evaluated for that copy, where `instance` is the copy's index from 0 and
/// `instance_count` is `count`. Copies are drawn in index order, the first lowest, each placed
/// over the drawing's own pixels as a `merge_2d` with those params would place it, strokes and
/// shadows included. A grid of 10 columns 40 pixels apart:
///
/// ```json
/// { "id": 1, "type": "shape_2d", "params": { "geometry_kind": "ellipse", "width": 24, "height": 24 } },
/// { "id": 2, "type": "fill_2d", "params": { "paint": "#ee5b24" } },
/// { "id": 3, "type": "instance_2d", "params": { "count": 50, "position": "=vec2((instance % 10) * 40, floor(instance / 10) * 40)" } },
/// { "id": 4, "type": "render_2d" },
/// { "from_node": 1, "to_node": 2, "to_port": "geometry" },
/// { "from_node": 2, "to_node": 3, "to_port": "drawing" },
/// { "from_node": 3, "to_node": 4, "to_port": "drawing" }
/// ```
///
/// Numbers that differ from copy to copy without a formula, such as a bar chart's values, are
/// listed in `data` and read with `instance_data('name')`. Bars on a baseline at y 900, scaled up from it
/// by their heights, entering one every two frames:
///
/// ```json
/// { "id": 1, "type": "shape_2d", "params": { "width": 10, "height": 1 } },
/// { "id": 2, "type": "fill_2d", "params": { "paint": "#d9480f" } },
/// { "id": 3, "type": "instance_2d", "params": { "count": "=min(floor(frame / 2), 3)", "data": { "height": [200, 254.2, 163.9] }, "position": "=vec2(40 + instance * 12, 900)", "scale": "=vec2(1, -instance_data('height'))" } },
/// { "id": 4, "type": "render_2d" },
/// { "from_node": 1, "to_node": 2, "to_port": "geometry" },
/// { "from_node": 2, "to_node": 3, "to_port": "drawing" },
/// { "from_node": 3, "to_node": 4, "to_port": "drawing" }
/// ```
///
/// with `height` holding a number for each bar, so `count` stops at 3, its length: a copy past
/// the end of a list fails the render. `count` is evaluated once per frame, so copies enter and
/// leave as it changes, and `instance_count` is its value at that frame.
///
/// A ring follows from `sin` and `cos` of `instance / instance_count`: `position =
/// vec2(960 + 300 * cos(6.283 * instance / instance_count), 540 + 300 * sin(6.283 * instance /
/// instance_count))` with `rotation = 360 * instance / instance_count` turns each copy to face
/// along the ring. `opacity` fades copies and `tint` colours them: `tint = rgb(255 * instance /
/// instance_count, 128, 255)` shifts the colour along the copies.
///
/// Copies placed by hand are listed in `copies` instead, as literals: `copies = [{ "position":
/// [0, 0] }, { "position": [80, 0], "rotation": 45, "tint": "#ff8040" }]` places two. `count`,
/// `position`, `scale`, `rotation`, `anchor`, `opacity`, `tint` and `data` must not be set beside
/// a `copies` list that has copies, or `check` fails.
///
/// The input drawing is walked once, and its outlines are flattened and measured once for every
/// copy that turns and scales them alike, so copies that only move cost a drawable each. A copy's
/// scale scales the softness and spread of the shadows inside it. An `instance_2d` may hold
/// another, which multiplies their counts, up to 8 deep; `instance`, `instance_count` and
/// `instance_data('name')` read the node whose params they are in. A drawing holds at most 16384
/// drawables in all, counting each copy's, and a count that would exceed this fails the render.
/// The node is static when its params don't read the frame and its drawing is static.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(
    kind = "instance_2d",
    name = "Instance 2D",
    category = "vector",
    output = "drawing"
)]
pub struct Instance2d {
    pub id: NodeId,
    #[params]
    pub params: Instance2dParamsDelegate,

    #[input(drawing)]
    pub drawing: Option<OutputRef>,
}

/// Params that can't be set beside a non-empty `copies` list.
const PER_COPY: [&str; 8] = [
    "count", "position", "scale", "rotation", "anchor", "opacity", "tint", "data",
];

impl Instance2d {
    /// What is wrong with a node whose JSON `params` set `copies` beside params that it replaces,
    /// if anything is.
    pub(crate) fn copies_conflict(params: &Map<String, Value>) -> Option<String> {
        copies_conflict(params, &PER_COPY)
    }

    /// The per-copy param that reads `data` wrongly and what is wrong, if one does: a name that
    /// isn't a string literal or that `data` doesn't list, or a list that a literal `count` runs
    /// past and that the param reads for every copy. `count` can't read `data` at all.
    pub(crate) fn data_read_problem(&self) -> Option<(&'static str, String)> {
        let params = &self.params;
        let transform = &params.transform;
        let names = self.data();
        let reads: [(&'static str, Option<&Expression>); 7] = [
            ("count", expression(&params.count)),
            ("position", expression(&transform.position)),
            ("scale", expression(&transform.scale)),
            ("rotation", expression(&transform.rotation)),
            ("anchor", expression(&transform.anchor)),
            ("opacity", expression(&params.opacity)),
            ("tint", expression(&params.tint)),
        ];
        reads.into_iter().find_map(|(param, expression)| {
            let mut problem = None;
            crate::expr::functions::visit(expression?.ast(), &mut |node| {
                let ExprNode::Builtin(BuiltinFn::InstanceData, args) = node else {
                    return;
                };
                problem = problem.take().or_else(|| match args.as_slice() {
                    _ if param == "count" => Some(
                        "`count` is evaluated once for all copies, so it can't read `data`"
                            .to_string(),
                    ),
                    [ExprNode::Literal(ExpressionValue::String(name))] => {
                        (!names.iter().any(|(listed, _)| **listed == **name)).then(|| {
                            let listed: Vec<String> =
                                names.iter().map(|(name, _)| format!("`{name}`")).collect();
                            format!(
                                "`{param}` reads `data.{name}`, but `data` {}",
                                if listed.is_empty() {
                                    "lists nothing".to_string()
                                } else {
                                    format!("lists only {}", listed.join(", "))
                                }
                            )
                        })
                    }
                    _ => Some(format!(
                        "`{param}` reads `data` by a name that isn't a string literal"
                    )),
                });
            });
            if problem.is_none()
                && let Deferred::Value(count) = &params.count
                && param != "count"
            {
                always_read(expression?.ast(), &mut |name| {
                    let Some((_, numbers)) = names.iter().find(|(listed, _)| listed == name) else {
                        return;
                    };
                    if problem.is_none() && numbers.len() < count.0 as usize {
                        problem = Some(format!(
                            "`{param}` reads `data.{name}` for every copy, but it holds {} \
                             numbers for {} copies",
                            numbers.len(),
                            count.0
                        ));
                    }
                });
            }
            problem.map(|problem| (param, problem))
        })
    }

    /// The named lists its per-copy params read with `instance_data('name')`.
    fn data(&self) -> &[DataList] {
        match &self.params.data {
            Deferred::Value(data) => &data.0,
            Deferred::Expr(_) => &[],
        }
    }

    /// Whether each copy has a value of its own for `param`.
    pub(crate) fn is_per_copy(param: &str) -> bool {
        matches!(
            param,
            "position" | "scale" | "rotation" | "anchor" | "opacity" | "tint"
        )
    }

    /// The per-copy param `param`, if it is an expression or the copies are literal, as it
    /// evaluates for the copy `ctx` is scoped to, in the JSON that sets it. Placing evaluates it
    /// the same way, so it reads `data`.
    pub(crate) fn evaluate_copy_param(
        &self,
        param: &str,
        ctx: &ExpressionContext<'_>,
    ) -> Option<crate::Result<Value>> {
        if let Some(copies) = self.literal_copies() {
            let copy = copies.0.get(ctx.instance?.index as usize)?;
            return Some(Ok(match param {
                "position" => copy.position.to_json_value(),
                "scale" => copy.scale.to_json_value(),
                "rotation" => copy.rotation.to_json_value(),
                "anchor" => copy.anchor.to_json_value(),
                "opacity" => copy.opacity.to_json_value(),
                "tint" => copy.tint.to_json_value(),
                _ => return None,
            }));
        }
        let params = &self.params;
        let transform = &params.transform;
        match param {
            "position" => self.evaluate_copy(param, &transform.position, ctx),
            "scale" => self.evaluate_copy(param, &transform.scale, ctx),
            "rotation" => self.evaluate_copy(param, &transform.rotation, ctx),
            "anchor" => self.evaluate_copy(param, &transform.anchor, ctx),
            "opacity" => self.evaluate_copy(param, &params.opacity, ctx),
            "tint" => self.evaluate_copy(param, &params.tint, ctx),
            _ => None,
        }
    }

    fn evaluate_copy<T: ParamValue>(
        &self,
        param: &str,
        value: &Deferred<T>,
        ctx: &ExpressionContext<'_>,
    ) -> Option<crate::Result<Value>> {
        let expression = expression(value)?;
        let index = ctx.instance?.index;
        let mut copy = PerCopy {
            node_id: self.id,
            expressions: InstanceEvaluator::new([expression], self.data()),
            next: 0,
            index,
        };
        Some(
            copy.value(ctx, param, value)
                .map(|evaluated| evaluated.to_json_value()),
        )
    }

    /// The literal list it places its copies from, if it has any copies in it.
    fn literal_copies(&self) -> Option<&Instance2dCopies> {
        match &self.params.copies {
            Deferred::Value(copies) if !copies.0.is_empty() => Some(copies),
            _ => None,
        }
    }

    /// How many copies it places, at `expr`.
    pub(crate) fn count(&self, expr: &ExpressionContext<'_>) -> crate::Result<u32> {
        match self.literal_copies() {
            Some(copies) => Ok(copies.0.len() as u32),
            None => Ok(self.params.count.eval(self.id, "count", expr)?.0),
        }
    }

    /// The placement and tint of each of its `count` copies, at `expr`.
    pub(super) fn copies(
        &self,
        expr: &ExpressionContext<'_>,
        count: u32,
    ) -> crate::Result<Vec<(DrawableTransform, [u8; 4])>> {
        self.evaluate(expr, count, true)
    }

    /// Whether where it places its copies may differ at another frame.
    pub(super) fn placement_reads_frame(&self) -> bool {
        self.placement_expressions()
            .into_iter()
            .flatten()
            .any(Expression::is_frame_dependent)
    }

    fn placement_expressions(&self) -> [Option<&Expression>; 4] {
        let transform = &self.params.transform;
        [
            expression(&transform.position),
            expression(&transform.scale),
            expression(&transform.rotation),
            expression(&transform.anchor),
        ]
    }

    /// The placement of each of its `count` copies at `expr`, which `copies` evaluates, but
    /// without evaluating its opacity and tint. The opacity of each is 1.
    pub(super) fn placements(
        &self,
        expr: &ExpressionContext<'_>,
        count: u32,
    ) -> crate::Result<Vec<DrawableTransform>> {
        let copies = self.evaluate(expr, count, false)?;
        Ok(copies.into_iter().map(|(placed, _)| placed).collect())
    }

    fn evaluate(
        &self,
        expr: &ExpressionContext<'_>,
        count: u32,
        styled: bool,
    ) -> crate::Result<Vec<(DrawableTransform, [u8; 4])>> {
        if let Some(copies) = self.literal_copies() {
            return Ok(copies.0.iter().map(Instance2dCopy::placed).collect());
        }
        let params = &self.params;
        let transform = &params.transform;
        let styles = [expression(&params.opacity), expression(&params.tint)];
        let expressions = InstanceEvaluator::new(
            self.placement_expressions()
                .into_iter()
                .chain(if styled { styles } else { [None; 2] })
                .flatten(),
            self.data(),
        );
        if let Some(copies) = self.all_copies(&expressions, expr, count, styled) {
            return Ok(copies);
        }
        let mut copy = PerCopy {
            node_id: self.id,
            expressions,
            next: 0,
            index: 0,
        };
        let mut scoped = *expr;
        (0..count)
            .map(|index| {
                scoped.instance = Some(InstanceScope { index, count });
                copy.next = 0;
                copy.index = index;
                let mut placed = DrawableTransform {
                    position: copy.value(&scoped, "position", &transform.position)?,
                    scale: copy.value(&scoped, "scale", &transform.scale)?,
                    rotation: copy.value(&scoped, "rotation", &transform.rotation)?,
                    anchor: copy.value(&scoped, "anchor", &transform.anchor)?,
                    opacity: 1.0,
                };
                if !styled {
                    return Ok((placed, [255; 4]));
                }
                placed.opacity = copy.value(&scoped, "opacity", &params.opacity)?;
                Ok((placed, copy.value(&scoped, "tint", &params.tint)?))
            })
            .collect()
    }

    /// What `evaluate` gives, from `expressions` evaluated for all copies at once. `None` when
    /// they can't be or a param fails, which evaluating copy by copy then reports.
    fn all_copies(
        &self,
        expressions: &InstanceEvaluator,
        expr: &ExpressionContext<'_>,
        count: u32,
        styled: bool,
    ) -> Option<Vec<(DrawableTransform, [u8; 4])>> {
        let values = expressions.evaluate_all(expr, count)?;
        let params = &self.params;
        let transform = &params.transform;
        let mut next = 0;
        let position = Batched::of(&transform.position, &mut next);
        let scale = Batched::of(&transform.scale, &mut next);
        let rotation = Batched::of(&transform.rotation, &mut next);
        let anchor = Batched::of(&transform.anchor, &mut next);
        let styles = styled.then(|| {
            (
                Batched::of(&params.opacity, &mut next),
                Batched::of(&params.tint, &mut next),
            )
        });
        if next == 0 {
            return None;
        }
        values
            .chunks_exact(next)
            .map(|values| {
                let placed = DrawableTransform {
                    position: position.value(values)?,
                    scale: scale.value(values)?,
                    rotation: rotation.value(values)?,
                    anchor: anchor.value(values)?,
                    opacity: 1.0,
                };
                let Some((opacity, tint)) = &styles else {
                    return Some((placed, [255; 4]));
                };
                let placed = DrawableTransform {
                    opacity: opacity.value(values)?,
                    ..placed
                };
                Some((placed, tint.value(values)?))
            })
            .collect()
    }
}

/// A per-copy param's value for each copy that [`InstanceEvaluator::evaluate_all`] evaluated.
enum Batched<T> {
    Literal(T),
    /// The index of its expression among those evaluated.
    Expression(usize),
}

impl<T: ParamValue + Copy> Batched<T> {
    /// `param`, which is the `next` expression evaluated when it is one.
    fn of(param: &Deferred<T>, next: &mut usize) -> Self {
        match param {
            Deferred::Expr(_) => {
                *next += 1;
                Self::Expression(*next - 1)
            }
            Deferred::Value(value) => Self::Literal(*value),
        }
    }

    /// Its value for the copy whose expressions evaluated to `values`.
    fn value(&self, values: &[ExpressionValue]) -> Option<T> {
        match self {
            Self::Literal(value) => Some(*value),
            Self::Expression(index) => T::from_expression(values[*index].clone()).ok(),
        }
    }
}

/// Calls `read` with the name of each `data` list that `node` reads wherever it is evaluated,
/// leaving out reads in a conditional's branches and on the right of `and` and `or`, which only
/// some copies may evaluate.
fn always_read(node: &ExprNode, read: &mut impl FnMut(&str)) {
    match node {
        ExprNode::Builtin(BuiltinFn::InstanceData, args) => {
            if let [ExprNode::Literal(ExpressionValue::String(name))] = args.as_slice() {
                read(name);
            }
        }
        ExprNode::Conditional(condition, ..) => always_read(condition, read),
        ExprNode::Binary(lhs, BinaryOp::And | BinaryOp::Or, _) => always_read(lhs, read),
        ExprNode::Chain(BinaryOp::And | BinaryOp::Or, operands) => always_read(&operands[0], read),
        node => node.children().for_each(|child| always_read(child, read)),
    }
}

fn expression<T>(param: &Deferred<T>) -> Option<&crate::expr::Expression> {
    match param {
        Deferred::Expr(expression) => Some(expression),
        Deferred::Value(_) => None,
    }
}

/// Evaluates the params of one copy, its expressions in the order they were given to
/// `expressions`.
struct PerCopy {
    node_id: NodeId,
    expressions: InstanceEvaluator,
    /// The next expression to evaluate.
    next: usize,
    index: u32,
}

impl PerCopy {
    fn value<T: ParamValue>(
        &mut self,
        scoped: &ExpressionContext<'_>,
        path: &str,
        param: &Deferred<T>,
    ) -> crate::Result<T> {
        let Deferred::Expr(_) = param else {
            return param.eval(self.node_id, path, scoped);
        };
        self.next += 1;
        self.expressions
            .evaluate(self.next - 1, scoped)
            .and_then(T::from_expression)
            .map_err(|error| at_instance(error.located(self.node_id, path), self.index))
    }
}

/// One copy of an `instance_2d`'s `copies` list.
#[derive(Debug, Clone, PartialEq, lumen_macros::StructuralHash)]
pub struct Instance2dCopy {
    pub position: (f64, f64),
    pub scale: (f64, f64),
    pub rotation: f64,
    pub anchor: (f64, f64),
    pub opacity: f64,
    /// The tint, whose alpha is ignored.
    pub tint: [u8; 4],
}

impl Default for Instance2dCopy {
    fn default() -> Self {
        Self {
            position: (0.0, 0.0),
            scale: (1.0, 1.0),
            rotation: 0.0,
            anchor: (0.0, 0.0),
            opacity: 1.0,
            tint: [255; 4],
        }
    }
}

impl Instance2dCopy {
    fn placed(&self) -> (DrawableTransform, [u8; 4]) {
        let placed = DrawableTransform {
            position: self.position,
            scale: self.scale,
            rotation: self.rotation,
            anchor: self.anchor,
            opacity: self.opacity,
        };
        (placed, self.tint)
    }

    fn from_json_value(value: &Value, path: &str) -> Result<Self, String> {
        let fields = value
            .as_object()
            .ok_or_else(|| format!("`{path}` must be an object, got {value}"))?;
        let mut copy = Self::default();
        for (name, value) in fields {
            let at = format!("{path}.{name}");
            let literal = |value: &Value| -> Result<(), String> {
                match value.as_str().and_then(classify_string) {
                    Some(StringParam::Expression(_)) => Err(format!(
                        "`{at}`: the copies are literal, so an expression can't go here"
                    )),
                    _ => Ok(()),
                }
            };
            match name.as_str() {
                "position" | "scale" | "anchor" => {
                    if let Some(items) = value.as_array() {
                        items.iter().try_for_each(literal)?;
                    }
                    let vector = <(f64, f64)>::from_json_value(value, &at)?;
                    match name.as_str() {
                        "position" => copy.position = vector,
                        "scale" => copy.scale = vector,
                        _ => copy.anchor = vector,
                    }
                }
                "rotation" | "opacity" => {
                    literal(value)?;
                    let number = value
                        .as_f64()
                        .ok_or_else(|| format!("`{at}` must be a number, got {value}"))?;
                    if name == "rotation" {
                        copy.rotation = number;
                    } else {
                        copy.opacity = number;
                    }
                }
                "tint" => {
                    literal(value)?;
                    if value.is_object() {
                        return Err(format!("`{at}` must be a solid colour, not a gradient"));
                    }
                    copy.tint =
                        try_parse_color(value).map_err(|error| format!("`{at}`: {error}"))?;
                }
                _ => {
                    return Err(format!(
                        "`{at}` isn't a copy field; a copy takes `position`, `scale`, `rotation`, `anchor`, `opacity` and `tint`"
                    ));
                }
            }
        }
        Ok(copy)
    }

    fn to_json_value(&self) -> Value {
        let mut fields = Map::new();
        fields.insert("position".into(), self.position.to_json_value());
        fields.insert("scale".into(), self.scale.to_json_value());
        fields.insert("rotation".into(), Value::from(self.rotation));
        fields.insert("anchor".into(), self.anchor.to_json_value());
        fields.insert("opacity".into(), Value::from(self.opacity));
        fields.insert("tint".into(), Value::from(self.tint.to_vec()));
        Value::Object(fields)
    }
}

/// The copies an `instance_2d` places, from a literal list. An empty list places none of its own.
#[derive(Debug, Clone, Default, PartialEq, lumen_macros::StructuralHash)]
pub struct Instance2dCopies(pub Vec<Instance2dCopy>);

pub(crate) static INSTANCE_2D_COPIES: ParamTypeDef = ParamTypeDef {
    name: "instance_2d_copies",
    #[cfg(feature = "metadata")]
    schema: || serde_json::json!({ "$ref": "#/$defs/instance2dCopies" }),
};

impl ParamValue for Instance2dCopies {
    const ACCEPTS_EXPRESSIONS: bool = false;

    fn from_json_value(value: &Value, path: &str) -> Result<Self, String> {
        let items = value
            .as_array()
            .ok_or_else(|| format!("`{path}` must be an array of copies, got {value}"))?;
        if items.len() > MAX_INSTANCES_2D as usize {
            return Err(format!(
                "`{path}` has {} copies, more than {MAX_INSTANCES_2D}",
                items.len()
            ));
        }
        items
            .iter()
            .enumerate()
            .map(|(index, item)| Instance2dCopy::from_json_value(item, &format!("{path}[{index}]")))
            .collect::<Result<_, _>>()
            .map(Self)
    }

    fn to_json_value(&self) -> Value {
        self.0.iter().map(Instance2dCopy::to_json_value).collect()
    }

    fn from_expression(_value: ExpressionValue) -> crate::Result<Self> {
        Err(LumenError::evaluate("`copies` can't be an expression"))
    }

    fn to_expression(&self) -> Option<ExpressionValue> {
        None
    }
}

impl Delegated for Instance2dCopies {
    type Delegate = Deferred<Instance2dCopies>;

    fn into_delegate(self) -> Self::Delegate {
        Deferred::value(self)
    }
}

impl NodeParamType for Instance2dCopies {
    fn property_kind() -> PropertyKind {
        PropertyKind::Custom(&INSTANCE_2D_COPIES)
    }
}

/// Named lists of numbers for the copies of an `instance_2d`, ordered by name.
#[derive(Debug, Clone, Default, PartialEq, lumen_macros::StructuralHash)]
pub struct Instance2dData(pub Vec<DataList>);

pub(crate) static INSTANCE_2D_DATA: ParamTypeDef = ParamTypeDef {
    name: "instance_2d_data",
    #[cfg(feature = "metadata")]
    schema: || serde_json::json!({ "$ref": "#/$defs/instance2dData" }),
};

impl ParamValue for Instance2dData {
    const ACCEPTS_EXPRESSIONS: bool = false;

    fn from_json_value(value: &Value, path: &str) -> Result<Self, String> {
        let lists = value.as_object().ok_or_else(|| {
            format!("`{path}` must be an object of named number lists, got {value}")
        })?;
        let mut data = lists
            .iter()
            .map(|(name, list)| {
                let at = format!("{path}.{name}");
                if !is_identifier(name) {
                    return Err(format!(
                        "`{at}`: a list's name must be an identifier, letters, digits and `_`"
                    ));
                }
                let items = list
                    .as_array()
                    .ok_or_else(|| format!("`{at}` must be an array of numbers, got {list}"))?;
                if items.len() > MAX_INSTANCES as usize {
                    return Err(format!(
                        "`{at}` has {} numbers, more than {MAX_INSTANCES}",
                        items.len()
                    ));
                }
                let numbers = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        item.as_f64().ok_or_else(|| {
                            format!("`{at}[{index}]` must be a literal number, got {item}")
                        })
                    })
                    .collect::<Result<Arc<[f64]>, _>>()?;
                Ok((name.clone(), numbers))
            })
            .collect::<Result<Vec<DataList>, String>>()?;
        data.sort_by(|(a, _), (b, _)| a.cmp(b));
        Ok(Self(data))
    }

    fn to_json_value(&self) -> Value {
        Value::Object(
            self.0
                .iter()
                .map(|(name, numbers)| (name.clone(), Value::from(numbers.to_vec())))
                .collect(),
        )
    }

    fn from_expression(_value: ExpressionValue) -> crate::Result<Self> {
        Err(LumenError::evaluate("`data` can't be an expression"))
    }

    fn to_expression(&self) -> Option<ExpressionValue> {
        None
    }
}

impl Delegated for Instance2dData {
    type Delegate = Deferred<Instance2dData>;

    fn into_delegate(self) -> Self::Delegate {
        Deferred::value(self)
    }
}

impl NodeParamType for Instance2dData {
    fn property_kind() -> PropertyKind {
        PropertyKind::Custom(&INSTANCE_2D_DATA)
    }
}
