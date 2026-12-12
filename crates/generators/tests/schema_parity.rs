use lumen_engine::node::{
    NodeKind, NodeSchemaDef, PortKind, compositing::clip::Clip, source::media_in::MediaIn,
};
use serde_json::{Value, json};

const SOURCE_ID: i64 = 100;
const OUTPUT_ID: i64 = 101;
const SCENE_SOURCE_ID: i64 = 102;
const RENDER_ID: i64 = 103;
const GEOMETRY_SOURCE_ID: i64 = 104;
const DRAWING_SOURCE_ID: i64 = 105;
const STYLE_ID: i64 = 106;
const RENDER_2D_ID: i64 = 107;
const MATERIAL_SOURCE_ID: i64 = 108;

fn schema() -> Value {
    let schema_json = lumen_generators::render_composition_schema_json().unwrap();
    serde_json::from_str(&schema_json).unwrap()
}

fn schema_validator() -> jsonschema::Validator {
    jsonschema::validator_for(&schema()).unwrap()
}

fn node_schema(kind: &str) -> NodeSchemaDef {
    NodeKind::schemas()
        .into_iter()
        .find(|schema| schema.kind == kind)
        .unwrap()
}

/// The default the schema gives a node param, absent for optional params.
fn default_param<'a>(schema: &'a Value, kind: &str, id: &str) -> Option<&'a Value> {
    schema["properties"]["nodes"]["items"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["properties"]["type"]["const"] == kind)?
        .pointer(&format!("/properties/params/properties/{id}/default"))
}

fn composition(nodes: Vec<Value>, connections: Vec<Value>) -> Value {
    let mut all = vec![
        json!({ "id": SOURCE_ID, "type": "background" }),
        json!({ "id": OUTPUT_ID, "type": "media_output" }),
    ];
    all.extend(nodes);
    json!({
        "timeline": { "fps": 30, "duration_frames": 10 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": all,
        "connections": connections
    })
}

/// A renderable composition containing `node` with `params`, its required inputs fed by a
/// background node or, for scene inputs, a shape, for geometry inputs a `path_2d`, for drawing
/// inputs its `fill_2d` and for material inputs a `material_3d`, and its output wired to the
/// media output: through a `render_3d` when it is a scene, a shape and a `render_3d` when it is a
/// material, and a `render_2d` when it is a drawing, which a geometry reaches through a `fill_2d`.
/// A `media_in` whose source `params` leaves unset shows a declared video.
fn composition_with_node(node: &NodeSchemaDef, mut params: Value) -> Value {
    let shows_clip = node.kind == "media_in" && params.get("source").is_none();
    if shows_clip {
        params["source"] = json!("clip");
    }
    let mut nodes = vec![json!({ "id": 1, "type": node.kind, "params": params })];
    let mut connections = Vec::new();
    for input in node.inputs.iter().filter(|input| !input.optional) {
        let source = match input.kind {
            PortKind::Raster => SOURCE_ID,
            PortKind::Scene => SCENE_SOURCE_ID,
            PortKind::Geometry => GEOMETRY_SOURCE_ID,
            PortKind::Drawing => DRAWING_SOURCE_ID,
            PortKind::Material => MATERIAL_SOURCE_ID,
        };
        connections.push(json!({ "from_node": source, "to_node": 1, "to_port": input.name }));
    }
    let feeds = |id: i64| connections.iter().any(|c| c["from_node"] == id);
    if feeds(SCENE_SOURCE_ID) {
        nodes.push(json!({ "id": SCENE_SOURCE_ID, "type": "shape_3d" }));
    }
    if feeds(MATERIAL_SOURCE_ID) {
        nodes.push(json!({ "id": MATERIAL_SOURCE_ID, "type": "material_3d" }));
    }
    if feeds(GEOMETRY_SOURCE_ID) || feeds(DRAWING_SOURCE_ID) {
        nodes.push(json!({ "id": GEOMETRY_SOURCE_ID, "type": "path_2d" }));
    }
    if feeds(DRAWING_SOURCE_ID) {
        nodes.push(json!({ "id": DRAWING_SOURCE_ID, "type": "fill_2d" }));
        connections.push(json!({ "from_node": GEOMETRY_SOURCE_ID, "to_node": DRAWING_SOURCE_ID, "to_port": "geometry" }));
    }
    let mut render = |scene: i64| {
        nodes.push(json!({ "id": RENDER_ID, "type": "render_3d" }));
        connections.push(json!({ "from_node": scene, "to_node": RENDER_ID, "to_port": "scene" }));
        RENDER_ID
    };
    let output = match node.output {
        PortKind::Raster => 1,
        PortKind::Scene => render(1),
        PortKind::Material => {
            let shape = json!({ "id": SCENE_SOURCE_ID, "type": "shape_3d" });
            let wire = json!({ "from_node": 1, "to_node": SCENE_SOURCE_ID, "to_port": "material" });
            let output = render(SCENE_SOURCE_ID);
            nodes.push(shape);
            connections.push(wire);
            output
        }
        PortKind::Geometry | PortKind::Drawing => {
            let mut drawing = 1;
            if node.output == PortKind::Geometry {
                nodes.push(json!({ "id": STYLE_ID, "type": "fill_2d" }));
                connections
                    .push(json!({ "from_node": 1, "to_node": STYLE_ID, "to_port": "geometry" }));
                drawing = STYLE_ID;
            }
            nodes.push(json!({ "id": RENDER_2D_ID, "type": "render_2d" }));
            connections.push(
                json!({ "from_node": drawing, "to_node": RENDER_2D_ID, "to_port": "drawing" }),
            );
            RENDER_2D_ID
        }
    };
    connections.push(json!({ "from_node": output, "to_node": OUTPUT_ID, "to_port": "source" }));
    let mut composition = composition(nodes, connections);
    if shows_clip {
        composition["assets"] = json!({ "clip": "video" });
    }
    composition
}

#[test]
fn expression_support_matches_engine_parsing() {
    let schema = schema();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for node in NodeKind::schemas() {
        for param in &node.properties {
            let label = format!("{}.{}", node.kind, param.id);
            if let Some(default) = default_param(&schema, node.kind, param.id) {
                let literal = composition_with_node(&node, json!({ param.id: default }));
                // A `media_in` the output shows must name its media.
                let empty_source = label == "media_in.source";
                assert_eq!(
                    lumen_engine::json::parse_value(&literal).is_ok(),
                    !empty_source,
                    "{label} literal"
                );
                assert!(
                    validator.is_valid(&literal),
                    "{label} literal should validate"
                );
            }

            // `=frame` changes, so loading leaves its value to rendering and only asks whether the
            // param takes an expression, except a timing param, which takes only values known
            // before the first frame. A pivot only applies with `custom_pivot` on.
            let mut params = json!({ param.id: "=frame" });
            if node.kind == "transform" && param.id.starts_with("pivot_") {
                params["custom_pivot"] = json!(true);
            }
            let expression = composition_with_node(&node, params);
            let engine_accepts = lumen_engine::json::parse_value(&expression).is_ok();
            // Media is named before rendering, so a media param takes no expression but a
            // template's bare read of an asset prop, which the schema's strings can't tell apart.
            let timing = match node.kind {
                "clip" => Clip::TIMING_PARAMS,
                "media_in" => MediaIn::TIMING_PARAMS,
                _ => &[],
            };
            let frame_accepted =
                param.accepts_expressions && param.media.is_none() && !timing.contains(&param.id);
            assert_eq!(engine_accepts, frame_accepted, "{label} engine");
            assert_eq!(
                validator.is_valid(&expression),
                param.accepts_expressions,
                "{label} schema"
            );
        }
    }
}

#[test]
fn text_kind_schemas_match_engine_parsing() {
    use lumen_engine::node::{
        DelegateEvaluable, Delegated,
        source::text_content::{
            TextContent, TextContentDelegate, TextHighlightDelegate, TextLineDelegate,
            TextSpanDelegate, TextStrokeDelegate,
        },
    };

    let schema = schema();
    let validator = |def: &str| {
        jsonschema::validator_for(&json!({
            "$defs": schema["$defs"].clone(),
            "$ref": format!("#/$defs/{def}")
        }))
        .unwrap()
    };
    let content = validator("textContent");

    for (def, value) in [
        (
            "textContent",
            TextContent::default()
                .into_delegate()
                .to_json_value()
                .unwrap(),
        ),
        (
            "textSpan",
            TextSpanDelegate::default().to_json_value().unwrap(),
        ),
        (
            "textLine",
            TextLineDelegate::default().to_json_value().unwrap(),
        ),
        (
            "textHighlight",
            TextHighlightDelegate::default().to_json_value().unwrap(),
        ),
        (
            "textStroke",
            TextStrokeDelegate::default().to_json_value().unwrap(),
        ),
    ] {
        assert!(validator(def).is_valid(&value), "{def} default: {value}");
    }

    let example = json!([
        { "text": "Hello, " },
        {
            "text": "=prop('name')",
            "font_family": "Inter",
            "font_size": 48.0,
            "font_weight": "=frame * 10",
            "font_style": "italic",
            "letter_spacing": -0.5,
            "font_features": { "liga": "=frame % 2", "tnum": 1 },
            "color": [255, 0, 0, 255],
            "underline": {
                "style": "wavy",
                "paint": "=rgb(0, 0, 255)",
                "thickness": 2.0,
                "offset": 3.0,
                "extent": "=vec2(0, frame / 24)"
            },
            "strikethrough": null,
            "highlight": {
                "paint": [255, 255, 0, 128],
                "padding": [4.0, 2.0],
                "radius": 3.0,
                "extent": [0.0, 1.0]
            },
            "stroke": { "paint": [0, 0, 0, 255], "width": "=frame / 4", "align": "center" }
        }
    ]);
    let parsed = TextContentDelegate::from_json_value(&example, "content").unwrap();
    assert_eq!(parsed.to_json_value(), Some(example.clone()));
    assert!(content.is_valid(&example));

    let enum_expressions = json!([{
        "text": "a",
        "font_style": "=frame % 3",
        "underline": { "style": "=1" }
    }]);
    assert!(content.is_valid(&enum_expressions));
    assert!(TextContentDelegate::from_json_value(&enum_expressions, "content").is_ok());

    for invalid in [
        json!(5),
        json!([{ "text": "a", "font_wieght": 700 }]),
        json!([{ "text": "a", "font_size": null }]),
        json!([{ "font_size": 12 }]),
        json!([{ "text": "a", "font_style": "bold" }]),
        json!([{ "text": "a", "underline": "=1" }]),
        json!([{ "text": "a", "highlight": { "radius": "big" } }]),
        json!([{ "text": "a", "font_features": "=1" }]),
        json!([{ "text": "a", "font_features": { "tnu": 1 } }]),
        json!([{ "text": "a", "font_features": { "tnum": -1 } }]),
        json!([{ "text": "a", "font_features": { "tnum": 1.5 } }]),
        json!([{ "text": "a", "font_features": { "tnum": 4294967296u64 } }]),
        json!([{ "text": "a", "font_features": { "liga\n": 1 } }]),
        json!([{ "text": "a", "stroke": { "align": "inside" } }]),
    ] {
        assert!(!content.is_valid(&invalid), "{invalid}");
        assert!(
            TextContentDelegate::from_json_value(&invalid, "content").is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn paint_shader_uniform_and_clip_props_schemas_match_engine_parsing() {
    let validator = schema_validator();
    let check = |label: &str, composition: Value, valid: bool| {
        assert_eq!(validator.is_valid(&composition), valid, "{label} schema");
        assert_eq!(
            lumen_engine::json::parse_value(&composition).is_ok(),
            valid,
            "{label} engine"
        );
    };

    let stops = json!([[0.0, [255, 0, 0]], { "offset": 1.0, "color": "#0000ff" }]);
    let gradient = |field: &str, value: Value| {
        let mut paint = json!({ "type": "linear", "stops": stops });
        paint[field] = value;
        paint
    };
    let mut paints = vec![
        (json!([255, 0, 0]), true),
        (json!([255, 0, 0, 128]), true),
        (json!("#ff0000"), true),
        (json!("#ff000080"), true),
        (json!("=rgb(255, 0, 0)"), true),
        (
            json!({
                "type": "radial_gradient",
                "units": "user_space",
                "spread": "reflect",
                "interpolation": "linear_srgb",
                "start": [0, 0],
                "end": [1, 0],
                "center": [0.5, 0.5],
                "radius": [0.25, 0.5],
                "angle": 90,
                "stops": [{ "offset": -0.5, "color": [0, 0, 0, 255] }, [1.5, "#ffffff"]]
            }),
            true,
        ),
        (gradient("radius", json!(0.25)), true),
        (json!("red"), false),
        (json!("#ff00"), false),
        (json!([255, 0]), false),
        (json!([256, 0, 0]), false),
        (json!({ "stops": stops }), false),
        (json!({ "type": "linear" }), false),
        (gradient("stops", json!([])), false),
        (
            gradient("stops", json!(vec![json!([0, [0, 0, 0]]); 8])),
            true,
        ),
        (
            gradient("stops", json!(vec![json!([0, [0, 0, 0]]); 9])),
            false,
        ),
        (gradient("colour", json!(1)), false),
        (gradient("type", json!("diamond")), false),
        (gradient("units", json!("user")), false),
        (gradient("spread", json!("mirror")), false),
        (gradient("interpolation", json!("oklab")), false),
        (gradient("radius", json!("big")), false),
        (gradient("radius", json!([1])), false),
        (gradient("start", json!("=vec2(0, 0)")), true),
        (gradient("angle", json!("=frame")), true),
        (gradient("radius", json!("=frame / 10")), true),
        (gradient("type", json!("='linear'")), false),
        (gradient("stops", json!("=frame")), false),
        (gradient("stops", json!(["=frame"])), false),
        (
            gradient("stops", json!([["=frame / 10", "=rgb(frame, 0, 0)"]])),
            true,
        ),
        (gradient("stops", json!([[0]])), false),
        (gradient("stops", json!([[0, [0, 0, 0], 1]])), false),
        (gradient("stops", json!([["0", [0, 0, 0]]])), false),
        (gradient("stops", json!([{ "color": [0, 0, 0] }])), false),
        (
            gradient(
                "stops",
                json!([{ "offset": 0, "color": "=rgb(frame, 0, 0)" }]),
            ),
            true,
        ),
        (
            gradient(
                "stops",
                json!([{ "offset": 0, "color": [0, 0, 0], "x": 1 }]),
            ),
            false,
        ),
    ];
    for (field, values) in [
        (
            "type",
            &[
                "linear",
                "linear_gradient",
                "radial",
                "radial_gradient",
                "conic",
                "conic_gradient",
            ][..],
        ),
        (
            "units",
            &["object_bounding_box", "user_space", "userSpaceOnUse"],
        ),
        ("spread", &["pad", "repeat", "reflect"]),
        ("interpolation", &["srgb", "linear_srgb", "linear"]),
    ] {
        paints.extend(
            values
                .iter()
                .map(|value| (gradient(field, json!(value)), true)),
        );
    }
    for (paint, valid) in paints {
        let composition = composition_with_node(&node_schema("fill_2d"), json!({ "paint": paint }));
        check(&paint.to_string(), composition, valid);
    }

    // The engine checks literal values against the shader's fields, so every case names one. The
    // schema can't see field types: a list too short or long for its field is the engine's error.
    let shader = "struct Params { a: f32, b: vec2<f32>, c: vec3<f32>, d: vec4<f32>, \
                  e: vec2<f32>, f: vec3<f32>, g: vec4<f32>, h: array<vec4<f32>, 2> }\n\
                  @group(0) @binding(1) var<uniform> params: Params;\n\
                  @compute @workgroup_size(8, 8, 1)\n\
                  fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {\n\
                  textureStore(output, vec2<i32>(id.xy), params.h[1] * params.a);\n\
                  }\n";
    for (uniforms, valid) in [
        (
            json!({
                "a": 1,
                "b": [1, "=frame"],
                "c": [1, 2, 3],
                "d": [1, 2, 3, "=frame"],
                "e": "=vec2(1, 2)",
                "f": "#ff0000",
                "g": "#ff000080",
                "h": [[1, 0, 0, "=frame"], "#00ff00"]
            }),
            true,
        ),
        (json!({ "a": true }), false),
        (json!({ "a": [1, "x"] }), false),
        (json!({ "a": "red" }), false),
        (json!({ "a": "#ff00" }), false),
        (json!({ "h": [[1, [2]]] }), false),
        (json!([1, 2]), false),
    ] {
        let composition = composition_with_node(
            &node_schema("wgsl_shader"),
            json!({ "shader": shader, "uniforms": uniforms }),
        );
        check(&uniforms.to_string(), composition, valid);
    }

    let demo: Value = serde_json::from_str(include_str!("../../cli/demo/clips.json")).unwrap();
    let clip = demo["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .position(|node| node["type"] == "clip")
        .unwrap();
    for (props, valid) in [
        (
            json!({ "title": "=frame", "subtitle": "==x", "accent": [255, 0, 0], "index": 2 }),
            true,
        ),
        (json!({ "accent": "#ff0000", "index": "=frame" }), true),
        (json!({ "index": true }), false),
        (json!({ "index": {} }), false),
        (json!({ "title": null }), false),
        (json!([1]), false),
    ] {
        let mut composition = demo.clone();
        composition["nodes"][clip]["params"]["props"] = props.clone();
        check(&props.to_string(), composition, valid);
    }
}

#[test]
fn dash_pattern_schema_matches_engine_parsing() {
    let validator = schema_validator();
    for (dash, valid) in [
        (json!([]), true),
        (json!([12, 6]), true),
        (json!([0, 4.5, "=frame"]), true),
        (json!(vec![1; 16]), true),
        (json!(vec![1; 17]), false),
        (json!([4, -1]), false),
        (json!([1e37, 1]), true),
        (json!([1e38, 1]), false),
        (json!(["x"]), false),
        (json!("=frame"), false),
        (json!(4), false),
    ] {
        let composition = composition_with_node(&node_schema("stroke_2d"), json!({ "dash": dash }));
        assert_eq!(validator.is_valid(&composition), valid, "{dash} schema");
        assert_eq!(
            lumen_engine::json::parse_value(&composition).is_ok(),
            valid,
            "{dash} engine"
        );
    }
}

#[test]
fn palette_schema_matches_engine_parsing() {
    let validator = schema_validator();
    for (colors, valid) in [
        (json!([[0, 0, 0], [255, 255, 255, 128]]), true),
        (json!(["#102030", [1, 2, 3]]), true),
        (json!(vec![[1, 2, 3]; 16]), true),
        (json!(vec![[1, 2, 3]; 17]), false),
        (json!([[1, 2, 3]]), false),
        (json!([]), false),
        (json!([[1, 2, 3], [1, 2, 300]]), false),
        (json!([[1, 2, 3], "red"]), false),
        (json!([[1, 2, 3], "=frame"]), false),
        (json!("=frame"), false),
    ] {
        let composition = composition_with_node(
            &node_schema("posterize"),
            json!({ "mode": "palette", "colors": colors }),
        );
        assert_eq!(validator.is_valid(&composition), valid, "{colors} schema");
        assert_eq!(
            lumen_engine::json::parse_value(&composition).is_ok(),
            valid,
            "{colors} engine"
        );
    }
}

#[test]
fn color_curves_schema_matches_engine_parsing() {
    let validator = schema_validator();
    let points = |count: usize| -> Vec<Value> {
        (0..count).map(|i| json!([i as f64 / 16.0, 0.5])).collect()
    };
    // JSON Schema can't say that `x` increases, so the schema accepts what the engine refuses.
    let unordered = json!({ "master": [[0.6, 0], [0.4, 1]] });
    for (curves, valid, schema_valid) in [
        (json!({}), true, true),
        (json!({ "master": [] }), true, true),
        (
            json!({ "master": [[0, 0], [0.5, 0.75], [1, 1]], "blue": [[0, 0.2]] }),
            true,
            true,
        ),
        (json!({ "red": [[0, "=frame"], ["=0.5", 1]] }), true, true),
        (json!({ "green": points(16) }), true, true),
        (json!({ "green": points(17) }), false, false),
        (unordered, false, true),
        (json!({ "master": [[0, 0], [1.2, 1]] }), false, false),
        (json!({ "master": [[0, -0.1]] }), false, false),
        (json!({ "master": [[0]] }), false, false),
        (json!({ "alpha": [[0, 0]] }), false, false),
        (json!({ "master": "=frame" }), false, false),
        (json!("=frame"), false, false),
    ] {
        let composition =
            composition_with_node(&node_schema("color_correct"), json!({ "curves": curves }));
        assert_eq!(
            validator.is_valid(&composition),
            schema_valid,
            "{curves} schema"
        );
        assert_eq!(
            lumen_engine::json::parse_value(&composition).is_ok(),
            valid,
            "{curves} engine"
        );
    }
}

/// A row of the document table: sets `path` (a JSON pointer) in the base document to `value`, or
/// removes it when `value` is null, and expects the schema and the engine to both give `valid`.
type Row = (&'static str, &'static str, Value, bool);

fn set_pointer(document: &mut Value, pointer: &str, value: Value) {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let parent = document.pointer_mut(parent).unwrap();
    match (parent, value.is_null()) {
        (Value::Object(object), false) => {
            object.insert(key.to_string(), value);
        }
        (Value::Object(object), true) => {
            object.remove(key);
        }
        (array, _) => array[key.parse::<usize>().unwrap()] = value,
    }
}

fn assert_rows_match(validator: &jsonschema::Validator, base: &Value, rows: &[Row]) {
    for (name, pointer, value, valid) in rows {
        let mut document = base.clone();
        set_pointer(&mut document, pointer, value.clone());
        assert_eq!(
            validator.is_valid(&document),
            *valid,
            "{name}: schema, {pointer} = {value}"
        );
        assert_eq!(
            lumen_engine::json::parse_value(&document).is_ok(),
            *valid,
            "{name}: engine, {pointer} = {value}"
        );
    }
}

/// The schema and the engine agree on the document's envelope: root keys, `timeline`,
/// `render_settings`, `audio`, `connections`, node ids and templates.
#[test]
fn document_envelope_matches_engine_parsing() {
    let validator = schema_validator();
    let mut base = composition_with_node(&node_schema("exposure"), json!({}));
    base["audio"] = json!({
        "tracks": [{ "id": "main" }],
        "clips": [{
            "id": "a", "source": "voice", "track_id": "main", "start_seconds": 0, "duration_seconds": 0.1
        }]
    });
    base["assets"] = json!({ "voice": "audio" });
    let own = lumen_engine::SCHEMA_VERSION;
    let rows: Vec<Row> = vec![
        ("unknown root key", "/editor", json!(1), true),
        ("video asset", "/assets/voice", json!("video"), true),
        ("unknown asset kind", "/assets/voice", json!("text"), false),
        ("non-object assets", "/assets", json!(1), false),
        ("$schema", "/$schema", json!("lumen.json"), true),
        ("non-string $schema", "/$schema", json!(1), false),
        (
            "metadata",
            "/metadata",
            json!({ "name": "Card", "author": 1 }),
            true,
        ),
        ("non-object metadata", "/metadata", json!(1), false),
        (
            "non-string metadata name",
            "/metadata",
            json!({ "name": 1 }),
            false,
        ),
        ("own version", "/lumenSchemaVersion", json!(own), true),
        (
            "own version with a patch",
            "/lumenSchemaVersion",
            json!(format!("{own}.3")),
            true,
        ),
        (
            "non-numeric patch",
            "/lumenSchemaVersion",
            json!(format!("{own}.x")),
            false,
        ),
        (
            "prefixed version",
            "/lumenSchemaVersion",
            json!(format!("v{own}")),
            false,
        ),
        (
            "older version",
            "/lumenSchemaVersion",
            json!("0.1.0"),
            false,
        ),
        ("numeric version", "/lumenSchemaVersion", json!(1), false),
        (
            "newer version",
            "/lumenSchemaVersion",
            json!("99.0.0"),
            false,
        ),
        // Retired, so like any unknown root key it can hold anything.
        (
            "retired schemaVersion",
            "/schemaVersion",
            json!("0.1.0"),
            true,
        ),
        (
            "retired schemaVersion, newer",
            "/schemaVersion",
            json!("99.0.0"),
            true,
        ),
        (
            "retired schemaVersion, number",
            "/schemaVersion",
            json!(1),
            true,
        ),
        (
            "timeline without fps",
            "/timeline",
            json!({ "duration_frames": 10 }),
            true,
        ),
        (
            "whole-float duration",
            "/timeline",
            json!({ "fps": 24, "duration_frames": 10.0 }),
            true,
        ),
        (
            "zero fps",
            "/timeline",
            json!({ "fps": 0, "duration_frames": 10 }),
            false,
        ),
        (
            "negative fps",
            "/timeline",
            json!({ "fps": -30, "duration_frames": 10 }),
            false,
        ),
        (
            "zero duration",
            "/timeline",
            json!({ "fps": 30, "duration_frames": 0 }),
            false,
        ),
        (
            "duration past u32",
            "/timeline",
            json!({ "fps": 30, "duration_frames": 4294967296u64 }),
            false,
        ),
        (
            "unknown timeline key",
            "/timeline",
            json!({ "fpss": 30, "duration_frames": 10 }),
            false,
        ),
        (
            "durationSeconds is not a timeline key",
            "/timeline",
            json!({ "durationSeconds": 2, "duration_frames": 10 }),
            false,
        ),
        (
            "unknown render setting",
            "/render_settings/scale",
            json!(2),
            false,
        ),
        (
            "codec is not a render setting",
            "/render_settings/codec",
            json!("hevc"),
            false,
        ),
        (
            "quality is not a render setting",
            "/render_settings/quality",
            json!("high"),
            false,
        ),
        (
            "bit_depth is not a render setting",
            "/render_settings/bit_depth",
            json!(10),
            false,
        ),
        (
            "alpha is not a render setting",
            "/render_settings/alpha",
            json!(true),
            false,
        ),
        ("negative node id", "/nodes/0/id", json!(-1), false),
        (
            "negative connection source",
            "/connections/0/from_node",
            json!(-1),
            false,
        ),
        (
            "negative connection target",
            "/connections/0/to_node",
            json!(-1),
            false,
        ),
        (
            "audio clip without a time",
            "/audio/clips/0",
            json!({ "id": "a", "source": "voice", "track_id": "main" }),
            false,
        ),
        (
            "unknown clip key",
            "/audio/clips/0/color",
            json!("#fff"),
            false,
        ),
        (
            "volume is not a clip key",
            "/audio/clips/0/volume",
            json!(1),
            false,
        ),
        ("clip gain", "/audio/clips/0/gain", json!(0.5), true),
        ("clip name", "/audio/clips/0/name", json!("take"), true),
        (
            "no start_seconds",
            "/audio/clips/0/start_seconds",
            Value::Null,
            false,
        ),
        (
            "no duration_seconds",
            "/audio/clips/0/duration_seconds",
            Value::Null,
            false,
        ),
        (
            "fractional seconds",
            "/audio/clips/0/range_start_seconds",
            json!(1.5),
            true,
        ),
        (
            "negative seconds",
            "/audio/clips/0/start_seconds",
            json!(-1),
            false,
        ),
        ("media clip speed", "/audio/clips/0/speed", json!(2), true),
        (
            "media clip held",
            "/audio/clips/0/on_end",
            json!("hold"),
            false,
        ),
        (
            "media clip with a composition",
            "/audio/clips/0/composition",
            json!("card"),
            false,
        ),
        (
            "media clip with a frame",
            "/audio/clips/0/start_frame",
            json!(3),
            false,
        ),
        (
            "whole-number float node id",
            "/nodes/0/id",
            json!(100.0),
            true,
        ),
        (
            "whole-number float connection source",
            "/connections/0/from_node",
            json!(100.0),
            true,
        ),
    ];
    assert_rows_match(&validator, &base, &rows);

    let demo: Value = serde_json::from_str(include_str!("../../cli/demo/clips.json")).unwrap();
    assert!(validator.is_valid(&demo), "clips demo should validate");
    let placing = |extra: Value| {
        let mut clip = json!({ "id": "p", "composition": "title_card", "track_id": "m" });
        clip.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({ "tracks": [{ "id": "m" }], "clips": [clip] })
    };
    lumen_engine::json::parse_value(&demo).unwrap();
    let rows: Vec<Row> = vec![
        (
            "template props as is",
            "/compositions/title_card/props",
            demo["compositions"]["title_card"]["props"].clone(),
            true,
        ),
        (
            "prop default of the wrong type",
            "/compositions/title_card/props",
            json!({ "n": { "type": "number", "default": "x" } }),
            false,
        ),
        (
            "unknown prop type",
            "/compositions/title_card/props",
            json!({ "n": { "type": "matrix" } }),
            false,
        ),
        (
            "functions in a template",
            "/compositions/title_card/functions",
            json!({}),
            false,
        ),
        (
            "template render settings",
            "/compositions/title_card/render_settings",
            json!({ "width": 16, "height": 16 }),
            true,
        ),
        (
            "unknown template render setting",
            "/compositions/title_card/render_settings",
            json!({ "width": 16, "height": 16, "scale": 2 }),
            false,
        ),
        (
            "codec is not a template render setting",
            "/compositions/title_card/render_settings",
            json!({ "width": 16, "height": 16, "codec": "hevc" }),
            false,
        ),
        (
            "audio placing a template",
            "/audio",
            placing(json!({ "start_frame": 10, "props": { "subtitle": "a" }, "on_end": "hold" })),
            true,
        ),
        (
            "an expression placing a template",
            "/audio",
            placing(json!({ "range_end_frame": "=fps * 2", "on_end": "loop" })),
            true,
        ),
        (
            "an unknown key placing a template",
            "/audio",
            placing(json!({ "subtitle_card": 1 })),
            false,
        ),
        (
            "a template placed faster",
            "/audio",
            placing(json!({ "speed": 2 })),
            false,
        ),
        (
            "a template placed ping-pong",
            "/audio",
            placing(json!({ "on_end": "ping_pong" })),
            false,
        ),
        (
            "a template placed in seconds",
            "/audio",
            placing(json!({ "start_seconds": 1 })),
            false,
        ),
    ];
    assert_rows_match(&validator, &demo, &rows);
}

/// Each row is a composition, whether the schema accepts it and whether the engine parses it.
#[test]
fn expression_placement_matches_engine_parsing() {
    let validator = schema_validator();
    let node = |kind: &str, params: Value| composition_with_node(&node_schema(kind), params);
    let with_function = |signature: &str| {
        let mut value = node("shape_2d", json!({ "position": "=vec2(0, 0)" }));
        value["functions"] = json!({ signature: "vec2(0, 0)" });
        value
    };
    let gradient_with_expression_stop = json!({
        "type": "linear",
        "stops": [{ "offset": 0, "color": "=rgb(frame, 0, 0)" }]
    });
    let rows = [
        (
            "expression missing its `=`",
            node("exposure", json!({ "exposure": "frame" })),
            false,
            false,
        ),
        (
            "expression inside an array",
            node("text", json!({ "position": ["=frame", 0] })),
            false,
            false,
        ),
        (
            "expression for a literal-only enum",
            node("shape_2d", json!({ "geometry_kind": "='ellipse'" })),
            false,
            false,
        ),
        (
            "expression as a paint",
            node("fill_2d", json!({ "paint": "=#ff0000" })),
            true,
            true,
        ),
        (
            "expression in a gradient stop",
            node("text", json!({ "color": gradient_with_expression_stop })),
            true,
            true,
        ),
        (
            "function signature",
            with_function("rise(start)"),
            true,
            true,
        ),
        (
            "function signature with spaces",
            with_function("pop( )"),
            true,
            true,
        ),
        (
            "function signature without `)`",
            with_function("rise(start"),
            false,
            false,
        ),
    ];
    for (label, composition, schema_accepts, engine_accepts) in rows {
        assert_eq!(
            validator.is_valid(&composition),
            schema_accepts,
            "{label} schema"
        );
        assert_eq!(
            lumen_engine::json::parse_value(&composition).is_ok(),
            engine_accepts,
            "{label} engine"
        );
    }
}

/// Each row is a node param set to a value outside its editor slider range, whether the schema
/// accepts it and whether the engine parses it. The engine clamps or floors these when it
/// renders, so the schema must not reject them.
#[test]
fn editor_hint_ranges_are_not_enforced() {
    let schema = schema();
    let opacity = &schema["properties"]["nodes"]["items"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["properties"]["type"]["const"] == "opacity")
        .unwrap()["properties"]["params"]["properties"]["opacity"];
    assert_eq!(
        opacity["x-lumen-constraints"],
        json!({ "min": 0.0, "max": 1.0, "step": 0.01 })
    );
    assert!(opacity["anyOf"][0].get("minimum").is_none());

    let validator = jsonschema::validator_for(&schema).unwrap();
    let rows = [
        ("opacity above 1", "opacity", json!({ "opacity": 2 }), true),
        ("opacity below 0", "opacity", json!({ "opacity": -1 }), true),
        ("crop width below 0", "crop", json!({ "width": -5 }), true),
        ("resize width of 0", "resize", json!({ "width": 0 }), true),
        ("levels gamma of 0", "levels", json!({ "gamma": 0 }), true),
        (
            "text font size below 1",
            "text",
            json!({ "font_size": 0.5 }),
            true,
        ),
        (
            "text motion blur above 360",
            "text",
            json!({ "motion_blur": 720 }),
            true,
        ),
        (
            "switch layer below 0",
            "switch",
            json!({ "selected_layer": -1 }),
            true,
        ),
    ];
    for (label, kind, params, engine_accepts) in rows {
        let composition = composition_with_node(&node_schema(kind), params);
        assert!(validator.is_valid(&composition), "{label} schema");
        assert_eq!(
            lumen_engine::json::parse_value(&composition).is_ok(),
            engine_accepts,
            "{label} engine"
        );
    }
}

/// Each row is a node type, a param, its lowest or highest literal and a literal past it the
/// engine refuses.
#[test]
fn enforced_ranges_match_engine_parsing() {
    let validator = schema_validator();
    let rows = [
        ("background", "width", json!(0), json!(-1)),
        ("background", "height", json!(0), json!(-1)),
        ("clip", "duration_frames", json!(-1), json!(-2)),
        ("text", "font_size", json!(0), json!(-1)),
        ("text", "font_weight", json!(1), json!(0)),
        ("text", "max_width", json!(0), json!(-1)),
        ("text", "line_height", json!(0), json!(-1)),
        ("text_2d", "font_weight", json!(1), json!(0)),
        ("text", "font_size", json!(1000000), json!(1000001)),
        ("text", "letter_spacing", json!(-1000000), json!(-1000001)),
        ("text_2d", "max_width", json!(1000000), json!(1000001)),
        ("text_3d", "depth", json!(1000000), json!(1000001)),
        ("extrude_3d", "bevel_size", json!(1000000), json!(1000001)),
        ("render_3d", "supersample", json!(1), json!(0)),
    ];
    for (kind, param, limit, past) in rows {
        let composition =
            |value: &Value| composition_with_node(&node_schema(kind), json!({ param: value }));
        assert!(
            validator.is_valid(&composition(&limit)),
            "{kind}.{param} {limit} schema"
        );
        assert!(
            !validator.is_valid(&composition(&past)),
            "{kind}.{param} {past} schema"
        );
        assert!(
            lumen_engine::json::parse_value(&composition(&past)).is_err(),
            "{kind}.{param} {past} engine"
        );
    }
}

/// Each row is a node param literal, and whether the schema and the engine both accept it.
#[test]
fn literal_params_match_engine_parsing() {
    let validator = schema_validator();
    let rows = [
        (
            "integer for a boolean",
            "background",
            json!({ "paint_supersample": 1 }),
            false,
        ),
        (
            "u32 above its range",
            "fractal_noise",
            json!({ "octaves": 4294967296_u64 }),
            false,
        ),
        (
            "u32 at its maximum",
            "fractal_noise",
            json!({ "octaves": 4294967295_u32 }),
            true,
        ),
        (
            "i64 below its range",
            "fractal_noise",
            json!({ "seed": -1e19 }),
            false,
        ),
        (
            "whole-number float colour",
            "background",
            json!({ "paint": [255.0, 0, 0] }),
            true,
        ),
        (
            "particles above 100000",
            "particles_3d",
            json!({ "count": 100001 }),
            false,
        ),
        (
            "motion blur samples above 64",
            "motion_blur",
            json!({ "samples": 65 }),
            false,
        ),
        (
            "motion blur shutter above 360",
            "motion_blur",
            json!({ "shutter": 361 }),
            false,
        ),
        (
            "aperture blades of 2",
            "lens_blur",
            json!({ "aperture_blades": 2 }),
            false,
        ),
        (
            "aperture blades of 0",
            "camera_3d",
            json!({ "aperture_blades": 0 }),
            true,
        ),
        (
            "aperture blades above 16",
            "camera_3d",
            json!({ "aperture_blades": 17 }),
            false,
        ),
        (
            "clip duration between -1 and 0",
            "clip",
            json!({ "duration_frames": -0.5 }),
            false,
        ),
        (
            "clip on_end that isn't a value",
            "clip",
            json!({ "on_end": "bounce" }),
            false,
        ),
        (
            "clip ping_pong over a range",
            "clip",
            json!({ "on_end": "ping_pong", "range_end_frame": 10 }),
            true,
        ),
        (
            "matte listed twice",
            "render_3d",
            json!({ "mattes": ["a", "a"] }),
            false,
        ),
        (
            "copies beside a param they replace",
            "instance_2d",
            json!({ "copies": [{ "position": [0, 0] }], "count": 2 }),
            false,
        ),
        (
            "no copies beside a param they replace",
            "instance_3d",
            json!({ "copies": [], "count": 2 }),
            true,
        ),
    ];
    for (label, kind, params, valid) in rows {
        let composition = composition_with_node(&node_schema(kind), params);
        assert_eq!(validator.is_valid(&composition), valid, "{label} schema");
        assert_eq!(
            lumen_engine::json::parse_value(&composition).is_ok(),
            valid,
            "{label} engine"
        );
    }
}

/// Each param a node declares with `#[media(...)]` carries `x-lumen-media` in the schema, and no
/// other param does, apart from the source of an audio clip.
#[test]
fn media_params_carry_the_kinds_they_accept() {
    let schema = schema();
    let mut declared = Vec::new();
    for node in schema["properties"]["nodes"]["items"]["oneOf"]
        .as_array()
        .unwrap()
    {
        let kind = node["properties"]["type"]["const"].as_str().unwrap();
        for (id, param) in node["properties"]["params"]["properties"]
            .as_object()
            .unwrap()
        {
            if let Some(media) = param.get("x-lumen-media") {
                declared.push((kind, id.as_str(), media.clone()));
            }
        }
    }
    assert_eq!(
        declared,
        [
            ("color_grade", "lut_source", json!({ "kinds": ["lut"] })),
            ("media_in", "source", json!({ "kinds": ["image", "video"] })),
            ("model_3d", "source", json!({ "kinds": ["model"] })),
            (
                "render_3d",
                "environment_map",
                json!({ "kinds": ["environment"] })
            ),
        ]
    );
    assert_eq!(
        schema["$defs"]["mediaAudioClip"]["properties"]["source"]["x-lumen-media"],
        json!({ "kinds": ["audio"] })
    );

    for kind in ["color_grade", "media_in", "model_3d", "render_3d"] {
        let media: Vec<_> = node_schema(kind)
            .properties
            .iter()
            .filter_map(|property| property.media)
            .collect();
        assert_eq!(media.len(), 1, "{kind}");
    }
}
