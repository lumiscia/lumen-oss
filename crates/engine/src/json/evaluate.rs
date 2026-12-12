//! Evaluating one param of a node at a frame, without rendering.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ParseError, load, read_json};
use crate::expr::InstanceScope;
use crate::{
    composition::{Composition, SceneId},
    diagnostic::Diagnostic,
    error::{At, DocumentError, RenderError},
    node::{Node, NodeId, NodeKind, PropertyEval},
    scope::{FrameTime, Routed, Scope, route},
};

/// Which param of which node to evaluate, and when.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "metadata", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EvaluateRequest {
    /// A node of the root composition.
    pub node: NodeId,
    /// The param's name in the node's `params`. A group of params the node flattens, such as
    /// `position`, is addressed by the names it flattens to.
    pub param: String,
    /// The composition frame, which may be fractional. A node inside a `clip`, or behind a
    /// `time_remap`, is evaluated at the frame of its own time that this frame maps to.
    pub frame: f64,
    /// The copy an `instance_2d`'s or `instance_3d`'s per-copy params are evaluated for, which
    /// they read as `instance`. Other nodes and params ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<u32>,
}

/// The param `request` names, evaluated as a render would at its frame, in the JSON that sets the
/// param. Without media, an expression that needs it fails, and text measures in the bundled font.
/// A composition with errors fails with the diagnostics [`check`](super::check) reports, and
/// anything wrong with the request fails with a diagnostic of its own.
pub fn evaluate_param(
    composition_json: &str,
    request: &EvaluateRequest,
) -> Result<Value, Vec<Diagnostic>> {
    let root = read_json(composition_json)
        .map_err(|error| vec![Diagnostic::from_error(&error, &Value::Null)])?;
    let composition =
        load(&root).map_err(|errors| ParseError::new(&root, errors).into_diagnostics())?;
    evaluate(&composition, request).map_err(|error| vec![Diagnostic::from_error(&error, &root)])
}

fn evaluate(composition: &Composition, request: &EvaluateRequest) -> crate::Result<Value> {
    let graph = composition.graph();
    let at = At::node(request.node);
    let Some(node) = graph.nodes.get(&request.node) else {
        let template = composition
            .compositions()
            .iter()
            .find(|(_, template)| template.scene.graph.nodes.contains_key(&request.node));
        return Err(match template {
            Some((name, _)) => RenderError::TemplateNode {
                at: at.in_template(Some(name)),
            },
            None => RenderError::MissingNode { at },
        }
        .into());
    };
    let scope = Scope::root(composition);
    let frame = local_frame(&scope, request)?;
    let mut ctx = scope.expr_context(frame, None);
    // `count` is the one param of an instance node that isn't evaluated for a copy.
    if let Some(index) = request.instance
        && request.param != "count"
    {
        let instances = match node {
            NodeKind::Instance2d(instances) => Some((
                instances.count(&ctx)?,
                crate::node::vector::drawing::Instance2d::is_per_copy(&request.param),
            )),
            #[cfg(feature = "3d")]
            NodeKind::Instance3d(instances) => Some((
                instances.count(&ctx)?,
                crate::node::scene::Instance3d::is_per_copy(&request.param),
            )),
            _ => None,
        };
        if let Some((count, per_copy)) = instances {
            if per_copy && index >= count {
                return Err(RenderError::evaluating_node(
                    node,
                    format!("there is no copy {index}, as it places {count} copies"),
                )
                .into());
            }
            ctx.instance = Some(InstanceScope { index, count });
        }
    }
    let copy = match node {
        NodeKind::Instance2d(instances) => instances.evaluate_copy_param(&request.param, &ctx),
        #[cfg(feature = "3d")]
        NodeKind::Instance3d(instances) => ctx
            .instance
            .and_then(|copy| instances.literal_copy_param(&request.param, copy.index))
            .map(Ok),
        _ => None,
    };
    if let Some(value) = copy {
        return value;
    }
    node.evaluate_property(&request.param, &ctx)
        .unwrap_or_else(|| {
            Err(DocumentError::UnknownParam {
                at: At::param(request.node, &request.param),
            }
            .into())
        })
}

/// The frame of its own time that `request.node` is evaluated at when the composition is at
/// `request.frame`: the requested frame carried through the clips and time remaps between the
/// output and the node, as rendering does. A node the output doesn't read keeps the requested
/// frame.
fn local_frame(scope: &Scope<'_>, request: &EvaluateRequest) -> crate::Result<FrameTime> {
    let mut walk = Walk {
        target: request.node,
        frames: Vec::new(),
        seen: HashSet::new(),
    };
    let mut pending = vec![(scope.output, scope.clone(), request.frame.into(), false)];
    while let Some((node_id, scope, frame, sampling)) = pending.pop() {
        walk.visit(&scope, node_id, frame, sampling, &mut pending)?;
    }
    let at = At::node(request.node);
    match walk.frames.as_slice() {
        [frame] => Ok(*frame),
        [] if output_reads(scope, request.node) => Err(RenderError::NodeNotEvaluated {
            at,
            frame: request.frame,
        }
        .into()),
        [] => Ok(request.frame.into()),
        frames => Err(RenderError::AmbiguousNodeFrame {
            at,
            frame: request.frame,
            local: frames
                .iter()
                .map(|frame| frame.value().to_string())
                .collect::<Vec<_>>()
                .join(", "),
        }
        .into()),
    }
}

/// A node to visit, with its scope, frame, and whether it is inside a `motion_blur` that samples.
type Visit<'a> = (NodeId, Scope<'a>, FrameTime, bool);

/// The walk of the graph from the output that finds the frames a node is evaluated at.
struct Walk {
    target: NodeId,
    /// Each distinct frame the target was reached at.
    frames: Vec<FrameTime>,
    seen: HashSet<(NodeId, u64, bool)>,
}

impl Walk {
    /// Visits `node_id` of the root at `frame`, and leaves the inputs `route` reads from it on
    /// `pending`, first on top. Templates hold no node of the root, so they aren't entered.
    fn visit<'a>(
        &mut self,
        scope: &Scope<'a>,
        node_id: NodeId,
        frame: FrameTime,
        sampling: bool,
        pending: &mut Vec<Visit<'a>>,
    ) -> crate::Result<()> {
        if !self
            .seen
            .insert((node_id, frame.value().to_bits(), sampling))
        {
            return Ok(());
        }
        if node_id == self.target {
            if !self.frames.iter().any(|seen| seen.value() == frame.value()) {
                self.frames.push(frame);
            }
            return Ok(());
        }
        let Some(node) = scope.node(node_id) else {
            return Ok(());
        };
        for Routed {
            input,
            frame,
            scope,
            instance,
        } in route(scope, node, frame, None, sampling)?.into_iter().rev()
        {
            if scope.id == SceneId::Root {
                let sampling =
                    sampling || (instance.is_some() && matches!(node, NodeKind::MotionBlur(_)));
                pending.push((input.node, scope, frame, sampling));
            }
        }
        Ok(())
    }
}

/// Whether `target` is `scope`'s output or among its inputs, however deep.
fn output_reads(scope: &Scope<'_>, target: NodeId) -> bool {
    let mut seen = HashSet::new();
    let mut pending = vec![scope.output];
    while let Some(node_id) = pending.pop() {
        if node_id == target {
            return true;
        }
        if seen.insert(node_id)
            && let Some(node) = scope.node(node_id)
        {
            pending.extend(
                node.input_ports()
                    .into_iter()
                    .flatten()
                    .map(|input| input.node),
            );
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn composition(nodes: Value, connections: Value) -> String {
        json!({
            "timeline": { "fps": 30, "duration_frames": 90 },
            "render_settings": { "width": 64, "height": 32 },
            "nodes": nodes,
            "connections": connections,
        })
        .to_string()
    }

    fn connect(from_node: u64, to_node: u64, to_port: &str) -> Value {
        json!({ "from_node": from_node, "to_node": to_node, "to_port": to_port })
    }

    fn request(node: u64, param: &str, frame: f64) -> EvaluateRequest {
        EvaluateRequest {
            node: NodeId::new(node),
            param: param.to_string(),
            frame,
            instance: None,
        }
    }

    fn opacity(value: Value) -> String {
        composition(
            json!([
                { "id": 1, "type": "background" },
                { "id": 2, "type": "opacity", "params": { "opacity": value } },
                { "id": 3, "type": "media_output" },
            ]),
            json!([connect(1, 2, "source"), connect(2, 3, "source")]),
        )
    }

    #[test]
    fn a_literal_param_is_returned_as_written() {
        let value = evaluate_param(&opacity(json!(0.25)), &request(2, "opacity", 40.0)).unwrap();
        assert_eq!(value.as_f64(), Some(0.25));
    }

    #[test]
    fn an_expression_is_evaluated_at_the_requested_frame() {
        let json = opacity(json!("=frame / 60 + time"));
        let at = |frame| evaluate_param(&json, &request(2, "opacity", frame)).unwrap();
        assert_eq!(at(0.0).as_f64(), Some(0.0));
        assert_eq!(at(30.0).as_f64(), Some(1.5));
    }

    #[test]
    fn seconds_land_on_the_frame_they_name_at_an_ntsc_rate() {
        let mut json: Value =
            serde_json::from_str(&opacity(json!("=tween(0, 1, 0, 1001ms)"))).unwrap();
        json["timeline"]["fps"] = json!(24_000.0 / 1001.0);
        let json = json.to_string();
        let at = |frame| evaluate_param(&json, &request(2, "opacity", frame)).unwrap();
        assert_eq!(at(24.0).as_f64(), Some(1.0));
    }

    #[cfg(feature = "3d")]
    #[test]
    fn an_instance_3d_param_is_evaluated_for_the_requested_copy() {
        let json = composition(
            json!([
                { "id": 1, "type": "shape_3d" },
                {
                    "id": 2,
                    "type": "instance_3d",
                    "params": { "count": 4, "position": "=vec3(instance * 2, 0, instance_count)" },
                },
                { "id": 3, "type": "render_3d" },
                { "id": 4, "type": "media_output" },
            ]),
            json!([
                connect(1, 2, "scene"),
                connect(2, 3, "scene"),
                connect(3, 4, "source")
            ]),
        );
        let copy = |index| EvaluateRequest {
            instance: Some(index),
            ..request(2, "position", 0.0)
        };
        assert_eq!(
            evaluate_param(&json, &copy(3)).unwrap(),
            json!([6.0, 0.0, 4.0])
        );
        let diagnostics = evaluate_param(&json, &copy(4)).unwrap_err();
        assert_eq!(diagnostics[0].code, "render.node_evaluation");
        assert!(
            diagnostics[0].message.contains("no copy 4"),
            "{diagnostics:?}"
        );
        let diagnostics = evaluate_param(&json, &request(2, "position", 0.0)).unwrap_err();
        assert_eq!(diagnostics[0].code, "expression.evaluate");
        assert_eq!(diagnostics[0].path, "/nodes/1/params/position");
    }

    #[cfg(feature = "3d")]
    #[test]
    fn an_instance_3d_param_is_read_from_the_requested_literal_copy() {
        let json = composition(
            json!([
                { "id": 1, "type": "shape_3d" },
                {
                    "id": 2,
                    "type": "instance_3d",
                    "params": { "copies": [{}, { "position": [2, 0, 1], "tint": "#ff8040" }] },
                },
                { "id": 3, "type": "render_3d" },
                { "id": 4, "type": "media_output" },
            ]),
            json!([
                connect(1, 2, "scene"),
                connect(2, 3, "scene"),
                connect(3, 4, "source")
            ]),
        );
        let copy = |param, index| EvaluateRequest {
            instance: Some(index),
            ..request(2, param, 0.0)
        };
        assert_eq!(
            evaluate_param(&json, &copy("position", 1)).unwrap(),
            json!([2.0, 0.0, 1.0])
        );
        assert_eq!(
            evaluate_param(&json, &copy("tint", 1)).unwrap(),
            json!([255, 128, 64, 255])
        );
        assert_eq!(
            evaluate_param(&json, &copy("scale", 0)).unwrap(),
            json!([1.0, 1.0, 1.0])
        );
    }

    #[test]
    fn an_instance_2d_param_is_read_from_the_requested_literal_copy() {
        let json = composition(
            json!([
                { "id": 1, "type": "shape_2d" },
                { "id": 2, "type": "fill_2d" },
                {
                    "id": 3,
                    "type": "instance_2d",
                    "params": { "copies": [
                        {},
                        { "position": [40, 0] },
                        { "position": [80, 0], "rotation": 45 },
                    ] },
                },
                { "id": 4, "type": "render_2d" },
                { "id": 5, "type": "media_output" },
            ]),
            json!([
                connect(1, 2, "geometry"),
                connect(2, 3, "drawing"),
                connect(3, 4, "drawing"),
                connect(4, 5, "source")
            ]),
        );
        let copy = |param, index| {
            evaluate_param(
                &json,
                &EvaluateRequest {
                    instance: Some(index),
                    ..request(3, param, 0.0)
                },
            )
        };
        assert_eq!(copy("position", 2).unwrap(), json!([80.0, 0.0]));
        assert_eq!(copy("rotation", 2).unwrap(), json!(45.0));
        assert_eq!(copy("rotation", 1).unwrap(), json!(0.0));
        let diagnostics = copy("rotation", 3).unwrap_err();
        assert_eq!(diagnostics[0].code, "render.node_evaluation");
        assert_eq!(diagnostics[0].path, "/nodes/2");
        assert!(
            diagnostics[0]
                .message
                .contains("there is no copy 3, as it places 3 copies"),
            "{diagnostics:?}"
        );
        // A param that isn't per copy ignores the copy asked for, and an unknown one says so.
        assert_eq!(copy("copies", 3).unwrap().as_array().map(Vec::len), Some(3));
        assert_eq!(
            copy("nothing", 3).unwrap_err()[0].code,
            "node.unknown_param"
        );
    }

    #[test]
    fn an_instance_2d_param_reads_the_data_of_the_requested_copy() {
        let json = composition(
            json!([
                { "id": 1, "type": "shape_2d" },
                { "id": 2, "type": "fill_2d" },
                {
                    "id": 3,
                    "type": "instance_2d",
                    "params": {
                        "count": 2,
                        "data": { "height": [12, 34] },
                        "rotation": "=instance_data('height')",
                    },
                },
                { "id": 4, "type": "render_2d" },
                { "id": 5, "type": "media_output" },
            ]),
            json!([
                connect(1, 2, "geometry"),
                connect(2, 3, "drawing"),
                connect(3, 4, "drawing"),
                connect(4, 5, "source")
            ]),
        );
        let copy = |index| EvaluateRequest {
            instance: Some(index),
            ..request(3, "rotation", 0.0)
        };
        assert_eq!(evaluate_param(&json, &copy(1)).unwrap(), json!(34.0));
        assert_eq!(evaluate_param(&json, &copy(0)).unwrap(), json!(12.0));
    }

    #[test]
    fn a_request_the_composition_cannot_answer_gets_a_diagnostic() {
        let json = opacity(json!(1));
        let codes = |request| {
            evaluate_param(&json, &request)
                .unwrap_err()
                .into_iter()
                .map(|diagnostic| (diagnostic.code, diagnostic.path))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            codes(request(2, "blur", 0.0)),
            [("node.unknown_param", "/nodes/1/params/blur".to_string())]
        );
        assert_eq!(
            codes(request(9, "opacity", 0.0)),
            [("render.missing_node", "/nodes".to_string())]
        );
        assert_eq!(
            evaluate_param("{", &request(2, "opacity", 0.0)).unwrap_err()[0].code,
            "document.syntax"
        );
    }

    #[test]
    fn a_template_node_is_not_evaluated() {
        let json = json!({
            "timeline": { "fps": 30, "duration_frames": 90 },
            "render_settings": { "width": 64, "height": 32 },
            "nodes": [{ "id": 1, "type": "background" }, { "id": 2, "type": "media_output" }],
            "connections": [connect(1, 2, "source")],
            "compositions": { "card": {
                "nodes": [{ "id": 7, "type": "background" }, { "id": 8, "type": "media_output" }],
                "connections": [connect(7, 8, "source")],
            } },
        })
        .to_string();
        let diagnostics = evaluate_param(&json, &request(7, "width", 0.0)).unwrap_err();
        assert_eq!(diagnostics[0].code, "render.template_node");
        assert_eq!(diagnostics[0].path, "/compositions/card/nodes/0");
    }

    fn clip_chain(starts: &[i64]) -> String {
        let mut nodes = vec![
            json!({ "id": 1, "type": "background" }),
            json!({ "id": 2, "type": "opacity", "params": { "opacity": "=frame / 100" } }),
        ];
        let mut connections = vec![connect(1, 2, "source")];
        let mut clips = Vec::new();
        for (index, start) in starts.iter().enumerate() {
            let id = 3 + index as u64;
            nodes.push(json!({ "id": id, "type": "clip", "params": { "start_frame": start } }));
            connections.push(connect(2, id, "source"));
            clips.push(id);
        }
        let output = 3 + starts.len() as u64;
        match clips.as_slice() {
            [only] => connections.push(connect(*only, output, "source")),
            [first, second] => {
                nodes.push(json!({ "id": output, "type": "merge" }));
                connections.push(connect(*first, output, "base"));
                connections.push(connect(*second, output, "overlay"));
                nodes.push(json!({ "id": output + 1, "type": "media_output" }));
                connections.push(connect(output, output + 1, "source"));
                return composition(json!(nodes), json!(connections));
            }
            _ => unreachable!(),
        }
        nodes.push(json!({ "id": output, "type": "media_output" }));
        composition(json!(nodes), json!(connections))
    }

    #[test]
    fn a_node_upstream_of_a_clip_is_evaluated_at_its_local_frame() {
        let json = clip_chain(&[30]);
        let at = |frame| evaluate_param(&json, &request(2, "opacity", frame));
        assert_eq!(at(60.0).unwrap().as_f64(), Some(0.3));
        assert_eq!(at(40.5).unwrap().as_f64(), Some(0.105));
        let diagnostics = at(10.0).unwrap_err();
        assert_eq!(diagnostics[0].code, "render.node_not_evaluated");
        assert_eq!(diagnostics[0].path, "/nodes/1");
    }

    #[test]
    fn a_node_reached_at_several_local_frames_is_ambiguous() {
        let json = clip_chain(&[30, 40]);
        let at = |frame| evaluate_param(&json, &request(2, "opacity", frame));
        assert_eq!(at(45.0).unwrap_err()[0].code, "render.ambiguous_node_frame");
        // The first clip hasn't started, so only the second reaches the node.
        assert_eq!(at(35.0).unwrap().as_f64(), Some(0.05));
    }

    #[test]
    fn expressions_nested_in_wgsl_shader_uniforms_are_evaluated() {
        let shader = "struct P { amount: f32, center: vec2<f32> } @group(0) @binding(1) var<uniform> p: P; \
             @compute @workgroup_size(8, 8, 1) fn cs_main() {}";
        let json = |uniforms| {
            composition(
                json!([
                    { "id": 1, "type": "background" },
                    { "id": 2, "type": "wgsl_shader", "params": { "shader": shader, "uniforms": uniforms } },
                    { "id": 3, "type": "media_output" },
                ]),
                json!([connect(1, 2, "source"), connect(2, 3, "source")]),
            )
        };
        let evaluated = evaluate_param(
            &json(json!({ "amount": "=frame / 100", "center": [1, "=frame"] })),
            &request(2, "uniforms", 60.0),
        )
        .unwrap();
        assert_eq!(evaluated, json!({ "amount": 0.6, "center": [1.0, 60.0] }));
        let diagnostics = evaluate_param(
            &json(json!({ "amount": "=frame / 100", "center": "='abc'" })),
            &request(2, "uniforms", 60.0),
        )
        .unwrap_err();
        assert_eq!(diagnostics[0].path, "/nodes/1/params/uniforms/center");
    }

    #[test]
    fn expressions_nested_in_clip_props_are_evaluated() {
        let json = |props| {
            json!({
                "timeline": { "fps": 30, "duration_frames": 90 },
                "render_settings": { "width": 64, "height": 32 },
                "nodes": [
                    { "id": 1, "type": "clip", "params": { "composition": "card", "props": props } },
                    { "id": 2, "type": "media_output" },
                ],
                "connections": [connect(1, 2, "source")],
                "compositions": { "card": {
                    "props": { "index": { "type": "number" } },
                    "nodes": [{ "id": 7, "type": "background" }, { "id": 8, "type": "media_output" }],
                    "connections": [connect(7, 8, "source")],
                } },
            })
            .to_string()
        };
        let evaluated = evaluate_param(
            &json(json!({ "index": "=frame / 10" })),
            &request(1, "props", 30.0),
        );
        assert_eq!(evaluated.unwrap(), json!({ "index": 3.0 }));
        let diagnostics = evaluate_param(
            &json(json!({ "index": "=frame > 1" })),
            &request(1, "props", 30.0),
        )
        .unwrap_err();
        assert!(
            diagnostics[0].path.ends_with("/props/index"),
            "{diagnostics:?}"
        );
    }

    #[test]
    fn text_spans_are_evaluated_with_their_styles() {
        let json = composition(
            json!([
                { "id": 1, "type": "text", "params": { "content": [
                    { "text": "a", "font_size": "=frame", "color": "=rgb(255, 0, 0)" },
                    { "text": "b", "underline": { "thickness": "=frame / 5" } },
                ] } },
                { "id": 2, "type": "media_output" },
            ]),
            json!([connect(1, 2, "source")]),
        );
        let content = evaluate_param(&json, &request(1, "content", 10.0)).unwrap();
        assert_eq!(content[0]["font_size"], json!(10.0));
        assert_eq!(content[0]["color"], json!([255, 0, 0, 255]));
        assert_eq!(content[1]["underline"]["thickness"], json!(2.0));
    }

    #[test]
    fn a_composition_with_errors_gets_the_diagnostics_check_reports() {
        let json = opacity(json!("=nope"));
        let expected = crate::json::check(&json, None, None);
        assert!(!expected.is_empty());
        assert_eq!(
            evaluate_param(&json, &request(2, "opacity", 0.0)).unwrap_err(),
            expected
        );
    }
}
