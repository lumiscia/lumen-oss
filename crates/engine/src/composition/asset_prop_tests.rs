//! Asset props, and the media sources that must be named before a render starts.

use serde_json::{Value, json};

use super::Composition;

/// A document whose root plays template `card` with `clip` params, where `card` declares `props`
/// and shows `media`, a node of id 1, and has `audio`, which the root places with the same props.
/// The root declares the assets the tests bind.
fn document(clip: Value, props: Value, media: Value, audio: Value) -> Value {
    let mut card = json!({
        "props": props,
        "nodes": [media, { "id": 2, "type": "media_output" }],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    });
    let mut clip_params = json!({ "composition": "card" });
    clip_params
        .as_object_mut()
        .unwrap()
        .extend(clip.as_object().unwrap().clone());
    let mut root_audio = Value::Null;
    if !audio.is_null() {
        card["audio"] = audio;
        let mut placement = json!({ "id": "card", "composition": "card", "track_id": "t" });
        if let Some(props) = clip_params.get("props") {
            placement["props"] = props.clone();
        }
        root_audio = json!({ "tracks": [{ "id": "t" }], "clips": [placement] });
    }
    let mut document = json!({
        "timeline": { "fps": 30, "duration_frames": 30 },
        "render_settings": { "width": 8, "height": 8 },
        "assets": {
            "logo.png": "image", "mark.png": "image", "a.png": "image", "b.png": "image",
            "song.mp3": "audio", "film.mp4": "video"
        },
        "compositions": { "card": card },
        "nodes": [
            { "id": 1, "type": "clip", "params": clip_params },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    });
    if !root_audio.is_null() {
        document["audio"] = root_audio;
    }
    document
}

fn image(source: &str) -> Value {
    json!({ "id": 1, "type": "media_in", "params": { "source": source } })
}

fn parse(document: &Value) -> Result<Composition, String> {
    crate::json::parse_value(document).map_err(|error| format!("{error:#}"))
}

fn assert_fails(document: &Value, expected: &str) {
    let error = parse(document).map(drop).unwrap_err();
    assert!(
        error.contains(expected),
        "expected `{expected}` in:\n{error}"
    );
}

#[test]
fn a_template_source_reads_a_bare_asset_prop_of_a_kind_it_reads() {
    let logo = json!({ "logo": { "type": "asset", "kind": "image" } });
    let bound = json!({ "props": { "logo": "logo.png" } });
    parse(&document(
        bound.clone(),
        logo.clone(),
        image("=prop('logo')"),
        Value::Null,
    ))
    .unwrap();

    assert_fails(
        &document(
            bound.clone(),
            logo.clone(),
            image("=if(frame < 5, prop('logo'), 'b.png')"),
            Value::Null,
        ),
        "node 1: `source`: `=if(frame < 5, prop('logo'), 'b.png')` would pick the media as frames render",
    );
    assert_fails(
        &document(
            json!({ "props": { "logo": "logo.png" } }),
            json!({ "logo": { "type": "string" } }),
            image("=prop('logo')"),
            Value::Null,
        ),
        "`=prop('logo')` reads string prop `logo`; media is read from an asset prop, declared as \
         `{ \"type\": \"asset\", \"kind\": \"image\" }`",
    );
    assert_fails(
        &document(
            json!({ "props": { "logo": "song.mp3" } }),
            json!({ "logo": { "type": "asset", "kind": "audio" } }),
            image("=prop('logo')"),
            Value::Null,
        ),
        "asset prop `logo` holds audio, and this param reads an image",
    );
}

#[test]
fn a_root_source_is_a_literal_name() {
    let mut root = document(json!({}), json!({}), image("a.png"), Value::Null);
    root["nodes"][0] = image("=if(frame < 5, 'a.png', 'b.png')");
    assert_fails(
        &root,
        "node 1: `source`: `=if(frame < 5, 'a.png', 'b.png')` would pick the media as frames \
         render, but media is named before the render starts: write the name. To change media \
         over time, give each source a node of its own and choose between them with a `switch`",
    );
}

#[test]
fn every_clip_binds_each_asset_prop_to_a_name_or_forwards_one() {
    let logo = json!({ "logo": { "type": "asset", "kind": "image" } });
    let source = image("=prop('logo')");
    let rows = [
        (
            json!({}),
            "asset prop `logo` of `card` is not set; bind it to the name of an image",
        ),
        (
            json!({ "props": { "logo": "" } }),
            "prop `logo` of `card`: expected the name of an image, got \"\"",
        ),
        (
            json!({ "props": { "logo": "=if(frame < 5, 'a.png', 'b.png')" } }),
            "asset prop `logo` of `card`: `=if(frame < 5, 'a.png', 'b.png')` would pick the media \
             as frames render",
        ),
    ];
    for (clip, expected) in rows {
        assert_fails(
            &document(clip, logo.clone(), source.clone(), Value::Null),
            expected,
        );
    }

    // A template that plays `card` forwards an asset prop of its own, of the same kind.
    let nested = |outer: Value| {
        let mut nested = document(
            json!({ "props": { "logo": "logo.png" } }),
            logo.clone(),
            source.clone(),
            Value::Null,
        );
        nested["compositions"]["frame"] = json!({
            "props": { "mark": outer },
            "nodes": [
                { "id": 1, "type": "clip", "params": {
                    "composition": "card", "props": { "logo": "=prop('mark')" } } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        });
        nested["nodes"][0]["params"] =
            json!({ "composition": "frame", "props": { "mark": "mark.png" } });
        nested
    };
    let forwarded = parse(&nested(json!({ "type": "asset", "kind": "image" }))).unwrap();
    let dependencies = forwarded.media_dependencies();
    assert_eq!(dependencies.media.len(), 1);
    assert_eq!(dependencies.media[0].source, "mark.png");
    assert_fails(
        &nested(json!({ "type": "asset", "kind": "video" })),
        "asset prop `logo` of `card`: it holds an image, and `=prop('mark')` forwards asset prop \
         `mark`, which holds a video",
    );
    assert_fails(
        &nested(json!({ "type": "string" })),
        "asset prop `logo` of `card`: `=prop('mark')` forwards string prop `mark`; forward an \
         asset prop that holds an image",
    );
}

#[test]
fn a_clip_binds_an_asset_prop_to_a_declared_asset_of_its_kind() {
    let logo = json!({ "logo": { "type": "asset", "kind": "image" } });
    let source = image("=prop('logo')");
    assert_fails(
        &document(
            json!({ "props": { "logo": "other.png" } }),
            logo.clone(),
            source.clone(),
            Value::Null,
        ),
        "`other.png` is not a declared asset: declare it in `assets`, such as \
         `\"other.png\": \"image\"`",
    );
    assert_fails(
        &document(
            json!({ "props": { "logo": "film.mp4" } }),
            logo,
            source,
            Value::Null,
        ),
        "`film.mp4` is declared as a video, and the asset prop holds an image",
    );
    // A video binds an asset prop read as sound.
    let audio = json!({
        "tracks": [{ "id": "t" }],
        "clips": [{ "id": "a", "source": "=prop('sound')", "track_id": "t",
                    "start_seconds": 0, "duration_seconds": 0.1 }]
    });
    parse(&document(
        json!({ "props": { "sound": "film.mp4" } }),
        json!({ "sound": { "type": "asset", "kind": "audio" } }),
        json!({ "id": 1, "type": "background" }),
        audio,
    ))
    .unwrap();
}

#[test]
fn an_asset_prop_names_its_kind_and_has_no_default() {
    let source = image("=prop('logo')");
    let bound = json!({ "props": { "logo": "logo.png" } });
    let rows = [
        (
            json!({ "type": "asset", "kind": "image", "default": "logo.png" }),
            "prop `logo`: an asset prop has no default; each clip that plays the template binds it",
        ),
        (
            json!({ "type": "asset" }),
            "prop `logo`: an asset prop names the `kind` of media it holds",
        ),
        (
            json!({ "type": "string", "kind": "image" }),
            "prop `logo`: only an asset prop has a `kind`",
        ),
        (
            json!({ "type": "asset", "kind": "font" }),
            "unknown variant `font`",
        ),
    ];
    for (declaration, expected) in rows {
        assert_fails(
            &document(
                bound.clone(),
                json!({ "logo": declaration }),
                source.clone(),
                Value::Null,
            ),
            expected,
        );
    }
}

#[test]
fn a_template_audio_clip_plays_the_asset_each_clip_binds() {
    let audio = json!({
        "tracks": [{ "id": "t" }],
        "clips": [{ "id": "a", "source": "=prop('film')", "track_id": "t",
                    "start_seconds": 0, "duration_seconds": 0.1 }]
    });
    let film = json!({ "film": { "type": "asset", "kind": "video" } });
    let video = json!({ "id": 1, "type": "media_in",
        "params": { "source": "=prop('film')" } });
    let composition = parse(&document(
        json!({ "props": { "film": "film.mp4" } }),
        film.clone(),
        video.clone(),
        audio.clone(),
    ))
    .unwrap();

    let plan = crate::audio::plan(&composition, None, 0, 4800).unwrap();
    assert_eq!(plan.voices[0].source, "film.mp4");
    // A video's picture and sound are read independently.
    let dependencies = composition.media_dependencies();
    assert_eq!(
        dependencies.media[0].kinds,
        [
            crate::media::AssetKind::Video,
            crate::media::AssetKind::Audio
        ]
    );

    assert_fails(
        &document(
            json!({ "props": { "film": "film.mp4" } }),
            json!({ "film": { "type": "asset", "kind": "image" } }),
            image("=prop('film')"),
            audio.clone(),
        ),
        "clip `a` source: asset prop `film` holds an image, and this param reads audio",
    );
    let mut root = document(
        json!({ "props": { "film": "film.mp4" } }),
        film,
        video,
        Value::Null,
    );
    root["audio"] = audio;
    assert_fails(
        &root,
        "clip `a` source: `prop('film')` is only available inside a composition template",
    );
}
