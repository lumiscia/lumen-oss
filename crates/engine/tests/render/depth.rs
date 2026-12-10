//! How deep a graph may nest before a frame refuses it, on the 2 MiB stack of a default thread.

use lumen_engine::{
    composition::Composition, diagnostic::Diagnostic, gpu::RenderTarget,
    media::collect_frame_requirements,
};
use serde_json::{Value, json};

use crate::support::{TestMedia, gpu};

/// Runs `run` on a thread with the default 2 MiB stack.
fn on_default_stack<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(run)
        .expect("spawns")
        .join()
        .expect("does not panic")
}

/// A line of text drawn through `links` nodes of `kind` in a row, into the output, node `links + 2`.
fn chain(kind: &str, params: Value, links: u64) -> Value {
    let mut nodes = vec![json!({ "id": 1, "type": "text", "params": {
        "content": "Deep", "font_size": 16, "color": "#30dc40"
    } })];
    let mut connections = Vec::new();
    for id in 2..links + 3 {
        let kind = if id == links + 2 {
            "media_output"
        } else {
            kind
        };
        nodes.push(json!({ "id": id, "type": kind, "params": params }));
        connections.push(json!({ "from_node": id - 1, "to_node": id, "to_port": "source" }));
    }
    nodes
        .last_mut()
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("params");
    json!({
        "timeline": { "fps": 30, "duration_frames": 1 },
        "render_settings": { "width": 64, "height": 32 },
        "nodes": nodes,
        "connections": connections,
    })
}

/// What loading `document` or rendering its first frame on a default stack fails with, as a
/// diagnostic, or `None` when it renders. Media prediction runs first, and must agree.
fn first_frame_error(document: Value) -> Option<Diagnostic> {
    on_default_stack(move || {
        let composition: Composition = match lumen_engine::json::parse_value(&document) {
            Ok(composition) => composition,
            Err(error) => {
                let [diagnostic] = error.diagnostics() else {
                    panic!("one error: {:?}", error.diagnostics());
                };
                return Some(diagnostic.clone());
            }
        };
        let media = TestMedia::default();
        let predicted = collect_frame_requirements(&composition, &media, 0).err();
        let gpu = gpu();
        let rendered = gpu
            .renderer()
            .render(&composition, 0.0, &media, RenderTarget::Owned)
            .err();
        assert_eq!(
            predicted.as_ref().map(ToString::to_string),
            rendered.as_ref().map(ToString::to_string),
            "prediction and rendering disagree"
        );
        rendered.map(|error| Diagnostic::from_error(&error, &document))
    })
}

#[test]
fn a_chain_too_deep_to_record_fails_with_an_error_instead_of_overflowing_the_stack() {
    let document = chain("transform", json!({ "rotate": 1 }), 500);
    // Loading finds it, so a check reports it before any render.
    assert!(lumen_engine::json::parse_value(&document).is_err());
    let error = first_frame_error(document).expect("500 transforms are too deep");
    assert_eq!(error.code, "render.too_deeply_nested");
    // The output, node 502, is the first of the 48 nodes recorded; node 454 is the 49th.
    assert_eq!(error.node.map(|node| node.0), Some(454));
    assert_eq!(error.path, "/nodes/453");
    assert!(
        error
            .message
            .starts_with("node 454 is more than 48 nodes deep"),
        "{}",
        error.message
    );
}

/// Makes the text at the bottom of `chain` evaluate the costliest expression the evaluator allows
/// while every node above it is still recording. The text's `opacity` reads the `rotate` of a
/// `transform`, and each nests right-leaning sums as deep as the 96 evaluation levels allow. The
/// second ends in the measurement of a text node, which shapes text with all those evaluations open.
fn with_the_costliest_expression(mut document: Value) -> Value {
    let nest = |levels: usize, leaf: &str| {
        format!("{}{leaf}{}", "1 + (".repeat(levels), ")".repeat(levels))
    };
    document["nodes"][0]["params"]["opacity"] =
        json!(format!("=min({}, 1)", nest(44, "node(900, 'rotate')")));
    let nodes = document["nodes"].as_array_mut().unwrap();
    nodes.push(json!({ "id": 900, "type": "transform", "params": {
        "rotate": format!("={}", nest(44, "text_width(node(901))"))
    } }));
    nodes.push(
        json!({ "id": 901, "type": "text", "params": { "content": "WWW", "font_size": 16 } }),
    );
    document["connections"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "from_node": 1, "to_node": 900, "to_port": "source" }));
    document
}

#[test]
fn the_deepest_chains_allowed_render_on_a_default_stack_with_the_costliest_expression() {
    // The output, 46 nodes and the text are 48 deep. `transform` has the largest frame of the nodes
    // with an input, with `color_grade` next after keeping its colour table out of it. In a debug
    // build the heaviest chain, 46 transforms, needs about 1.65 MiB of the 2 MiB.
    for (kind, params) in [
        ("color_grade", json!({})),
        ("transform", json!({ "rotate": 1 })),
    ] {
        let document = with_the_costliest_expression(chain(kind, params, 46));
        assert!(first_frame_error(document).is_none(), "{kind}");
    }
}

/// `chain` of transforms with its text replaced by a `render_2d` of a filled path, placed by
/// `merges` `merge_2d` nodes in a row.
fn chain_to_a_drawing(links: u64, merges: u64) -> Value {
    let mut document = chain("transform", json!({ "rotate": 1 }), links);
    document["nodes"][0] = json!({ "id": 1, "type": "render_2d" });
    let nodes = document["nodes"].as_array_mut().unwrap();
    nodes.push(json!({ "id": 1001, "type": "path_2d", "params": {
        "data": "M 0 0 L 10 0 L 0 10 Z"
    } }));
    nodes.push(json!({ "id": 1002, "type": "fill_2d", "params": { "paint": "#30dc40" } }));
    let last = 1002 + merges;
    for id in 1003..=last {
        nodes.push(json!({ "id": id, "type": "merge_2d" }));
    }
    let connections = document["connections"].as_array_mut().unwrap();
    connections.push(json!({ "from_node": 1001, "to_node": 1002, "to_port": "geometry" }));
    for id in 1003..=last {
        connections.push(json!({ "from_node": id - 1, "to_node": id, "to_port": "drawings" }));
    }
    connections.push(json!({ "from_node": last, "to_node": 1, "to_port": "drawing" }));
    document
}

#[test]
fn the_nodes_of_a_drawing_do_not_count_towards_the_depth() {
    for merges in [0, 2000] {
        assert!(first_frame_error(chain_to_a_drawing(46, merges)).is_none());
        let error = first_frame_error(chain_to_a_drawing(47, merges)).expect("49 rasters deep");
        assert_eq!(error.node.map(|node| node.0), Some(1));
    }
}

#[test]
fn the_deepest_drawing_allowed_evaluates_on_a_default_stack() {
    on_default_stack(|| {
        let mut document = chain_to_a_drawing(46, 4000);
        let nodes = document["nodes"].as_array_mut().unwrap();
        nodes.push(json!({ "id": 900, "type": "transform" }));
        nodes.push(json!({ "id": 901, "type": "background" }));
        document["connections"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "from_node": 901, "to_node": 900, "to_port": "source" }));
        let document = document.to_string();
        // The fill at the bottom of the drawing, and a background the output doesn't read.
        for (node, param) in [(1002, "opacity"), (901, "paint")] {
            let request = lumen_engine::json::EvaluateRequest {
                node: lumen_engine::node::NodeId::new(node),
                param: param.to_string(),
                frame: 0.0,
                instance: None,
            };
            let value = lumen_engine::json::evaluate_param(&document, &request);
            assert!(value.is_ok(), "{value:?}");
        }
    });
}

#[test]
fn a_deep_read_of_an_input_that_is_already_recorded_is_not_too_deep() {
    // The merge records its base, a background, first. The overlay's 46 transforms read that
    // background again as their 49th node, from the cache.
    let mut nodes = vec![
        json!({ "id": 1, "type": "background", "params": { "paint": [200, 30, 30, 255] } }),
        json!({ "id": 2, "type": "merge" }),
        json!({ "id": 3, "type": "media_output" }),
    ];
    let mut connections = vec![
        json!({ "from_node": 1, "to_node": 2, "to_port": "base" }),
        json!({ "from_node": 2, "to_node": 3, "to_port": "source" }),
    ];
    for id in 10..56 {
        nodes.push(json!({ "id": id, "type": "transform", "params": { "rotate": 1 } }));
        let from = if id == 10 { 1 } else { id - 1 };
        connections.push(json!({ "from_node": from, "to_node": id, "to_port": "source" }));
    }
    connections.push(json!({ "from_node": 55, "to_node": 2, "to_port": "overlay" }));
    let document = json!({
        "timeline": { "fps": 30, "duration_frames": 1 },
        "render_settings": { "width": 64, "height": 32 },
        "nodes": nodes,
        "connections": connections,
    });
    assert!(first_frame_error(document).is_none());
}

#[test]
fn templates_nested_through_clips_count_towards_the_depth() {
    // Each template plays the one before it, and its clip reads past the output it plays into:
    // one node per template.
    let mut compositions = serde_json::Map::new();
    for index in 0..60 {
        let mut content = match index {
            0 => json!({ "type": "background", "params": { "paint": [200, 30, 30, 255] } }),
            _ => json!({ "type": "clip", "params": { "composition": format!("t{}", index - 1) } }),
        };
        content["id"] = json!(1);
        compositions.insert(
            format!("t{index}"),
            json!({
                "nodes": [content, { "id": 2, "type": "media_output" }],
                "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }],
            }),
        );
    }
    let document = json!({
        "timeline": { "fps": 30, "duration_frames": 1 },
        "render_settings": { "width": 64, "height": 32 },
        "compositions": compositions,
        "nodes": [
            { "id": 1, "type": "clip", "params": { "composition": "t59" } },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }],
    });
    assert!(lumen_engine::json::parse_value(&document).is_err());
    let error = first_frame_error(document).expect("60 nested templates are too deep");
    assert_eq!(error.code, "render.too_deeply_nested");
    // The root's two nodes and the clips of `t59` to `t14` make 48; the 49th is the clip of `t13`.
    assert_eq!(error.path, "/compositions/t13/nodes/0");
    assert!(
        error
            .message
            .starts_with("composition `t13`: node 1 is more than 48 nodes deep"),
        "{}",
        error.message
    );
}
