//! The `media_*` builtins: which assets a document reads the metadata of, how the reads evaluate,
//! and what is wrong with them.

use std::{cell::RefCell, collections::BTreeMap};

use serde_json::{Value, json};

use super::{Dependencies, check_before_media, dependencies, parse_value_with_metadata};
use crate::{
    composition::Composition,
    error::MediaError,
    expr::ExpressionContext,
    media::{AssetKind, MediaMetadata},
    node::{NodeId, PropertyEval},
};

/// A root showing `layers`, each a node of the root with its own id, merged over each other, with
/// `extra` set on the document.
fn document(layers: Value, extra: Value) -> Value {
    let layers = layers.as_array().unwrap();
    let mut nodes = layers.clone();
    nodes.extend([
        json!({ "id": 100, "type": "multimerge" }),
        json!({ "id": 101, "type": "media_output" }),
    ]);
    let mut connections: Vec<Value> = (layers.iter())
        .map(|layer| json!({ "from_node": layer["id"], "to_node": 100, "to_port": "layers" }))
        .collect();
    connections.push(json!({ "from_node": 100, "to_node": 101, "to_port": "source" }));
    let mut document = json!({
        "timeline": { "fps": 30, "duration_frames": 30 },
        "render_settings": { "width": 8, "height": 8 },
        "assets": {
            "intro": "video", "film": "video", "logo": "image", "song": "audio",
            "Display": "font"
        },
        "nodes": nodes,
        "connections": connections,
    });
    for (key, value) in extra.as_object().unwrap() {
        document[key] = value.clone();
    }
    document
}

/// A template `card` that shows the video its asset prop `film` holds, from 0 to its `len` prop,
/// with `nodes` merged under it.
fn card(nodes: Value) -> Value {
    let mut layers = vec![json!({ "id": 1, "type": "media_in", "params": {
        "source": "=prop('film')", "range_end_frame": "=prop('len')"
    } })];
    layers.extend(nodes.as_array().unwrap().iter().cloned());
    let mut connections: Vec<Value> = (layers.iter())
        .map(|layer| json!({ "from_node": layer["id"], "to_node": 100, "to_port": "layers" }))
        .collect();
    connections.push(json!({ "from_node": 100, "to_node": 101, "to_port": "source" }));
    layers.extend([
        json!({ "id": 100, "type": "multimerge" }),
        json!({ "id": 101, "type": "media_output" }),
    ]);
    json!({
        "props": {
            "film": { "type": "asset", "kind": "video" },
            "len": { "type": "number", "default": 1 }
        },
        "nodes": layers,
        "connections": connections
    })
}

fn metadata(name: &str) -> MediaMetadata {
    match name {
        "intro" => MediaMetadata::video(1920, 1080, 300, 30.0),
        "film" => MediaMetadata::video(640, 360, 90, 30.0),
        "logo" => MediaMetadata::image(200, 100),
        "song" => MediaMetadata {
            duration_seconds: Some(4.2005),
            ..MediaMetadata::default()
        },
        _ => MediaMetadata::default(),
    }
}

/// The composition, or its diagnostics as `code path: message`.
type Parsed = Result<Composition, Vec<String>>;

/// `root` parsed with the metadata above, and the assets it was asked for, in order.
fn parse(root: &Value) -> (Parsed, Vec<(String, AssetKind)>) {
    let asked = RefCell::new(Vec::new());
    let parsed = parse_value_with_metadata(root, &mut |name, kind| {
        asked.borrow_mut().push((name.to_string(), kind));
        Ok(metadata(name))
    });
    (parsed.map_err(lines), asked.into_inner())
}

/// `root` prepared, then loaded as [`parse`] loads it.
fn prepare_and_load(root: &Value) -> (Parsed, Vec<(String, AssetKind)>) {
    let (_, prepared) = Dependencies::with_composition(root.clone()).unwrap();
    let mut asked = Vec::new();
    let loaded = prepared.load(&mut |name, kind| {
        asked.push((name.to_string(), kind));
        Ok(metadata(name))
    });
    (loaded.map_err(lines), asked)
}

fn lines(error: super::ParseError) -> Vec<String> {
    (error.diagnostics().iter())
        .map(|d| format!("{} {}: {}", d.code, d.path, d.message))
        .collect()
}

/// Param `param` of root node `node` at frame 0.
fn param(composition: &Composition, node: u64, param: &str) -> Value {
    let ctx = ExpressionContext {
        fps: composition.timeline().fps(),
        graph: Some(composition.graph()),
        metadata: composition.metadata(),
        ..ExpressionContext::default()
    };
    composition.graph().nodes[&NodeId::new(node)]
        .evaluate_property(param, &ctx)
        .unwrap()
        .unwrap()
}

#[test]
fn the_metadata_read_is_found_however_the_call_is_written_and_only_it_is_read() {
    let root = document(
        json!([
            { "id": 1, "type": "background", "params": {
                "paint": "=rgb(mw(('logo')) - 190, 0, 0)"
            } },
            { "id": 2, "type": "clip", "params": {
                "composition": "card",
                "props": { "film": "film", "len": "=media_frames('intro') - 270" }
            } }
        ]),
        json!({
            "timeline": { "fps": 30, "duration_frames": "=frames_of(('intro')) + 1" },
            "functions": {
                "frames_of(name)": "ceil(media_duration(name) * fps)",
                "width_of(name)": "media_width(name)",
                "mw(name)": "width_of(name)"
            },
            "compositions": { "card": card(json!([
                { "id": 2, "type": "background", "params": {
                    "paint": "=rgb(media_height(prop('film')) / 360, 0, 0)"
                } }
            ])) },
            "audio": {
                "tracks": [{ "id": "music" }],
                "clips": [{
                    "id": "song", "source": "song", "track_id": "music", "start_seconds": 0,
                    "duration_seconds": "=media_duration('song')"
                }]
            }
        }),
    );
    let expected = [
        ("film", AssetKind::Video),
        ("intro", AssetKind::Video),
        ("logo", AssetKind::Image),
        ("song", AssetKind::Audio),
    ]
    .map(|(name, kind)| (name.to_string(), kind));
    let dependencies = dependencies(&root).unwrap();
    assert_eq!(dependencies.metadata, BTreeMap::from(expected.clone()));
    let (composition, asked) = parse(&root);
    assert_eq!(asked, expected);
    let (prepared, prepared_asked) = prepare_and_load(&root);
    assert_eq!(prepared_asked, expected);
    let composition = composition.unwrap();
    let prepared = prepared.unwrap();
    assert_eq!(prepared.fingerprint(), composition.fingerprint());
    assert_eq!(dependencies.inventory, composition.media_dependencies());
    assert_eq!(composition.timeline().duration_frames, 301);
    for composition in [&composition, &prepared] {
        let crate::audio::AudioContent::Media(song) =
            &composition.audio().unwrap().clips[0].content
        else {
            panic!("a clip of media");
        };
        assert_eq!(song.duration_seconds, 4.2005);
    }
    assert_eq!(param(&composition, 1, "paint"), json!([10, 0, 0, 255]));
}

#[test]
fn dependencies_give_the_loaded_composition_when_it_reads_no_metadata() {
    let root = document(
        json!([{ "id": 1, "type": "media_in", "params": { "source": "film" } }]),
        json!({}),
    );
    let (prepared, asked) = prepare_and_load(&root);
    let (prepared, loaded) = (prepared.unwrap(), parse(&root).0.unwrap());
    assert!(asked.is_empty());
    assert_eq!(prepared.fingerprint(), loaded.fingerprint());
    assert!(prepared.metadata().is_some());
}

#[test]
fn a_prepared_composition_fails_where_its_metadata_makes_a_direct_load_fail() {
    let root = document(
        json!([
            { "id": 1, "type": "background", "params": {
                "paint": "=rgb(255 / (media_width('logo') - 200), 0, 0)"
            } },
            { "id": 2, "type": "clip", "params": {
                "composition": "card",
                "props": { "film": "film", "len": "=1 / (media_frames('film') - 90)" }
            } }
        ]),
        json!({
            "compositions": { "card": card(json!([])) },
            "audio": {
                "tracks": [{ "id": "t" }],
                "clips": [{
                    "id": "s", "source": "song", "track_id": "t", "start_seconds": 0,
                    "duration_seconds": "=media_duration('song') / 1e9"
                }]
            }
        }),
    );
    let direct = parse(&root).0.unwrap_err();
    assert!(
        matches!(direct.as_slice(), [paint, len, song]
            if paint.contains("/nodes/0/params/paint") && len.contains("/props/len")
                && song.contains("one sample")),
        "{direct:?}"
    );
    assert_eq!(prepare_and_load(&root).0.unwrap_err(), direct);
}

#[test]
fn an_audio_clip_placing_a_composition_reads_metadata_in_its_frames_and_props() {
    let mut sting = card(json!([]));
    sting["audio"] = json!({
        "tracks": [{ "id": "t" }],
        "clips": [{
            "id": "s", "source": "=prop('film')", "track_id": "t",
            "start_seconds": 0, "duration_seconds": 0.1, "gain": "=prop('len') / 90"
        }]
    });
    let root = document(
        json!([]),
        json!({
            "compositions": { "sting": sting },
            "audio": {
                "tracks": [{ "id": "t" }],
                "clips": [{
                    "id": "p", "composition": "sting", "track_id": "t",
                    "range_end_frame": "=media_frames('intro') - 290", "on_end": "loop",
                    "props": { "film": "film", "len": "=media_frames('film')" }
                }]
            }
        }),
    );
    let expected = [("film", AssetKind::Video), ("intro", AssetKind::Video)]
        .map(|(name, kind)| (name.to_string(), kind));
    assert_eq!(
        dependencies(&root).unwrap().metadata,
        BTreeMap::from(expected.clone())
    );
    let composition = parse(&root).0.unwrap();
    // The ten frames of `intro`'s 300 less 290 loop every 16,000 samples.
    let starts: Vec<_> = crate::audio::plan(&composition, None, 0, 48_000)
        .unwrap()
        .segments
        .iter()
        .map(|segment| segment.start)
        .collect();
    assert_eq!(starts, [0, 16_000, 32_000]);
}

#[test]
fn a_metadata_read_names_a_declared_asset_with_the_value_read() {
    let paint =
        |paint: &str| json!([{ "id": 1, "type": "background", "params": { "paint": paint } }]);
    let template_paint = |paint: &str| {
        json!({ "compositions": { "card": card(json!([
            { "id": 2, "type": "background", "params": { "paint": paint } }
        ])) } })
    };
    let placed = json!([{ "id": 1, "type": "clip", "params": {
        "composition": "card", "props": { "film": "film" }
    } }]);
    let cases = [
        (
            paint("=rgb(media_width('missing'), 0, 0)"),
            json!({}),
            "asset.undeclared /nodes/0/params/paint: node 1 `paint`: `media_width('missing')` \
             reads `missing`, which is not a declared asset: declare it in `assets`",
        ),
        (
            placed.clone(),
            template_paint("=rgb(media_width('missing'), 0, 0)"),
            "asset.undeclared /compositions/card/nodes/1/params/paint: composition `card`: node \
             2 `paint`: `media_width('missing')` reads `missing`, which is not a declared asset: \
             declare it in `assets`",
        ),
        (
            paint("=rgb(media_frames('logo'), 0, 0)"),
            json!({}),
            "asset.wrong_kind /nodes/0/params/paint: node 1 `paint`: `media_frames('logo')` reads \
             `logo`, which is declared as an image and has no such value",
        ),
        (
            placed,
            template_paint("=rgb(media_width(prop('len')), 0, 0)"),
            "node.invalid_param /compositions/card/nodes/1/params/paint: composition `card`: \
             node 2: `paint`: `media_width` reads `prop('len')`, which is not an asset prop; it \
             takes the name of a declared asset, such as `media_width('intro')`, or an asset \
             prop, such as `media_width(prop('film'))`",
        ),
    ];
    for (layers, extra, expected) in cases {
        let (parsed, asked) = parse(&document(layers, extra));
        assert_eq!(parsed.map(drop), Err(vec![expected.to_string()]));
        assert!(asked.is_empty(), "{asked:?}");
    }

    let root = document(paint("=rgb(media_width('logo'), 0, 0)"), json!({}));
    let error = parse_value_with_metadata(&root, &mut |name, _| {
        Err(MediaError::source_not_found(name, "it is not there"))
    })
    .unwrap_err();
    let found: Vec<_> = (error.diagnostics().iter())
        .map(|d| (d.code, d.path.as_str(), d.message.as_str()))
        .collect();
    assert_eq!(
        found,
        [(
            "media.not_found",
            "/nodes/0/params/paint",
            "image `logo` (node 1 `paint`) not found: it is not there"
        )]
    );
}

#[test]
fn a_value_the_asset_does_not_have_fails_the_load_where_it_is_read() {
    let mut root = document(
        json!([{ "id": 1, "type": "background", "params": {
            "paint": "=rgb(media_duration('song') + frame, 0, 0)"
        } }]),
        json!({}),
    );
    root["audio"] = json!({
        "tracks": [{ "id": "music" }],
        "clips": [{
            "id": "song", "source": "song", "track_id": "music", "start_seconds": 0,
            "duration_seconds": 1
        }]
    });
    let error =
        parse_value_with_metadata(&root, &mut |_, _| Ok(MediaMetadata::default())).unwrap_err();
    let found: Vec<_> = (error.diagnostics().iter())
        .map(|d| (d.code, d.path.as_str(), d.message.as_str()))
        .collect();
    assert_eq!(
        found,
        [(
            "media.decode",
            "/nodes/0/params/paint",
            "audio `song` (node 1 `paint`) failed to decode: its metadata has no duration"
        )]
    );
}

#[test]
fn a_font_measured_anywhere_in_an_expression_is_read() {
    let text = json!([
        { "id": 1, "type": "text", "params": { "content": [{
            "text": "a", "color": "=rgb(text_width('A', 16, 0, 'Display'), 0, 0)"
        }] } },
        { "id": 2, "type": "text", "params": {
            "content": "b",
            "font_size": "=text_width('B', 16, 0, 'Display') + media_width('logo') / 10"
        } }
    ]);
    let root = document(text, json!({}));
    let codes: Vec<_> = (check_before_media(&root.to_string(), Some(&|_| false)).into_iter())
        .map(|d| (d.code, d.path))
        .collect();
    assert_eq!(
        codes,
        [
            ("media.not_found", "/nodes/0/params".to_string()),
            ("media.not_found", "/nodes/1/params/font_size".to_string()),
            ("asset.unused", "/assets/film".to_string()),
            ("asset.unused", "/assets/intro".to_string()),
            ("asset.unused", "/assets/song".to_string()),
        ]
    );
    let dependencies = dependencies(&root).unwrap();
    let display = (dependencies.inventory.fonts.iter())
        .find(|font| font.family == "Display")
        .unwrap();
    let uses: Vec<_> = display.uses.iter().map(ToString::to_string).collect();
    assert_eq!(uses, ["node 1", "node 2 `font_size`"]);
    assert_eq!(
        dependencies.metadata,
        BTreeMap::from([("logo".to_string(), AssetKind::Image)])
    );
}

#[test]
fn a_check_without_media_evaluates_no_metadata() {
    let root = document(
        json!([{ "id": 1, "type": "background", "params": {
            "paint": "=rgb(255 / media_frames('intro'), 0, 0)"
        } }]),
        json!({ "timeline": { "fps": 30, "duration_frames": "=media_frames('intro') * 0" } }),
    );
    let codes: Vec<_> = (check_before_media(&root.to_string(), None).into_iter())
        .map(|d| d.code)
        .collect();
    assert_eq!(
        codes,
        [
            "asset.unused",
            "asset.unused",
            "asset.unused",
            "asset.unused"
        ]
    );
    let (parsed, _) = parse(&root);
    let errors = parsed.map(drop).unwrap_err();
    assert!(
        errors.len() == 1 && errors[0].contains("gives 0; it must be from 1"),
        "{errors:?}"
    );
}

#[test]
fn browser_fonts_come_from_declarations_while_host_fonts_must_resolve() {
    let root = document(
        json!([
            { "id": 1, "type": "text", "params": { "content": "a", "font_family": "Display" } },
            { "id": 2, "type": "text", "params": { "content": "b", "font_family": "System" } },
            { "id": 3, "type": "text", "params": { "content": "c", "font_family": "Roboto" } }
        ]),
        json!({ "assets": { "Display": "font", "spare/~": "image" } }),
    );
    let json = format!("\u{feff}{root}");
    let browser = super::check_with_declared_fonts(&json);
    let composition = super::parse_value(&root).unwrap();
    let host = super::check_composition(
        &composition,
        &root,
        Some(&|family| family == "System"),
        None,
    );
    let paths = |diagnostics: Vec<crate::diagnostic::Diagnostic>| {
        diagnostics
            .into_iter()
            .map(|d| (d.code, d.path))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        paths(browser),
        [
            ("font.fallback", "/nodes/1/params/font_family".to_string()),
            ("asset.unused", "/assets/spare~1~0".to_string()),
        ]
    );
    assert_eq!(
        paths(host),
        [
            ("media.not_found", "/nodes/0/params/font_family".to_string()),
            ("asset.unused", "/assets/spare~1~0".to_string()),
        ]
    );
}

#[test]
fn metadata_errors_precede_source_errors_and_rebuilding_checks_both() {
    let mut root = document(
        json!([{ "id": 1, "type": "media_in", "params": { "source": "logo" } }]),
        json!({ "timeline": { "duration_frames": "=media_frames('intro')" } }),
    );
    let mut builder = parse(&root).0.unwrap().into_builder();
    builder.assets.clear();
    let errors = builder.build().unwrap_err();
    let diagnostics = super::ParseError::new(&root, errors).into_diagnostics();
    let paths: Vec<_> = diagnostics
        .iter()
        .map(|d| (d.code, d.path.as_str()))
        .collect();
    assert_eq!(
        paths,
        [
            ("asset.undeclared", "/nodes/0/params/source"),
            ("asset.undeclared", "/timeline/duration_frames"),
        ]
    );

    root["assets"] = json!({});
    let (parsed, asked) = parse(&root);
    assert!(asked.is_empty());
    let errors = parsed.unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("asset.undeclared /timeline/duration_frames:"));

    root["assets"]["intro"] = json!("video");
    let (parsed, asked) = parse(&root);
    assert_eq!(asked, [("intro".to_string(), AssetKind::Video)]);
    let errors = parsed.unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("asset.undeclared /nodes/0/params/source:"));
}
