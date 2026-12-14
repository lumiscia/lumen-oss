//! JSON deserialization for Lumen compositions.
//!
//! Parses a JSON object into a [`Composition`] containing a validated [`Graph`]
//! of renderer-agnostic nodes and connections. The `*Json` structs are the shape of the document;
//! [`CompositionBuilder::build`] checks what their values mean.
//!
//! # Modules
//!
//! - `audio` — audio tracks and clips
//! - `evaluate` — one param of a node, evaluated at a frame
//! - `preflight` — checks and dependency discovery without rendering
//! - `property` — the JSON forms params share: a leading `=`, whole numbers and colors
//! - `timing` — load expressions, which set root values once when a composition loads

mod audio;
mod evaluate;
mod preflight;
mod property;
pub(crate) mod timing;

use audio::{AudioJson, audio_timeline};
use timing::Target;

use std::{collections::BTreeMap, fmt, marker::PhantomData, ops::Deref};

use serde::{
    Deserialize, Deserializer,
    de::{Error as _, MapAccess, Visitor, value::MapAccessDeserializer},
};
#[cfg(feature = "metadata")]
use serde_json::json;
use serde_json::{Number, Value};

use crate::node::count_read_problem;
use crate::{
    audio::AudioContent,
    composition::{
        BlendSpace, Composition, CompositionBuilder, CompositionTemplate, MetadataCheck,
        MetadataRead, MetadataReads, PropDef, PropKind, RenderSettings, Scene, TimelineSettings,
        check_assets,
    },
    diagnostic::{Diagnostic, MAX_DIAGNOSTICS},
    error::{
        At, DocumentError, FromPort, GraphValidationError, InvalidFromPort, LumenError, MediaError,
    },
    expr::{Expression, FunctionScope},
    gpu::frame_graph::RecordNode,
    graph::{Connection, Graph},
    media::{
        AssetKind, AssetMetadata, Found, MediaInventory, MediaLocation, MediaMetadata, MediaStore,
        SourceChecker,
    },
    node::{Node, NodeId, NodeKind, OutputPort, compositing::merge::MaskModeDelegate},
};

pub use evaluate::{EvaluateRequest, evaluate_param};
pub use preflight::{
    Dependencies, PreparedComposition, check, check_before_media, check_composition, check_value,
    check_with_declared_fonts, dependencies,
};
pub(crate) use property::{
    StringParam, classify_string, expression_unsupported, integer_mismatch, integral_i64,
    reject_expression,
};
pub use property::{parse_color, try_parse_color};

const DEFAULT_FPS: f64 = 30.0;

/// The `major.minor` of the Lumen release line this engine reads. A composition's
/// `lumenSchemaVersion` must name it, as `major.minor` or `major.minor.patch`.
pub const SCHEMA_VERSION: &str = "0.8";

/// A struct read only from a JSON object. A derived `Deserialize` alone also reads a positional
/// array, which the schema rejects.
struct Object<T>(T);

impl<T> Deref for Object<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Object<T>, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }

        deserializer.deserialize_map(ObjectVisitor(PhantomData))
    }
}

/// The document root. Keys it doesn't name are ignored.
#[derive(Deserialize)]
struct DocumentJson {
    timeline: Object<TimelineJson>,
    render_settings: Object<RenderSettingsJson>,
    #[serde(default)]
    functions: BTreeMap<String, String>,
    #[serde(default)]
    shaders: BTreeMap<String, String>,
    #[serde(default)]
    blend_space: BlendSpace,
    #[serde(default)]
    assets: BTreeMap<String, AssetKind>,
    #[serde(default)]
    compositions: BTreeMap<String, Object<TemplateJson>>,
    #[serde(default, deserialize_with = "present")]
    audio: Option<Object<AudioJson>>,
    /// Nothing reads `$schema` or `metadata`, but they must hold what the schema says they hold.
    #[serde(rename = "$schema", default, deserialize_with = "present")]
    _schema: Option<String>,
    #[serde(rename = "metadata", default, deserialize_with = "present")]
    _metadata: Option<Object<MetadataJson>>,
    nodes: Vec<Object<NodeJson>>,
    connections: Vec<Object<ConnectionJson>>,
}

#[cfg(feature = "metadata")]
impl DocumentJson {
    fn schema() -> Value {
        let lumen_version = SCHEMA_VERSION;
        let lumen_version_pattern = format!("^{}(\\.[0-9]+)?$", lumen_version.replace('.', "\\."));
        json!({
            "type": "object",
            "required": ["timeline", "render_settings", "nodes", "connections"],
            "additionalProperties": true,
            "properties": {
                "$schema": {
                    "description": "URL of the composition schema, for editors.",
                    "type": "string"
                },
                "lumenSchemaVersion": {
                    "description": format!("The Lumen major.minor the composition was written for, such as `{lumen_version}`; an engine reads only its own line. Absent means the engine's own version."),
                    "type": "string",
                    "pattern": lumen_version_pattern
                },
                "metadata": MetadataJson::schema(),
                "timeline": { "$ref": "#/$defs/timeline" },
                "audio": { "$ref": "#/$defs/audio" },
                "render_settings": { "$ref": "#/$defs/renderSettings" },
                "blend_space": { "$ref": "#/$defs/blendSpace" },
                "assets": {
                    "description": "The assets the composition and its templates read, each name with the kind of asset it is. Media params, audio clips, clip asset props and `media_*` reads name only these. A `font_family` naming a `font` asset requires that font. Hosts bind the names to files or uploaded media outside the document.",
                    "type": "object",
                    "propertyNames": { "minLength": 1, "not": { "pattern": "^(=|asset:|lumen:)" } },
                    "additionalProperties": {
                        "type": "string",
                        "enum": ["video", "audio", "image", "font", "model", "environment", "lut"]
                    }
                },
                "functions": {
                    "description": "Expression functions keyed by signature, such as `rise(start)`. Calls expand where they're used.",
                    "type": "object",
                    "x-lumen-keyType": "`${string}(${string})`",
                    "propertyNames": {
                        "pattern": "^\\s*[A-Za-z_][A-Za-z0-9_]*\\s*\\(\\s*([A-Za-z_][A-Za-z0-9_]*\\s*(,\\s*[A-Za-z_][A-Za-z0-9_]*\\s*)*)?\\)\\s*$"
                    },
                    "additionalProperties": { "type": "string" }
                },
                "shaders": {
                    "description": "WGSL shader sources by name, which `wgsl_shader` nodes here and in every template use as `shader:<name>`. Each is at most 262144 bytes (256 KiB).",
                    "type": "object",
                    "propertyNames": { "pattern": "^[A-Za-z_][A-Za-z0-9_]*$" },
                    "additionalProperties": { "type": "string" }
                },
                "compositions": {
                    "description": "Reusable compositions by name, which `clip` nodes play. Node ids are scoped to each template.",
                    "type": "object",
                    "additionalProperties": { "$ref": "#/$defs/compositionTemplate" }
                },
                "nodes": {
                    "type": "array",
                    "items": {}
                },
                "connections": {
                    "type": "array",
                    "items": { "$ref": "#/$defs/connection" }
                }
            }
        })
    }
}

/// Keys other than `name` are ignored.
#[derive(Deserialize)]
struct MetadataJson {
    #[serde(rename = "name", default, deserialize_with = "present")]
    _name: Option<String>,
}

#[cfg(feature = "metadata")]
impl MetadataJson {
    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": { "description": "Display name of the composition.", "type": "string" }
            },
            "additionalProperties": true
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineJson {
    #[serde(default, deserialize_with = "present")]
    fps: Option<f64>,
    #[serde(deserialize_with = "whole_u32_or_timing")]
    duration_frames: TimingJson<u64>,
}

impl TimelineJson {
    /// The settings. A load expression in it is added to `loads` at the root, which sets its
    /// value when the composition loads, and is an error in a template, which holds none.
    fn settings(
        &self,
        default_fps: f64,
        loads: Option<&mut Loads>,
        errors: &mut Vec<LumenError>,
    ) -> TimelineSettings {
        let duration_frames = self.duration_frames.value(Target::Duration, loads, errors);
        TimelineSettings::new(
            self.fps.unwrap_or(default_fps),
            u32::try_from(duration_frames).expect("read as a u32"),
        )
    }
}

/// A number, or a load expression that gives one when the composition loads.
enum TimingJson<T> {
    Value(T),
    Expr(String),
}

impl<T: Copy + Default> TimingJson<T> {
    /// The number, or for a load expression the default after adding it to `loads`, or adding an
    /// error to `errors` in a template, which has no `loads`.
    fn value(&self, target: Target, loads: Option<&mut Loads>, errors: &mut Vec<LumenError>) -> T {
        let source = match self {
            Self::Value(value) => return *value,
            Self::Expr(source) => source,
        };
        match loads {
            Some(loads) => match target.parse(source) {
                Ok(expression) => loads.push((target, expression)),
                Err(error) => errors.push(error),
            },
            None => {
                let pointer = target.pointer();
                let quoted = crate::expr::quoted_source(source, "");
                errors.push(
                    DocumentError::Invalid {
                        at: At::default(),
                        details: format!(
                            "`{}`: a timing expression such as `={quoted}` is only read at the \
                             root, not in a template",
                            dotted(&pointer)
                        ),
                        pointer,
                    }
                    .into(),
                );
            }
        }
        T::default()
    }
}

#[cfg(feature = "metadata")]
impl TimelineJson {
    fn schema() -> Value {
        json!({
            "x-lumen-type": "Timeline",
            "description": "Length and frame rate. `fps` defaults to 30 at the root, and a template's timeline takes the root's `fps`.",
            "type": "object",
            "required": ["duration_frames"],
            "properties": {
                "fps": { "type": "number", "exclusiveMinimum": 0 },
                "duration_frames": {
                    "description": "Length in frames. At the root it can be a timing expression, such as `=ceil(media_duration('intro.mp4') * fps)`, evaluated once before the composition loads; it reads only `fps`, `width`, `height` and the `media_*` functions, and must give a whole number.",
                    "anyOf": [
                        { "type": "integer", "minimum": 1, "maximum": 4294967295u32 },
                        { "$ref": "#/$defs/expression" }
                    ]
                }
            },
            "additionalProperties": false
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenderSettingsJson {
    #[serde(deserialize_with = "whole_u32")]
    width: u32,
    #[serde(deserialize_with = "whole_u32")]
    height: u32,
}

impl RenderSettingsJson {
    fn settings(&self) -> RenderSettings {
        RenderSettings {
            width: self.width,
            height: self.height,
        }
    }
}

#[cfg(feature = "metadata")]
impl RenderSettingsJson {
    fn schema() -> Value {
        json!({
            "x-lumen-type": "RenderSettings",
            "description": "The canvas size in pixels.",
            "type": "object",
            "required": ["width", "height"],
            "properties": {
                "width": { "type": "integer", "minimum": 1, "maximum": 4294967295u32 },
                "height": { "type": "integer", "minimum": 1, "maximum": 4294967295u32 }
            },
            "additionalProperties": false
        })
    }
}

#[cfg(feature = "metadata")]
fn blend_space_schema() -> Value {
    json!({
        "x-lumen-type": "BlendSpace",
        "description": "The space every blend, fade, blur and shadow works in, for the whole render, templates included. `linear`, the default, mixes linear light, so translucent layers, crossfades and blurs look lighter than in a browser. `srgb` mixes sRGB-encoded colour, as CSS, canvas and After Effects' default projects do, to match designs made there; `render_3d` still lights in linear light.",
        "type": "string",
        "enum": ["linear", "srgb"],
        "default": "linear"
    })
}

/// A composition a `clip` plays. A template without `render_settings` takes the root's size, and
/// without `timeline` the root's timeline; a `timeline` without `fps` takes the root's fps.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplateJson {
    #[serde(default, deserialize_with = "present")]
    render_settings: Option<Object<RenderSettingsJson>>,
    #[serde(default, deserialize_with = "present")]
    timeline: Option<Object<TimelineJson>>,
    #[serde(default)]
    props: BTreeMap<String, Object<PropDefJson>>,
    #[serde(default, deserialize_with = "present")]
    audio: Option<Object<AudioJson>>,
    nodes: Vec<Object<NodeJson>>,
    connections: Vec<Object<ConnectionJson>>,
}

#[cfg(feature = "metadata")]
impl TemplateJson {
    fn schema() -> Value {
        json!({
            "x-lumen-type": "CompositionTemplate",
            "description": "A composition a `clip` plays. Without `render_settings` it takes the root's size, and without `timeline` the root's timeline; a `timeline` without `fps` takes the root's fps.",
            "type": "object",
            "required": ["nodes", "connections"],
            "properties": {
                "render_settings": { "$ref": "#/$defs/renderSettings" },
                "timeline": { "$ref": "#/$defs/timeline" },
                "audio": { "$ref": "#/$defs/audio" },
                "props": {
                    "description": "Props that `prop('name')` reads inside the template, set per `clip`.",
                    "type": "object",
                    "additionalProperties": { "$ref": "#/$defs/compositionProp" }
                },
                "nodes": { "type": "array", "items": { "$ref": "#/properties/nodes/items" } },
                "connections": {
                    "type": "array",
                    "items": { "$ref": "#/$defs/connection" }
                }
            },
            "additionalProperties": false
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PropDefJson {
    #[serde(rename = "type")]
    kind: PropTypeJson,
    /// The kind of media an `asset` prop holds.
    #[serde(rename = "kind", default, deserialize_with = "present")]
    asset: Option<AssetPropKindJson>,
    #[serde(default, deserialize_with = "present")]
    default: Option<Value>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum PropTypeJson {
    String,
    Number,
    Color,
    Vec2,
    Vec3,
    Asset,
}

/// The kinds of media an asset prop can hold, which [`crate::composition::ASSET_PROP_KINDS`] lists.
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum AssetPropKindJson {
    Image,
    Video,
    Audio,
    Model,
    Environment,
    Lut,
}

impl AssetPropKindJson {
    fn kind(self) -> AssetKind {
        match self {
            Self::Image => AssetKind::Image,
            Self::Video => AssetKind::Video,
            Self::Audio => AssetKind::Audio,
            Self::Model => AssetKind::Model,
            Self::Environment => AssetKind::Environment,
            Self::Lut => AssetKind::Lut,
        }
    }
}

impl PropDefJson {
    /// The declared kind, or the field at fault and why: an `asset` prop names the `kind` of
    /// media it holds and has no default, and other props have no `kind`.
    fn kind(&self) -> Result<PropKind, (&'static str, String)> {
        let kind = match (self.kind, self.asset) {
            (PropTypeJson::Asset, Some(asset)) => PropKind::Asset(asset.kind()),
            (PropTypeJson::Asset, None) => {
                return Err((
                    "type",
                    "an asset prop names the `kind` of media it holds".to_string(),
                ));
            }
            (_, Some(_)) => {
                return Err(("kind", "only an asset prop has a `kind`".to_string()));
            }
            (PropTypeJson::String, None) => PropKind::String,
            (PropTypeJson::Number, None) => PropKind::Number,
            (PropTypeJson::Color, None) => PropKind::Color,
            (PropTypeJson::Vec2, None) => PropKind::Vec2,
            (PropTypeJson::Vec3, None) => PropKind::Vec3,
        };
        if matches!(kind, PropKind::Asset(_)) && self.default.is_some() {
            return Err((
                "default",
                "an asset prop has no default; each clip that plays the template binds it"
                    .to_string(),
            ));
        }
        Ok(kind)
    }
}

#[cfg(feature = "metadata")]
impl PropDefJson {
    fn schema() -> Value {
        let declaration = |kind: &str, default: Value| {
            json!({
                "type": "object",
                "required": ["type"],
                "properties": { "type": { "const": kind }, "default": default },
                "additionalProperties": false
            })
        };
        json!({
            "x-lumen-type": "CompositionPropDeclaration",
            "description": "A template prop's type and the value clips that don't set it get. Without a default it is empty, 0, transparent, [0, 0] or [0, 0, 0]. An `asset` prop holds the name of a media file of its `kind`, which the template's media sources read with a bare `=prop('name')`. It has no default: every clip that plays the template binds it to a name, or forwards an asset prop of the same kind.",
            "oneOf": [
                declaration("string", json!({ "type": "string" })),
                declaration("number", json!({ "type": "number" })),
                declaration("color", json!({ "$ref": "#/$defs/color" })),
                declaration("vec2", json!({ "$ref": "#/$defs/vec2" })),
                declaration("vec3", json!({ "$ref": "#/$defs/vec3" })),
                {
                    "type": "object",
                    "required": ["type", "kind"],
                    "properties": {
                        "type": { "const": "asset" },
                        "default": {
                            "description": "An asset prop has no default; each clip that plays the template binds it.",
                            "not": {}
                        },
                        "kind": {
                            "type": "string",
                            "enum": crate::composition::ASSET_PROP_KINDS.map(AssetKind::name)
                        }
                    },
                    "additionalProperties": false
                }
            ]
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeJson {
    #[serde(deserialize_with = "whole_u64")]
    id: u64,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, deserialize_with = "present")]
    params: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectionJson {
    #[serde(deserialize_with = "whole_u64")]
    from_node: u64,
    /// `output`, the default, when omitted.
    #[serde(default, deserialize_with = "present")]
    from_port: Option<String>,
    #[serde(deserialize_with = "whole_u64")]
    to_node: u64,
    to_port: String,
    /// A name the source `render_3d` lists in `mattes`, whose channel of its `matte` output the
    /// target's `mask` reads.
    #[serde(default, deserialize_with = "present")]
    matte: Option<String>,
}

#[cfg(feature = "metadata")]
impl ConnectionJson {
    fn schema() -> Value {
        json!({
            "x-lumen-type": "Connection",
            "type": "object",
            "required": ["from_node", "to_node", "to_port"],
            "properties": {
                "from_node": { "type": "integer", "minimum": 0 },
                "from_port": {
                    "description": "The output of `from_node` to read: `output`, every node's default and what an omitted `from_port` reads, or one of the outputs its kind names beside it, which the node kind's `x-lumen-outputs` lists.",
                    "type": "string"
                },
                "to_node": { "type": "integer", "minimum": 0 },
                "to_port": { "type": "string" },
                "matte": {
                    "description": "Reads one matte of a `render_3d`'s `matte` output by a name its `mattes` lists, with `from_port` `matte`, into the `mask` of a `merge` or `lens_blur`. It sets the target's `mask_mode` to the name's channel, `red`, `green`, `blue` or `alpha` by its place in `mattes`; a target that sets `mask_mode` to another channel, or a name `mattes` doesn't list, fails the composition when it loads.",
                    "type": "string",
                    "minLength": 1
                }
            },
            "additionalProperties": false
        })
    }
}

/// `/audio/clips/0/gain` as `audio.clips[0].gain`, as document errors name values.
pub(crate) fn dotted(pointer: &str) -> String {
    let mut path = String::new();
    for segment in pointer.split('/').skip(1) {
        if segment.bytes().all(|byte| byte.is_ascii_digit()) {
            path.push_str(&format!("[{segment}]"));
        } else {
            if !path.is_empty() {
                path.push('.');
            }
            path.push_str(segment);
        }
    }
    path
}

/// An optional key that must hold a value when it is there, so `null` fails as the schema says.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

/// Reads a `u32`, accepting whole floats such as `1.0` like JSON Schema does.
fn whole_u32<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    whole(deserializer, u64::from(u32::MAX)).map(|whole| whole as u32)
}

/// Reads a `u64`, accepting whole floats such as `1.0` like JSON Schema does.
pub(crate) fn whole_u64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    whole(deserializer, u64::MAX)
}

/// Reads a whole `u32`, or an `=expression` for timing.
fn whole_u32_or_timing<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<TimingJson<u64>, D::Error> {
    let max = u64::from(u32::MAX);
    match Value::deserialize(deserializer)? {
        Value::String(text) => match classify_string(&text) {
            Some(StringParam::Expression(source)) => Ok(TimingJson::Expr(source.to_string())),
            _ => Err(D::Error::custom(format!(
                "must be a whole number from 0 to {max} or an `=expression`, got \"{text}\""
            ))),
        },
        value => whole(value, max)
            .map(TimingJson::Value)
            .map_err(D::Error::custom),
    }
}

/// Reads a whole number from 0 to `max`.
fn whole<'de, D: Deserializer<'de>>(deserializer: D, max: u64) -> Result<u64, D::Error> {
    let number = Number::deserialize(deserializer)?;
    let whole = match number.as_u64() {
        Some(integer) => Some(integer),
        // `u64::MAX as f64` rounds up to 2^64, which the exclusive bound leaves out.
        None => number.as_f64().and_then(|float| {
            (float.fract() == 0.0 && (0.0..u64::MAX as f64).contains(&float))
                .then_some(float as u64)
        }),
    };
    whole.filter(|whole| *whole <= max).ok_or_else(|| {
        D::Error::custom(format!(
            "must be a whole number from 0 to {max}, got {number}"
        ))
    })
}

/// The schema of the document root without its nodes: `properties.nodes.items` is left for the
/// caller, which knows the node kinds.
#[cfg(feature = "metadata")]
pub fn root_schema() -> Value {
    DocumentJson::schema()
}

/// The `$defs` the root schema refers to, in the order the schema lists them.
#[cfg(feature = "metadata")]
pub fn schema_defs() -> Vec<(&'static str, Value)> {
    let mut defs = vec![
        ("timeline", TimelineJson::schema()),
        ("renderSettings", RenderSettingsJson::schema()),
        ("blendSpace", blend_space_schema()),
        ("compositionTemplate", TemplateJson::schema()),
        ("compositionProp", PropDefJson::schema()),
        ("connection", ConnectionJson::schema()),
    ];
    defs.extend(audio::schema_defs());
    defs
}

/// Why a document isn't a composition: its errors, at most [`MAX_DIAGNOSTICS`] of them, each
/// with its path in the document.
#[derive(Debug, Clone)]
pub struct ParseError {
    diagnostics: Vec<Diagnostic>,
}

impl ParseError {
    fn new(document: &Value, mut errors: Vec<LumenError>) -> Self {
        errors.truncate(MAX_DIAGNOSTICS);
        Self {
            diagnostics: errors
                .iter()
                .map(|error| Diagnostic::from_error(error, document))
                .collect(),
        }
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn into_diagnostics(self) -> Vec<Diagnostic> {
        self.diagnostics
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, diagnostic) in self.diagnostics.iter().enumerate() {
            if index > 0 {
                f.write_str("; ")?;
            }
            f.write_str(&diagnostic.message)?;
        }
        Ok(())
    }
}

impl std::error::Error for ParseError {}

/// Parse a JSON string into a [`Composition`].
pub fn parse(json: &str) -> Result<Composition, ParseError> {
    parse_value(&read_document(json)?)
}

/// Reads a JSON document, skipping a UTF-8 byte-order mark at its start, as [`parse`] does.
pub fn read_document(json: &str) -> Result<Value, ParseError> {
    read_json(json).map_err(|error| ParseError::new(&Value::Null, vec![error]))
}

/// Parse a [`serde_json::Value`] into a [`Composition`]. A `media_*` read fails: nothing gives
/// metadata.
pub fn parse_value(root: &Value) -> Result<Composition, ParseError> {
    parse_value_with_metadata(root, &mut no_metadata)
}

fn no_metadata(name: &str, _: AssetKind) -> Result<MediaMetadata, MediaError> {
    Err(MediaError::source_not_found(
        name,
        "its metadata is not available: nothing gives media",
    ))
}

/// [`parse_value`], with `metadata` giving the metadata of each declared asset the composition's
/// `media_*` calls read, as the asset's declared kind. It is asked once for each such asset and
/// for no other.
pub fn parse_value_with_metadata(
    root: &Value,
    metadata: &mut dyn FnMut(&str, AssetKind) -> Result<MediaMetadata, MediaError>,
) -> Result<Composition, ParseError> {
    load(root, Metadata::Read(metadata), None)
        .map(|loaded| loaded.composition)
        .map_err(|errors| ParseError::new(root, errors))
}

/// [`parse_value_with_metadata`] with the metadata of each asset as `store` resolves it as its
/// declared kind. Media that fails to resolve fails as it would in a render.
pub fn parse_value_with_store(
    root: &Value,
    store: &dyn MediaStore,
) -> Result<Composition, ParseError> {
    parse_value_with_metadata(root, &mut |name, kind| {
        MediaMetadata::read(store, name, kind)
    })
}

/// Reads a JSON document, skipping a UTF-8 byte-order mark at its start.
fn read_json(json: &str) -> Result<Value, LumenError> {
    serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json)).map_err(|error| {
        DocumentError::Syntax {
            details: error.to_string(),
        }
        .into()
    })
}

/// The root's load expressions, as [`CompositionBuilder::load_expressions`] holds them: each
/// with the value it sets.
type Loads = Vec<(Target, Expression)>;

/// Where a load gets the metadata of the assets the composition's `media_*` calls read.
enum Metadata<'a> {
    /// From the host, by the asset's name and declared kind.
    Read(&'a mut dyn FnMut(&str, AssetKind) -> Result<MediaMetadata, MediaError>),
    /// Nowhere, for [`check_before_media`] and [`dependencies`], whose composition never renders
    /// as it is, and for a [`PreparedComposition`], which loads the metadata later. The load
    /// expressions that read metadata keep the smallest value they could give, and nothing
    /// evaluates the calls.
    Unchecked,
}

/// What [`load`] gives: the composition, the assets whose metadata it reads, and the constant
/// expressions a load without that metadata left unchecked.
struct Loaded {
    composition: Composition,
    reads: BTreeMap<String, MetadataRead>,
    unchecked: Vec<MetadataCheck>,
}

/// Reads `root` in phases, each reporting every error it finds: the document's shape, the
/// functions, every graph's nodes, every graph's connections, the assets the `media_*` calls
/// read, their metadata and the load expressions, then [`CompositionBuilder::build`]. A phase
/// with errors ends the load, since later phases would only repeat them.
fn load(
    root: &Value,
    metadata: Metadata<'_>,
    record: Option<&mut crate::media::RecordUse<'_>>,
) -> Result<Loaded, Vec<LumenError>> {
    check_schema_version(root).map_err(|error| vec![error])?;
    check_template_count(root).map_err(|error| vec![error])?;
    let Object(document): Object<DocumentJson> =
        serde_path_to_error::deserialize(root).map_err(|error| {
            let pointer = error
                .path()
                .iter()
                .filter_map(|segment| match segment {
                    serde_path_to_error::Segment::Seq { index } => Some(format!("/{index}")),
                    serde_path_to_error::Segment::Map { key } => {
                        Some(format!("/{}", crate::diagnostic::escape(key)))
                    }
                    serde_path_to_error::Segment::Enum { .. }
                    | serde_path_to_error::Segment::Unknown => None,
                })
                .collect();
            vec![
                DocumentError::Invalid {
                    at: At::default(),
                    pointer,
                    details: error.to_string(),
                }
                .into(),
            ]
        })?;
    let mut errors = Vec::new();
    let function_scope = FunctionScope::enter(&document.functions)
        .map_err(|error| vec![DocumentError::Function { error }.into()])?;
    let mut loads = Vec::new();
    let timeline = document
        .timeline
        .settings(DEFAULT_FPS, Some(&mut loads), &mut errors);
    let render_settings = document.render_settings.settings();
    let mut graph = build_nodes(&document.nodes, &mut errors);
    let mut templates = BTreeMap::new();
    for (name, template) in &document.compositions {
        if name.len() > MAX_TEMPLATE_NAME_BYTES {
            errors.push(
                DocumentError::Invalid {
                    at: At::default(),
                    pointer: "/compositions".to_string(),
                    details: format!(
                        "a name in `compositions` is {} bytes long; the most is \
                         {MAX_TEMPLATE_NAME_BYTES}",
                        name.len()
                    ),
                }
                .into(),
            );
        }
        let built = in_template(name, &mut errors, |errors| {
            build_template(template, &timeline, &render_settings, errors)
        });
        templates.insert(name.clone(), built);
    }
    let audio = document
        .audio
        .as_ref()
        .map(|audio| audio_timeline(audio, Some(&mut loads), &mut errors));
    drop(function_scope);
    end_phase(&mut errors)?;

    connect(
        &mut graph,
        &document.nodes,
        &document.connections,
        &mut errors,
    );
    for (name, template) in &document.compositions {
        let graph = &mut templates.get_mut(name).expect("built above").scene.graph;
        in_template(name, &mut errors, |errors| {
            connect(graph, &template.nodes, &template.connections, errors)
        });
    }
    end_phase(&mut errors)?;

    let mut builder = CompositionBuilder {
        scene: Scene {
            graph,
            timeline,
            render_settings,
        },
        assets: document.assets,
        audio,
        compositions: templates,
        shaders: document.shaders,
        blend_space: document.blend_space,
        metadata: None,
        load_expressions: loads,
    };
    let mut discovered = MetadataReads::default();
    let checked = check_assets(&builder, Some(&mut discovered), record);
    end_phase(&mut discovered.errors)?;
    let reads = discovered.reads;
    builder.apply_metadata(&reads, metadata)?;
    let (composition, unchecked) = builder.build_with_assets(Some(checked))?;
    Ok(Loaded {
        composition,
        reads,
        unchecked,
    })
}

fn in_template<T>(
    name: &str,
    errors: &mut Vec<LumenError>,
    f: impl FnOnce(&mut Vec<LumenError>) -> T,
) -> T {
    let mut template_errors = Vec::new();
    let value = f(&mut template_errors);
    errors.extend(
        template_errors
            .into_iter()
            .map(|error| error.in_template(name)),
    );
    value
}

impl Metadata<'_> {
    fn read(
        self,
        reads: &BTreeMap<String, MetadataRead>,
    ) -> Result<Option<AssetMetadata>, Vec<LumenError>> {
        let Self::Read(read) = self else {
            return Ok(reads.is_empty().then(AssetMetadata::new));
        };
        let mut errors = Vec::new();
        let mut table = AssetMetadata::new();
        for (name, MetadataRead { kind, reads }) in reads {
            let located = |error: MediaError, at: &MediaLocation| {
                LumenError::from(error.used_as(&[*kind], || at.clone()))
            };
            match read(name, *kind) {
                Ok(metadata) => {
                    for (builtin, at) in reads {
                        if let Err(what) = metadata.value(*builtin) {
                            let error =
                                MediaError::decode(name, format!("its metadata has no {what}"));
                            errors.push(located(error, at));
                        }
                    }
                    table.insert(name.clone(), metadata);
                }
                Err(error) => errors.push(located(error, &reads[0].1)),
            }
        }
        end_phase(&mut errors)?;
        Ok(Some(table))
    }
}

impl CompositionBuilder {
    /// Preflight uses a positive placeholder for durations that need missing metadata.
    fn apply_metadata(
        &mut self,
        reads: &BTreeMap<String, MetadataRead>,
        metadata: Metadata<'_>,
    ) -> Result<(), Vec<LumenError>> {
        self.metadata = metadata.read(reads)?;
        let ctx = self.scene.load_context(self.metadata.as_ref());
        let mut errors = Vec::new();
        for &(target, ref expression) in &self.load_expressions {
            let value = if ctx.metadata.is_none() && timing::reads_metadata(expression) {
                1.0
            } else {
                match target.value(expression, &ctx) {
                    Ok(value) => value,
                    Err(error) => {
                        errors.push(error);
                        continue;
                    }
                }
            };
            match target {
                Target::Duration => self.scene.timeline.duration_frames = value as u32,
                Target::ClipDuration(index) => {
                    let clip = &mut (self.audio.as_mut())
                        .expect("the clip is in the root's audio")
                        .clips[index];
                    if let AudioContent::Media(media) = &mut clip.content {
                        media.duration_seconds = value;
                    }
                }
            }
        }
        let duration_frames = self.scene.timeline.duration_frames;
        for template in self.compositions.values_mut() {
            if !template.has_duration {
                template.scene.timeline.duration_frames = duration_frames;
            }
        }
        end_phase(&mut errors)
    }
}

fn end_phase(errors: &mut Vec<LumenError>) -> Result<(), Vec<LumenError>> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(std::mem::take(errors))
    }
}

/// The longest name a template in `compositions` may have. Whatever lists a composition's parts
/// repeats the name for each, so it is kept short.
const MAX_TEMPLATE_NAME_BYTES: usize = 256;

/// The most templates `compositions` may declare. Each costs far more to load than its JSON, so
/// a document with many is rejected before they are read.
const MAX_TEMPLATES: usize = 1024;

fn check_template_count(root: &Value) -> Result<(), LumenError> {
    match root.get("compositions") {
        Some(Value::Object(templates)) if templates.len() > MAX_TEMPLATES => {
            Err(DocumentError::Invalid {
                at: At::default(),
                pointer: "/compositions".to_string(),
                details: format!(
                    "`compositions` declares {} templates; the most is {MAX_TEMPLATES}",
                    templates.len()
                ),
            }
            .into())
        }
        _ => Ok(()),
    }
}

fn check_schema_version(root: &Value) -> Result<(), LumenError> {
    let details = match root.get("lumenSchemaVersion") {
        None => return Ok(()),
        Some(Value::String(version)) if reads_schema_version(version) => return Ok(()),
        Some(Value::String(version)) => format!(
            "this composition declares schema version {version}; this engine reads \
             {SCHEMA_VERSION}, so it was written for a different Lumen version"
        ),
        Some(_) => format!(
            "`lumenSchemaVersion` must be a string such as \"{SCHEMA_VERSION}\", the Lumen \
             version the composition was written for"
        ),
    };
    Err(DocumentError::SchemaVersion { details }.into())
}

/// Whether `version` is [`SCHEMA_VERSION`], or that `major.minor` with a numeric patch.
fn reads_schema_version(version: &str) -> bool {
    version == SCHEMA_VERSION
        || version
            .strip_prefix(SCHEMA_VERSION)
            .and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(|patch| !patch.is_empty() && patch.bytes().all(|b| b.is_ascii_digit()))
}

fn json_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

/// Builds the nodes of the root or of a template, adding what's wrong with each to `errors`.
fn build_nodes(nodes: &[Object<NodeJson>], errors: &mut Vec<LumenError>) -> Graph {
    let mut graph = Graph::new();
    let mut ids = std::collections::HashSet::new();
    for (index, node) in nodes.iter().enumerate() {
        let id = NodeId::new(node.id);
        if !ids.insert(id) {
            errors.push(
                DocumentError::DuplicateNodeId {
                    at: At::node(id),
                    index,
                }
                .into(),
            );
            continue;
        }
        let params = match &node.params {
            None => None,
            Some(Value::Object(params)) => Some(params),
            Some(other) => {
                errors.push(
                    DocumentError::ParamsNotObject {
                        at: At::param(id, ""),
                        kind: node.kind.clone(),
                        got: json_type(other),
                    }
                    .into(),
                );
                continue;
            }
        };
        #[cfg(not(feature = "3d"))]
        if let Some(kind) = NodeKind::unsupported_3d_kind(&node.kind) {
            errors.push(
                GraphValidationError::No3dSupport {
                    at: At::node(id),
                    kind,
                }
                .into(),
            );
            continue;
        }
        let node_kind = match NodeKind::from_json(&node.kind, id, params) {
            Ok(node_kind) => node_kind,
            Err(node_errors) => {
                errors.extend(node_errors.into_iter().map(LumenError::from));
                continue;
            }
        };
        // A problem with what an instance node's data or count reads is reported on its own.
        let read_problem = match &node_kind {
            NodeKind::Instance2d(instance) => instance.data_read_problem().or_else(|| {
                count_read_problem(&instance.params.count).map(|details| ("count", details))
            }),
            #[cfg(feature = "3d")]
            NodeKind::Instance3d(instance) => {
                count_read_problem(&instance.params.count).map(|details| ("count", details))
            }
            _ => None,
        };
        let invalid = match read_problem {
            Some(problem) => vec![problem],
            None => node_kind.literal_param_errors(),
        };
        if !invalid.is_empty() {
            errors.extend(invalid.into_iter().map(|(param, details)| {
                DocumentError::InvalidParam {
                    at: At::param(id, param),
                    details,
                }
                .into()
            }));
            continue;
        }
        graph.nodes.insert(id, node_kind);
        graph.positions.insert(id, index);
    }
    graph
}

/// Writes each connection into its target node, adding the ones that can't be made to `errors`.
/// `nodes` are the graph's nodes as the document writes them.
fn connect(
    graph: &mut Graph,
    nodes: &[Object<NodeJson>],
    connections: &[Object<ConnectionJson>],
    errors: &mut Vec<LumenError>,
) {
    for (index, connection) in connections.iter().enumerate() {
        let from_node = NodeId::new(connection.from_node);
        let to_node = NodeId::new(connection.to_node);
        let to_port = &connection.to_port;
        if let Some(name) = &connection.matte
            && let Err(details) = read_matte_by_name(graph, nodes, connection, name)
        {
            errors.push(
                DocumentError::Connection {
                    at: At::default(),
                    index,
                    from_node,
                    to_node,
                    to_port: to_port.clone(),
                    error: Box::new(GraphValidationError::InvalidMatte {
                        at: At::node(to_node),
                        details,
                    }),
                }
                .into(),
            );
            continue;
        }
        // A missing source node is the connection's error, which `connect` reports.
        let source = graph.nodes.get(&from_node);
        let from_port = match (&connection.from_port, source) {
            (Some(name), Some(source)) => match source.output_port(name) {
                Some(port) => port,
                None => {
                    errors.push(
                        GraphValidationError::InvalidFromPort(Box::new(InvalidFromPort {
                            at: At::default(),
                            index: Some(index),
                            from_node,
                            port: FromPort::Name(name.as_str().into()),
                            outputs: source.output_port_defs(),
                        }))
                        .into(),
                    );
                    continue;
                }
            },
            _ => OutputPort::DEFAULT,
        };
        let connected = graph.connect(Connection {
            from_node,
            from_port,
            to_node,
            to_port: to_port.clone(),
        });
        if let Err(LumenError::GraphValidation(error)) = connected {
            errors.push(
                DocumentError::Connection {
                    at: At::default(),
                    index,
                    from_node,
                    to_node,
                    to_port: to_port.clone(),
                    error: Box::new(error),
                }
                .into(),
            );
        }
    }
}

/// The `mask_mode` each channel of a `render_3d`'s `matte` output is read by, in channel order.
const MATTE_CHANNEL_MODES: [(&str, MaskModeDelegate); 4] = [
    ("red", MaskModeDelegate::Red),
    ("green", MaskModeDelegate::Green),
    ("blue", MaskModeDelegate::Blue),
    ("alpha", MaskModeDelegate::Alpha),
];

/// Sets the `mask_mode` of the target of `connection`, which reads matte `name` of its source, to
/// the channel the source's `mattes` gives the name, or says why it can't. The packed `matte`
/// output stays as it is; only the target's choice of channel follows the name.
fn read_matte_by_name(
    graph: &mut Graph,
    nodes: &[Object<NodeJson>],
    connection: &ConnectionJson,
    name: &str,
) -> Result<(), String> {
    let from_node = NodeId::new(connection.from_node);
    let to_node = NodeId::new(connection.to_node);
    let names = match graph.nodes.get(&from_node) {
        // A missing node is the error the connection reports once it is made.
        None => return Ok(()),
        Some(source) => source.matte_names().ok_or_else(|| {
            format!(
                "matte `{name}` is read by name from a `render_3d`, and node {from_node} is a \
                 `{}`",
                source.kind_name()
            )
        })?,
    };
    if connection.from_port.as_deref() != Some("matte") {
        return Err(format!(
            "matte `{name}` is a channel of the `matte` output, so `from_port` must be `matte`"
        ));
    }
    let channel = names
        .iter()
        .position(|listed| listed == name)
        .ok_or_else(|| {
            let listed: Vec<_> = names.iter().map(|listed| format!("`{listed}`")).collect();
            match listed.is_empty() {
                true => format!("node {from_node} lists no `mattes`, so it has no matte `{name}`"),
                false => format!(
                    "node {from_node} has no matte `{name}`; its `mattes` are {}",
                    listed.join(", ")
                ),
            }
        })?;
    let (mode_name, mode) = &MATTE_CHANNEL_MODES[channel];
    let written = graph
        .position(to_node)
        .and_then(|position| nodes[position].params.as_ref())
        .and_then(|params| params.get("mask_mode"));
    let Some(target) = graph.nodes.get_mut(&to_node) else {
        return Ok(());
    };
    let kind = target.kind_name();
    let mask_mode = match (connection.to_port.as_str(), target.mask_mode_mut()) {
        ("mask", Some(mask_mode)) => mask_mode,
        _ => {
            return Err(format!(
                "a matte read by name feeds the `mask` of a node with a `mask_mode`, such as \
                 `merge` or `lens_blur`, not `{}` of a `{kind}`",
                connection.to_port
            ));
        }
    };
    if let Some(written) = written
        && written.as_str() != Some(mode_name)
    {
        return Err(format!(
            "matte `{name}` is the {mode_name} channel of node {from_node}'s `matte` output, \
             and node {to_node} sets `mask_mode` to {written}; leave `mask_mode` out or set it \
             to `{mode_name}`"
        ));
    }
    *mask_mode = mode.clone();
    Ok(())
}

fn build_template(
    template: &TemplateJson,
    root_timeline: &TimelineSettings,
    root_settings: &RenderSettings,
    errors: &mut Vec<LumenError>,
) -> CompositionTemplate {
    let timeline = template.timeline.as_ref().map_or_else(
        || root_timeline.clone(),
        |timeline| timeline.settings(root_timeline.fps(), None, errors),
    );
    let render_settings = template
        .render_settings
        .as_ref()
        .map_or_else(|| root_settings.clone(), |settings| settings.settings());
    let mut props = BTreeMap::new();
    for (name, def) in &template.props {
        let kind = def.kind().unwrap_or_else(|(field, details)| {
            errors.push(
                GraphValidationError::InvalidSettings {
                    at: At::default(),
                    field: format!("/props/{}/{field}", crate::diagnostic::escape(name)),
                    details: format!("prop `{name}`: {details}"),
                }
                .into(),
            );
            PropKind::String
        });
        let default = match &def.default {
            Some(_) if matches!(kind, PropKind::Asset(_)) => kind.zero(),
            Some(value) => kind.literal(value).unwrap_or_else(|error| {
                errors.push(
                    GraphValidationError::InvalidSettings {
                        at: At::default(),
                        field: format!("/props/{}/default", crate::diagnostic::escape(name)),
                        details: format!("prop `{name}` default: {error}"),
                    }
                    .into(),
                );
                kind.zero()
            }),
            None => kind.zero(),
        };
        props.insert(name.clone(), PropDef { kind, default });
    }
    CompositionTemplate {
        has_duration: template.timeline.is_some(),
        scene: Scene {
            graph: build_nodes(&template.nodes, errors),
            timeline,
            render_settings,
        },
        props,
        audio: template
            .audio
            .as_ref()
            .map(|audio| audio_timeline(audio, None, errors)),
    }
}

#[cfg(test)]
mod metadata_tests;
#[cfg(test)]
mod tests;
