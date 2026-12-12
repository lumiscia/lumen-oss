//! Timing expressions: the root's `timeline.duration_frames` and its audio clips' `duration_ms`
//! written as an `=expression` of media metadata, such as
//! `=ceil(media_duration('intro.mp4') * fps)`. They are resolved to numbers once, before the
//! composition loads: [`timing_preflight`] names the media they read, and [`resolve_timing`]
//! writes their values into the document from that media's metadata.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{DEFAULT_FPS, ParseError, StringParam, classify_string, dotted};
use crate::{
    audio::AudioResolver,
    error::{At, DocumentError, GraphValidationError, LumenError, MediaError},
    expr::{
        BuiltinFn, ExprNode, Expression, ExpressionContext, ExpressionValue, FunctionScope,
        GlobalVar, UnaryOp, functions::visit, quoted_source,
    },
    media::{AssetKind, ImageResolver, MediaStore, VideoFrameResolver, resolve_as},
};

/// What timing expressions read of one media file. A value the media doesn't have is `None`, and
/// an expression that reads it fails.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct MediaTiming {
    /// Seconds it plays: a video's presented frames divided by its frame rate, or an audio
    /// file's duration.
    pub duration_seconds: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    /// A video's presented frames.
    pub frames: Option<u64>,
}

/// A structural check before a host fetches metadata: the media `root`'s timing expressions
/// read, and a document for dependency discovery only. Rendering always loads the document
/// produced by [`resolve_timing`].
pub struct TimingPreflight<'a> {
    /// When any expression needs media, use placeholders until the host supplies metadata.
    pub document: Cow<'a, Value>,
    /// The declared kind of each asset the expressions read.
    pub inputs: BTreeMap<String, Vec<AssetKind>>,
}

pub fn timing_preflight(root: &Value) -> Result<TimingPreflight<'_>, ParseError> {
    let timings = timings(root).map_err(|errors| ParseError::new(root, errors))?;
    let assets = declared_assets(root);
    let inputs: BTreeMap<String, Vec<AssetKind>> = read_names(&timings)
        .into_iter()
        .filter_map(|name| {
            let kind = *assets.get(&name)?;
            Some((name, vec![kind]))
        })
        .collect();
    let document = if inputs.is_empty() {
        resolve_parsed(root, &timings, &mut |_| {
            Err(Unavailable::Missing("no metadata was given for it".into()))
        })?
    } else {
        let mut copy = root.clone();
        for timing in &timings {
            *copy
                .pointer_mut(&timing.pointer)
                .expect("timings are found at their pointers") = match timing.unit {
                // Only the media reads are placeholders, so checks still see what else it reads.
                Unit::Parameter => value(timing, &ExpressionContext::default(), &mut |_| {
                    Ok(MediaTiming {
                        duration_seconds: Some(1.0),
                        width: Some(1),
                        height: Some(1),
                        fps: Some(1.0),
                        frames: Some(1),
                    })
                })
                .map_err(|error| ParseError::new(root, vec![error]))?,
                Unit::Frames | Unit::Milliseconds => Value::from(1),
            };
        }
        Cow::Owned(copy)
    };
    Ok(TimingPreflight { document, inputs })
}

/// `root` with each timing expression replaced by its value, from the metadata `media` gives
/// for each name it reads. A document without timing expressions is returned as it is.
pub fn resolve_timing<'a>(
    root: &'a Value,
    mut media: impl FnMut(&str) -> Option<MediaTiming>,
) -> Result<Cow<'a, Value>, ParseError> {
    resolve_with(root, &mut |name| {
        media(name).ok_or_else(|| Unavailable::Missing("no metadata was given for it".into()))
    })
}

/// [`resolve_timing`] with the metadata of media that `store` resolves as its declared kind, each
/// read once. Media that fails to resolve fails as it would in a render.
pub fn resolve_timing_from_store<'a>(
    root: &'a Value,
    store: &dyn MediaStore,
) -> Result<Cow<'a, Value>, ParseError> {
    let assets = declared_assets(root);
    let mut probed = BTreeMap::new();
    resolve_with(root, &mut |name| {
        // Validation refuses a read of a name `assets` doesn't declare.
        let Some(&kind) = assets.get(name) else {
            return Err(Unavailable::Missing("it isn't a declared asset".into()));
        };
        probed
            .entry(name.to_string())
            .or_insert_with(|| probe_media_timing(store, name, kind).map_err(Unavailable::Media))
            .clone()
    })
}

/// The metadata of `source`, an asset declared as `kind`, as `store` resolves it as that kind.
pub fn probe_media_timing(
    store: &dyn MediaStore,
    source: &str,
    kind: AssetKind,
) -> Result<MediaTiming, MediaError> {
    match kind {
        AssetKind::Video => {
            resolve_as::<dyn VideoFrameResolver>(store, source).map(|(_, video)| {
                let metadata = video.metadata();
                let fps = video.exact_fps();
                MediaTiming {
                    duration_seconds: (fps > 0.0).then(|| f64::from(metadata.frame_count) / fps),
                    width: Some(metadata.width),
                    height: Some(metadata.height),
                    fps: Some(fps),
                    frames: Some(u64::from(metadata.frame_count)),
                }
            })
        }
        AssetKind::Audio => {
            resolve_as::<dyn AudioResolver>(store, source).map(|(_, audio)| MediaTiming {
                duration_seconds: audio.duration_seconds(),
                ..MediaTiming::default()
            })
        }
        AssetKind::Image => resolve_as::<dyn ImageResolver>(store, source).map(|(_, image)| {
            let metadata = image.metadata();
            MediaTiming {
                width: Some(metadata.width),
                height: Some(metadata.height),
                ..MediaTiming::default()
            }
        }),
        // Validation refuses a timing read of any other kind.
        _ => Ok(MediaTiming::default()),
    }
}

/// Why a timing expression has no metadata for a name it reads.
#[derive(Clone)]
enum Unavailable {
    /// The host gave none, for the reason held.
    Missing(String),
    /// Resolving the media failed.
    Media(MediaError),
}

/// What a timing expression gives.
#[derive(Clone, Copy)]
enum Unit {
    Frames,
    Milliseconds,
    Parameter,
}

/// A timing expression, and the JSON pointer of the value that holds it.
struct Timing {
    pointer: String,
    unit: Unit,
    expression: Expression,
}

impl Timing {
    /// The `media_*` reads of a literal name in the expression, and for a parameter also those
    /// written in its text, which resolution replaces where they stand.
    fn reads(&self) -> Vec<(BuiltinFn, String)> {
        let mut reads = Vec::new();
        visit(self.expression.ast(), &mut |node| {
            if let Some((builtin, name)) = media_read(node) {
                reads.push((builtin, name.to_string()));
            }
        });
        if matches!(self.unit, Unit::Parameter) {
            // Text that doesn't tokenize fails when it resolves.
            let calls = crate::expr::media_calls(&self.expression.source).unwrap_or_default();
            reads.extend(calls.into_iter().map(|(_, builtin, name)| (builtin, name)));
        }
        reads
    }

    fn error(&self, details: impl std::fmt::Display) -> LumenError {
        invalid(
            self.pointer.clone(),
            &self.expression.source,
            "",
            format!(" {details}"),
        )
    }
}

/// An error at the timing expression `source` held at `pointer`, quoted with `highlight` marked.
fn invalid(pointer: String, source: &str, highlight: &str, details: String) -> LumenError {
    let quoted = quoted_source(source, highlight);
    DocumentError::Invalid {
        at: At::default(),
        details: format!("`{}`: `={quoted}`{details}", dotted(&pointer)),
        pointer,
    }
    .into()
}

fn resolve_with<'a>(
    root: &'a Value,
    media: &mut dyn FnMut(&str) -> Result<MediaTiming, Unavailable>,
) -> Result<Cow<'a, Value>, ParseError> {
    let timings = timings(root).map_err(|errors| ParseError::new(root, errors))?;
    resolve_parsed(root, &timings, media)
}

fn resolve_parsed<'a>(
    root: &'a Value,
    timings: &[Timing],
    media: &mut dyn FnMut(&str) -> Result<MediaTiming, Unavailable>,
) -> Result<Cow<'a, Value>, ParseError> {
    if timings.is_empty() {
        return Ok(Cow::Borrowed(root));
    }
    let ctx = ExpressionContext {
        fps: crate::composition::TimelineSettings::new(
            root.pointer("/timeline/fps")
                .and_then(Value::as_f64)
                .unwrap_or(DEFAULT_FPS),
            1,
        )
        .fps(),
        width: dimension(root, "/render_settings/width"),
        height: dimension(root, "/render_settings/height"),
        ..ExpressionContext::default()
    };
    let mut resolved = root.clone();
    let mut errors = Vec::new();
    for timing in timings {
        match value(timing, &ctx, media) {
            Ok(value) => {
                *resolved
                    .pointer_mut(&timing.pointer)
                    .expect("timings are found at their pointers") = value;
            }
            Err(error) => errors.push(error),
        }
    }
    if errors.is_empty() {
        Ok(Cow::Owned(resolved))
    } else {
        Err(ParseError::new(root, errors))
    }
}

/// A render setting as a timing expression's `width` or `height` reads it. One that isn't a whole
/// number reads as 0, and loading the composition then reports it.
fn dimension(root: &Value, pointer: &str) -> u32 {
    (root.pointer(pointer))
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(0)
}

/// The timing expressions of `root`, parsed with its functions, or what is wrong with them.
fn timings(root: &Value) -> Result<Vec<Timing>, Vec<LumenError>> {
    let mut found = Vec::new();
    let mut add = |pointer: String, unit| {
        if let Some(Value::String(text)) = root.pointer(&pointer)
            && let Some(StringParam::Expression(source)) = classify_string(text)
        {
            found.push((pointer, unit, source));
        }
    };
    add("/timeline/duration_frames".to_string(), Unit::Frames);
    let clips = (root.pointer("/audio/clips"))
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    for index in 0..clips {
        add(
            format!("/audio/clips/{index}/duration_ms"),
            Unit::Milliseconds,
        );
    }
    // A node param, at the root or in a template, can combine a static metadata read with
    // per-frame arithmetic. Bind the read and keep the rest of the expression live.
    let templates = (root.get("compositions"))
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(name, template)| {
            let name = name.replace('~', "~0").replace('/', "~1");
            (format!("/compositions/{name}"), template)
        });
    for (at, graph) in std::iter::once((String::new(), root)).chain(templates) {
        let Some(nodes) = graph.get("nodes").and_then(Value::as_array) else {
            continue;
        };
        for (index, node) in nodes.iter().enumerate() {
            if let Some(params) = node.get("params").and_then(Value::as_object) {
                for (key, value) in params {
                    if let Some(text) = value.as_str()
                        && text.starts_with('=')
                        && text.contains("media_")
                        && !key.contains(['/', '~'])
                    {
                        add(format!("{at}/nodes/{index}/params/{key}"), Unit::Parameter);
                    }
                }
            }
        }
    }
    if found.is_empty() {
        return Ok(Vec::new());
    }
    // Functions that aren't a map of strings are reported when the composition loads.
    let functions = (root.get("functions"))
        .and_then(|functions| BTreeMap::<String, String>::deserialize(functions).ok())
        .unwrap_or_default();
    let _scope = FunctionScope::enter(&functions)
        .map_err(|error| vec![DocumentError::Function { error }.into()])?;
    let assets = declared_assets(root);
    let mut timings = Vec::new();
    let mut errors = Vec::new();
    for (pointer, unit, source) in found {
        match Expression::parse(source) {
            Ok(expression) => {
                let timing = Timing {
                    pointer,
                    unit,
                    expression,
                };
                match problem(&timing.expression, matches!(unit, Unit::Parameter)) {
                    Some(problem) => errors.push(timing.error(problem)),
                    None => match asset_problem(&timing, &assets) {
                        Some(error) => errors.push(error),
                        None => timings.push(timing),
                    },
                }
            }
            Err(error) => {
                let error = error.to_string();
                errors.push(invalid(pointer, source, &error, format!(": {error}")));
            }
        }
    }
    if errors.is_empty() {
        Ok(timings)
    } else {
        Err(errors)
    }
}

/// Whether `args` is one `prop('name')` read.
pub(crate) fn is_prop_read(args: &[ExprNode]) -> bool {
    matches!(
        args,
        [ExprNode::Builtin(BuiltinFn::Prop, name)]
            if matches!(name.as_slice(), [ExprNode::Literal(ExpressionValue::String(_))])
    )
}

/// The names `root`'s timing expressions read media of, or none when they don't parse.
pub(super) fn timing_reads(root: &Value) -> BTreeSet<String> {
    read_names(&timings(root).unwrap_or_default())
}

/// The names `timings` read media of.
fn read_names(timings: &[Timing]) -> BTreeSet<String> {
    (timings.iter())
        .flat_map(|timing| timing.reads().into_iter().map(|(_, name)| name))
        .collect()
}

/// The kinds `root`'s `assets` declares, leaving out what isn't a declaration, which loading the
/// composition reports.
fn declared_assets(root: &Value) -> BTreeMap<String, AssetKind> {
    (root
        .get("assets")
        .and_then(Value::as_object)
        .into_iter()
        .flatten())
    .filter_map(|(name, kind)| Some((name.clone(), AssetKind::deserialize(kind).ok()?)))
    .collect()
}

/// An error for the first `media_*` read in `timing` of a name `assets` doesn't declare, or of an
/// asset whose kind has no such value: a width of audio, a duration of an image, or a frame rate
/// or frame count of anything but a video.
fn asset_problem(timing: &Timing, assets: &BTreeMap<String, AssetKind>) -> Option<LumenError> {
    timing.reads().into_iter().find_map(|(builtin, name)| {
        let call = format!("`{}('{name}')`", builtin.name());
        let source = &timing.expression.source;
        let pointer = timing.pointer.as_str().into();
        match assets.get(&name) {
            None => Some(
                GraphValidationError::UndeclaredAsset {
                    at: At::default(),
                    field: pointer,
                    details: format!(
                        "`{}`: `={source}` reads {call}, and `{name}` is not a declared asset: \
                         declare it in `assets`",
                        dotted(&timing.pointer)
                    ),
                }
                .into(),
            ),
            Some(&kind) => {
                let reads = match builtin {
                    BuiltinFn::MediaWidth | BuiltinFn::MediaHeight => {
                        matches!(kind, AssetKind::Image | AssetKind::Video)
                    }
                    BuiltinFn::MediaDuration => matches!(kind, AssetKind::Audio | AssetKind::Video),
                    _ => kind == AssetKind::Video,
                };
                (!reads).then(|| {
                    GraphValidationError::AssetKindMismatch {
                        at: At::default(),
                        field: pointer,
                        details: format!(
                            "`{}`: `={source}` reads {call}, and `{name}` is declared as {kind}, \
                             which has no such value",
                            dotted(&timing.pointer)
                        ),
                    }
                    .into()
                })
            }
        }
    })
}

/// `node` as a `media_*` read of a literal name.
fn media_read(node: &ExprNode) -> Option<(BuiltinFn, &str)> {
    match node {
        ExprNode::Builtin(builtin, args) if builtin.reads_media() => match args.as_slice() {
            [ExprNode::Literal(ExpressionValue::String(name))] => Some((*builtin, name)),
            _ => None,
        },
        _ => None,
    }
}

/// What `expression` reads that a timing expression, evaluated once before the composition
/// loads, has no value for. A node param may also read the media a template prop names, which
/// each instance of the template reads when it is bound.
fn problem(expression: &Expression, parameter: bool) -> Option<String> {
    const READS: &str = "a timing expression is evaluated once, before the composition loads, \
                         and reads only `fps`, `width`, `height` and the `media_*` functions";
    let mut problem = None;
    visit(expression.ast(), &mut |node| {
        if problem.is_some() {
            return;
        }
        if parameter && !matches!(node, ExprNode::Builtin(b, _) if b.reads_media()) {
            return;
        }
        problem = match node {
            ExprNode::Builtin(BuiltinFn::Prop, _) => {
                Some(format!("calls `{}`; {READS}", BuiltinFn::Prop.name()))
            }
            ExprNode::Builtin(_, args) if parameter && is_prop_read(args) => None,
            ExprNode::Builtin(builtin, _) if builtin.reads_media() => media_read(node).map_or_else(
                || {
                    Some({
                        format!(
                            "calls `{}` with a name that isn't a string literal; it takes the \
                         media's name as written, such as `{}('intro.mp4')`",
                            builtin.name(),
                            builtin.name()
                        )
                    })
                },
                |(_, name)| crate::media::binding_name_problem(name),
            ),
            node => frame_dependent_read(node).map(|read| format!("{read}; {READS}")),
        };
    });
    problem
}

/// What `part` of an expression reads that has no value until a frame is evaluated: the frame,
/// the time, a node, a glyph or copy, or measured text, said as "reads `frame`". `None` for what
/// is known once the composition is bound: literals, `fps`, `width`, `height`, props, media
/// metadata and arithmetic.
pub(crate) fn frame_dependent_read(part: &ExprNode) -> Option<String> {
    match part {
        ExprNode::Global(GlobalVar::Fps | GlobalVar::Width | GlobalVar::Height) => None,
        ExprNode::Global(global) => Some(format!("reads `{}`", global.name())),
        ExprNode::Node(id) | ExprNode::PropertyValue(id, _) => Some(format!("reads node {id}")),
        ExprNode::Builtin(
            builtin @ (BuiltinFn::InstanceData
            | BuiltinFn::TextWidth
            | BuiltinFn::TextHeight
            | BuiltinFn::Progress
            | BuiltinFn::Tween),
            _,
        ) => Some(format!("calls `{}`", builtin.name())),
        _ => None,
    }
}

/// What the `media_*` call `builtin` in `timing` reads of the media `name`.
fn media_value(
    timing: &Timing,
    builtin: BuiltinFn,
    name: &str,
    media: &mut dyn FnMut(&str) -> Result<MediaTiming, Unavailable>,
) -> Result<f64, LumenError> {
    let call = format!("`{}('{name}')`", builtin.name());
    let metadata = media(name).map_err(|why| match why {
        Unavailable::Missing(why) => timing.error(format!("reads {call}, but {why}")),
        Unavailable::Media(error) => error.into(),
    })?;
    metadata_value(builtin, name, &metadata)
        .map_err(|why| timing.error(format!("reads {call}, but {why}")))
}

/// What the `media_*` call `builtin` reads of `metadata`, the media `name`'s, or why it has none.
pub(crate) fn metadata_value(
    builtin: BuiltinFn,
    name: &str,
    metadata: &MediaTiming,
) -> Result<f64, String> {
    let (what, value) = match builtin {
        BuiltinFn::MediaDuration => ("duration", metadata.duration_seconds),
        BuiltinFn::MediaWidth => ("width", metadata.width.map(f64::from)),
        BuiltinFn::MediaHeight => ("height", metadata.height.map(f64::from)),
        BuiltinFn::MediaFps => ("frame rate", metadata.fps),
        BuiltinFn::MediaFrames => ("frame count", metadata.frames.map(|frames| frames as f64)),
        _ => unreachable!("only media reads have a name"),
    };
    value.ok_or_else(|| format!("`{name}` has no {what}"))
}

/// The value `timing` resolves to, as the number its value holds.
fn value(
    timing: &Timing,
    ctx: &ExpressionContext<'_>,
    media: &mut dyn FnMut(&str) -> Result<MediaTiming, Unavailable>,
) -> Result<Value, LumenError> {
    if matches!(timing.unit, Unit::Parameter) {
        let mut source = timing.expression.source.clone();
        let calls = crate::expr::media_calls(&source).map_err(|error| timing.error(error))?;
        for (span, function, name) in calls.into_iter().rev() {
            let number = media_value(timing, function, &name, media)?;
            source.replace_range(span, &number.to_string());
        }
        return Ok(Value::String(format!("={source}")));
    }
    let expression = timing.expression.rewrite(&mut |node| match node {
        // Whole frames computed from seconds can land a rounding error past the whole number.
        ExprNode::Builtin(builtin @ (BuiltinFn::Ceil | BuiltinFn::Floor), args) => {
            let args = (args.into_iter())
                .map(|arg| ExprNode::Unary(UnaryOp::Frames, Box::new(arg)))
                .collect();
            Ok(ExprNode::Builtin(builtin, args))
        }
        node => match media_read(&node) {
            Some((builtin, name)) => media_value(timing, builtin, name, media)
                .map(|value| ExprNode::Literal(ExpressionValue::Number(value))),
            None => Ok(node),
        },
    })?;
    let value = expression
        .evaluate(ctx)
        .map_err(|error| timing.error(format!("fails: {error}")))?;
    let number = value.as_f64().ok_or_else(|| {
        timing.error(format!(
            "gives a {}, where a number is needed",
            value.type_name()
        ))
    })?;
    let (unit, max) = match timing.unit {
        Unit::Parameter => unreachable!(),
        Unit::Frames => ("frames", f64::from(u32::MAX)),
        // The most a JSON number holds exactly.
        Unit::Milliseconds => ("milliseconds", 9_007_199_254_740_991.0),
    };
    let whole = number.round();
    if !number.is_finite() || (number - whole).abs() > 1e-9 {
        return Err(timing.error(format!(
            "gives {number}, which isn't a whole number of {unit}; round it with `ceil`, \
             `floor` or `round`"
        )));
    }
    if !(1.0..=max).contains(&whole) {
        return Err(timing.error(format!("gives {whole}; it must be from 1 to {max} {unit}")));
    }
    Ok(Value::from(whole as u64))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{Value, json};

    use super::{MediaTiming, resolve_timing, timing_preflight};

    fn document(duration_frames: Value, clip_ms: Value) -> Value {
        json!({
            "timeline": { "fps": 30, "duration_frames": duration_frames },
            "render_settings": { "width": 64, "height": 36 },
            "functions": { "frames_of(name)": "ceil(media_duration(name) * fps)" },
            "assets": { "intro.mp4": "video", "outro.mp4": "video", "song.mp3": "audio" },
            "audio": {
                "tracks": [{ "id": "music" }],
                "clips": [{
                    "id": "song", "source_id": "song.mp3", "track_id": "music",
                    "start_ms": 0, "duration_ms": clip_ms
                }]
            },
            "nodes": [
                { "id": 1, "type": "background", "params": {} },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        })
    }

    fn media() -> BTreeMap<String, MediaTiming> {
        BTreeMap::from([
            (
                "intro.mp4".to_string(),
                MediaTiming {
                    duration_seconds: Some(10.01),
                    width: Some(1920),
                    height: Some(1080),
                    fps: Some(30000.0 / 1001.0),
                    frames: Some(300),
                },
            ),
            (
                "song.mp3".to_string(),
                MediaTiming {
                    duration_seconds: Some(4.2005),
                    ..MediaTiming::default()
                },
            ),
        ])
    }

    fn resolve(root: &Value) -> Result<std::borrow::Cow<'_, Value>, crate::json::ParseError> {
        let media = media();
        resolve_timing(root, |name| media.get(name).copied())
    }

    fn timing_media(root: &Value) -> Vec<String> {
        timing_preflight(root).unwrap().inputs.into_keys().collect()
    }

    fn errors(root: &Value) -> Vec<String> {
        match resolve(root) {
            Ok(_) => Vec::new(),
            Err(error) => error
                .diagnostics()
                .iter()
                .map(|diagnostic| format!("{}: {}", diagnostic.path, diagnostic.message))
                .collect(),
        }
    }

    #[test]
    fn a_preflight_keeps_what_a_param_reads_besides_media() {
        let document = json!({
            "timeline": { "fps": 30, "duration_frames": 10 },
            "render_settings": { "width": 8, "height": 8 },
            "assets": { "shot": "video" },
            "nodes": [
                { "id": 1, "type": "media_in", "params": {
                    "source": "shot",
                    "range_end_frame": "=media_frames('shot') - frame"
                } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        });
        let preflight = timing_preflight(&document).unwrap();
        let range_end = &preflight.document["nodes"][0]["params"]["range_end_frame"];
        assert_eq!(range_end, "=1 - frame");
        let found = crate::json::check_value(&preflight.document, None, None);
        assert!(
            found.iter().any(|diagnostic| {
                diagnostic.code == "timing.not_static"
                    && diagnostic.path == "/nodes/0/params/range_end_frame"
            }),
            "{found:?}"
        );
    }

    #[test]
    fn an_ntsc_timeline_resolves_durations_at_the_rate_it_plays() {
        let mut root = document(json!("=media_duration('ntsc') * fps"), json!(1000));
        root["timeline"]["fps"] = json!(29.97);
        root["assets"]["ntsc"] = json!("video");
        let media = BTreeMap::from([(
            "ntsc".to_string(),
            MediaTiming {
                duration_seconds: Some(1001.0),
                fps: Some(30000.0 / 1001.0),
                frames: Some(30_000),
                ..MediaTiming::default()
            },
        )]);
        let resolved = resolve_timing(&root, |name| media.get(name).copied()).unwrap();
        assert_eq!(resolved["timeline"]["duration_frames"], json!(30_000));
    }

    #[test]
    fn timing_expressions_resolve_from_media_metadata_before_the_composition_loads() {
        let root = document(
            json!("=frames_of('intro.mp4') + media_frames('intro.mp4') - 300"),
            json!("=round(media_duration('song.mp3') * 1000)"),
        );
        assert_eq!(timing_media(&root), ["intro.mp4", "song.mp3"]);
        let resolved = resolve(&root).unwrap();
        assert_eq!(resolved["timeline"]["duration_frames"], json!(301));
        assert_eq!(resolved["audio"]["clips"][0]["duration_ms"], json!(4201));
        let composition = crate::json::parse_value(&resolved).unwrap();
        assert_eq!(composition.timeline().duration_frames, 301);
        // `intro.mp4` is read only by the expressions, which the check reads in `root`.
        let unused: Vec<_> = crate::json::check_composition(&composition, &root, None, None)
            .into_iter()
            .map(|diagnostic| (diagnostic.code, diagnostic.path))
            .collect();
        assert_eq!(unused, [("asset.unused", "/assets/outro.mp4".to_string())]);

        let literal = document(json!(90), json!(1000));
        assert!(timing_media(&literal).is_empty());
        assert!(matches!(
            resolve_timing(&literal, |_| None).unwrap(),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    #[test]
    fn a_parameter_never_probes_media_it_does_not_declare() {
        let mut root = document(json!(90), json!(1000));
        root["functions"]["ignore(x)"] = json!("1");
        root["nodes"][0]["params"]["paint"] =
            json!("=rgb(ignore(media_width('sample.png')), 0, 0)");
        let probed = std::cell::Cell::new(false);
        let error = resolve_timing(&root, |_| {
            probed.set(true);
            None
        })
        .unwrap_err();
        assert!(!probed.get(), "an undeclared name is never read");
        let codes: Vec<_> = error.diagnostics().iter().map(|d| d.code).collect();
        assert_eq!(codes, ["asset.undeclared"]);
    }

    #[test]
    fn timing_expressions_that_cannot_resolve_say_why() {
        let cases = [
            (json!("=frame + 1"), "reads `frame`"),
            (
                json!("=media_frames(concat('intro', '.mp4'))"),
                "isn't a string literal",
            ),
            (
                json!("=media_duration('intro.mp4') * fps"),
                "isn't a whole number of frames",
            ),
            (
                json!("=media_fps('song.mp3')"),
                "`song.mp3` is declared as audio, which has no such value",
            ),
            (
                json!("=media_frames('gone.mp4')"),
                "`gone.mp4` is not a declared asset: declare it in `assets`",
            ),
            (
                json!("=media_frames('outro.mp4')"),
                "no metadata was given for it",
            ),
            (json!("=pow(media_width('intro.mp4'), 400)"), "gives inf"),
            (json!("=media_width('intro.mp4') - 1920"), "must be from 1"),
        ];
        for (duration_frames, expected) in cases {
            let root = document(duration_frames.clone(), json!(1000));
            let errors = errors(&root);
            assert!(
                errors.len() == 1
                    && errors[0].starts_with("/timeline/duration_frames: ")
                    && errors[0].contains(expected),
                "{duration_frames}: {errors:?}"
            );
        }
    }

    #[test]
    fn a_composition_holds_no_timing_expression_and_reads_no_media_elsewhere() {
        let message = |root: &Value| crate::json::parse_value(root).unwrap_err().to_string();

        let unresolved = document(json!("=media_frames('intro.mp4')"), json!(1000));
        assert!(
            message(&unresolved).contains("resolve it with `resolve_timing` first"),
            "{}",
            message(&unresolved)
        );

        let mut template = document(json!(30), json!(1000));
        template["compositions"] = json!({
            "card": {
                "timeline": { "duration_frames": "=media_frames('intro.mp4')" },
                "nodes": [{ "id": 1, "type": "media_output" }],
                "connections": []
            }
        });
        assert!(
            message(&template).contains("only read at the root"),
            "{}",
            message(&template)
        );
        // Templates aren't resolved, so their expressions reach the parser.
        assert!(timing_media(&template).is_empty());

        let mut param = document(json!(30), json!(1000));
        param["nodes"][1] = json!({
            "id": 3, "type": "opacity", "params": { "opacity": "=media_width('intro.mp4')" }
        });
        param["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "id": 2, "type": "media_output" }));
        param["connections"] = json!([
            { "from_node": 1, "to_node": 3, "to_port": "source" },
            { "from_node": 3, "to_node": 2, "to_port": "source" }
        ]);
        assert!(
            message(&param).contains("`media_width` is only read in timing expressions, which"),
            "{}",
            message(&param)
        );

        param["nodes"][1]["params"]["opacity"] = json!("=frame / media_width('intro.mp4')");
        let resolved = resolve(&param).unwrap();
        assert_eq!(resolved["nodes"][1]["params"]["opacity"], "=frame / 1920");
        super::super::parse_value(&resolved).unwrap();

        let mut gain = document(json!(30), json!(1000));
        gain["audio"]["tracks"][0]["gain"] = json!("=media_frames('intro.mp4') / 300");
        assert!(
            message(&gain).contains("reads `media_frames`, which only timing expressions may"),
            "{}",
            message(&gain)
        );
    }
}
