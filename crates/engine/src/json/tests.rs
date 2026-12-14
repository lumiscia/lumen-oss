use super::*;
use crate::expr::ExpressionValue;
use crate::media::{AssetResolver, BoundSources, MediaBinding, MediaBindings, NoAssets};

#[test]
fn parses_every_bundled_demo() {
    let demos = concat!(env!("CARGO_MANIFEST_DIR"), "/../cli/demo");
    for entry in std::fs::read_dir(demos).unwrap() {
        let path = entry.unwrap().path();
        let source = std::fs::read_to_string(&path).unwrap();
        parse(&source).unwrap_or_else(|error| panic!("{}: {error:#}", path.display()));
    }
}

fn audio_composition(audio: Value) -> Result<Composition, ParseError> {
    parse_value(&serde_json::json!({
        "timeline": { "fps": 30, "duration_frames": 90 },
        "render_settings": { "width": 16, "height": 16 },
        "assets": { "voice": "audio" },
        "audio": audio,
        "nodes": [
            { "id": 1, "type": "background", "params": { "width": 16, "height": 16 } },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [
            { "from_node": 1, "from_port": "output", "to_node": 2, "to_port": "source" }
        ]
    }))
}

#[test]
fn audio_ids_and_track_references_are_checked() {
    let clip = |id: &str, track_id: &str, duration_seconds: f64| {
        serde_json::json!({
            "id": id,
            "source": "voice",
            "track_id": track_id,
            "start_seconds": 0,
            "duration_seconds": duration_seconds
        })
    };
    let error = |tracks: Value, clips: Value| {
        let audio = serde_json::json!({ "tracks": tracks, "clips": clips });
        format!("{:#}", audio_composition(audio).unwrap_err())
    };
    let main = serde_json::json!([{ "id": "main" }, { "id": "fx" }]);

    let unknown = error(main.clone(), serde_json::json!([clip("a", "typo", 0.1)]));
    assert!(
        unknown.contains("clip `a` names unknown track `typo`; declared tracks: `main`, `fx`"),
        "{unknown}"
    );
    let undeclared = error(
        serde_json::json!([]),
        serde_json::json!([clip("a", "x", 0.001)]),
    );
    assert!(undeclared.contains("declared tracks: none"), "{undeclared}");
    let tracks = error(
        serde_json::json!([{ "id": "main" }, { "id": "main" }]),
        serde_json::json!([]),
    );
    assert!(tracks.contains("duplicate track id `main`"), "{tracks}");
    let clips = error(
        main.clone(),
        serde_json::json!([clip("a", "main", 0.1), clip("a", "fx", 0.1)]),
    );
    assert!(clips.contains("duplicate clip id `a`"), "{clips}");
    let duration = error(main, serde_json::json!([clip("a", "main", 0.0)]));
    assert!(
        duration.contains("clip `a` duration_seconds must be finite and at least one sample long"),
        "{duration}"
    );
}

#[test]
fn builders_get_the_audio_checks_too() {
    let composition = audio_composition(serde_json::json!({
        "tracks": [{ "id": "main" }],
        "clips": []
    }))
    .unwrap();
    let mut builder = composition.into_builder();
    let audio = builder.audio.as_mut().unwrap();
    audio.tracks[0].gain = f32::NAN.into();
    let errors = builder.build().unwrap_err();
    assert!(
        errors[0].to_string().contains("track `main` gain"),
        "{}",
        errors[0]
    );
}

fn graph_error(nodes: Value, connections: Value) -> String {
    let error = parse_value(&serde_json::json!({
        "timeline": { "fps": 30, "duration_frames": 90 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": nodes,
        "connections": connections
    }))
    .unwrap_err();
    format!("{error:#}")
}

#[test]
fn instance_2d_params_that_cant_place_their_copies_fail_check() {
    for (params, expected) in [
        (
            serde_json::json!({
                "copies": [{ "position": [10, 10] }], "count": 2, "tint": "#ff0000"
            }),
            "can't be set together with `count`, `tint`",
        ),
        (
            serde_json::json!({
                "count": 2,
                "data": { "height": [1, 2] },
                "scale": "=vec2(1, instance_data('weight'))"
            }),
            "`scale` reads `data.weight`, but `data` lists only `height`",
        ),
        (
            serde_json::json!({
                "copies": [{ "position": [10, 10] }], "data": { "height": [1] }
            }),
            "can't be set together with `data`",
        ),
        (
            serde_json::json!({ "count": "=instance + 1" }),
            "`count` is evaluated once for all copies, so it can't read `instance`",
        ),
        (
            serde_json::json!({ "count": 16385 }),
            "must be an integer from 0 to 16384, got 16385",
        ),
        (
            serde_json::json!({
                "count": 4,
                "data": { "height": [1, 2, 3] },
                "position": "=vec2(instance, instance_data('height'))"
            }),
            "`position` reads `data.height` for every copy, but it holds 3 numbers for 4 copies",
        ),
    ] {
        let error = graph_error(
            serde_json::json!([
                { "id": 1, "type": "path_2d", "params": { "data": "M 0 0 L 10 10" } },
                { "id": 2, "type": "fill_2d" },
                { "id": 3, "type": "instance_2d", "params": params },
                { "id": 4, "type": "render_2d" }
            ]),
            serde_json::json!([
                { "from_node": 1, "to_node": 2, "to_port": "geometry" },
                { "from_node": 2, "to_node": 3, "to_port": "drawing" },
                { "from_node": 3, "to_node": 4, "to_port": "drawing" }
            ]),
        );
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

#[test]
fn unknown_variables_name_the_node_param_and_variable_at_load() {
    for (params, param) in [
        (serde_json::json!({ "opacity": "=foo + 1" }), "opacity"),
        (
            serde_json::json!({ "content": [{ "text": "a", "font_size": "=foo + 1" }] }),
            "font_size",
        ),
    ] {
        let error = graph_error(
            serde_json::json!([{ "id": 3, "type": "text", "params": params }]),
            serde_json::json!([]),
        );
        for expected in ["node 3", param, "unknown variable `foo`"] {
            assert!(error.contains(expected), "{expected}: {error}");
        }
    }
}

#[test]
fn a_long_expression_that_does_not_parse_is_quoted_around_the_failure() {
    let frames = vec!["frame"; 100].join(" + ");
    let tail = |source: &str| format!("`=…{}`", &source[source.len() - 80..]);
    for (source, failure) in [
        (format!("{frames} + {frames} + )"), "+ )"),
        (format!("{frames} + {frames} &"), "&"),
        (format!("{frames} + {frames} + frmae"), "frmae"),
        (format!("{frames} + nope(1) + {frames}"), "nope"),
    ] {
        let error = graph_error(
            serde_json::json!([{ "id": 3, "type": "opacity", "params": { "opacity": format!("={source}") } }]),
            serde_json::json!([]),
        );
        let at = source.find(failure).unwrap();
        let quoted = if at + 40 >= source.len() {
            tail(&source)
        } else {
            format!("`=…{}…`", &source[at - 40..at + 40])
        };
        assert!(error.contains(&quoted), "{failure}: {error}");
        assert!(error.len() < 400, "{error}");
    }
}

#[test]
fn duplicate_node_ids_are_rejected_within_a_graph() {
    let error = graph_error(
        serde_json::json!([
            { "id": 1, "type": "background" },
            { "id": 1, "type": "media_output" }
        ]),
        serde_json::json!([]),
    );
    assert!(error.contains("node 1: duplicate node id"), "{error}");
}

#[test]
fn malformed_params_and_unknown_keys_name_what_is_wrong() {
    for (params, got) in [
        (serde_json::json!(5), "a number"),
        (serde_json::json!("x"), "a string"),
        (serde_json::json!(true), "a boolean"),
        (serde_json::json!([]), "an array"),
        (Value::Null, "null"),
    ] {
        let error = graph_error(
            serde_json::json!([{ "id": 7, "type": "background", "params": params }]),
            serde_json::json!([]),
        );
        assert!(
            error.contains(&format!(
                "node 7 (`background`): `params` must be an object, got {got}"
            )),
            "{error}"
        );
    }

    let error = graph_error(
        serde_json::json!([{ "id": 7, "type": "background", "properties": {} }]),
        serde_json::json!([]),
    );
    assert!(
        error.contains("nodes[0].properties: unknown field `properties`, expected one of `id`, `type`, `params`"),
        "{error}"
    );

    let error = graph_error(
        serde_json::json!([
            { "id": 1, "type": "background" },
            { "id": 2, "type": "media_output" }
        ]),
        serde_json::json!([
            { "from_node": 1, "to_node": 2, "to_port": "source", "toPort": "source" }
        ]),
    );
    assert!(
        error.contains("connections[0].toPort: unknown field `toPort`"),
        "{error}"
    );
}

#[test]
fn a_connection_names_an_output_its_source_has_or_none() {
    let composition = |source: &str, from_port: Value| {
        serde_json::json!({
            "timeline": { "fps": 30, "duration_frames": 90 },
            "render_settings": { "width": 16, "height": 16 },
            "nodes": [
                { "id": 1, "type": source },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [
                { "from_node": 1, "from_port": from_port, "to_node": 2, "to_port": "source" }
            ]
        })
    };
    assert!(parse_value(&composition("background", serde_json::json!("output"))).is_ok());
    let mut omitted = composition("background", Value::Null);
    omitted["connections"][0]
        .as_object_mut()
        .unwrap()
        .remove("from_port");
    assert!(parse_value(&omitted).is_ok());
    let cases = [
        ("background", "mask", "its only output is `output`"),
        #[cfg(feature = "3d")]
        (
            "render_3d",
            "velocity",
            "its outputs are `output`, `color`, `depth`, `normal`, `matte`, `light` and \
             `albedo`",
        ),
    ];
    for (source, port, outputs) in cases {
        let document = composition(source, serde_json::json!(port));
        let error = parse_value(&document).unwrap_err();
        let expected = format!("connection 0: node 1 has no output \"{port}\"; {outputs}");
        assert!(format!("{error:#}").contains(&expected), "{error:#}");
        let diagnostics = check_value(&document, None, None);
        assert_eq!(diagnostics[0].code, "connection.invalid_from_port");
    }

    let (background, output) = (NodeId::new(1), NodeId::new(2));
    let mut graph = Graph::new();
    graph.nodes.insert(
        background,
        NodeKind::Background(Box::new(crate::node::source::background::Background {
            id: background,
            ..Default::default()
        })),
    );
    graph.nodes.insert(
        output,
        NodeKind::MediaOutput(Box::new(crate::node::media_output::MediaOutput {
            id: output,
            source: Some(crate::node::OutputRef::new(
                background,
                OutputPort::named(0),
            )),
        })),
    );
    let errors = graph
        .validate(&crate::graph::TemplateOutputs::new(), false)
        .unwrap_err();
    let messages: Vec<_> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(
        messages,
        ["node 2: node 1 has no named output 0; its only output is `output`"]
    );
    assert!(matches!(
        errors[0],
        LumenError::GraphValidation(GraphValidationError::InvalidFromPort(_))
    ));
}

#[cfg(feature = "3d")]
#[test]
fn a_connection_from_a_named_output_is_checked_against_that_outputs_kind() {
    let document = serde_json::json!({
        "timeline": { "fps": 30, "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": [
            { "id": 1, "type": "shape_3d" },
            { "id": 2, "type": "render_3d" },
            { "id": 3, "type": "merge_3d" },
            { "id": 4, "type": "render_3d" },
            { "id": 5, "type": "media_output" }
        ],
        "connections": [
            { "from_node": 1, "to_node": 2, "to_port": "scene" },
            { "from_node": 2, "from_port": "depth", "to_node": 3, "to_port": "objects" },
            { "from_node": 3, "to_node": 4, "to_port": "scene" },
            { "from_node": 4, "to_node": 5, "to_port": "source" }
        ]
    });
    let error = parse_value(&document).unwrap_err();
    assert!(
        format!("{error:#}").contains(
            "node 3: input `objects` takes a scene, but output `depth` of node 2 is a raster"
        ),
        "{error:#}"
    );
    assert_eq!(
        codes_and_paths(&check_value(&document, None, None)),
        [("connection.wrong_kind", "/connections/1", Some(3))]
    );
}

#[test]
fn positional_arrays_are_rejected_where_objects_belong() {
    let valid = serde_json::json!({
        "metadata": { "name": "card" },
        "timeline": { "fps": 30, "duration_frames": 90 },
        "render_settings": { "width": 16, "height": 16 },
        "assets": { "voice": "audio" },
        "audio": {
            "tracks": [{ "id": "track-1" }],
            "clips": [{
                "id": "clip-1",
                "source": "voice",
                "track_id": "track-1",
                "start_seconds": 0,
                "duration_seconds": 0.1
            }]
        },
        "compositions": {
            "card": {
                "props": { "index": { "type": "number" } },
                "nodes": [{ "id": 1, "type": "background" }, { "id": 2, "type": "media_output" }],
                "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
            }
        },
        "nodes": [
            { "id": 1, "type": "background", "params": { "width": 16, "height": 16 } },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    });
    parse_value(&valid).unwrap();

    for (pointer, positional, path) in [
        ("/timeline", serde_json::json!([30, 10]), "timeline"),
        (
            "/render_settings",
            serde_json::json!([16, 16]),
            "render_settings",
        ),
        ("/nodes/0", serde_json::json!([1, "background"]), "nodes[0]"),
        (
            "/connections/0",
            serde_json::json!([1, null, 2, "source"]),
            "connections[0]",
        ),
        ("/metadata", serde_json::json!(["card"]), "metadata"),
        ("/audio", serde_json::json!([[], []]), "audio"),
        (
            "/audio/tracks/0",
            serde_json::json!(["track-1"]),
            "audio.tracks[0]",
        ),
        (
            "/audio/clips/0",
            serde_json::json!(["clip-1"]),
            "audio.clips[0]",
        ),
        (
            "/compositions/card",
            serde_json::json!([]),
            "compositions.card",
        ),
        (
            "/compositions/card/nodes/0",
            serde_json::json!([1, "background"]),
            "compositions.card.nodes[0]",
        ),
        (
            "/compositions/card/props/index",
            serde_json::json!(["number"]),
            "compositions.card.props.index",
        ),
    ] {
        let mut document = valid.clone();
        *document.pointer_mut(pointer).unwrap() = positional;
        let error = format!("{:#}", parse_value(&document).expect_err(path));
        assert!(
            error.contains(path) && error.contains("an object"),
            "{error}"
        );
    }
    let error = format!("{:#}", parse_value(&serde_json::json!([])).err().unwrap());
    assert!(error.contains("an object"), "{error}");
}

#[test]
fn audio_gain_must_be_a_finite_non_negative_number() {
    let parse_audio = |track_gain: Value, clip_gain: Value| {
        parse_value(&serde_json::json!({
            "timeline": { "fps": 30, "duration_frames": 90 },
            "render_settings": { "width": 16, "height": 16 },
            "assets": { "voice": "audio" },
            "audio": {
                "tracks": [{ "id": "track-1", "gain": track_gain }],
                "clips": [{
                    "id": "clip-1",
                    "source": "voice",
                    "track_id": "track-1",
                    "start_seconds": 0,
                    "duration_seconds": 0.1,
                    "gain": clip_gain
                }]
            },
            "nodes": [
                { "id": 1, "type": "background", "params": { "width": 16, "height": 16 } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [
                { "from_node": 1, "from_port": "output", "to_node": 2, "to_port": "source" }
            ]
        }))
    };

    let comp = parse_audio(serde_json::json!(-0.0), serde_json::json!(2.5)).unwrap();
    let audio = comp.audio().unwrap();
    assert_eq!(audio.tracks[0].gain, 0.0.into());
    assert_eq!(audio.clips[0].gain, 2.5.into());

    for (invalid, track, clip) in [
        (
            serde_json::json!(-0.5),
            "audio.tracks[0].gain: must be at least 0",
            "audio.clips[0].gain: must be at least 0",
        ),
        (
            serde_json::json!(-1e-50),
            "audio.tracks[0].gain: must be at least 0",
            "audio.clips[0].gain: must be at least 0",
        ),
        (
            serde_json::json!(1e300),
            "track `track-1` gain",
            "clip `clip-1` gain",
        ),
        (
            serde_json::json!("loud"),
            "audio.tracks[0].gain",
            "audio.clips[0].gain",
        ),
    ] {
        let track_error = parse_audio(invalid.clone(), serde_json::json!(1)).unwrap_err();
        assert!(
            track_error.to_string().contains(track),
            "{invalid}: {track_error}"
        );
        let clip_error = parse_audio(serde_json::json!(1), invalid.clone()).unwrap_err();
        assert!(
            clip_error.to_string().contains(clip),
            "{invalid}: {clip_error}"
        );
    }
}

#[test]
fn audio_clip_times_are_seconds_or_frames_by_what_the_clip_plays() {
    let audio = |clip: Value| {
        audio_composition(serde_json::json!({
            "tracks": [{ "id": "main", "name": "Voice" }],
            "clips": [clip]
        }))
    };
    let composition = audio(serde_json::json!({
        "id": "a", "source": "voice", "track_id": "main", "name": "take 2",
        "start_seconds": 1.5, "duration_seconds": 0.25, "range_end_seconds": 2.125
    }))
    .unwrap();
    let crate::audio::AudioContent::Media(media) = &composition.audio().unwrap().clips[0].content
    else {
        panic!("a clip of media");
    };
    assert_eq!(
        (
            media.start_seconds,
            media.duration_seconds,
            media.range_start_seconds,
            media.range_end_seconds
        ),
        (1.5, 0.25, 0.0, Some(2.125))
    );
    for (key, value) in [
        ("start_seconds", serde_json::json!("1.5")),
        ("range_start_seconds", serde_json::json!(true)),
    ] {
        let mut clip = serde_json::json!({
            "id": "a", "source": "voice", "track_id": "main",
            "start_seconds": 0, "duration_seconds": 0.1
        });
        clip[key] = value;
        let message = format!("{:#}", audio(clip).unwrap_err());
        assert!(
            message.contains(&format!("audio.clips[0].{key}")),
            "{message}"
        );
    }
}

#[test]
fn audio_keys_the_format_does_not_name_fail() {
    let error = |audio: Value| format!("{:#}", audio_composition(audio).unwrap_err());
    let clip = |extra: Value| {
        let mut clip = serde_json::json!({
            "id": "a", "source": "voice", "track_id": "main", "start_seconds": 0, "duration_seconds": 0.1
        });
        clip.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        clip
    };
    let message = error(serde_json::json!({
        "tracks": [{ "id": "main" }],
        "clips": [clip(serde_json::json!({ "volume": 1 }))]
    }));
    assert!(
        message.contains("audio.clips[0].volume: unknown field `volume`"),
        "{message}"
    );
    let message = error(serde_json::json!({
        "tracks": [{ "id": "main", "volume": 1 }],
        "clips": []
    }));
    assert!(
        message.contains("audio.tracks[0].volume: unknown field `volume`"),
        "{message}"
    );
    let message = error(serde_json::json!({ "tracks": [], "clips": [], "mixer": {} }));
    assert!(
        message.contains("audio.mixer: unknown field `mixer`"),
        "{message}"
    );
}

#[test]
fn parses_and_evaluates_vec2_expression() {
    let json = r##"{
            "timeline": { "fps": 24, "duration_frames": 48 },
            "render_settings": { "width": 800, "height": 600 },
            "nodes": [
                { "id": 1, "type": "path_2d", "params": {
                    "data": "M 0 0 L 100 100",
                    "position": "=vec2(frame * 2, time + 3)"
                }},
                { "id": 3, "type": "stroke_2d" },
                { "id": 4, "type": "render_2d" },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [
                { "from_node": 1, "to_node": 3, "to_port": "geometry" },
                { "from_node": 3, "to_node": 4, "to_port": "drawing" },
                { "from_node": 4, "from_port": "output", "to_node": 2, "to_port": "source" }
            ]
        }"##;

    let composition = parse(json).expect("should parse vec2 expression");
    let crate::node::NodeKind::Path2d(path) = composition
        .graph()
        .nodes
        .get(&NodeId::new(1))
        .expect("path node")
    else {
        panic!("expected path node");
    };
    for (frame, expected) in [(0.0, (0.0, 3.0)), (24.0, (48.0, 4.0)), (48.0, (96.0, 5.0))] {
        let context = crate::expr::ExpressionContext {
            frame,
            fps: 24.0,
            width: 800,
            height: 600,
            graph: Some(composition.graph()),
            media: None,
            assets: None,
            metadata: None,
            glyph: None,
            instance: None,
            props: None,
            held: None,
        };

        assert_eq!(
            path.params
                .transform
                .position
                .eval(path.id, "position", &context)
                .unwrap(),
            expected
        );
    }
}

#[test]
fn parse_rejects_invalid_enum_property_name() {
    let json = r#"{
            "timeline": { "fps": 30, "duration_frames": 60 },
            "render_settings": { "width": 100, "height": 100 },
            "nodes": [
                { "id": 1, "type": "merge", "params": { "blend_mode": "not_real" } }
            ],
            "connections": []
        }"#;

    let err = parse(json).unwrap_err().to_string();
    assert!(err.contains("unknown enum value `not_real`"));
}

fn param_error(node_type: &str, params: &str) -> String {
    let json = format!(
        r#"{{
                "timeline": {{ "fps": 30, "duration_frames": 1 }},
                "render_settings": {{ "width": 100, "height": 100 }},
                "nodes": [{{ "id": 1, "type": "{node_type}", "params": {params} }}],
                "connections": []
            }}"#
    );
    format!("{:#}", parse(&json).unwrap_err())
}

#[test]
fn fractional_int_param_says_whole_number() {
    let err = param_error("crop", r#"{ "height": 23.84 }"#);
    assert!(
        err.contains("`height` must be a whole number, got 23.84"),
        "{err}"
    );
}

#[test]
fn out_of_range_int_param_keeps_range_message() {
    let err = param_error("crop", r#"{ "height": 1e30 }"#);
    assert!(
        err.contains("`height` must be an integer within the i64 range"),
        "{err}"
    );
}

#[cfg(feature = "3d")]
#[test]
fn mattes_listing_more_than_four_names_or_a_name_twice_fail_at_load() {
    for (mattes, expected) in [
        (
            r#"["a", "b", "c", "d", "e"]"#,
            "`mattes` lists 5 names, more than the 4 channels",
        ),
        (r#"["a", "b", "a"]"#, "`mattes` lists `a` twice"),
    ] {
        let err = param_error("render_3d", &format!(r#"{{ "mattes": {mattes} }}"#));
        assert!(err.contains(expected), "{err}");
    }
}

/// A `render_3d`, node 2, listing `mattes` `["a", "b", "c", "d"]`, with `merge` 3 and
/// `lens_blur` 4 reading it, then `connections` and the edges the graph needs to load.
#[cfg(feature = "3d")]
fn named_matte_document(merge_params: Value, connections: Vec<Value>) -> Value {
    let mut edges = vec![
        serde_json::json!({ "from_node": 1, "to_node": 2, "to_port": "scene" }),
        serde_json::json!({ "from_node": 2, "to_node": 3, "to_port": "base" }),
        serde_json::json!({ "from_node": 2, "to_node": 3, "to_port": "overlay" }),
        serde_json::json!({ "from_node": 3, "to_node": 4, "to_port": "source" }),
        serde_json::json!({ "from_node": 4, "to_node": 5, "to_port": "source" }),
    ];
    edges.extend(connections);
    serde_json::json!({
        "timeline": { "fps": 30, "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": [
            { "id": 1, "type": "shape_3d" },
            { "id": 2, "type": "render_3d", "params": { "mattes": ["a", "b", "c", "d"] } },
            { "id": 3, "type": "merge", "params": merge_params },
            { "id": 4, "type": "lens_blur" },
            { "id": 5, "type": "media_output" }
        ],
        "connections": edges
    })
}

#[cfg(feature = "3d")]
#[test]
fn a_matte_read_by_name_sets_the_mask_mode_of_its_channel() {
    use crate::node::compositing::merge::MaskModeDelegate;
    let read = |name: &str, to_node: u64| {
        serde_json::json!({
            "from_node": 2, "from_port": "matte", "matte": name, "to_node": to_node, "to_port": "mask"
        })
    };
    for (merge_params, merge_matte) in [
        (serde_json::json!({}), "b"),
        (serde_json::json!({ "mask_mode": "blue" }), "c"),
    ] {
        let document = named_matte_document(merge_params, vec![read(merge_matte, 3), read("d", 4)]);
        let composition = parse_value(&document).unwrap();
        let nodes = &composition.graph().nodes;
        let NodeKind::Merge(merge) = &nodes[&NodeId::new(3)] else {
            panic!("node 3 is a merge")
        };
        let NodeKind::LensBlur(blur) = &nodes[&NodeId::new(4)] else {
            panic!("node 4 is a lens_blur")
        };
        assert!(matches!(
            (merge_matte, &merge.params.mask_mode, &blur.params.mask_mode),
            ("b", MaskModeDelegate::Green, MaskModeDelegate::Alpha)
                | ("c", MaskModeDelegate::Blue, MaskModeDelegate::Alpha)
        ));
        assert_eq!(
            merge.mask,
            Some(crate::node::OutputRef::new(
                NodeId::new(2),
                composition.graph().nodes[&NodeId::new(2)]
                    .output_port("matte")
                    .unwrap()
            ))
        );
    }
}

#[cfg(feature = "3d")]
#[test]
fn a_matte_read_by_name_must_be_listed_and_fit_its_target() {
    let read = |connection: Value| {
        let mut base = serde_json::json!({
            "from_node": 2, "from_port": "matte", "to_node": 3, "to_port": "mask"
        });
        base.as_object_mut()
            .unwrap()
            .extend(connection.as_object().unwrap().clone());
        base
    };
    let cases = [
        (
            serde_json::json!({}),
            read(serde_json::json!({ "matte": "floor" })),
            "node 2 has no matte `floor`; its `mattes` are `a`, `b`, `c`, `d`",
        ),
        (
            serde_json::json!({ "mask_mode": "red" }),
            read(serde_json::json!({ "matte": "b" })),
            "matte `b` is the green channel of node 2's `matte` output, and node 3 sets \
             `mask_mode` to \"red\"",
        ),
        (
            serde_json::json!({ "mask_mode": "alpha" }),
            read(serde_json::json!({ "matte": "a" })),
            "node 3 sets `mask_mode` to \"alpha\"",
        ),
        (
            serde_json::json!({}),
            read(serde_json::json!({ "matte": "a", "from_port": "color" })),
            "so `from_port` must be `matte`",
        ),
        (
            serde_json::json!({}),
            read(serde_json::json!({ "matte": "a", "from_node": 1 })),
            "node 1 is a `shape_3d`",
        ),
        (
            serde_json::json!({}),
            read(serde_json::json!({ "matte": "a", "to_node": 5, "to_port": "source" })),
            "not `source` of a `media_output`",
        ),
    ];
    for (merge_params, connection, expected) in cases {
        let document = named_matte_document(merge_params, vec![connection]);
        let error = parse_value(&document).unwrap_err();
        assert!(format!("{error:#}").contains(expected), "{error:#}");
        let diagnostics = check_value(&document, None, None);
        let (code, path, _) = codes_and_paths(&diagnostics)[0];
        assert_eq!(
            (code, path),
            ("connection.invalid_matte", "/connections/5/matte"),
            "{expected}"
        );
    }
}

fn composition_json(timeline: &str, render_settings: &str) -> String {
    format!(
        r#"{{
                "timeline": {timeline},
                "render_settings": {render_settings},
                "nodes": [
                    {{ "id": 1, "type": "background", "params": {{ "paint": [255, 0, 0], "width": 100, "height": 100 }} }},
                    {{ "id": 2, "type": "media_output" }}
                ],
                "connections": [
                    {{ "from_node": 1, "from_port": "output", "to_node": 2, "to_port": "source" }}
                ]
            }}"#
    )
}

fn parse_with_schema_version(version: Value) -> Result<(), String> {
    let mut value: Value = serde_json::from_str(&composition_json(
        r#"{ "duration_frames": 1 }"#,
        r#"{ "width": 1, "height": 1 }"#,
    ))
    .unwrap();
    value["lumenSchemaVersion"] = version;
    parse_value(&value)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[test]
fn schema_version_is_absent_or_the_engines_line() {
    let own = SCHEMA_VERSION;
    assert_eq!(parse_with_schema_version(Value::from(own)), Ok(()));
    assert_eq!(
        parse_with_schema_version(Value::from(format!("{own}.0"))),
        Ok(())
    );
    assert_eq!(
        parse_with_schema_version(Value::from(format!("{own}.17"))),
        Ok(())
    );

    let absent: Value = serde_json::from_str(&composition_json(
        r#"{ "duration_frames": 1 }"#,
        r#"{ "width": 1, "height": 1 }"#,
    ))
    .unwrap();
    assert!(absent.get("lumenSchemaVersion").is_none());
    assert!(parse_value(&absent).is_ok());
}

#[test]
fn other_schema_versions_name_both_versions() {
    let own = SCHEMA_VERSION;
    let (major, minor) = own.split_once('.').unwrap();
    let minor: u64 = minor.parse().unwrap();
    let versions = [
        "0.1.0".to_string(),
        format!("{major}.{}", minor + 1),
        format!("1{own}"),
        String::new(),
        format!("{own}.x"),
        format!("v{own}"),
        format!(" {own} "),
        format!("{own}0"),
        format!("{own}."),
        format!("{own}.1.2"),
        format!("{own}.-1"),
    ];
    for version in &versions {
        let error = parse_with_schema_version(Value::from(version.as_str())).unwrap_err();
        assert_eq!(
            error,
            format!(
                "this composition declares schema version {version}; this engine reads \
                     {own}, so it was written for a different Lumen version"
            ),
            "{version:?}"
        );
    }
}

#[test]
fn non_string_schema_version_says_what_it_must_be() {
    let error = parse_with_schema_version(serde_json::json!(1)).unwrap_err();
    assert_eq!(
        error,
        format!(
            "`lumenSchemaVersion` must be a string such as \"{SCHEMA_VERSION}\", the Lumen \
                 version the composition was written for"
        )
    );
}

#[test]
fn schema_version_does_not_lag_the_crate_version() {
    let number = |value: &str| value.parse::<u64>().unwrap();
    let (major, minor) = SCHEMA_VERSION.split_once('.').unwrap();
    let crate_line = (
        number(env!("CARGO_PKG_VERSION_MAJOR")),
        number(env!("CARGO_PKG_VERSION_MINOR")),
    );
    assert!(
        crate_line <= (number(major), number(minor)),
        "lumen-engine is {} but SCHEMA_VERSION is {SCHEMA_VERSION}; run \
             `just set-schema-version {}.{}`",
        env!("CARGO_PKG_VERSION"),
        crate_line.0,
        crate_line.1,
    );
}

#[test]
fn root_keys_it_does_not_name_are_ignored_but_timeline_and_render_settings_keys_fail() {
    let timeline = r#"{ "duration_frames": 1 }"#;
    let settings = r#"{ "width": 1, "height": 1 }"#;
    let mut root: Value = serde_json::from_str(&composition_json(timeline, settings)).unwrap();
    root["schemaVersion"] = serde_json::json!("99.0.0");
    root["editor"] = serde_json::json!({ "zoom": 2 });
    assert!(parse_value(&root).is_ok());

    let error = parse(&composition_json(
        r#"{ "fpss": 60, "duration_frames": 1 }"#,
        settings,
    ))
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("timeline.fpss: unknown field `fpss`"),
        "{error}"
    );

    let error = parse(&composition_json(
        timeline,
        r#"{ "width": 1, "height": 1, "scale": 2 }"#,
    ))
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("render_settings.scale: unknown field"),
        "{error}"
    );
}

#[test]
fn a_byte_order_mark_before_the_document_is_skipped() {
    let json = composition_json(
        r#"{ "fps": 30, "duration_frames": 10 }"#,
        r#"{ "width": 100, "height": 100 }"#,
    );
    parse(&format!("\u{feff}{json}")).unwrap();
    assert!(check(&format!("\u{feff}{json}"), None, None).is_empty());
}

#[test]
fn parse_rejects_invalid_fps() {
    for fps in ["0", "-30", "\"30\"", "null", "1e300", "1e-310"] {
        let json = composition_json(
            &format!(r#"{{ "fps": {fps}, "duration_frames": 10 }}"#),
            r#"{ "width": 100, "height": 100 }"#,
        );
        let err = parse(&json).unwrap_err().to_string();
        assert!(err.contains("timeline.fps"), "{fps}: {err}");
    }
}

#[test]
fn parse_rejects_missing_or_invalid_duration_frames() {
    for timeline in [
        r#"{ "fps": 30 }"#,
        r#"{ "fps": 30, "duration_frames": 0 }"#,
        r#"{ "fps": 30, "duration_frames": -5 }"#,
        r#"{ "fps": 30, "duration_frames": 1.5 }"#,
        r#"{ "fps": 30, "duration_frames": 4294967296 }"#,
    ] {
        let json = composition_json(timeline, r#"{ "width": 100, "height": 100 }"#);
        let err = parse(&json).unwrap_err().to_string();
        assert!(err.contains("duration_frames"), "{timeline}: {err}");
    }
}

#[test]
fn dimensions_and_frames_reject_wrapping_or_zero_and_accept_integral_floats() {
    let timeline = r#"{ "fps": 30, "duration_frames": 10 }"#;
    for (settings, field) in [
        (r#"{ "width": 4294967297, "height": 100 }"#, "width"),
        (r#"{ "width": 100, "height": 4294967296 }"#, "height"),
        (r#"{ "width": 0, "height": 100 }"#, "width"),
        (r#"{ "width": 100, "height": 1.5 }"#, "height"),
    ] {
        let err = parse(&composition_json(timeline, settings))
            .unwrap_err()
            .to_string();
        assert!(err.contains(&format!("render_settings.{field}")), "{err}");
    }

    let comp = parse(&composition_json(
        r#"{ "fps": 30, "duration_frames": 10.0 }"#,
        r#"{ "width": 100.0, "height": 50.0 }"#,
    ))
    .unwrap();
    assert_eq!(comp.timeline().duration_frames, 10);
    assert_eq!(
        (comp.render_settings().width, comp.render_settings().height),
        (100, 50)
    );
}

/// A root that plays `card` with `clip` params, where `card` declares a string `title` and a
/// number `index` and draws `card_nodes` into its output.
fn clip_composition(clip: Value, card_nodes: Value) -> Value {
    serde_json::json!({
        "timeline": { "fps": 30, "duration_frames": 60 },
        "render_settings": { "width": 16, "height": 16 },
        "compositions": {
            "card": {
                "props": {
                    "title": { "type": "string", "default": "Untitled" },
                    "index": { "type": "number" }
                },
                "nodes": card_nodes,
                "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
            }
        },
        "nodes": [
            { "id": 1, "type": "clip", "params": clip },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    })
}

fn card_nodes(paint: &str) -> Value {
    serde_json::json!([
        { "id": 1, "type": "background", "params": { "paint": paint } },
        { "id": 2, "type": "media_output" }
    ])
}

fn clip_error(clip: Value, paint: &str) -> String {
    format!(
        "{:#}",
        parse_value(&clip_composition(clip, card_nodes(paint))).unwrap_err()
    )
}

#[test]
fn template_node_ids_are_scoped_to_the_template() {
    let comp = parse_value(&clip_composition(
        serde_json::json!({ "composition": "card", "props": { "title": "A", "index": 2 } }),
        card_nodes("=rgb(prop('index'), 0, 0)"),
    ))
    .unwrap();
    let card = &comp.compositions()["card"];
    assert!(matches!(
        card.scene.graph.nodes[&NodeId::new(1)],
        NodeKind::Background(_)
    ));
    assert!(matches!(
        comp.graph().nodes[&NodeId::new(1)],
        NodeKind::Clip(_)
    ));
    assert_eq!(card.props["index"].default, ExpressionValue::Number(0.0));
    assert_eq!(
        card.scene.timeline.duration_frames, 60,
        "a template without a timeline takes the root's"
    );
}

#[test]
fn clip_props_are_checked_against_the_template() {
    let paint = "#ff0000";
    for (clip, expected) in [
        (
            serde_json::json!({ "composition": "card", "props": { "titel": "x" } }),
            "node 1: composition `card` has no prop `titel`; the template declares `index`, `title`",
        ),
        (
            serde_json::json!({ "composition": "card", "props": { "index": "two" } }),
            "prop `index` of `card`: expected a number, got \"two\"",
        ),
        (
            serde_json::json!({ "composition": "missing" }),
            "composition `missing` is not defined; `compositions` has `card`",
        ),
        (
            serde_json::json!({ "props": { "title": "x" } }),
            "prop `title` is set, but the clip plays its `source`",
        ),
        (
            serde_json::json!({ "composition": "card", "props": "=1" }),
            "node 1: `props` does not support expressions",
        ),
    ] {
        let error = clip_error(clip.clone(), paint);
        assert!(error.contains(expected), "{clip}: {error}");
    }
}

#[test]
fn prop_reads_must_name_a_declared_prop_inside_a_template() {
    let clip = serde_json::json!({ "composition": "card" });
    for (paint, expected) in [
        (
            "=rgb(prop('size'), 0, 0)",
            "unknown prop `size` in `=rgb(prop('size'), 0, 0)`; the template declares `index`, `title`",
        ),
        (
            "=rgb(prop(uppercase('index')), 0, 0)",
            "`prop` takes the prop's name as a string literal",
        ),
    ] {
        let error = clip_error(clip.clone(), paint);
        assert!(error.contains("composition `card`"), "{error}");
        assert!(error.contains(expected), "{paint}: {error}");
    }

    let mut root_read = clip_composition(clip, card_nodes("#000000"));
    root_read["nodes"][0] = serde_json::json!({
        "id": 1, "type": "background", "params": { "paint": "=rgb(prop('index'), 0, 0)" }
    });
    let error = format!("{:#}", parse_value(&root_read).unwrap_err());
    assert!(
        error.contains("`prop('index')` is only available inside a composition template"),
        "{error}"
    );
}

#[test]
fn text_measured_by_node_must_be_a_text_or_text_2d_node() {
    for (target, expected) in [
        (9, "`text_width(node(9))` measures no node"),
        (2, "`text_width(node(2))` measures a shape_2d node"),
        (1, ""),
    ] {
        let document = serde_json::json!({
            "timeline": { "fps": 30, "duration_frames": 1 },
            "render_settings": { "width": 8, "height": 8 },
            "nodes": [
                { "id": 1, "type": "text", "params": { "content": "a" } },
                { "id": 2, "type": "shape_2d", "params": {
                    "width": format!("=text_width(node({target}))")
                } },
                { "id": 3, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 3, "to_port": "source" }]
        });
        let diagnostics = check_value(&document, None, None);
        if expected.is_empty() {
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
        } else {
            assert_eq!(
                codes_and_paths(&diagnostics),
                [("node.invalid_param", "/nodes/1/params", Some(2))]
            );
            assert!(diagnostics[0].message.contains(expected), "{diagnostics:?}");
        }
    }
}

#[test]
fn prop_reads_are_checked_however_deeply_a_param_holds_them() {
    let read = "=prop('index')";
    for (kind, params) in [
        (
            "text",
            serde_json::json!({ "content": [{ "text": "a", "color": "=rgb(prop('index'), 0, 0)" }] }),
        ),
        (
            "text",
            serde_json::json!({ "content": [{ "text": "a", "underline": { "thickness": read } }] }),
        ),
        (
            "text",
            serde_json::json!({ "font_features": { "tnum": read } }),
        ),
        (
            "wgsl_shader",
            serde_json::json!({ "uniforms": { "amount": [1, read] } }),
        ),
        ("clip", serde_json::json!({ "props": { "title": read } })),
    ] {
        let document = serde_json::json!({
            "timeline": { "fps": 30, "duration_frames": 1 },
            "render_settings": { "width": 8, "height": 8 },
            "nodes": [{ "id": 1, "type": kind, "params": params }],
            "connections": []
        });
        let error = format!("{:#}", parse_value(&document).unwrap_err());
        assert!(
            error.contains("`prop('index')` is only available inside a composition template"),
            "{kind} {params}: {error}"
        );
    }
}

#[test]
fn prop_declarations_need_a_type_and_a_default_of_it() {
    for (props, expected) in [
        (
            serde_json::json!({ "a": { "type": "bool" } }),
            "props.a.type: unknown variant `bool`, expected one of `string`, `number`, `color`, `vec2`, `vec3`",
        ),
        (
            serde_json::json!({ "a": { "type": "color", "default": "red" } }),
            "prop `a` default: expected a color, got \"red\"",
        ),
        (
            serde_json::json!({ "a": { "type": "color", "default": "#+f+f+f" } }),
            "prop `a` default: expected a color, got \"#+f+f+f\"",
        ),
        (
            serde_json::json!({ "a": { "type": "vec2", "default": [1] } }),
            "expected a vec2",
        ),
        (
            serde_json::json!({ "a": { "type": "vec3", "default": [1, 2] } }),
            "expected a vec3",
        ),
        (
            serde_json::json!({ "a": { "type": "number", "deflt": 1 } }),
            "props.a.deflt: unknown field `deflt`",
        ),
    ] {
        let mut comp = clip_composition(
            serde_json::json!({ "composition": "card" }),
            card_nodes("#000000"),
        );
        comp["compositions"]["card"]["props"] = props.clone();
        let error = format!("{:#}", parse_value(&comp).unwrap_err());
        assert!(error.contains(expected), "{props}: {error}");
    }
}

#[test]
fn templates_that_instantiate_themselves_are_rejected() {
    let template = |plays: &str| {
        serde_json::json!({
            "nodes": [
                { "id": 1, "type": "clip", "params": { "composition": plays } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        })
    };
    let mut comp = clip_composition(
        serde_json::json!({ "composition": "a" }),
        card_nodes("#000000"),
    );
    comp["compositions"] = serde_json::json!({ "a": template("b"), "b": template("a") });
    let error = format!("{:#}", parse_value(&comp).unwrap_err());
    assert!(
        error.contains("compositions instantiate themselves: `a` -> `b` -> `a`"),
        "{error}"
    );
    comp["compositions"] = serde_json::json!({ "a": template("a") });
    let error = format!("{:#}", parse_value(&comp).unwrap_err());
    assert!(error.contains("`a` -> `a`"), "{error}");
}

#[test]
fn a_template_nothing_places_is_a_warning_at_its_key() {
    let mut comp = clip_composition(
        serde_json::json!({ "composition": "card" }),
        card_nodes("#000000"),
    );
    let card = comp["compositions"]["card"].clone();
    let mut plays_card = card.clone();
    plays_card["nodes"][0] =
        serde_json::json!({ "id": 1, "type": "clip", "params": { "composition": "lower/third" } });
    comp["compositions"]["spare"] = plays_card;
    comp["compositions"]["lower/third"] = card;
    let unused: Vec<_> = check_value(&comp, None, None)
        .into_iter()
        .map(|diagnostic| (diagnostic.code, diagnostic.severity, diagnostic.path))
        .collect();
    assert_eq!(
        unused,
        [(
            "composition.unused",
            crate::diagnostic::Severity::Warning,
            "/compositions/spare".to_string()
        )]
    );
}

#[test]
fn build_rejects_templates_that_instantiate_themselves() {
    let mut comp = parse_value(&clip_composition(
        serde_json::json!({ "composition": "card" }),
        card_nodes("#000000"),
    ))
    .unwrap()
    .into_builder();
    let NodeKind::Clip(clip) = &comp.scene.graph.nodes[&NodeId::new(1)] else {
        unreachable!("node 1 is the clip");
    };
    let clip = NodeKind::Clip(clip.clone());
    let card = comp.compositions.get_mut("card").unwrap();
    card.scene.graph.nodes.insert(NodeId::new(1), clip);
    let errors = comp.build().unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.to_string().contains("`card` -> `card`")),
        "{errors:?}"
    );
}

#[test]
fn template_cycle_checks_visit_each_template_once() {
    // Template i plays i + 1 and i + 2, so following every path visits 2^(n/2) or more.
    let count = 40;
    let mut comp = clip_composition(
        serde_json::json!({ "composition": "t0" }),
        card_nodes("#000000"),
    );
    for index in 0..count {
        let plays = (index + 1..count.min(index + 3)).map(|next| format!("t{next}"));
        let mut nodes = vec![serde_json::json!({ "id": 1, "type": "background" })];
        nodes.extend(plays.enumerate().map(|(clip, name)| {
            serde_json::json!({ "id": clip + 3, "type": "clip", "params": { "composition": name } })
        }));
        nodes.push(serde_json::json!({ "id": 2, "type": "media_output" }));
        comp["compositions"][format!("t{index}")] = serde_json::json!({
            "nodes": nodes,
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        });
    }
    let started = std::time::Instant::now();
    parse_value(&comp).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn explicit_zero_duration_hides_the_clip_and_negative_literals_are_rejected() {
    let shown_at = |duration: Value, frame: f64| {
        let comp = parse_value(&clip_composition(
            serde_json::json!({ "composition": "card", "duration_frames": duration }),
            card_nodes("#000000"),
        ))
        .unwrap();
        let scope = crate::scope::Scope::root(&comp);
        let NodeKind::Clip(clip) = &comp.graph().nodes[&NodeId::new(1)] else {
            unreachable!("node 1 is the clip");
        };
        clip.route(&scope, frame.into(), None).unwrap().is_some()
    };
    assert!(!shown_at(serde_json::json!(0), 0.0));
    assert!(shown_at(serde_json::json!(-1), 59.0));
    assert!(shown_at(serde_json::json!("=fps - 10"), 19.0));
    assert!(!shown_at(serde_json::json!("=fps - 10"), 20.0));

    let error = clip_error(
        serde_json::json!({ "composition": "card", "duration_frames": -2 }),
        "#000000",
    );
    assert!(
        error.contains("`duration_frames` must be -1 or at least 0, got -2"),
        "{error}"
    );
}

/// The code, path and message of each diagnostic `document` checks with.
fn diagnostics(document: &Value) -> Vec<(String, String, String)> {
    check_value(document, None, None)
        .into_iter()
        .map(|diagnostic| {
            (
                diagnostic.code.to_string(),
                diagnostic.path.to_string(),
                diagnostic.message,
            )
        })
        .collect()
}

#[test]
fn timing_params_take_only_values_known_before_the_first_frame() {
    let mut document = clip_composition(
        serde_json::json!({ "composition": "card", "start_frame": "=fps * 2", "duration_frames": "=time * fps" }),
        card_nodes("#000000"),
    );
    document["nodes"][1] = serde_json::json!({ "id": 3, "type": "media_in", "params": {
        "source": "a.mp4", "range_start_frame": "=node(1, 'start_frame')"
    } });
    document["assets"]["a.mp4"] = "video".into();
    document["nodes"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "id": 2, "type": "media_output" }));
    let found = diagnostics(&document);
    let not_static = |path: &str, read: &str| {
        found.iter().any(|(code, at, message)| {
            code == "timing.not_static" && at == path && message.contains(read)
        })
    };
    assert!(
        not_static("/nodes/0/params/duration_frames", "reads `time`"),
        "{found:?}"
    );
    assert!(
        not_static("/nodes/1/params/range_start_frame", "reads node 1"),
        "{found:?}"
    );
    assert_eq!(
        found
            .iter()
            .filter(|(code, ..)| code == "timing.not_static")
            .count(),
        2,
        "{found:?}"
    );
}

#[test]
fn a_prop_a_template_times_by_is_bound_to_a_value_known_before_the_first_frame() {
    let placed = |at: Value, index: Value| {
        let mut document = clip_composition(
            serde_json::json!({ "composition": "outer", "props": { "at": at, "index": index } }),
            card_nodes("#000000"),
        );
        // `outer` forwards `at` to the start of a clip of `card`, and `index` to its paint.
        document["compositions"]["outer"] = serde_json::json!({
            "props": { "at": { "type": "number" }, "index": { "type": "number" } },
            "nodes": [
                { "id": 1, "type": "clip", "params": {
                    "composition": "card",
                    "start_frame": "=prop('at') + 1",
                    "props": { "index": "=prop('index')" }
                } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        });
        document["compositions"]["card"]["nodes"] = card_nodes("=rgb(prop('index'), 0, 0)");
        diagnostics(&document)
    };
    assert_eq!(
        placed(serde_json::json!(4), serde_json::json!("=frame")),
        []
    );
    assert_eq!(
        placed(serde_json::json!("=fps / 2"), serde_json::json!(1)),
        []
    );
    let found = placed(serde_json::json!("=frame / 2"), serde_json::json!(1));
    assert!(
        matches!(found.as_slice(), [(code, path, message)]
            if code == "timing.not_static"
                && path == "/nodes/0/params/props/at"
                && message.contains("prop `at` of `outer` sets its timing")
                && message.contains("reads `frame`")),
        "{found:?}"
    );
}

#[test]
fn reversing_or_looping_content_of_unknown_length_asks_for_range_end_frame() {
    let check = |clip: Value, timeline: bool| {
        let mut document = clip_composition(clip, card_nodes("#000000"));
        if timeline {
            document["compositions"]["card"]["timeline"] =
                serde_json::json!({ "duration_frames": 20 });
        }
        diagnostics(&document)
    };
    let unknown = |found: &[(String, String, String)], param: &str, content: &str| {
        matches!(found, [(code, path, message)]
            if code == "timing.unknown_length"
                && *path == format!("/nodes/0/params/{param}")
                && message.contains(content)
                && message.contains("set `range_end_frame`"))
    };
    let found = check(
        serde_json::json!({ "composition": "card", "reverse": true }),
        false,
    );
    assert!(
        unknown(&found, "reverse", "no duration of its own"),
        "{found:?}"
    );
    let found = check(
        serde_json::json!({ "composition": "card", "on_end": "ping_pong" }),
        false,
    );
    assert!(
        unknown(&found, "on_end", "no duration of its own"),
        "{found:?}"
    );
    for known in [
        check(
            serde_json::json!({ "composition": "card", "on_end": "loop" }),
            true,
        ),
        check(
            serde_json::json!({ "composition": "card", "reverse": true, "range_end_frame": 10 }),
            false,
        ),
    ] {
        assert_eq!(known, [], "{known:?}");
    }

    let mut source = clip_composition(
        serde_json::json!({ "on_end": "loop" }),
        card_nodes("#000000"),
    );
    source["nodes"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "id": 3, "type": "background" }));
    source["connections"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "from_node": 3, "to_node": 1, "to_port": "source" }));
    let found = diagnostics(&source);
    assert!(
        unknown(&found, "on_end", "a `source` input has no length"),
        "{found:?}"
    );
}

#[test]
fn reverse_and_on_end_take_literals_only() {
    let mut source = clip_composition(serde_json::json!({}), card_nodes("#000000"));
    source["nodes"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "id": 3, "type": "media_in", "params": { "source": "v" } }));
    source["assets"]["v"] = "video".into();
    source["connections"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "from_node": 3, "to_node": 1, "to_port": "source" }));
    for (node, param, value) in [
        (0, "reverse", "=fps > 0"),
        (0, "on_end", "='loop'"),
        (2, "reverse", "=fps > 0"),
        (2, "on_end", "='loop'"),
    ] {
        let mut document = source.clone();
        document["nodes"][node]["params"][param] = serde_json::json!(value);
        let found = diagnostics(&document);
        assert!(
            found
                .iter()
                .any(|(_, path, _)| *path == format!("/nodes/{node}/params/{param}")),
            "{param} of node {node}: {found:?}"
        );
    }
}

#[test]
fn clip_rejects_a_composition_and_a_source_together() {
    let mut comp = clip_composition(
        serde_json::json!({ "composition": "card" }),
        card_nodes("#000000"),
    );
    comp["nodes"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "id": 3, "type": "background" }));
    comp["connections"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "from_node": 3, "to_node": 1, "to_port": "source" }));
    let error = format!("{:#}", parse_value(&comp).unwrap_err());
    assert!(
        error.contains("plays either a `composition` or its `source` input"),
        "{error}"
    );
}

#[test]
fn prop_expressions_of_the_wrong_type_fail_when_evaluated() {
    // Loading rejects `='two'`, which is the same on every frame.
    let comp = parse_value(&clip_composition(
        serde_json::json!({ "composition": "card",
            "props": { "index": "=if(frame >= 0, 'two', 'three')" } }),
        card_nodes("#000000"),
    ))
    .unwrap();
    let scope = crate::scope::Scope::root(&comp);
    let error = crate::scope::route(
        &scope,
        &comp.graph().nodes[&NodeId::new(1)],
        0.0.into(),
        None,
        false,
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("node 1 `props.index`: expected a number, got string"),
        "{error}"
    );
}

#[test]
fn a_wgsl_shader_needs_no_source() {
    let document = serde_json::json!({
        "timeline": { "fps": 30, "duration_frames": 1 },
        "render_settings": { "width": 64, "height": 64 },
        "shaders": { "gen": "@compute @workgroup_size(8,8) fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) { textureStore(output, vec2<i32>(id.xy), vec4<f32>(1.0, 0.0, 0.0, 1.0)); }" },
        "nodes": [
            { "id": 0, "type": "wgsl_shader", "params": { "shader": "shader:gen", "uniforms": {} } },
            { "id": 1, "type": "media_output" }
        ],
        "connections": [{ "from_node": 0, "to_node": 1, "to_port": "source" }]
    });
    assert_eq!(codes_and_paths(&check_value(&document, None, None)), []);
}

fn codes_and_paths(diagnostics: &[Diagnostic]) -> Vec<(&'static str, &str, Option<u64>)> {
    diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code,
                diagnostic.path.as_str(),
                diagnostic.node.map(|node| node.0),
            )
        })
        .collect()
}

#[test]
fn a_phase_reports_every_error_with_its_path_and_stops_the_check() {
    let document = serde_json::json!({
        "timeline": { "fps": 30, "duration_frames": 10 },
        "render_settings": { "width": 16, "height": 16 },
        "compositions": { "card/a": {
            "nodes": [
                { "id": 1, "type": "text", "params": { "opacity": "=1 +" } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": []
        } },
        "nodes": [
            { "id": 1, "type": "background", "params": { "paintt": "#fff", "width": "wide" } },
            { "id": 2, "type": "sparkle" },
            { "id": 2, "type": "media_output" },
            { "id": 3, "type": "color_grade", "params": { "lut": "rgb1d:0,0,0;255,128,0" } },
            { "id": 4, "type": "color_grade",
              "params": { "lut": "rgb1d:0,0,0;1,1,1", "lut_source": "grade.cube" } },
            { "id": 5, "type": "color_grade", "params": { "lut_source": "rgb1d:0,0,0;1,1,1" } }
        ],
        // Not reported: connections are checked once every node reads.
        "connections": [{ "from_node": 7, "to_node": 2, "to_port": "source" }]
    });
    let diagnostics = check_value(&document, None, None);
    assert_eq!(
        codes_and_paths(&diagnostics),
        [
            ("node.unknown_param", "/nodes/0/params/paintt", Some(1)),
            ("node.invalid_param", "/nodes/0/params/width", Some(1)),
            ("node.unknown_type", "/nodes/1/type", Some(2)),
            ("graph.duplicate_node_id", "/nodes/2", Some(2)),
            ("node.invalid_param", "/nodes/3/params/lut", Some(3)),
            ("node.invalid_param", "/nodes/4/params/lut", Some(4)),
            ("node.invalid_param", "/nodes/5/params/lut_source", Some(5)),
            (
                "node.invalid_param",
                "/compositions/card~1a/nodes/0/params/opacity",
                Some(1)
            ),
        ]
    );
    assert!(diagnostics.iter().all(Diagnostic::is_error));
    assert!(
        diagnostics[7]
            .message
            .starts_with("composition `card/a`: node 1: "),
        "{}",
        diagnostics[7].message
    );
    assert!(
        diagnostics[4].message.contains("`lut` value 255")
            && diagnostics[4].message.contains("0..1"),
        "{}",
        diagnostics[4].message
    );
    assert!(
        diagnostics[6].message.contains("is the `lut` param"),
        "{}",
        diagnostics[6].message
    );
    assert_eq!(
        parse_value(&document).unwrap_err().diagnostics(),
        diagnostics.as_slice()
    );
}

#[test]
fn settings_a_template_inherits_are_reported_at_the_root() {
    let template = |extra: serde_json::Value| {
        let mut card = serde_json::json!({
            "nodes": [{ "id": 5, "type": "media_output" }],
            "connections": []
        });
        card.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        card
    };
    let document = serde_json::json!({
        "timeline": { "fps": 0, "duration_frames": 10 },
        "render_settings": { "width": 0, "height": 16 },
        "compositions": {
            "inherits": template(serde_json::json!({})),
            "partial": template(serde_json::json!({ "timeline": { "duration_frames": 5 } })),
            "own": template(serde_json::json!({
                "timeline": { "fps": 30, "duration_frames": 0 },
                "render_settings": { "width": 8, "height": 8 }
            })),
        },
        "nodes": [{ "id": 2, "type": "media_output" }],
        "connections": []
    });
    let settings = check_value(&document, None, None)
        .into_iter()
        .filter(|diagnostic| diagnostic.code == "settings.invalid")
        .collect::<Vec<_>>();
    assert_eq!(
        codes_and_paths(&settings),
        [
            ("settings.invalid", "/timeline/fps", None),
            ("settings.invalid", "/render_settings/width", None),
            (
                "settings.invalid",
                "/compositions/own/timeline/duration_frames",
                None
            ),
        ]
    );
}

#[test]
fn a_channel_read_from_an_unconnected_input_is_reported_at_its_param() {
    let mut document = serde_json::json!({
        "timeline": { "fps": 30, "duration_frames": 10 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": [
            { "id": 1, "type": "background" },
            { "id": 2, "type": "channels",
              "params": { "alpha": "other_red", "red": "source_blue", "blue": "other_luma" } },
            { "id": 3, "type": "media_output" }
        ],
        "connections": [
            { "from_node": 1, "to_node": 2, "to_port": "source" },
            { "from_node": 2, "to_node": 3, "to_port": "source" }
        ]
    });
    let diagnostics = check_value(&document, None, None);
    assert_eq!(
        codes_and_paths(&diagnostics),
        [
            ("node.invalid_param", "/nodes/1/params/blue", Some(2)),
            ("node.invalid_param", "/nodes/1/params/alpha", Some(2)),
        ]
    );
    assert!(
        diagnostics[1].message.contains("`alpha`") && diagnostics[1].message.contains("`other`"),
        "{}",
        diagnostics[1].message
    );

    document["connections"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "from_node": 1, "to_node": 2, "to_port": "other" }));
    assert!(check_value(&document, None, None).is_empty());
}

#[test]
fn graph_and_build_errors_point_at_what_they_name() {
    let document = serde_json::json!({
        "timeline": { "fps": 0, "duration_frames": 10 },
        "render_settings": { "width": 16, "height": 16 },
        "compositions": { "card": {
            "nodes": [{ "id": 4, "type": "opacity" }, { "id": 5, "type": "media_output" }],
            "connections": [{ "from_node": 4, "to_node": 5, "to_port": "source" }]
        } },
        "nodes": [
            { "id": 1, "type": "clip", "params": { "composition": "missing" } },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    });
    assert_eq!(
        codes_and_paths(&check_value(&document, None, None)),
        [
            // The template takes the root's timeline, so the error is reported once.
            ("settings.invalid", "/timeline/fps", None),
            (
                "graph.missing_required_input",
                "/compositions/card/nodes/0",
                Some(4)
            ),
            ("clip.invalid", "/nodes/0/params", Some(1)),
        ]
    );

    let mut connections = document.clone();
    connections["timeline"]["fps"] = serde_json::json!(30);
    connections["connections"] = serde_json::json!([
        { "from_node": 1, "to_node": 2, "to_port": "source" },
        { "from_node": 9, "to_node": 2, "to_port": "source" },
        { "from_node": 1, "from_port": "mask", "to_node": 2, "to_port": "source" }
    ]);
    assert_eq!(
        codes_and_paths(&check_value(&connections, None, None)),
        [
            (
                "connection.missing_source_node",
                "/connections/1/from_node",
                Some(2)
            ),
            (
                "connection.invalid_from_port",
                "/connections/2/from_port",
                None
            ),
        ]
    );

    assert_eq!(
        codes_and_paths(&check("{ \"nodes\": ", None, None)),
        [("document.syntax", "", None)]
    );
    let mut shape = document;
    shape["timeline"]["fpss"] = serde_json::json!(30);
    assert_eq!(
        codes_and_paths(&check_value(&shape, None, None)),
        [("document.invalid", "/timeline/fpss", None)]
    );
}

/// A box drawn by a `render_3d` into the output, with `connections` added.
fn scene_document(nodes: Value, connections: Value) -> Value {
    let mut all = vec![
        serde_json::json!({ "id": 1, "type": "shape_3d" }),
        serde_json::json!({ "id": 2, "type": "render_3d" }),
        serde_json::json!({ "id": 3, "type": "media_output" }),
    ];
    all.extend(nodes.as_array().unwrap().iter().cloned());
    let mut wired = vec![
        serde_json::json!({ "from_node": 1, "to_node": 2, "to_port": "scene" }),
        serde_json::json!({ "from_node": 2, "to_node": 3, "to_port": "source" }),
    ];
    wired.extend(connections.as_array().unwrap().iter().cloned());
    serde_json::json!({
        "timeline": { "fps": 30, "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": all,
        "connections": wired
    })
}

#[cfg(feature = "3d")]
#[test]
fn scenes_and_rasters_only_wire_into_inputs_of_their_kind() {
    let document = scene_document(
        serde_json::json!([
            { "id": 4, "type": "opacity" },
            { "id": 5, "type": "background" },
            { "id": 6, "type": "merge_3d" }
        ]),
        serde_json::json!([
            { "from_node": 1, "to_node": 4, "to_port": "source" },
            { "from_node": 5, "to_node": 6, "to_port": "objects" }
        ]),
    );
    let diagnostics = check_value(&document, None, None);
    let wrong: Vec<(&str, &str)> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "connection.wrong_kind")
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.message.as_str()))
        .collect();
    assert_eq!(
        wrong,
        [
            (
                "/connections/2",
                "node 4: input `source` takes a raster, but node 1 outputs a scene: draw the scene into a raster through a render_3d, and wire that in"
            ),
            (
                "/connections/3",
                "node 6: input `objects` takes a scene, but node 5 outputs a raster: show the raster in the scene through an image_plane_3d"
            ),
        ]
    );
}

#[cfg(feature = "3d")]
#[test]
fn a_clip_outputs_what_its_template_outputs() {
    let template = |nodes: Value| {
        serde_json::json!({
            "nodes": nodes,
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        })
    };
    let mut document = scene_document(
        serde_json::json!([
            { "id": 4, "type": "clip", "params": { "composition": "card" } },
            { "id": 5, "type": "clip", "params": { "composition": "flat" } },
            { "id": 6, "type": "opacity" },
            { "id": 7, "type": "merge_3d" },
            { "id": 8, "type": "clip", "params": { "composition": "outline" } }
        ]),
        serde_json::json!([
            { "from_node": 4, "to_node": 7, "to_port": "objects" },
            { "from_node": 4, "to_node": 6, "to_port": "source" },
            { "from_node": 5, "to_node": 7, "to_port": "objects" }
        ]),
    );
    document["compositions"] = serde_json::json!({
        "card": template(serde_json::json!([
            { "id": 1, "type": "shape_3d" },
            { "id": 2, "type": "media_output" }
        ])),
        "flat": template(serde_json::json!([
            { "id": 1, "type": "background" },
            { "id": 2, "type": "media_output" }
        ])),
        "outline": template(serde_json::json!([
            { "id": 1, "type": "shape_2d" },
            { "id": 2, "type": "media_output" }
        ])),
    });
    let wrong: Vec<String> = check_value(&document, None, None)
        .iter()
        .filter(|diagnostic| diagnostic.code == "connection.wrong_kind")
        .map(|diagnostic| format!("{}: {}", diagnostic.path, diagnostic.message))
        .collect();
    assert_eq!(
        wrong,
        [
            "/connections/3: node 6: input `source` takes a raster, but node 4, a clip of composition `card`, outputs a scene: draw the scene into a raster through a render_3d, and wire that in",
            "/connections/4: node 7: input `objects` takes a scene, but node 5, a clip of composition `flat`, outputs a raster: show the raster in the scene through an image_plane_3d",
            "/compositions/outline/connections/0: composition `outline`: node 2: input `source` takes a raster, but node 1 outputs a geometry: style the geometry with a fill_2d or stroke_2d, and draw that into a raster through a render_2d",
        ]
    );
}

#[cfg(feature = "3d")]
#[test]
fn a_raster_wired_into_a_solid_s_geometry_points_at_the_2d_geometry_nodes() {
    let document = scene_document(
        serde_json::json!([
            { "id": 4, "type": "extrude_3d" },
            { "id": 5, "type": "background" },
            { "id": 6, "type": "lathe_3d" }
        ]),
        serde_json::json!([
            { "from_node": 5, "to_node": 4, "to_port": "geometry" },
            { "from_node": 5, "to_node": 6, "to_port": "geometry" }
        ]),
    );
    let diagnostics = check_value(&document, None, None);
    let wrong: Vec<&str> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "connection.wrong_kind")
        .map(|diagnostic| diagnostic.message.as_str())
        .collect();
    assert_eq!(
        wrong,
        [
            "node 4: input `geometry` takes a geometry, but node 5 outputs a raster: build the outline from path_2d, shape_2d, text_2d and offset_2d nodes",
            "node 6: input `geometry` takes a geometry, but node 5 outputs a raster: build the outline from path_2d, shape_2d, text_2d and offset_2d nodes",
        ]
    );
}

/// Each param that takes a plain colour, as its node kind, the param `evaluate_param` reads, the
/// params setting the colour to `color`, and where the colour sits in what it reads.
fn plain_color_params(color: &Value) -> Vec<(&'static str, &'static str, Value, &'static str)> {
    use serde_json::json;
    #[allow(unused_mut)]
    let mut params = vec![
        ("shadow", "color", json!({ "color": color }), ""),
        ("halftone", "ink", json!({ "ink": color }), ""),
        ("halftone", "paper", json!({ "paper": color }), ""),
        ("ordered_dither", "ink", json!({ "ink": color }), ""),
        ("ordered_dither", "paper", json!({ "paper": color }), ""),
        ("chroma_key", "key_color", json!({ "key_color": color }), ""),
        ("glow", "tint", json!({ "tint": color }), ""),
        (
            "shadow_2d",
            "shadows",
            json!({ "shadows": [{ "color": color }] }),
            "/0/color",
        ),
    ];
    #[cfg(feature = "3d")]
    params.extend([
        ("material_3d", "color", json!({ "color": color }), ""),
        ("light_3d", "color", json!({ "color": color }), ""),
        ("render_3d", "fog_color", json!({ "fog_color": color }), ""),
        ("instance_3d", "tint", json!({ "tint": color }), ""),
    ]);
    params
}

#[test]
fn a_param_that_takes_a_plain_color_reads_every_solid_form() {
    let forms = [
        (serde_json::json!("#10203040"), [16, 32, 48, 64]),
        (serde_json::json!([1, 2, 3]), [1, 2, 3, 255]),
        (serde_json::json!([1, 2, 3, 4]), [1, 2, 3, 4]),
        (serde_json::json!("=rgba(5, 6, 7, 128)"), [5, 6, 7, 128]),
        (
            serde_json::json!("=lerp(rgb(0, 0, 0), rgb(200, 100, 50), 0.5)"),
            [100, 50, 25, 255],
        ),
        (
            serde_json::json!("=tween(#000000, #ff0000, 0, 30, 'linear')"),
            [128, 0, 0, 255],
        ),
    ];
    let expr = crate::expr::ExpressionContext {
        frame: 15.0,
        ..Default::default()
    };
    for (form, expected) in forms {
        for (kind, param, params, pointer) in plain_color_params(&form) {
            let node = NodeKind::from_json(kind, NodeId::new(1), params.as_object())
                .unwrap_or_else(|errors| panic!("{kind} `{param}` = {form}: {errors:?}"));
            let evaluated = crate::node::PropertyEval::evaluate_property(&node, param, &expr)
                .unwrap()
                .unwrap_or_else(|error| panic!("{kind} `{param}` = {form}: {error}"));
            assert_eq!(
                evaluated.pointer(pointer),
                Some(&serde_json::json!(expected)),
                "{kind} `{param}` = {form}"
            );
        }
    }
}

#[test]
fn a_gradient_where_a_param_takes_a_plain_color_fails_check_at_that_param() {
    let gradient = serde_json::json!({
        "type": "linear",
        "stops": [{ "offset": 0, "color": "#000000" }, { "offset": 1, "color": "#ffffff" }]
    });
    #[allow(unused_mut)]
    let mut nodes: Vec<Value> = plain_color_params(&gradient)
        .into_iter()
        .map(|(kind, _, params, _)| serde_json::json!({ "type": kind, "params": params }))
        .collect();
    #[cfg(feature = "3d")]
    nodes.push(serde_json::json!({
        "type": "instance_3d",
        "params": { "copies": [{ "tint": gradient }] }
    }));
    for (index, node) in nodes.iter_mut().enumerate() {
        node["id"] = serde_json::json!(index + 1);
    }
    let document = serde_json::json!({
        "timeline": { "fps": 30, "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": nodes,
        "connections": []
    });
    let invalid: Vec<_> = check_value(&document, None, None)
        .into_iter()
        .filter(|diagnostic| diagnostic.code == "node.invalid_param")
        .map(|diagnostic| (diagnostic.path, diagnostic.message))
        .collect();
    let mut expected: Vec<_> = plain_color_params(&gradient)
        .into_iter()
        .enumerate()
        .map(|(index, (_, param, _, pointer))| {
            let field = if pointer.is_empty() {
                format!("`{param}`")
            } else {
                "`shadows[0].color`".to_string()
            };
            (
                format!("/nodes/{index}/params/{param}"),
                format!(
                    "node {}: {field} expected color: color must be an array or a #RRGGBB string, got {gradient}",
                    index + 1
                ),
            )
        })
        .collect();
    #[cfg(feature = "3d")]
    expected.push((
        format!("/nodes/{}/params/copies", nodes.len() - 1),
        format!(
            "node {}: `copies[0].tint`: color must be an array or a #RRGGBB string, got {gradient}",
            nodes.len()
        ),
    ));
    assert_eq!(invalid, expected);
}

#[cfg(not(feature = "3d"))]
#[test]
fn every_3d_node_kind_reports_node_unsupported_without_3d_feature() {
    let kinds = [
        "material_3d",
        "shape_3d",
        "image_plane_3d",
        "text_3d",
        "extrude_3d",
        "lathe_3d",
        "model_3d",
        "camera_3d",
        "light_3d",
        "merge_3d",
        "instance_3d",
        "particles_3d",
        "render_3d",
    ];
    let nodes: Vec<_> = kinds
        .iter()
        .enumerate()
        .map(|(index, kind)| serde_json::json!({ "id": index + 1, "type": kind }))
        .chain(std::iter::once(
            serde_json::json!({ "id": 100, "type": "media_output" }),
        ))
        .collect();
    let document = serde_json::json!({
        "timeline": { "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": nodes,
        "connections": []
    });
    let diagnostics = check_value(&document, None, None);
    assert_eq!(diagnostics.len(), kinds.len());
    for (index, (diagnostic, kind)) in diagnostics.iter().zip(kinds).enumerate() {
        let id = index + 1;
        assert_eq!(diagnostic.code, "node.unsupported", "{kind}");
        assert_eq!(diagnostic.path, format!("/nodes/{index}/type"), "{kind}");
        assert_eq!(diagnostic.node, Some(NodeId::new(id as u64)), "{kind}");
        assert_eq!(
            diagnostic.message,
            format!("node {id} (`{kind}`): {}", crate::error::NO_3D_SUPPORT),
            "{kind}"
        );
    }
}

#[test]
fn diagnostics_are_capped() {
    let nodes = (0..80)
        .map(|id| serde_json::json!({ "id": id, "type": "sparkle" }))
        .collect::<Vec<_>>();
    let document = serde_json::json!({
        "timeline": { "duration_frames": 1 },
        "render_settings": { "width": 1, "height": 1 },
        "nodes": nodes,
        "connections": []
    });
    assert_eq!(check_value(&document, None, None).len(), MAX_DIAGNOSTICS);
}

#[test]
fn too_many_templates_fail_before_any_is_read() {
    let document = |count: usize| {
        let templates: serde_json::Map<String, Value> = (0..count)
            .map(|index| {
                let template = serde_json::json!({ "nodes": [], "connections": [] });
                (format!("t{index}"), template)
            })
            .collect();
        serde_json::json!({
            "timeline": { "duration_frames": 1 },
            "render_settings": { "width": 1, "height": 1 },
            "nodes": [],
            "connections": [],
            "compositions": templates,
        })
    };
    let message = format!(
        "`compositions` declares {} templates; the most is {MAX_TEMPLATES}",
        MAX_TEMPLATES + 1
    );
    assert!(
        diagnostics(&document(MAX_TEMPLATES))
            .iter()
            .all(|(_, _, got)| *got != message)
    );
    assert_eq!(
        diagnostics(&document(MAX_TEMPLATES + 1)),
        [(
            "document.invalid".to_string(),
            "/compositions".to_string(),
            message
        )]
    );
}

#[test]
fn check_warns_of_literal_families_the_host_cannot_resolve() {
    let document = serde_json::json!({
        "timeline": { "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": [
            { "id": 3, "type": "text", "params": {
                "font_family": "Brand",
                "content": [
                    { "text": "a", "font_family": "Known" },
                    { "text": "b", "font_family": "Display" },
                    { "text": "c" }
                ]
            } },
            { "id": 4, "type": "text", "params": {
                "font_family": "Unused",
                "content": [{ "text": "a", "font_family": "Roboto" }]
            } },
            // Only rendering knows what an expression names.
            { "id": 5, "type": "text", "params": { "font_family": "=uppercase('brand')" } },
            { "id": 6, "type": "media_output" }
        ],
        "connections": [{ "from_node": 3, "to_node": 6, "to_port": "source" }]
    });
    let known = |family: &str| family == "Known";
    let diagnostics = check_value(&document, Some(&known), None);
    assert_eq!(
        codes_and_paths(&diagnostics),
        [
            ("font.fallback", "/nodes/0/params/font_family", Some(3)),
            (
                "font.fallback",
                "/nodes/0/params/content/1/font_family",
                Some(3)
            ),
        ]
    );
    assert_eq!(
        diagnostics[1].severity,
        crate::diagnostic::Severity::Warning
    );
    assert!(
        diagnostics[1].message.contains("`Display`"),
        "{}",
        diagnostics[1].message
    );
    assert!(check_value(&document, None, None).is_empty());
    parse_value(&document).unwrap();
}

#[test]
fn a_literal_family_text_is_measured_in_is_a_read_of_it() {
    let mut document = serde_json::json!({
        "timeline": { "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "assets": { "Brand": "font" },
        "nodes": [
            { "id": 1, "type": "background", "params": {
                "paint": "=rgb(text_width('a', 16, 0, 'Brand'), 0, 0)"
            } },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    });
    let unknown = |_: &str| false;
    let paint = "/nodes/0/params/paint";
    assert_eq!(
        codes_and_paths(&check_value(&document, Some(&unknown), None)),
        [("media.not_found", paint, Some(1))]
    );
    document["assets"]["Brand"] = "image".into();
    assert_eq!(
        codes_and_paths(&check_value(&document, Some(&unknown), None)),
        [("asset.wrong_kind", paint, Some(1))]
    );
}

#[cfg(feature = "3d")]
#[test]
fn check_warns_of_a_text_3d_family_the_host_cannot_resolve() {
    let document = scene_document(
        serde_json::json!([
            { "id": 4, "type": "text_3d", "params": { "font_family": "Brand" } },
            { "id": 5, "type": "text_3d", "params": { "font_family": "Known" } }
        ]),
        serde_json::json!([]),
    );
    let known = |family: &str| family == "Known";
    let diagnostics = check_value(&document, Some(&known), None);
    assert_eq!(
        codes_and_paths(&diagnostics),
        [("font.fallback", "/nodes/3/params/font_family", Some(4))]
    );
}

#[test]
fn check_rejects_text_literals_out_of_range() {
    let document = serde_json::json!({
        "timeline": { "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": [
            { "id": 3, "type": "text", "params": {
                "font_weight": 1200, "font_size": -1, "max_width": -5, "line_height": "=-1",
                "content": [{ "text": "a", "font_size": -2 }, { "text": "b", "font_weight": 0 }]
            } },
            { "id": 4, "type": "text_2d", "params": { "font_weight": 0, "font_size": "=-1" } },
            { "id": 5, "type": "media_output" }
        ],
        "connections": [{ "from_node": 3, "to_node": 5, "to_port": "source" }]
    });
    let diagnostics = check_value(&document, None, None);
    let mut found = codes_and_paths(&diagnostics);
    found.sort();
    assert_eq!(
        found,
        [
            ("node.invalid_param", "/nodes/0/params/content", Some(3)),
            ("node.invalid_param", "/nodes/0/params/font_size", Some(3)),
            ("node.invalid_param", "/nodes/0/params/font_weight", Some(3)),
            ("node.invalid_param", "/nodes/0/params/max_width", Some(3)),
            ("node.invalid_param", "/nodes/1/params/font_weight", Some(4)),
        ]
    );
    assert!(
        diagnostics.iter().any(|diagnostic| diagnostic
            .message
            .contains("`content[0].font_size` must be from 0 to 1000000, got -2")),
        "{diagnostics:?}"
    );

    let mut later_span = document;
    later_span["nodes"][0]["params"] = serde_json::json!({
        "content": [{ "text": "a" }, { "text": "b", "font_weight": 0 }]
    });
    let diagnostics = check_value(&later_span, None, None);
    assert!(
        diagnostics.iter().any(|diagnostic| diagnostic
            .message
            .contains("`content[1].font_weight` must be from 1 to 1000, got 0")),
        "{diagnostics:?}"
    );
}

#[cfg(feature = "3d")]
#[test]
fn check_rejects_text_3d_literals_that_no_text_has() {
    let document = scene_document(
        serde_json::json!([
            { "id": 4, "type": "text_3d", "params": {
                "depth": 1e40, "bevel_size": -1, "font_size": 2, "font_weight": 0,
                "letter_spacing": -0.1, "line_height": "=2 * 3"
            } },
            { "id": 5, "type": "text_3d", "params": { "max_width": 1e300 } }
        ]),
        serde_json::json!([]),
    );
    let diagnostics = check_value(&document, None, None);
    let mut found = codes_and_paths(&diagnostics);
    found.sort();
    assert_eq!(
        found,
        [
            ("node.invalid_param", "/nodes/3/params/bevel_size", Some(4)),
            ("node.invalid_param", "/nodes/3/params/depth", Some(4)),
            ("node.invalid_param", "/nodes/3/params/font_weight", Some(4)),
            ("node.invalid_param", "/nodes/4/params/max_width", Some(5)),
        ]
    );
}

#[derive(Debug)]
struct Assets;

impl AssetResolver for Assets {
    fn resolve(&self, id: &str) -> Option<crate::media::Asset> {
        use crate::media::Asset;
        let path = std::path::PathBuf::from(id);
        match id {
            "photo" => Some(Asset::Image(path)),
            "clip" => Some(Asset::Video(path)),
            "voice" => Some(Asset::Audio(path)),
            "brand" => Some(Asset::Font(vec![path])),
            "robot" => Some(Asset::Model(path)),
            _ => None,
        }
    }
}

/// The names the tests use, each bound to the stored media of the same id in [`Assets`].
fn bound_names() -> MediaBindings {
    let names = ["photo", "clip", "voice", "brand", "robot", "gone"];
    MediaBindings::try_from(
        names
            .map(|name| (name.to_string(), MediaBinding::Asset(name.to_string())))
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>(),
    )
    .unwrap()
}

#[test]
fn a_composition_refuses_stored_media_ids_and_reserved_names_where_written() {
    let document = serde_json::json!({
        "timeline": { "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": [
            { "id": 1, "type": "media_in", "params": { "source": "asset:m_1" } },
            { "id": 2, "type": "text", "params": {
                "font_family": "lumen:brand",
                "content": [{ "text": "a", "font_family": "asset:font" }, { "text": "b" }]
            } },
            { "id": 3, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 3, "to_port": "source" }],
        "audio": {
            "tracks": [{ "id": "t", "name": "T", "muted": false, "solo": false, "gain": 1 }],
            "clips": [
                { "id": "a", "source": "asset:voice", "track_id": "t", "start_seconds": 0, "duration_seconds": 0.01 }
            ]
        }
    });
    let diagnostics = check_value(&document, None, None);
    assert_eq!(
        codes_and_paths(&diagnostics),
        [
            ("node.invalid_param", "/nodes/0/params/source", Some(1)),
            ("node.invalid_param", "/nodes/1/params/font_family", Some(2)),
            (
                "node.invalid_param",
                "/nodes/1/params/content/0/font_family",
                Some(2)
            ),
            ("audio.invalid", "/audio/clips/0/source", None),
        ]
    );
    assert!(
        diagnostics[0].message.contains(
            "`source`: `asset:m_1` references stored media by id, which a composition can't"
        ),
        "{}",
        diagnostics[0].message
    );
}

// Without 3D, the node fails as unsupported before assets are checked.
#[cfg(feature = "3d")]
#[test]
fn model_sources_must_reference_model_assets() {
    let model = |id: u64, source: &str| serde_json::json!({ "id": id, "type": "model_3d", "params": { "source": source } });
    let mut document = scene_document(
        serde_json::json!([model(4, "robot"), model(5, "photo"), model(6, "gone")]),
        serde_json::json!([]),
    );
    document["assets"] = serde_json::json!({ "robot": "model", "photo": "model", "gone": "model" });
    let diagnostics = check_value(
        &document,
        None,
        Some(&BoundSources {
            assets: &Assets,
            bindings: &bound_names(),
            staged: &|_| false,
        }),
    );
    let assets: Vec<_> = codes_and_paths(&diagnostics)
        .into_iter()
        .filter(|(code, ..)| code.starts_with("media."))
        .collect();
    assert_eq!(
        assets,
        [
            ("media.wrong_kind", "/nodes/4/params/source", Some(5)),
            ("media.not_found", "/nodes/5/params/source", Some(6)),
        ]
    );
    let wrong_kind = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "media.wrong_kind")
        .unwrap();
    assert!(
        wrong_kind.message.contains("is an image, not a model"),
        "{}",
        wrong_kind.message
    );
}

#[test]
fn check_finds_bound_names_the_host_lacks_or_holds_as_another_kind() {
    let media = |id: u64, source: &str| serde_json::json!({ "id": id, "type": "media_in", "params": { "source": source } });
    let clip = |id: &str, source: &str| serde_json::json!({ "id": id, "source": source, "track_id": "t", "start_seconds": 0, "duration_seconds": 0.01 });
    let document = serde_json::json!({
        "timeline": { "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "assets": {
            "photo": "image", "clip": "video", "gone": "video", "staged.png": "image",
            "unbound.png": "image", "robot": "image", "voice": "audio", "brand": "audio"
        },
        "compositions": {
            "card": {
                "nodes": [media(1, "robot"), { "id": 2, "type": "media_output" }],
                "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }],
                "audio": { "tracks": [{ "id": "t" }], "clips": [clip("c", "gone")] }
            }
        },
        "nodes": [
            media(1, "photo"),
            media(2, "clip"),
            media(3, "gone"),
            media(4, "staged.png"),
            media(5, "unbound.png"),
            { "id": 6, "type": "media_output" },
            { "id": 7, "type": "clip", "params": { "composition": "card" } }
        ],
        "connections": [{ "from_node": 1, "to_node": 6, "to_port": "source" }],
        "audio": {
            "tracks": [{ "id": "t" }],
            "clips": [clip("a", "voice"), clip("b", "brand"), clip("v", "clip")]
        }
    });
    let bindings = bound_names();
    let staged = |name: &str| name == "staged.png";
    let sources = BoundSources {
        assets: &Assets,
        bindings: &bindings,
        staged: &staged,
    };
    assert_eq!(
        codes_and_paths(&check_value(&document, None, Some(&sources))),
        [
            ("media.not_found", "/nodes/2/params/source", Some(3)),
            ("media.not_found", "/nodes/4/params/source", Some(5)),
            (
                "media.wrong_kind",
                "/compositions/card/nodes/0/params/source",
                Some(1)
            ),
            ("media.wrong_kind", "/audio/clips/1/source", None),
            ("media.wrong_kind", "/audio/clips/2/source", None),
            (
                "media.not_found",
                "/compositions/card/audio/clips/0/source",
                None
            ),
        ]
    );
    // Without a checker, bound names aren't checked.
    assert!(check_value(&document, None, None).is_empty());
    let no_assets = check_value(
        &document,
        None,
        Some(&BoundSources {
            assets: &NoAssets,
            bindings: &bindings,
            staged: &staged,
        }),
    );
    assert_eq!(no_assets.len(), 9);
    assert!(
        no_assets
            .iter()
            .all(|diagnostic| diagnostic.code == "media.not_found")
    );
}

#[cfg(feature = "3d")]
#[test]
fn a_masked_shadow_catcher_is_reported_at_the_materials_alpha_mode() {
    let diagnostics = check_value(
        &scene_document(
            serde_json::json!([
                { "id": 4, "type": "material_3d", "params": { "alpha_mode": "mask", "shadow_catcher": true } },
                { "id": 5, "type": "material_3d", "params": { "alpha_mode": "mask" } },
                { "id": 6, "type": "material_3d", "params": { "shadow_catcher": true } }
            ]),
            serde_json::json!([]),
        ),
        None,
        None,
    );
    let invalid: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "node.invalid_param")
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.message.as_str()))
        .collect();
    let masked = "node {}: a shadow catcher's alpha sets its coverage; it can't be masked";
    assert_eq!(
        invalid,
        [(
            "/nodes/3/params/alpha_mode",
            masked.replace("{}", "4").as_str()
        ),]
    );
}

#[test]
fn an_image_takes_no_playback_param() {
    for (param, value) in [
        ("range_start_frame", serde_json::json!(2)),
        ("range_end_frame", serde_json::json!(4)),
        ("reverse", serde_json::json!(true)),
        ("on_end", serde_json::json!("loop")),
    ] {
        let document = serde_json::json!({
            "timeline": { "duration_frames": 1 },
            "render_settings": { "width": 16, "height": 16 },
            "assets": { "photo.png": "image" },
            "nodes": [
                { "id": 1, "type": "media_in", "params": { "source": "photo.png", param: value } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        });
        let path = format!("/nodes/0/params/{param}");
        assert_eq!(
            codes_and_paths(&check_value(&document, None, None)),
            [("node.invalid_param", path.as_str(), Some(1))],
            "{param}"
        );
    }
}

#[test]
fn empty_sources_fail_where_media_must_play() {
    let document = serde_json::json!({
        "timeline": { "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": [
            { "id": 1, "type": "media_in", "params": { "source": "" } },
            { "id": 2, "type": "media_in", "params": {} },
            { "id": 3, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 3, "to_port": "source" }],
        "audio": {
            "tracks": [{ "id": "t" }],
            "clips": [
                { "id": "a", "source": "", "track_id": "t", "start_seconds": 0, "duration_seconds": 0.01 }
            ]
        }
    });
    let diagnostics = check_value(&document, None, None);
    assert_eq!(
        codes_and_paths(&diagnostics),
        [
            ("node.invalid_param", "/nodes/0/params/source", Some(1)),
            ("audio.invalid", "/audio/clips/0/source", None),
        ]
    );
    assert!(
        diagnostics[1]
            .message
            .contains("audio clip `a` on track `t`: the source is empty"),
        "{diagnostics:?}"
    );
}

#[test]
fn media_reads_declared_assets_of_kinds_they_can_read() {
    let document = serde_json::json!({
        "timeline": { "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "assets": {
            "photo.png": "image", "song.mp3": "audio", "film.mp4": "video",
            "Brand": "font", "spare.png": "image", "=bad": "image"
        },
        "nodes": [
            { "id": 1, "type": "media_in", "params": { "source": "missing.png" } },
            { "id": 2, "type": "media_in", "params": { "source": "song.mp3" } },
            { "id": 3, "type": "media_in", "params": { "source": "photo.png", "range_end_frame": 4 } },
            { "id": 4, "type": "media_in", "params": { "source": "film.mp4", "range_end_frame": 4 } },
            { "id": 5, "type": "text", "params": { "content": "a", "font_family": "photo.png" } },
            { "id": 6, "type": "text", "params": { "content": "a", "font_family": "Brand" } },
            { "id": 7, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 7, "to_port": "source" }],
        "audio": {
            "tracks": [{ "id": "t" }],
            "clips": [
                { "id": "a", "source": "film.mp4", "track_id": "t", "start_seconds": 0, "duration_seconds": 0.01 },
                { "id": "b", "source": "photo.png", "track_id": "t", "start_seconds": 0, "duration_seconds": 0.01 }
            ]
        }
    });
    let diagnostics = check_value(&document, None, None);
    assert_eq!(
        codes_and_paths(&diagnostics),
        [
            ("document.invalid", "/assets/=bad", None),
            ("asset.undeclared", "/nodes/0/params/source", Some(1)),
            ("asset.wrong_kind", "/nodes/1/params/source", Some(2)),
            ("asset.wrong_kind", "/nodes/4/params/font_family", Some(5)),
            ("asset.wrong_kind", "/audio/clips/1/source", None),
            (
                "node.invalid_param",
                "/nodes/2/params/range_end_frame",
                Some(3)
            ),
        ]
    );
    let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert!(
        messages[1].contains(
            "`missing.png` is not a declared asset: declare it in `assets`, such as \
             `\"missing.png\": \"image\"`"
        ),
        "{messages:?}"
    );
    assert!(
        messages[2].contains("`song.mp3` is declared as audio, and this reads an image or a video"),
        "{messages:?}"
    );
    assert!(
        messages[5].contains("`range_end_frame` is set, but the source is an image"),
        "{messages:?}"
    );

    // Each declared asset is read, except one, which is a warning.
    let mut valid = document.clone();
    let assets = valid["assets"].as_object_mut().unwrap();
    assets.remove("=bad");
    assets.insert("missing.png".into(), "image".into());
    valid["nodes"][1]["params"]["source"] = "photo.png".into();
    valid["nodes"][2]["params"] = serde_json::json!({ "source": "photo.png" });
    valid["nodes"][4]["params"]["font_family"] = "Brand".into();
    valid["audio"]["clips"][1]["source"] = "song.mp3".into();
    let diagnostics = check_value(&valid, None, None);
    let unused: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code.starts_with("asset."))
        .map(|diagnostic| (diagnostic.code, diagnostic.path.as_str()))
        .collect();
    assert_eq!(unused, [("asset.unused", "/assets/spare.png")]);
}

#[test]
fn literal_values_every_render_rejects_fail_check_at_the_param() {
    let rows = [
        (
            serde_json::json!({ "type": "clip",
              "params": { "range_start_frame": 10, "range_end_frame": 4 } }),
            "range_end_frame",
            "must be greater than range_start_frame (10), got 4",
        ),
        (
            serde_json::json!({ "type": "media_in", "params": {
                "source": "a.mp4", "range_start_frame": 10, "range_end_frame": 4
            } }),
            "range_end_frame",
            "must be greater than range_start_frame (10), got 4",
        ),
        (
            serde_json::json!({ "type": "time_remap", "params": { "frame": 1e16 } }),
            "frame",
            "must be at most 2^53",
        ),
        (
            serde_json::json!({ "type": "crop", "params": { "x": -5_000_000_000_i64 } }),
            "x",
            "must be between -2147483648 and 2147483647 pixels",
        ),
        (
            serde_json::json!({ "type": "resize", "params": { "height": 5_000_000_000_i64 } }),
            "height",
            "must be at most 4294967295 pixels",
        ),
        (
            serde_json::json!({ "type": "corner_pin", "params": {
                "top_left": [0, 0], "top_right": [60, 60],
                "bottom_right": [60, 0], "bottom_left": [0, 60] } }),
            "top_left",
            "the corners cross each other",
        ),
    ];
    for (mut node, param, message) in rows {
        node["id"] = serde_json::json!(2);
        let document = serde_json::json!({
            "timeline": { "fps": 30, "duration_frames": 10 },
            "render_settings": { "width": 16, "height": 16 },
            "assets": { "a.mp4": "video" },
            "nodes": [{ "id": 1, "type": "media_output" }, node],
            "connections": []
        });
        let diagnostics = check_value(&document, None, None);
        let path = format!("/nodes/1/params/{param}");
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "node.invalid_param"
                    && diagnostic.path.as_str() == path
                    && diagnostic.message.contains(message)),
            "{param}: {diagnostics:?}"
        );
    }
}

#[cfg(feature = "3d")]
#[test]
fn fixed_scene_wiring_errors_fail_check_at_the_node_and_param() {
    let diagnostics = check_value(
        &scene_document(
            serde_json::json!([
                { "id": 4, "type": "instance_3d", "params": { "count": "=instance_count" } },
                { "id": 5, "type": "render_3d", "params": { "supersample": 0, "dof_samples": 0 } },
                { "id": 6, "type": "render_3d", "params": { "supersample": "=0" } }
            ]),
            serde_json::json!([]),
        ),
        None,
        None,
    );
    let invalid: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "node.invalid_param")
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.message.as_str()))
        .collect();
    assert_eq!(
        invalid,
        [
            (
                "/nodes/3/params/count",
                "node 4: `count` is evaluated once for all copies, so it can't read `instance_count`"
            ),
            (
                "/nodes/4/params/supersample",
                "node 5: `supersample` must be at least 1, got 0"
            ),
            (
                "/nodes/4/params/dof_samples",
                "node 5: `dof_samples` must be at least 1, got 0"
            ),
        ]
    );
}

#[cfg(feature = "3d")]
#[test]
fn inputs_their_literal_params_leave_unused_fail_check_at_the_node_and_port() {
    let diagnostics = check_value(
        &scene_document(
            serde_json::json!([
                { "id": 4, "type": "material_3d" },
                { "id": 5, "type": "camera_3d" },
                { "id": 6, "type": "model_3d" },
                { "id": 7, "type": "background" },
                { "id": 8, "type": "model_3d" },
                { "id": 9, "type": "shape_3d", "params": { "shape": "sphere" } }
            ]),
            serde_json::json!([
                { "from_node": 5, "to_node": 4, "to_port": "projector" },
                { "from_node": 5, "to_node": 6, "to_port": "projector" },
                { "from_node": 7, "to_node": 8, "to_port": "texture" },
                { "from_node": 4, "to_node": 9, "to_port": "top_material" }
            ]),
        ),
        None,
        None,
    );
    let invalid: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.message.as_str()))
        .collect();
    assert_eq!(
        invalid,
        [
            (
                "/nodes/3/params/projector",
                "node 4: a `projector` needs a `texture` to project"
            ),
            (
                "/nodes/5/params/projector",
                "node 6: a `projector` needs a `texture` to project"
            ),
            (
                "/nodes/7/params/texture_material",
                "node 8: a `texture` input needs `texture_material` to name the material it \
                 shows on"
            ),
            (
                "/nodes/8/params/top_material",
                "node 9: input `top_material` is for a box, but `shape` is `sphere`"
            ),
        ]
    );
}

#[test]
fn a_wgsl_shader_with_more_than_16_sources_fails_check() {
    let mut nodes = vec![serde_json::json!({ "id": 99, "type": "media_output" })];
    let mut connections =
        vec![serde_json::json!({ "from_node": 100, "to_node": 99, "to_port": "source" })];
    nodes.push(serde_json::json!({ "id": 100, "type": "wgsl_shader" }));
    for id in 1..=17 {
        nodes.push(serde_json::json!({ "id": id, "type": "background" }));
        connections
            .push(serde_json::json!({ "from_node": id, "to_node": 100, "to_port": "source" }));
    }
    let diagnostics = check_value(
        &serde_json::json!({
            "timeline": { "fps": 30, "duration_frames": 1 },
            "render_settings": { "width": 16, "height": 16 },
            "nodes": nodes,
            "connections": connections
        }),
        None,
        None,
    );
    let invalid: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.message.as_str()))
        .collect();
    assert_eq!(
        invalid,
        [(
            "/nodes/1/params/shader",
            "node 100: has 17 `source` inputs; WebGPU allows at most 16"
        )]
    );
}

/// A background, the wgsl_shader nodes `shaders` from id 2 on reading it, and the output, with
/// `entries` as the composition's `shaders` and a template `intro` of one shader node.
fn shader_document(entries: Value, shaders: &[&str], intro: &str) -> Value {
    let mut nodes = vec![serde_json::json!({ "id": 1, "type": "background" })];
    let mut connections = Vec::new();
    for (index, shader) in shaders.iter().enumerate() {
        let id = index + 2;
        nodes.push(
            serde_json::json!({ "id": id, "type": "wgsl_shader", "params": { "shader": shader } }),
        );
        connections.push(serde_json::json!({ "from_node": 1, "to_node": id, "to_port": "source" }));
    }
    nodes.push(
        serde_json::json!({ "id": 98, "type": "clip", "params": { "composition": "intro" } }),
    );
    nodes.push(serde_json::json!({ "id": 99, "type": "media_output" }));
    connections.push(serde_json::json!({ "from_node": 2, "to_node": 99, "to_port": "source" }));
    serde_json::json!({
        "timeline": { "fps": 30, "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "shaders": entries,
        "compositions": { "intro": {
            "nodes": [
                { "id": 1, "type": "wgsl_shader", "params": { "shader": intro } },
                { "id": 2, "type": "media_output" },
                { "id": 3, "type": "background" }
            ],
            "connections": [
                { "from_node": 3, "to_node": 1, "to_port": "source" },
                { "from_node": 1, "to_node": 2, "to_port": "source" }
            ]
        } },
        "nodes": nodes,
        "connections": connections
    })
}

#[test]
fn a_broken_shader_is_reported_once_with_the_nodes_using_it() {
    let broken = "@group(1) @binding(0) var t: texture_2d<f32>;";
    let document = shader_document(
        serde_json::json!({ "grain": broken }),
        &[
            "shader:grain",
            "shader:grain",
            "@binding(7) var x: f32;",
            "@binding(7) var x: f32;",
        ],
        "shader:grain",
    );
    let diagnostics = check_value(&document, None, None);
    let found: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code,
                diagnostic.path.as_str(),
                diagnostic.message.as_str(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (
                "document.invalid",
                "/shaders/grain",
                "`shaders.grain`: only `@group(0)` is available; used by node 2, node 3, node 1 \
                 of composition `intro`"
            ),
            (
                "node.invalid_param",
                "/nodes/3/params/shader",
                "node 4: shader: `@binding(7)` is reserved for the prelude; declare only bindings \
                 0-2; the same source is in node 5"
            ),
        ]
    );
}

#[test]
fn shader_references_and_names_are_checked() {
    let valid = "@compute @workgroup_size(8, 8, 1) fn cs_main() {}";
    let document = shader_document(
        serde_json::json!({ "grain": valid, "2d": valid }),
        &["shader:grain", "shader:missing"],
        "shader:grain",
    );
    assert_eq!(
        codes_and_paths(&check_value(&document, None, None)),
        [
            ("document.invalid", "/shaders/2d", None),
            ("node.invalid_param", "/nodes/2/params/shader", Some(3)),
        ]
    );
    let mut fixed = document.clone();
    fixed["shaders"] = serde_json::json!({ "grain": valid, "missing": valid });
    assert!(check_value(&fixed, None, None).is_empty());

    let misnamed = shader_document(
        serde_json::json!({}),
        &["@compute @workgroup_size(8, 8, 1) fn main() {}"],
        valid,
    );
    let diagnostics = check_value(&misnamed, None, None);
    assert_eq!(
        codes_and_paths(&diagnostics),
        [("node.invalid_param", "/nodes/1/params/shader", Some(2))]
    );
    assert!(
        diagnostics[0]
            .message
            .contains("the entry point must be named `cs_main`, not `main`"),
        "{diagnostics:?}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn shader_code_that_does_not_compile_is_reported_at_its_line() {
    let entry = "@compute @workgroup_size(8, 8, 1)\n\
        fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {";
    let copy = "textureStore(output, vec2<i32>(id.xy), textureLoad(input0, vec2<i32>(id.xy), 0));";
    let valid = "@compute @workgroup_size(8, 8, 1) fn cs_main() {}";
    for (shader, expected) in [
        (
            format!("{entry}\n    let x = ;\n    {copy}\n}}"),
            "line 3, column 13: expected expression",
        ),
        (
            format!("{entry}\n    let x: f32 = vec2<f32>(1.0, 2.0);\n    {copy}\n}}"),
            "line 3, column 9: the type of `x` is expected to be `f32`",
        ),
        (
            format!("{entry}\n    let x = nope * 2.0;\n    {copy}\n}}"),
            "line 3, column 13: no definition in scope for identifier: `nope`",
        ),
        (
            format!(
                "@group(0) @binding(0) var input0: texture_2d<u32>;\n{entry}\n    \
                 textureStore(output, vec2<i32>(id.xy), vec4<f32>(textureLoad(input0, vec2<i32>(id.xy), 0)));\n}}"
            ),
            "line 1, column 23: `input0` at `@binding(0)` must be declared `texture_2d<f32>`",
        ),
        (
            format!(
                "@compute\nfn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {{\n    {copy}\n}}"
            ),
            "line 1, column 2: workgroup size is missing",
        ),
        (
            "fn cs_main() {}".to_string(),
            "line 1, column 1: `cs_main` must be a compute entry point",
        ),
    ] {
        let diagnostics = check_value(
            &shader_document(serde_json::json!({}), &[&shader], valid),
            None,
            None,
        );
        assert_eq!(
            codes_and_paths(&diagnostics),
            [("node.invalid_param", "/nodes/1/params/shader", Some(2))],
            "{shader}"
        );
        assert!(diagnostics[0].message.contains(expected), "{diagnostics:?}");
    }

    // A shader in a template a clip plays.
    let unknown = format!("{entry}\n    let x = nope;\n}}");
    let mut document = shader_document(serde_json::json!({}), &[valid], &unknown);
    document["nodes"].as_array_mut().unwrap().push(
        serde_json::json!({ "id": 50, "type": "clip", "params": { "composition": "intro" } }),
    );
    document["connections"][0]["from_node"] = serde_json::json!(50);
    let diagnostics = check_value(&document, None, None);
    assert_eq!(
        codes_and_paths(&diagnostics),
        [(
            "node.invalid_param",
            "/compositions/intro/nodes/0/params/shader",
            Some(1)
        )]
    );
    assert!(
        diagnostics[0].message.contains("line 3, column 13"),
        "{diagnostics:?}"
    );

    let helper = format!(
        "fn half(color: vec4<f32>) -> vec4<f32> {{ return color * 0.5; }}\n{entry}\n    \
         textureStore(output, vec2<i32>(id.xy), half(textureLoad(input0, vec2<i32>(id.xy), 0)));\n}}"
    );
    let document = shader_document(serde_json::json!({}), &[&helper], valid);
    assert!(check_value(&document, None, None).is_empty());
}

#[test]
fn shader_sources_are_limited_in_size() {
    use crate::node::processing::wgsl_shader::MAX_SHADER_SOURCE_BYTES as MAX;
    let valid = "@compute @workgroup_size(8, 8, 1) fn cs_main() {}";
    let sized = |bytes: usize| format!("{valid}{}", " ".repeat(bytes - valid.len()));
    let message = format!(
        "the shader is {} bytes; a shader is limited to {MAX} bytes",
        MAX + 1
    );
    for (bytes, expected) in [(MAX, None), (MAX + 1, Some(message.as_str()))] {
        let inline = shader_document(serde_json::json!({}), &[&sized(bytes)], valid);
        let entry = shader_document(
            serde_json::json!({ "big": sized(bytes) }),
            &["shader:big"],
            valid,
        );
        for (document, path, node) in [
            (inline, "/nodes/1/params/shader", Some(2)),
            (entry, "/shaders/big", None),
        ] {
            let diagnostics = check_value(&document, None, None);
            match expected {
                None => assert!(diagnostics.is_empty(), "{path}: {diagnostics:?}"),
                Some(expected) => {
                    let code = if node.is_some() {
                        "node.invalid_param"
                    } else {
                        "document.invalid"
                    };
                    assert_eq!(codes_and_paths(&diagnostics), [(code, path, node)]);
                    assert!(diagnostics[0].message.contains(expected), "{diagnostics:?}");
                }
            }
        }
    }
}

#[test]
fn shader_uniform_values_are_checked_against_their_fields() {
    const SHADER: &str = "struct U { tint: vec4<f32>, boxes: array<vec4<f32>, 2> }\n\
        @group(0) @binding(1) var<uniform> uniforms: U;\n\
        @compute @workgroup_size(8, 8, 1) fn cs_main() {}";
    let check = |uniforms: Value| {
        let mut document = shader_document(serde_json::json!({}), &[SHADER], SHADER);
        document["nodes"][1]["params"]["uniforms"] = uniforms;
        check_value(&document, None, None)
    };
    assert!(check(serde_json::json!({ "tint": [1, 2, 3, 4], "boxes": [[1, 2, 3, 4]] })).is_empty());
    for tint in [
        serde_json::json!([]),
        serde_json::json!([1]),
        serde_json::json!([1, 2, 3, 4, 5]),
    ] {
        let diagnostics = check(serde_json::json!({ "tint": tint }));
        assert_eq!(diagnostics.len(), 1, "{tint}: {diagnostics:?}");
        assert!(
            diagnostics[0].message.contains("uniforms.tint"),
            "{}",
            diagnostics[0].message
        );
    }
    let diagnostics = check(serde_json::json!({ "boxes": [[1, 2, 3, 4], [1], [2]] }));
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(diagnostics[0].message.contains("uniforms.boxes"));
    for (uniforms, field) in [
        (serde_json::json!({ "missing": 1 }), "uniforms.missing"),
        (
            serde_json::json!({ "tint": [1, "=frame"] }),
            "uniforms.tint",
        ),
    ] {
        let diagnostics = check(uniforms.clone());
        assert_eq!(diagnostics.len(), 1, "{uniforms}: {diagnostics:?}");
        assert!(diagnostics[0].message.contains(field), "{uniforms}");
    }
    // A whole vector given by an expression is only evaluated when it is drawn.
    assert!(check(serde_json::json!({ "tint": "=frame" })).is_empty());

    let diagnostics = check(serde_json::json!({ "tint": [1] }));
    assert_eq!(
        diagnostics[0].path, "/nodes/1/params/uniforms/tint",
        "{diagnostics:?}"
    );
    let mut document = shader_document(serde_json::json!({}), &[SHADER], SHADER);
    document["compositions"]["intro"]["nodes"][0]["params"]["uniforms"] =
        serde_json::json!({ "tint": [1] });
    let diagnostics = check_value(&document, None, None);
    assert_eq!(
        diagnostics[0].path, "/compositions/intro/nodes/0/params/uniforms/tint",
        "{diagnostics:?}"
    );
}
