//! What every render of a graph would fail on in its expressions, found without evaluating a
//! frame: `node(id, 'param')` reads of what isn't there or can't be read, reads that loop or nest
//! deeper than evaluation allows, globals read where nothing gives them a value, and expressions
//! that read nothing and fail.

use std::{collections::HashMap, sync::Arc};

use crate::{
    composition::Scene,
    error::LumenError,
    expr::{
        BuiltinFn, ExprNode, Expression, ExpressionContext, GlobalVar, MAX_EVALUATION_LEVELS,
        functions, scoped_global,
    },
    graph::Graph,
    node::{Node, NodeKind, PropertyEval, PropertyRead},
};

/// The params a text node evaluates for each glyph, where the glyph globals have values.
const GLYPH_PARAMS: [&str; 4] = [
    "glyph_offset",
    "glyph_scale",
    "glyph_rotation",
    "glyph_opacity",
];

/// An error for the first problem of each param, located at it, and of each node's expressions
/// nested inside a param, located at the node.
pub(super) fn expression_problems(scene: &Scene, template: Option<&str>) -> Vec<LumenError> {
    let graph = &scene.graph;
    let ctx = ExpressionContext {
        fps: scene.timeline.fps,
        width: scene.render_settings.width,
        height: scene.render_settings.height,
        ..ExpressionContext::default()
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
        let in_template = |error: LumenError| match template {
            Some(template) => error.in_template(template),
            None => error,
        };
        let locate = |details: String, param: &str| {
            in_template(LumenError::evaluate(details).located(id, param))
        };
        let mut params = Vec::new();
        for param in node.param_ids() {
            let Some(PropertyRead::Expr(expression)) = node.get_property(param) else {
                continue;
            };
            params.push(expression as *const Expression);
            let problem = match reads.problem(node, Some(param), expression) {
                Some(details) => Some(locate(details, param)),
                None => constant_failure(node, param, expression, &ctx).map(in_template),
            };
            errors.extend(problem);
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
        let mut outcome = Outcome::Levels(0);
        for target in self.targets(expression) {
            if let Some(read) = first_scoped_read(target.expression) {
                return Some(format!(
                    "{} reads `{read}`, which a read from another node has no value for",
                    target.label
                ));
            }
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

    /// The param expressions `expression` reads.
    fn targets(&self, expression: &Expression) -> Vec<Target<'g>> {
        let mut targets = Vec::new();
        functions::visit(expression.ast(), &mut |part| {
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

    fn frame(&self, target: Target<'g>) -> Frame<'g> {
        Frame {
            targets: self.targets(target.expression),
            target,
            next: 0,
            outcome: Outcome::Levels(0),
        }
    }
}

fn key(expression: &Expression) -> *const Expression {
    expression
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

/// The failure of `param` of `node`, located at it, when `expression`, which the param holds,
/// reads nothing that changes, so every frame evaluates it the same way.
fn constant_failure(
    node: &NodeKind,
    param: &str,
    expression: &Expression,
    ctx: &ExpressionContext<'_>,
) -> Option<LumenError> {
    if expression.is_frame_dependent()
        || expression.reads_state()
        || first_scoped_read(expression).is_some()
    {
        return None;
    }
    node.evaluate_property(param, ctx)?.err()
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
        // Reads of another param of the same node, and expressions as deep as evaluation allows,
        // are fine.
        assert_eq!(check(&[(2, "rotate", json!("=node(2, 'scale_x')"))]), []);
        let deep = [
            (2, "pivot_x", json!(nested(46, "frame"))),
            (2, "custom_pivot", json!(true)),
            (4, "pivot_x", json!(nested(44, "node(2, 'pivot_x')"))),
            (4, "custom_pivot", json!(true)),
        ];
        assert_eq!(check(&deep), []);
    }
}
