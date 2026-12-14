//! What every render of a graph would fail on in its expressions, found without evaluating a
//! frame: `node(id, 'param')` reads of what isn't there or can't be read, reads that loop or nest
//! deeper than evaluation allows, globals read where nothing gives them a value, and expressions
//! that read nothing and fail.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use crate::{
    composition::{CompositionBuilder, CompositionTemplate, PropDef, ScenePart},
    error::LumenError,
    expr::{
        BinaryOp, BuiltinFn, ExprNode, Expression, ExpressionContext, GlobalVar,
        MAX_EVALUATION_LEVELS, functions, scoped_global,
    },
    graph::Graph,
    media::AssetMetadata,
    node::{ClipPropValue, Node, NodeId, NodeKind, PropertyEval, PropertyRead},
};

/// The params a text node evaluates for each glyph, where the glyph globals have values.
const GLYPH_PARAMS: [&str; 4] = [
    "glyph_offset",
    "glyph_scale",
    "glyph_rotation",
    "glyph_opacity",
];

/// A param or clip prop holding a constant expression that reads metadata, which a check without
/// the metadata leaves for [`metadata_problems`].
pub(crate) struct MetadataCheck {
    /// The template it is in, or `None` for the root.
    template: Option<String>,
    node: NodeId,
    read: CheckedRead,
}

enum CheckedRead {
    Param(&'static str),
    ClipProp(String),
}

/// An error for the first problem of each param and clip prop, located at it, and of each node's
/// other expressions nested inside a param, located at the node. `templates` declare the props
/// a clip sets, and `metadata` is what the `media_*` calls read, or `None` in a check without it,
/// which adds the constant expressions that read it to `unchecked`.
pub(super) fn expression_problems(
    part: ScenePart<'_>,
    templates: &BTreeMap<String, CompositionTemplate>,
    metadata: Option<&AssetMetadata>,
    unchecked: &mut Vec<MetadataCheck>,
) -> Vec<LumenError> {
    let graph = &part.scene.graph;
    let ctx = part.scene.load_context(metadata);
    let mut defer = |node: NodeId, read: CheckedRead| {
        unchecked.push(MetadataCheck {
            template: part.name().map(str::to_owned),
            node,
            read,
        });
    };
    let mut reads = Reads {
        graph,
        done: HashMap::new(),
    };
    let mut errors = Vec::new();
    let mut nodes = graph.nodes.values().collect::<Vec<_>>();
    NodeKind::sort_by_id(&mut nodes);
    for node in nodes {
        let id = node.id();
        let locate = |details: String, param: &str| {
            part.locate(LumenError::evaluate(details).located(id, param))
        };
        let mut params = Vec::new();
        for param in node.param_ids() {
            let Some(PropertyRead::Expr(expression)) = node.get_property(param) else {
                continue;
            };
            params.push(expression as *const Expression);
            let problem = match reads.problem(node, Some(param), expression) {
                Some(details) => Some(locate(details, param)),
                None if lacks_metadata(expression, &ctx) && is_constant(expression) => {
                    defer(id, CheckedRead::Param(param));
                    None
                }
                None => {
                    constant_failure(node, param, expression, &ctx).map(|error| part.locate(error))
                }
            };
            errors.extend(problem);
        }
        if let NodeKind::Clip(clip) = node {
            let declared = clip
                .template_name()
                .and_then(|name| templates.get(name))
                .map(|template| &template.props);
            for (name, value) in &clip.props().0 {
                let ClipPropValue::Expr(expression) = value else {
                    continue;
                };
                params.push(expression as *const Expression);
                let path = format!("props.{name}");
                let def = declared.and_then(|props| props.get(name));
                let problem = match reads.problem(node, Some(&path), expression) {
                    Some(details) => Some(details),
                    None if def.is_some()
                        && lacks_metadata(expression, &ctx)
                        && is_constant(expression) =>
                    {
                        defer(id, CheckedRead::ClipProp(name.clone()));
                        None
                    }
                    None => def.and_then(|def| constant_prop_failure(def, expression, &ctx)),
                };
                errors.extend(problem.map(|details| locate(details, &path)));
            }
        }
        let mut nested = None;
        node.for_each_expression(&mut |expression| {
            if nested.is_none() && !params.contains(&(expression as *const Expression)) {
                nested = reads.problem(node, None, expression);
            }
        });
        if let Some(details) = nested {
            errors.push(locate(details, ""));
        }
    }
    errors
}

/// How the reads an expression starts end: the levels of evaluation they take at most, or the
/// loop they go round.
#[derive(Debug, Clone)]
enum Outcome {
    Levels(u32),
    Loop(Arc<str>),
}

impl Outcome {
    fn join(&mut self, other: &Self) {
        match (&*self, other) {
            (Self::Loop(_), _) => {}
            (_, Self::Loop(_)) => *self = other.clone(),
            (Self::Levels(levels), Self::Levels(other)) => *self = Self::Levels(*levels.max(other)),
        }
    }

    /// This outcome of the reads of `expression`, with the levels of evaluating it.
    fn evaluating(self, expression: &Expression) -> Self {
        match self {
            Self::Levels(levels) => {
                Self::Levels(levels.saturating_add(expression.evaluation_levels()))
            }
            outcome => outcome,
        }
    }
}

/// A param expression that a read evaluates, and how it is named.
struct Target<'g> {
    expression: &'g Expression,
    label: String,
}

/// An expression whose reads are being followed.
struct Frame<'g> {
    target: Target<'g>,
    targets: Vec<Target<'g>>,
    next: usize,
    outcome: Outcome,
}

/// The outcomes of the param expressions of a graph that reads evaluate, found once each.
struct Reads<'g> {
    graph: &'g Graph,
    done: HashMap<*const Expression, Outcome>,
}

impl<'g> Reads<'g> {
    /// What is wrong with `expression`, held by `param` of `node` (or nested in one of its params
    /// for `None`), that evaluating it at any frame fails on.
    fn problem(
        &mut self,
        node: &NodeKind,
        param: Option<&str>,
        expression: &Expression,
    ) -> Option<String> {
        let mut problem = None;
        functions::visit(expression.ast(), &mut |part| {
            if problem.is_none() {
                problem = unscoped_read(node, param, part).or_else(|| self.missing(part));
            }
        });
        if problem.is_some() {
            return problem;
        }
        for target in self.targets(expression, visit_all) {
            if let Some(read) = first_scoped_read(target.expression) {
                return Some(format!(
                    "{} reads `{read}`, which a read from another node has no value for",
                    target.label
                ));
            }
        }
        let mut outcome = Outcome::Levels(0);
        for target in self.targets(expression, visit_unconditional) {
            outcome.join(&self.resolve(target));
        }
        match outcome.evaluating(expression) {
            Outcome::Loop(path) => Some(format!("node reads go round in a loop: {path}")),
            Outcome::Levels(levels) if levels > MAX_EVALUATION_LEVELS => Some(format!(
                "node reads nest deeper than {MAX_EVALUATION_LEVELS} levels of evaluation: \
                 {levels} levels, counting each expression's depth along the reads"
            )),
            Outcome::Levels(_) => None,
        }
    }

    /// What a `node(id, 'param')` read fails on when the node or its param isn't there or can't
    /// be read.
    fn missing(&self, part: &ExprNode) -> Option<String> {
        let ExprNode::PropertyValue(id, property) = part else {
            return None;
        };
        let Some(node) = self.graph.nodes.get(id) else {
            return Some(format!(
                "node `{}` not found for property reference `{property}`",
                id.0
            ));
        };
        match node.get_property(property) {
            None => Some(format!(
                "property `{property}` not found on node `{}`",
                id.0
            )),
            Some(PropertyRead::Value(None)) => Some(format!(
                "property `{property}` on node {} can't be read in an expression",
                id.0
            )),
            Some(_) => None,
        }
    }

    /// The param expressions `expression` reads in the parts of it `visit` walks.
    fn targets(&self, expression: &Expression, visit: Walk) -> Vec<Target<'g>> {
        let mut targets = Vec::new();
        visit(expression.ast(), &mut |part| {
            let ExprNode::PropertyValue(id, property) = part else {
                return;
            };
            if let Some(PropertyRead::Expr(expression)) = self
                .graph
                .nodes
                .get(id)
                .and_then(|node| node.get_property(property))
            {
                targets.push(Target {
                    expression,
                    label: format!("node {} `{property}`", id.0),
                });
            }
        });
        targets
    }

    /// The outcome of evaluating `start`, following its reads depth first with a stack of its
    /// own, so a long chain of reads can't run out of call stack.
    fn resolve(&mut self, start: Target<'g>) -> Outcome {
        if let Some(outcome) = self.done.get(&key(start.expression)) {
            return outcome.clone();
        }
        let mut open = HashMap::from([(key(start.expression), 0)]);
        let mut stack = vec![self.frame(start)];
        loop {
            let frame = stack
                .last_mut()
                .expect("the stack holds the start until it is done");
            if let Some(target) = frame.targets.get(frame.next) {
                frame.next += 1;
                let found = key(target.expression);
                if let Some(outcome) = self.done.get(&found) {
                    frame.outcome.join(outcome);
                } else if let Some(&at) = open.get(&found) {
                    let path = stack[at..]
                        .iter()
                        .map(|frame| frame.target.label.as_str())
                        .chain([stack[at].target.label.as_str()])
                        .collect::<Vec<_>>()
                        .join(" reads ");
                    let frame = stack.last_mut().expect("a frame is open");
                    frame.outcome.join(&Outcome::Loop(path.into()));
                } else {
                    let target = Target {
                        expression: target.expression,
                        label: target.label.clone(),
                    };
                    open.insert(found, stack.len());
                    let frame = self.frame(target);
                    stack.push(frame);
                }
                continue;
            }
            let frame = stack.pop().expect("a frame is open");
            let found = key(frame.target.expression);
            open.remove(&found);
            let outcome = frame.outcome.evaluating(frame.target.expression);
            self.done.insert(found, outcome.clone());
            match stack.last_mut() {
                Some(reader) => reader.outcome.join(&outcome),
                None => return outcome,
            }
        }
    }

    /// A frame following the reads `target` makes every time it is evaluated. Reads in a branch
    /// that may not run are left to the render, which finds a loop through them as it evaluates.
    fn frame(&self, target: Target<'g>) -> Frame<'g> {
        Frame {
            targets: self.targets(target.expression, visit_unconditional),
            target,
            next: 0,
            outcome: Outcome::Levels(0),
        }
    }
}

fn key(expression: &Expression) -> *const Expression {
    expression
}

/// A walk of an expression's parts, calling its visitor on each.
type Walk = fn(&ExprNode, &mut dyn FnMut(&ExprNode));

fn visit_all(node: &ExprNode, f: &mut dyn FnMut(&ExprNode)) {
    functions::visit(node, &mut |part| f(part));
}

/// Visits `node` and the parts of it that every evaluation of it evaluates: not the arms of an
/// `if`, nor the right of `&&` or `||`.
fn visit_unconditional(node: &ExprNode, f: &mut dyn FnMut(&ExprNode)) {
    f(node);
    match node {
        ExprNode::Conditional(condition, ..) => visit_unconditional(condition, f),
        ExprNode::Binary(left, BinaryOp::And | BinaryOp::Or, _) => visit_unconditional(left, f),
        ExprNode::Chain(BinaryOp::And | BinaryOp::Or, operands) => {
            if let Some(first) = operands.first() {
                visit_unconditional(first, f);
            }
        }
        _ => {
            for child in node.children() {
                visit_unconditional(child, f);
            }
        }
    }
}

/// What is wrong with `part` reading a global or `instance_data` that `param` of `node` has no
/// value for. A nested expression is taken to have the scopes its node gives any of its params.
fn unscoped_read(node: &NodeKind, param: Option<&str>, part: &ExprNode) -> Option<String> {
    let copies = matches!(node, NodeKind::Instance2d(_)) || is_instance_3d(node);
    let per_copy = copies && param != Some("count");
    match part {
        ExprNode::Global(global) => {
            let details = scoped_global(*global)?;
            let glyphs = matches!(node, NodeKind::Text(_))
                && param.is_none_or(|param| GLYPH_PARAMS.contains(&param));
            let available = match global {
                GlobalVar::Instance | GlobalVar::InstanceCount => per_copy,
                _ => glyphs,
            };
            (!available).then_some(details)
        }
        // An `instance_2d` checks its own reads of `data` against it.
        ExprNode::Builtin(BuiltinFn::InstanceData, args)
            if !matches!(node, NodeKind::Instance2d(_)) =>
        {
            let name = match args.as_slice() {
                [ExprNode::Literal(crate::expr::ExpressionValue::String(name))] => &**name,
                _ => "name",
            };
            Some(format!(
                "`instance_data('{name}')` reads `data.{name}`, which only an `instance_2d` that \
                 lists `{name}` in its `data` holds, in its per-copy params"
            ))
        }
        _ => None,
    }
}

#[cfg(feature = "3d")]
fn is_instance_3d(node: &NodeKind) -> bool {
    matches!(node, NodeKind::Instance3d(_))
}

#[cfg(not(feature = "3d"))]
fn is_instance_3d(_: &NodeKind) -> bool {
    false
}

/// The first global or `instance_data` call `expression` reads that only a glyph or a copy gives
/// a value.
fn first_scoped_read(expression: &Expression) -> Option<String> {
    let mut found = None;
    functions::visit(expression.ast(), &mut |part| {
        if found.is_some() {
            return;
        }
        found = match part {
            ExprNode::Global(global) if scoped_global(*global).is_some() => {
                Some(global.name().to_string())
            }
            ExprNode::Builtin(BuiltinFn::InstanceData, _) => Some("instance_data".to_string()),
            _ => None,
        };
    });
    found
}

/// The errors of the constant expressions in `unchecked`, with the metadata `composition` now
/// has, in the order [`expression_problems`] would give them.
pub(super) fn metadata_problems(
    composition: &CompositionBuilder,
    unchecked: &[MetadataCheck],
) -> Vec<LumenError> {
    let mut errors = Vec::new();
    for check in unchecked {
        let part = (composition.scenes())
            .find(|part| part.name() == check.template.as_deref())
            .expect("a check is of a scene of the composition");
        let ctx = part.scene.load_context(composition.metadata.as_ref());
        let node = &part.scene.graph.nodes[&check.node];
        let error = match &check.read {
            CheckedRead::Param(param) => node.evaluate_property(param, &ctx).and_then(Result::err),
            CheckedRead::ClipProp(name) => {
                let NodeKind::Clip(clip) = node else {
                    unreachable!("a clip prop is of a clip");
                };
                let ClipPropValue::Expr(expression) = &clip.props().0[name] else {
                    unreachable!("an unchecked clip prop holds an expression");
                };
                let def = (clip.template_name())
                    .and_then(|template| composition.compositions[template].props.get(name))
                    .expect("an unchecked clip prop is declared");
                constant_prop_failure(def, expression, &ctx).map(|details| {
                    LumenError::evaluate(details).located(check.node, &format!("props.{name}"))
                })
            }
        };
        errors.extend(error.map(|error| part.locate(error)));
    }
    errors
}

/// The failure of `param` of `node`, located at it, when `expression`, which the param holds,
/// reads nothing that changes, so every frame evaluates it the same way.
fn constant_failure(
    node: &NodeKind,
    param: &str,
    expression: &Expression,
    ctx: &ExpressionContext<'_>,
) -> Option<LumenError> {
    if !is_constant(expression) {
        return None;
    }
    node.evaluate_property(param, ctx)?.err()
}

/// Whether `expression` evaluates the same at every frame.
fn is_constant(expression: &Expression) -> bool {
    !(expression.is_frame_dependent()
        || expression.reads_state()
        || first_scoped_read(expression).is_some())
}

/// Whether `ctx`, of a composition checked without metadata, lacks the metadata `expression`
/// reads, so a constant `expression` is checked once the metadata is known.
fn lacks_metadata(expression: &Expression, ctx: &ExpressionContext<'_>) -> bool {
    ctx.metadata.is_none() && crate::json::timing::reads_metadata(expression)
}

/// Why the clip prop `expression`, declared by `def`, fails at every frame, when it reads nothing
/// that changes.
fn constant_prop_failure(
    def: &PropDef,
    expression: &Expression,
    ctx: &ExpressionContext<'_>,
) -> Option<String> {
    if !is_constant(expression) {
        return None;
    }
    match expression.evaluate(ctx) {
        Ok(value) => def.kind.check(value).err(),
        Err(error) => Some(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    /// The code, path and message of each diagnostic of a background through transforms 2 and 4,
    /// with `params` set, each `(id, param, value)`.
    fn check(params: &[(u64, &str, Value)]) -> Vec<(&'static str, String, String)> {
        let mut nodes = vec![
            json!({ "id": 1, "type": "background" }),
            json!({ "id": 2, "type": "transform", "params": {} }),
            json!({ "id": 4, "type": "transform", "params": {} }),
            json!({ "id": 3, "type": "media_output" }),
        ];
        for (id, param, value) in params {
            let index = match id {
                2 => 1,
                _ => 2,
            };
            nodes[index]["params"][*param] = value.clone();
        }
        let document = json!({
            "timeline": { "fps": 30, "duration_frames": 3 },
            "render_settings": { "width": 16, "height": 16 },
            "nodes": nodes,
            "connections": [
                { "from_node": 1, "to_node": 2, "to_port": "source" },
                { "from_node": 2, "to_node": 4, "to_port": "source" },
                { "from_node": 4, "to_node": 3, "to_port": "source" }
            ]
        });
        crate::json::check_value(&document, None, None)
            .into_iter()
            .map(|diagnostic| (diagnostic.code, diagnostic.path, diagnostic.message))
            .collect()
    }

    #[test]
    fn expressions_every_frame_fails_on_are_load_errors() {
        let nested = |depth: usize, inner: &str| {
            format!("={}{inner}{}", "abs(".repeat(depth), ")".repeat(depth))
        };
        for (params, expected) in [
            (
                vec![(2, "rotate", json!("=node(9, 'rotate')"))],
                "node `9` not found for property reference `rotate`",
            ),
            (
                vec![(2, "rotate", json!("=node(4, 'rotatee')"))],
                "property `rotatee` not found on node `4`",
            ),
            (
                vec![(2, "rotate", json!("=node(1, 'paint')"))],
                "property `paint` on node 1 can't be read in an expression",
            ),
            (
                vec![(2, "rotate", json!("=node(2, 'rotate')"))],
                "node reads go round in a loop: node 2 `rotate` reads node 2 `rotate`",
            ),
            (
                vec![
                    (2, "rotate", json!("=node(4, 'scale_x')")),
                    (4, "scale_x", json!("=1 + node(2, 'rotate')")),
                ],
                "node reads go round in a loop: node 4 `scale_x` reads node 2 `rotate` reads \
                 node 4 `scale_x`",
            ),
            (
                vec![
                    (2, "rotate", json!("=node(4, 'rotate')")),
                    (4, "rotate", json!("=node(2, 'rotate')")),
                ],
                "node reads go round in a loop: node 4 `rotate` reads node 2 `rotate` reads \
                 node 4 `rotate`",
            ),
            (
                vec![(2, "rotate", json!("=instance"))],
                "`instance` is only available in the per-copy params",
            ),
            (
                vec![(2, "rotate", json!("=glyph"))],
                "`glyph` is only available in a text node's glyph_offset",
            ),
            (
                vec![(2, "rotate", json!("=instance_data('x')"))],
                "`instance_data('x')` reads `data.x`",
            ),
            (
                vec![
                    (4, "pivot_x", json!(nested(45, "node(2, 'pivot_x')"))),
                    (4, "custom_pivot", json!(true)),
                    (2, "pivot_x", json!(nested(46, "frame"))),
                    (2, "custom_pivot", json!(true)),
                ],
                "node reads nest deeper than 96 levels of evaluation: 97 levels",
            ),
            (vec![(2, "rotate", json!("=1 / 0"))], "division by zero"),
            (
                vec![(2, "rotate", json!("=vec2(1, 2)"))],
                "expected a number, got vec2",
            ),
        ] {
            let found = check(&params);
            let param = params[0].1;
            let path = format!("/nodes/{}/params/{param}", params[0].0 / 2);
            assert!(
                found
                    .iter()
                    .any(|(code, at, message)| *code == "expression.evaluate"
                        && *at == path
                        && message.contains(expected)),
                "{params:?}: {found:?}"
            );
        }
        // Reads of another param of the same node, reads that loop only through branches that may
        // not run, which the render finds as it evaluates, and expressions as deep as evaluation
        // allows, are fine.
        assert_eq!(check(&[(2, "rotate", json!("=node(2, 'scale_x')"))]), []);
        let branches = [
            (2, "rotate", json!("=if(frame < 10, node(4, 'rotate'), 0)")),
            (4, "rotate", json!("=if(frame >= 10, node(2, 'rotate'), 0)")),
        ];
        assert_eq!(check(&branches), []);
        assert_eq!(
            check(&[(
                2,
                "rotate",
                json!("=frame > 99 && frame < 200 && node(2, 'rotate') > 0")
            )]),
            []
        );
        let deep = [
            (2, "pivot_x", json!(nested(46, "frame"))),
            (2, "custom_pivot", json!(true)),
            (4, "pivot_x", json!(nested(44, "node(2, 'pivot_x')"))),
            (4, "custom_pivot", json!(true)),
        ];
        assert_eq!(check(&deep), []);
    }

    #[test]
    fn clip_props_are_checked_at_their_path_against_the_declared_kind() {
        let check = |value: &str| {
            let document = json!({
                "timeline": { "fps": 30, "duration_frames": 3 },
                "render_settings": { "width": 16, "height": 16 },
                "compositions": { "card": {
                    "props": { "alpha": { "type": "number", "default": 1 } },
                    "nodes": [{ "id": 1, "type": "background" }, { "id": 2, "type": "media_output" }],
                    "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
                } },
                "nodes": [
                    { "id": 1, "type": "clip",
                      "params": { "composition": "card", "props": { "alpha": value } } },
                    { "id": 2, "type": "media_output" }
                ],
                "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
            });
            crate::json::check_value(&document, None, None)
                .into_iter()
                .map(|diagnostic| (diagnostic.path, diagnostic.message))
                .collect::<Vec<_>>()
        };
        for (value, expected) in [
            ("=1 / 0", "division by zero"),
            ("='half'", "expected a number, got string"),
            ("=node(9, 'rotate')", "node `9` not found"),
        ] {
            let found = check(value);
            assert!(
                matches!(found.as_slice(), [(path, message)]
                    if path == "/nodes/0/params/props/alpha" && message.contains(expected)),
                "{value}: {found:?}"
            );
        }
        assert_eq!(check("=frame / 10"), []);
    }
}
