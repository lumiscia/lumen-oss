//! JSON deserialization for Lumen compositions.
//!
//! Parses a JSON object into a [`Composition`] containing a validated [`Graph`]
//! of renderer-agnostic nodes and connections. The `*Json` structs are the shape of the document;
//! [`CompositionBuilder::build`] checks what their values mean.
//!
//! # Modules
//!
//! - `evaluate` — one param of a node, evaluated at a frame
//! - `property` — the JSON forms params share: a leading `=`, whole numbers and colors
//! - `timing` — load expressions, which set root values once when a composition loads

mod evaluate;
mod property;
pub(crate) mod timing;

use timing::{LoadExpression, Target};

use std::{borrow::Cow, collections::BTreeMap, fmt, marker::PhantomData, ops::Deref};

use serde::{
    Deserialize, Deserializer,
    de::{Error as _, MapAccess, Visitor, value::MapAccessDeserializer},
};
#[cfg(feature = "metadata")]
use serde_json::json;
use serde_json::{Number, Value};

use crate::node::count_read_problem;
use crate::{
    audio::{
        AudioClip, AudioContent, AudioGain, AudioTimeline, AudioTrack, CompositionAudio, FadeCurve,
        MediaAudio, RangeEnd,
    },
    composition::{
        BlendSpace, Composition, CompositionBuilder, CompositionTemplate, MetadataRead, PropDef,
        PropKind, RenderSettings, Scene, TimelineSettings, metadata_reads,
    },
    diagnostic::{Diagnostic, MAX_DIAGNOSTICS},
    error::{
        At, DocumentError, FromPort, GraphValidationError, InvalidFromPort, LumenError, MediaError,
        Warning, WarningKind,
    },
    expr::{ExpressionContext, FunctionScope},
    gpu::frame_graph::RecordNode,
    graph::{Connection, Graph},
    media::{
        AssetKind, AssetMetadata, Found, MediaInventory, MediaLocation, MediaMetadata, MediaStore,
        SourceChecker,
    },
    node::{
        ClipProps, Deferred, Node, NodeId, NodeKind, OutputPort,
        compositing::{clip::PLAY_TO_END, merge::MaskModeDelegate},
    },
};

pub use evaluate::{EvaluateRequest, evaluate_param};
pub(crate) use property::{
    StringParam, classify_string, expression_unsupported, integer_mismatch, integral_i64,
    reject_expression,
};
pub use property::{parse_color, try_parse_color};

const DEFAULT_FPS: f64 = 30.0;

/// The `major.minor` of the Lumen release line this engine reads. A composition's
/// `lumenSchemaVersion` must name it, as `major.minor` or `major.minor.patch`.
pub const SCHEMA_VERSION: &str = "0.7";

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
        loads: Option<&mut Vec<LoadExpression>>,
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
    fn value(
        &self,
        target: Target,
        loads: Option<&mut Vec<LoadExpression>>,
        errors: &mut Vec<LumenError>,
    ) -> T {
        let source = match self {
            Self::Value(value) => return *value,
            Self::Expr(source) => source,
        };
        match loads {
            Some(loads) => match LoadExpression::parse(target, source) {
                Ok(load) => loads.push(load),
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AudioJson {
    tracks: Vec<Object<AudioTrackJson>>,
    clips: Vec<Object<AudioClipJson>>,
}

#[cfg(feature = "metadata")]
impl AudioJson {
    fn schema() -> Value {
        json!({
            "x-lumen-type": "AudioTimeline",
            "description": "Audio tracks and clips. A template's audio plays wherever a clip of the timeline places the template.",
            "type": "object",
            "required": ["tracks", "clips"],
            "properties": {
                "tracks": {
                    "type": "array",
                    "items": { "$ref": "#/$defs/audioTrack" }
                },
                "clips": {
                    "type": "array",
                    "items": { "$ref": "#/$defs/audioClip" }
                }
            },
            "additionalProperties": false
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AudioTrackJson {
    id: String,
    /// A label for editors; playback doesn't read it.
    #[serde(rename = "name", default)]
    _name: Option<String>,
    #[serde(default)]
    muted: bool,
    #[serde(default)]
    solo: bool,
    #[serde(default)]
    gain: GainJson,
}

#[cfg(feature = "metadata")]
impl AudioTrackJson {
    fn schema() -> Value {
        json!({
            "x-lumen-type": "AudioTrack",
            "type": "object",
            "required": ["id"],
            "properties": {
                "id": { "type": "string" },
                "name": { "type": "string" },
                "muted": { "type": "boolean" },
                "solo": { "type": "boolean" },
                "gain": GainJson::schema()
            },
            "additionalProperties": false
        })
    }
}

/// An audio clip as the document holds it: a clip of a media file or of a composition, each key
/// read when it is there so a key of the other kind can be named in an error.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AudioClipJson {
    id: String,
    /// A label for editors; playback doesn't read it.
    #[serde(rename = "name", default)]
    _name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    source: Option<String>,
    #[serde(default, deserialize_with = "present")]
    composition: Option<String>,
    track_id: String,
    #[serde(default)]
    gain: GainJson,
    #[serde(default, deserialize_with = "present")]
    fade_in_seconds: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    fade_out_seconds: Option<f64>,
    #[serde(default)]
    fade_in_curve: FadeCurve,
    #[serde(default)]
    fade_out_curve: FadeCurve,
    #[serde(default, deserialize_with = "present")]
    on_end: Option<AudioEndJson>,
    #[serde(default, deserialize_with = "present")]
    start_seconds: Option<f64>,
    #[serde(default, deserialize_with = "some_seconds_or_timing")]
    duration_seconds: Option<TimingJson<f64>>,
    #[serde(default, deserialize_with = "present")]
    range_start_seconds: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    range_end_seconds: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    speed: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    reverse: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pan: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    props: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    start_frame: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    duration_frames: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    range_start_frame: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    range_end_frame: Option<Value>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum AudioEndJson {
    Hide,
    Hold,
    Loop,
    PingPong,
}

impl From<AudioEndJson> for RangeEnd {
    fn from(end: AudioEndJson) -> Self {
        match end {
            AudioEndJson::Hide => Self::Hide,
            AudioEndJson::Hold => Self::Hold,
            AudioEndJson::Loop => Self::Loop,
            AudioEndJson::PingPong => Self::PingPong,
        }
    }
}

impl AudioClipJson {
    /// The keys of one kind of clip that are set, by their names.
    fn media_keys(&self) -> impl Iterator<Item = &'static str> {
        [
            ("start_seconds", self.start_seconds.is_some()),
            ("duration_seconds", self.duration_seconds.is_some()),
            ("range_start_seconds", self.range_start_seconds.is_some()),
            ("range_end_seconds", self.range_end_seconds.is_some()),
            ("speed", self.speed.is_some()),
            ("reverse", self.reverse.is_some()),
            ("pan", self.pan.is_some()),
        ]
        .into_iter()
        .filter_map(|(key, set)| set.then_some(key))
    }

    fn composition_keys(&self) -> impl Iterator<Item = &'static str> {
        [
            ("props", self.props.is_some()),
            ("start_frame", self.start_frame.is_some()),
            ("duration_frames", self.duration_frames.is_some()),
            ("range_start_frame", self.range_start_frame.is_some()),
            ("range_end_frame", self.range_end_frame.is_some()),
        ]
        .into_iter()
        .filter_map(|(key, set)| set.then_some(key))
    }
}

#[cfg(feature = "metadata")]
impl AudioClipJson {
    fn schema() -> Value {
        json!({
            "x-lumen-type": "AudioClip",
            "description": "A clip of a media file, timed in seconds, or a placement of a composition's own audio, timed in frames as a `clip` node places its picture.",
            "oneOf": [
                { "$ref": "#/$defs/mediaAudioClip" },
                { "$ref": "#/$defs/compositionAudioClip" }
            ]
        })
    }

    fn shared_properties() -> serde_json::Map<String, Value> {
        let Value::Object(properties) = json!({
            "id": { "type": "string" },
            "name": { "type": "string" },
            "track_id": { "type": "string" },
            "gain": GainJson::schema(),
            "fade_in_seconds": {
                "description": "Seconds the clip rises from silence over at its start, on `fade_in_curve`.",
                "type": "number",
                "minimum": 0
            },
            "fade_out_seconds": {
                "description": "Seconds the clip falls to silence over at its end, on `fade_out_curve`.",
                "type": "number",
                "minimum": 0
            },
            "fade_in_curve": { "$ref": "#/$defs/audioFadeCurve" },
            "fade_out_curve": { "$ref": "#/$defs/audioFadeCurve" }
        }) else {
            unreachable!("an object literal")
        };
        properties
    }

    fn media_schema() -> Value {
        let mut properties = Self::shared_properties();
        let Value::Object(own) = json!({
            "source": {
                "description": "The name of the media to play. In a template it can be a bare `=prop('name')` of an asset prop that holds audio, or a video whose sound plays.",
                "type": "string"
            },
            "start_seconds": {
                "description": "Seconds into the composition the clip is in where it starts.",
                "type": "number",
                "minimum": 0
            },
            "duration_seconds": {
                "description": "Seconds the clip plays. In the root's audio it can be a timing expression, such as `=media_duration('song.mp3')`, evaluated once before the composition loads; it reads only `fps`, `width`, `height` and the `media_*` functions.",
                "anyOf": [
                    { "type": "number", "exclusiveMinimum": 0 },
                    { "$ref": "#/$defs/expression" }
                ]
            },
            "range_start_seconds": {
                "description": "Seconds into the source where play starts, 0 by default.",
                "type": "number",
                "minimum": 0
            },
            "range_end_seconds": {
                "description": "Seconds into the source where the range ends. Without it the clip plays on through the source.",
                "type": "number",
                "minimum": 0
            },
            "on_end": {
                "description": "What plays once the range runs out: `hide`, silence, by default, or `loop`, the range again, which needs `range_end_seconds`.",
                "type": "string",
                "enum": ["hide", "loop"]
            },
            "speed": {
                "description": "Source time played per second of the clip, 1 by default. The clip resamples its source, so pitch follows speed.",
                "type": "number",
                "exclusiveMinimum": 0
            },
            "reverse": {
                "description": "Plays the range backwards: to `range_end_seconds`, or without it the source the clip covers, `duration_seconds` times `speed` from `range_start_seconds`.",
                "type": "boolean"
            },
            "pan": {
                "description": "Equal-power stereo pan from -1, left, to 1, right, 0 by default, as the Web Audio stereo panner places a stereo source: panning one way folds the other channel in.",
                "type": "number",
                "minimum": -1,
                "maximum": 1
            }
        }) else {
            unreachable!("an object literal")
        };
        properties.extend(own);
        json!({
            "x-lumen-type": "MediaAudioClip",
            "description": "A clip of a media file, timed in seconds, which may be fractional.",
            "type": "object",
            "required": ["id", "source", "track_id", "start_seconds", "duration_seconds"],
            "properties": properties,
            "additionalProperties": false
        })
    }

    fn composition_schema() -> Value {
        let frames = |description: &str| {
            json!({
                "description": description,
                "anyOf": [{ "type": "number" }, { "$ref": "#/$defs/expression" }]
            })
        };
        let mut properties = Self::shared_properties();
        let Value::Object(own) = json!({
            "composition": {
                "description": "The template from `compositions` whose audio timeline plays.",
                "type": "string",
                "minLength": 1
            },
            "props": { "$ref": "#/$defs/clipProps" },
            "start_frame": frames("Frame of the composition the clip is in where it starts, 0 by default. A literal or a value known before the first frame."),
            "duration_frames": frames("Frames it plays for, -1 by default, which plays it to the end of the composition it is in. A literal or a value known before the first frame."),
            "range_start_frame": frames("First frame of the template's audio to play, in the template's frames, 0 by default."),
            "range_end_frame": frames("Template frame the range ends before; the template's end when unset."),
            "on_end": {
                "description": "What plays once the range runs out: `hide` or `hold`, silence, `hide` by default, or `loop`, the range again, which needs the content's length.",
                "type": "string",
                "enum": ["hide", "hold", "loop"]
            }
        }) else {
            unreachable!("an object literal")
        };
        properties.extend(own);
        json!({
            "x-lumen-type": "CompositionAudioClip",
            "description": "A placement of a template's own audio timeline, with the meanings a `clip` node's timing params have: it starts at `start_frame` of the composition it is in and plays the template's audio from `range_start_frame` on the template's clock. A `clip` node of a template is silent; its sound plays only through such a clip.",
            "type": "object",
            "required": ["id", "composition", "track_id"],
            "properties": properties,
            "additionalProperties": false
        })
    }
}

#[cfg(feature = "metadata")]
fn fade_curve_schema() -> Value {
    json!({
        "x-lumen-type": "AudioFadeCurve",
        "description": "A fade's shape, `equal_power` by default: `sin` of the way through it, which keeps the loudness of a crossfade between different sounds. `linear`, and `s_curve`, which eases in and out, keep the level of a crossfade between two takes of the same sound. A clip fading out while another fades in, over the same time on the same curve, crossfades into it.",
        "type": "string",
        "enum": ["equal_power", "linear", "s_curve"],
        "default": "equal_power"
    })
}

/// A gain as the document holds it: a number of at least 0, or an `=expression` parsed once
/// the composition's functions are known.
enum GainJson {
    Value(f32),
    Expr(String),
}

impl Default for GainJson {
    fn default() -> Self {
        Self::Value(1.0)
    }
}

impl<'de> Deserialize<'de> for GainJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let expected = "must be a number of at least 0 or an `=expression`";
        match Value::deserialize(deserializer)? {
            // Negative gains are rejected before narrowing could round them to zero.
            Value::Number(number) => match number.as_f64() {
                Some(gain) if gain < 0.0 => {
                    Err(D::Error::custom(format!("must be at least 0, got {gain}")))
                }
                Some(gain) => Ok(Self::Value(gain as f32)),
                None => Err(D::Error::custom(expected)),
            },
            Value::String(text) => match classify_string(&text) {
                Some(StringParam::Expression(source)) => Ok(Self::Expr(source.to_string())),
                _ => Err(D::Error::custom(format!("{expected}, got \"{text}\""))),
            },
            other => Err(D::Error::custom(format!("{expected}, got {other}"))),
        }
    }
}

#[cfg(feature = "metadata")]
impl GainJson {
    /// An audio track's or clip's gain: a number, or an expression of the composition's time.
    fn schema() -> Value {
        json!({
            "description": "Gain, 1 by default. An expression is evaluated in the time of the composition the audio is in, and reads `frame`, `time`, `fps`, `width`, `height` and props.",
            "anyOf": [
                { "type": "number", "minimum": 0, "maximum": f32::MAX as f64 },
                { "$ref": "#/$defs/expression" }
            ]
        })
    }
}

impl GainJson {
    /// The gain, or the error for the expression at `pointer` that doesn't parse.
    fn gain(&self, pointer: String) -> Result<AudioGain, LumenError> {
        match self {
            Self::Value(gain) => Ok(AudioGain::Value(*gain)),
            Self::Expr(source) => crate::expr::Expression::parse(source)
                .map(AudioGain::Expr)
                .map_err(|error| {
                    let error = error.to_string();
                    let source = crate::expr::quoted_source(source, &error);
                    DocumentError::Invalid {
                        at: At::default(),
                        details: format!("`{}`: `={source}`: {error}", dotted(&pointer)),
                        pointer,
                    }
                    .into()
                }),
        }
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

/// An audio timeline, adding the expressions that don't parse, and the keys a clip of its kind
/// doesn't take, to `errors`. A load expression is added to `loads` at the root, and is an error
/// in a template, which has no `loads`.
fn audio_timeline(
    audio: &AudioJson,
    mut loads: Option<&mut Vec<LoadExpression>>,
    errors: &mut Vec<LumenError>,
) -> AudioTimeline {
    let gain = |gain: &GainJson, pointer: String, errors: &mut Vec<LumenError>| {
        gain.gain(pointer).unwrap_or_else(|error| {
            errors.push(error);
            AudioGain::Value(0.0)
        })
    };
    let tracks = (audio.tracks.iter().enumerate())
        .map(|(index, track)| AudioTrack {
            id: track.id.clone(),
            muted: track.muted,
            solo: track.solo,
            gain: gain(&track.gain, format!("/audio/tracks/{index}/gain"), errors),
        })
        .collect();
    let clips = (audio.clips.iter().enumerate())
        .map(|(index, clip)| AudioClip {
            id: clip.id.clone(),
            track_id: clip.track_id.clone(),
            gain: gain(&clip.gain, format!("/audio/clips/{index}/gain"), errors),
            fade_in_seconds: clip.fade_in_seconds.unwrap_or(0.0),
            fade_out_seconds: clip.fade_out_seconds.unwrap_or(0.0),
            fade_in_curve: clip.fade_in_curve,
            fade_out_curve: clip.fade_out_curve,
            content: audio_content(clip, index, loads.as_deref_mut(), errors),
        })
        .collect();
    AudioTimeline { tracks, clips }
}

/// What clip `index` plays, adding to `errors` the keys its kind doesn't take and the
/// expressions that don't parse.
fn audio_content(
    clip: &AudioClipJson,
    index: usize,
    loads: Option<&mut Vec<LoadExpression>>,
    errors: &mut Vec<LumenError>,
) -> AudioContent {
    let mut invalid = |key: &str, details: String| {
        errors.push(
            GraphValidationError::InvalidAudio {
                at: At::default(),
                field: format!("/audio/clips/{index}/{key}").into(),
                details: format!("clip `{}` {details}", clip.id),
            }
            .into(),
        );
    };
    match (&clip.source, &clip.composition) {
        (Some(source), None) => {
            for key in clip.composition_keys() {
                invalid(
                    key,
                    format!(
                        "plays a media file, which takes no `{key}`; `{key}` is for a clip of a composition"
                    ),
                );
            }
            if matches!(
                clip.on_end,
                Some(AudioEndJson::Hold | AudioEndJson::PingPong)
            ) {
                invalid(
                    "on_end",
                    "plays a media file, whose on_end is `hide` or `loop`".to_string(),
                );
            }
            let (Some(start_seconds), Some(duration)) =
                (clip.start_seconds, &clip.duration_seconds)
            else {
                let missing = [
                    ("start_seconds", clip.start_seconds.is_none()),
                    ("duration_seconds", clip.duration_seconds.is_none()),
                ];
                for (key, _) in missing.into_iter().filter(|(_, missing)| *missing) {
                    invalid(key, format!("plays a media file and needs `{key}`"));
                }
                return AudioContent::Media(MediaAudio {
                    source: Deferred::Value(String::new()),
                    start_seconds: 0.0,
                    duration_seconds: 1.0,
                    range_start_seconds: 0.0,
                    range_end_seconds: None,
                    on_end: RangeEnd::Hide,
                    reverse: false,
                    speed: 1.0,
                    pan: 0.0,
                });
            };
            AudioContent::Media(MediaAudio {
                source: audio_source(source, index, errors),
                start_seconds,
                duration_seconds: duration.value(Target::ClipDuration(index), loads, errors),
                range_start_seconds: clip.range_start_seconds.unwrap_or(0.0),
                range_end_seconds: clip.range_end_seconds,
                on_end: clip.on_end.map_or(RangeEnd::Hide, RangeEnd::from),
                reverse: clip.reverse.unwrap_or(false),
                speed: clip.speed.unwrap_or(1.0),
                pan: clip.pan.unwrap_or(0.0),
            })
        }
        (None, Some(composition)) => {
            if composition.is_empty() {
                invalid(
                    "composition",
                    "names no composition; name the template from `compositions` it plays"
                        .to_string(),
                );
            }
            for key in clip.media_keys() {
                let details = match key {
                    "reverse" => "places a composition, whose audio can't play reversed yet".to_string(),
                    "speed" => "places a composition, which plays at the speed of the composition it is in; retime its audio inside the template".to_string(),
                    "pan" => "places a composition, which takes no `pan`; pan the clips inside the template".to_string(),
                    _ => format!(
                        "places a composition, which is timed in frames and takes no `{key}`"
                    ),
                };
                invalid(key, details);
            }
            let props = match &clip.props {
                None => ClipProps::default(),
                Some(props) => ClipProps::from_json_value(props, "props").unwrap_or_else(|error| {
                    invalid("props", error);
                    ClipProps::default()
                }),
            };
            let mut frames =
                |key: &str, value: Option<&Value>, default: f64| -> Option<Deferred<f64>> {
                    let value = value?;
                    let parsed = match value {
                        Value::Number(number) => number.as_f64().map(Deferred::Value),
                        Value::String(text) => match classify_string(text) {
                            Some(StringParam::Expression(source)) => {
                                match crate::expr::Expression::parse(source) {
                                    Ok(expression) => Some(Deferred::Expr(Box::new(expression))),
                                    Err(error) => {
                                        invalid(key, format!("`{key}`: `={source}`: {error}"));
                                        return Some(Deferred::Value(default));
                                    }
                                }
                            }
                            _ => None,
                        },
                        _ => None,
                    };
                    Some(parsed.unwrap_or_else(|| {
                        invalid(
                            key,
                            format!("`{key}` must be a number or an `=expression`, got {value}"),
                        );
                        Deferred::Value(default)
                    }))
                };
            let start_frame = frames("start_frame", clip.start_frame.as_ref(), 0.0);
            let duration_frames = frames("duration_frames", clip.duration_frames.as_ref(), 0.0);
            let range_start_frame =
                frames("range_start_frame", clip.range_start_frame.as_ref(), 0.0);
            let range_end_frame = frames("range_end_frame", clip.range_end_frame.as_ref(), 1.0);
            AudioContent::Composition(CompositionAudio {
                composition: composition.clone(),
                props,
                start_frame: start_frame.unwrap_or(Deferred::Value(0.0)),
                duration_frames: duration_frames.unwrap_or(Deferred::Value(PLAY_TO_END)),
                range_start_frame: range_start_frame.unwrap_or(Deferred::Value(0.0)),
                range_end_frame,
                on_end: clip.on_end.map_or(RangeEnd::Hide, RangeEnd::from),
            })
        }
        (source, _) => {
            let details = if source.is_some() {
                "sets both `source` and `composition`; a clip plays a media file or a composition"
            } else {
                "sets neither `source` nor `composition`; name the media file or the composition it plays"
            };
            invalid("composition", details.to_string());
            AudioContent::Composition(CompositionAudio {
                composition: String::new(),
                props: ClipProps::default(),
                start_frame: Deferred::Value(0.0),
                duration_frames: Deferred::Value(PLAY_TO_END),
                range_start_frame: Deferred::Value(0.0),
                range_end_frame: None,
                on_end: RangeEnd::Hide,
            })
        }
    }
}

/// An audio clip's `source`: a name, or an `=expression` that validation narrows to a bare
/// prop read. An expression that doesn't parse is added to `errors`.
fn audio_source(source: &str, index: usize, errors: &mut Vec<LumenError>) -> Deferred<String> {
    match classify_string(source) {
        Some(StringParam::Expression(expression)) => {
            match crate::expr::Expression::parse(expression) {
                Ok(parsed) => Deferred::Expr(Box::new(parsed)),
                Err(error) => {
                    let error = error.to_string();
                    let quoted = crate::expr::quoted_source(expression, &error);
                    let pointer = format!("/audio/clips/{index}/source");
                    errors.push(
                        DocumentError::Invalid {
                            at: At::default(),
                            details: format!("`{}`: `={quoted}`: {error}", dotted(&pointer)),
                            pointer,
                        }
                        .into(),
                    );
                    Deferred::Value(String::new())
                }
            }
        }
        Some(StringParam::EscapedLiteral(text)) => Deferred::Value(text.to_string()),
        None => Deferred::Value(source.to_string()),
    }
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

/// Reads an optional number of seconds, or an `=expression` for timing, that must be there when
/// the key is.
fn some_seconds_or_timing<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<TimingJson<f64>>, D::Error> {
    match Value::deserialize(deserializer)? {
        Value::String(text) => match classify_string(&text) {
            Some(StringParam::Expression(source)) => Ok(Some(TimingJson::Expr(source.to_string()))),
            _ => Err(D::Error::custom(format!(
                "must be a number of seconds or an `=expression`, got \"{text}\""
            ))),
        },
        Value::Number(number) => Ok(number.as_f64().map(TimingJson::Value)),
        other => Err(D::Error::custom(format!(
            "must be a number of seconds or an `=expression`, got {other}"
        ))),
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
    vec![
        ("timeline", TimelineJson::schema()),
        ("renderSettings", RenderSettingsJson::schema()),
        ("blendSpace", blend_space_schema()),
        ("compositionTemplate", TemplateJson::schema()),
        ("compositionProp", PropDefJson::schema()),
        ("connection", ConnectionJson::schema()),
        ("audio", AudioJson::schema()),
        ("audioTrack", AudioTrackJson::schema()),
        ("audioClip", AudioClipJson::schema()),
        ("mediaAudioClip", AudioClipJson::media_schema()),
        ("compositionAudioClip", AudioClipJson::composition_schema()),
        ("audioFadeCurve", fade_curve_schema()),
    ]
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
    parse_value_with_metadata(root, &mut |name, _| {
        Err(MediaError::source_not_found(
            name,
            "its metadata is not available: nothing gives media",
        ))
    })
}

/// [`parse_value`], with `metadata` giving the metadata of each declared asset the composition's
/// `media_*` calls read, as the asset's declared kind. It is asked once for each such asset and
/// for no other.
pub fn parse_value_with_metadata(
    root: &Value,
    metadata: &mut dyn FnMut(&str, AssetKind) -> Result<MediaMetadata, MediaError>,
) -> Result<Composition, ParseError> {
    load(root, Metadata::Read(metadata))
        .map(|(composition, _)| composition)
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

/// What a composition needs from its host before it loads, found without reading any media.
#[derive(Debug, Clone)]
pub struct Dependencies {
    pub inventory: MediaInventory,
    /// The declared assets whose metadata its `media_*` calls read, each with its declared kind.
    pub metadata: BTreeMap<String, AssetKind>,
    /// The kind each asset is declared as.
    pub assets: BTreeMap<String, AssetKind>,
}

/// What `root` needs from its host before it loads, for a host that fetches its media only once
/// it knows, or the errors [`parse_value_with_metadata`] would find in it with any metadata. No
/// `media_*` call is evaluated.
pub fn dependencies(root: &Value) -> Result<Dependencies, ParseError> {
    let (composition, metadata) =
        load(root, Metadata::Unchecked).map_err(|errors| ParseError::new(root, errors))?;
    Ok(Dependencies {
        inventory: composition.media_dependencies(),
        metadata: (metadata.into_iter())
            .map(|(name, read)| (name, read.kind))
            .collect(),
        assets: composition.assets().clone(),
    })
}

/// Everything wrong with a composition that can be told without rendering it: its errors, or the
/// warnings of one that parses. `known_font` says whether the host can resolve a font family, and
/// `sources` checks the media sources and bound font families the composition holds as literals,
/// such as [`crate::media::BoundSources`] for the names a host binds to its asset store; without
/// them, fonts and sources aren't checked. A `media_*` call fails as in [`parse_value`]: a host
/// with media checks with [`parse_value_with_store`] and [`check_composition`]. Values set by
/// expressions, and anything that only rendering finds, aren't covered.
pub fn check(
    json: &str,
    known_font: Option<&dyn Fn(&str) -> bool>,
    sources: Option<&dyn SourceChecker>,
) -> Vec<Diagnostic> {
    match read_json(json) {
        Ok(root) => check_value(&root, known_font, sources),
        Err(error) => vec![Diagnostic::from_error(&error, &Value::Null)],
    }
}

/// [`check`] for a [`serde_json::Value`].
pub fn check_value(
    root: &Value,
    known_font: Option<&dyn Fn(&str) -> bool>,
    sources: Option<&dyn SourceChecker>,
) -> Vec<Diagnostic> {
    match parse_value(root) {
        Ok(composition) => check_composition(&composition, root, known_font, sources),
        Err(error) => error.into_diagnostics(),
    }
}

/// [`check`], for a host that fetches its media only after the check, such as a browser, without
/// sources. No `media_*` call is evaluated: a timing value that reads one is taken as 1 so the
/// rest of the document is checked, and the composition is never rendered.
pub fn check_before_media(
    json: &str,
    known_font: Option<&dyn Fn(&str) -> bool>,
) -> Vec<Diagnostic> {
    let root = match read_json(json) {
        Ok(root) => root,
        Err(error) => return vec![Diagnostic::from_error(&error, &Value::Null)],
    };
    match load(&root, Metadata::Unchecked) {
        Ok((composition, _)) => check_composition(&composition, &root, known_font, None),
        Err(errors) => ParseError::new(&root, errors).into_diagnostics(),
    }
}

/// [`check_value`] for a composition already parsed from `root`.
pub fn check_composition(
    composition: &Composition,
    root: &Value,
    known_font: Option<&dyn Fn(&str) -> bool>,
    sources: Option<&dyn SourceChecker>,
) -> Vec<Diagnostic> {
    let mut diagnostics = sources.map_or_else(Vec::new, |sources| {
        source_errors(composition, root, sources)
    });
    if let Some(known_font) = known_font {
        let checked = |family: &str| sources.is_some_and(|sources| sources.checks_font(family));
        diagnostics.extend(font_fallbacks(composition, root, &|family| {
            checked(family) || known_font(family)
        }));
    }
    diagnostics.extend(
        crate::composition::unused_assets(composition)
            .into_iter()
            .map(|name| {
                let warning = Warning {
                    at: At::default(),
                    kind: WarningKind::AssetUnused {
                        name: name.to_string(),
                    },
                };
                let path = format!("/assets/{}", crate::diagnostic::escape(name));
                Diagnostic::from_warning(&warning, path)
            }),
    );
    diagnostics.extend(composition.unused_templates().into_iter().map(|name| {
        let warning = Warning {
            at: At::default(),
            kind: WarningKind::CompositionUnused {
                name: name.to_string(),
            },
        };
        let path = format!("/compositions/{}", crate::diagnostic::escape(name));
        Diagnostic::from_warning(&warning, path)
    }));
    diagnostics.extend(composition.silent_placements().into_iter().map(
        |(template, index, name)| {
            let warning = Warning {
                at: At::default().in_template(template),
                kind: WarningKind::SilentComposition {
                    name: name.to_string(),
                },
            };
            let scene = template.map_or_else(String::new, |template| {
                format!("/compositions/{}", crate::diagnostic::escape(template))
            });
            Diagnostic::from_warning(&warning, format!("{scene}/audio/clips/{index}"))
        },
    ));
    diagnostics.truncate(MAX_DIAGNOSTICS);
    diagnostics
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

/// Where a load gets the metadata of the assets the composition's `media_*` calls read.
enum Metadata<'a> {
    /// From the host, by the asset's name and declared kind.
    Read(&'a mut dyn FnMut(&str, AssetKind) -> Result<MediaMetadata, MediaError>),
    /// Nowhere, for [`check_before_media`] and [`dependencies`], whose composition never renders.
    /// The load expressions that read metadata keep the smallest value they could give, and
    /// nothing evaluates the calls.
    Unchecked,
}

/// Reads `root` in phases, each reporting every error it finds: the document's shape, the
/// functions, every graph's nodes, every graph's connections, the assets the `media_*` calls
/// read, their metadata and the load expressions, then [`CompositionBuilder::build`]. A phase
/// with errors ends the load, since later phases would only repeat them. Gives the composition
/// and the assets whose metadata it reads.
fn load(
    root: &Value,
    metadata: Metadata<'_>,
) -> Result<(Composition, BTreeMap<String, MetadataRead>), Vec<LumenError>> {
    check_schema_version(root).map_err(|error| vec![error])?;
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
        let mut template_errors = Vec::new();
        let built = build_template(template, &timeline, &render_settings, &mut template_errors);
        errors.extend(
            template_errors
                .into_iter()
                .map(|error| error.in_template(name)),
        );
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
        let mut template_errors = Vec::new();
        let graph = &mut templates.get_mut(name).expect("built above").scene.graph;
        connect(
            graph,
            &template.nodes,
            &template.connections,
            &mut template_errors,
        );
        errors.extend(
            template_errors
                .into_iter()
                .map(|error| error.in_template(name)),
        );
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
        load_expressions: (loads.iter())
            .map(|load| (load.target.pointer(), load.expression.clone()))
            .collect(),
    };
    let reads = metadata_reads(&builder)?;
    match metadata {
        Metadata::Read(read) => {
            let mut table = AssetMetadata::new();
            for (name, MetadataRead { kind, reads }) in &reads {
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
            for load in &loads {
                match load.value(&load_context(&builder.scene, Some(&table))) {
                    Ok(value) => set_load_value(&mut builder, load.target, value),
                    Err(error) => errors.push(error),
                }
            }
            end_phase(&mut errors)?;
            builder.metadata = Some(table);
        }
        Metadata::Unchecked => {
            for load in &loads {
                let value = if load.reads_metadata() {
                    Ok(1.0)
                } else {
                    load.value(&load_context(&builder.scene, None))
                };
                match value {
                    Ok(value) => set_load_value(&mut builder, load.target, value),
                    Err(error) => errors.push(error),
                }
            }
            end_phase(&mut errors)?;
        }
    }
    let duration_frames = builder.scene.timeline.duration_frames;
    for template in builder.compositions.values_mut() {
        if !template.has_duration {
            template.scene.timeline.duration_frames = duration_frames;
        }
    }
    builder.build().map(|composition| (composition, reads))
}

/// The context a load expression of the root `scene` is evaluated in.
fn load_context<'a>(scene: &Scene, metadata: Option<&'a AssetMetadata>) -> ExpressionContext<'a> {
    ExpressionContext {
        fps: scene.timeline.fps(),
        width: scene.render_settings.width,
        height: scene.render_settings.height,
        metadata,
        ..ExpressionContext::default()
    }
}

/// Sets the value `target` of `builder` to `value`, which a load expression gave.
fn set_load_value(builder: &mut CompositionBuilder, target: Target, value: f64) {
    match target {
        Target::Duration => {
            builder.scene.timeline.duration_frames = value as u32;
        }
        Target::ClipDuration(index) => {
            let clip = &mut (builder.audio.as_mut())
                .expect("the clip is in the root's audio")
                .clips[index];
            if let AudioContent::Media(media) = &mut clip.content {
                media.duration_seconds = value;
            }
        }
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
        if let NodeKind::Instance2d(instance) = &node_kind
            && let Some((param, details)) = instance.data_read_problem()
        {
            errors.push(
                DocumentError::InvalidParam {
                    at: At::param(id, param),
                    details,
                }
                .into(),
            );
            continue;
        }
        let count_problem = match &node_kind {
            NodeKind::Instance2d(instance) => count_read_problem(&instance.params.count),
            #[cfg(feature = "3d")]
            NodeKind::Instance3d(instance) => count_read_problem(&instance.params.count),
            _ => None,
        };
        if let Some(details) = count_problem {
            errors.push(
                DocumentError::InvalidParam {
                    at: At::param(id, "count"),
                    details,
                }
                .into(),
            );
            continue;
        }
        let invalid = node_kind.literal_param_errors();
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

/// An error for each media source, and each font family `sources` checks, held as a literal that
/// `sources` finds missing or of another kind than the place using it reads.
fn source_errors(
    composition: &Composition,
    root: &Value,
    sources: &dyn SourceChecker,
) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    crate::media::walk_media(composition.parts(), &mut |found| {
        let (source, checks, at) = match found {
            Found::Media {
                source, kinds, at, ..
            } => match composition.assets().get(source) {
                // What is bound must be the declared kind however it is read, and must also give
                // each other kind it is read as: a video read for its sound must have sound.
                Some(&declared) => {
                    let mut checks = vec![vec![declared]];
                    let reads = crate::composition::asset_reads(declared, &kinds);
                    checks.extend(
                        (reads.into_iter())
                            .filter(|read| *read != declared)
                            .map(|read| vec![read]),
                    );
                    (Cow::Borrowed(source), checks, at)
                }
                None => (Cow::Borrowed(source), vec![kinds], at),
            },
            Found::Font { family, at } if sources.checks_font(&family) => {
                (family, vec![vec![AssetKind::Font]], MediaLocation::Node(at))
            }
            Found::Font { .. } | Found::Metadata { .. } | Found::BadMetadataRead { .. } => return,
        };
        for kinds in checks {
            if let Err(error) = sources.check_source(&source, &kinds) {
                let error = LumenError::from(error).media_used_as(&kinds, || at.clone());
                errors.push(Diagnostic::from_error(&error, root));
                break;
            }
        }
    });
    errors
}

/// A diagnostic for each family a text node names as a literal that `known_font` can't resolve:
/// an error for a family declared as a `font` asset, which must resolve, and a warning for any
/// other. The bundled family always resolves.
fn font_fallbacks(
    composition: &Composition,
    root: &Value,
    known_font: &dyn Fn(&str) -> bool,
) -> Vec<Diagnostic> {
    let mut warnings = Vec::new();
    crate::media::walk_media(composition.parts(), &mut |found| {
        let Found::Font { family, at } = found else {
            return;
        };
        if family == lumen_text::DEFAULT_FONT_FAMILY || known_font(&family) {
            return;
        }
        if composition.requires_font(&family) {
            let error = LumenError::from(crate::error::MediaError::from(
                crate::error::MediaFailure::not_found(&family, "no font has this family name"),
            ))
            .media_used_as(&[AssetKind::Font], || MediaLocation::Node(at));
            warnings.push(Diagnostic::from_error(&error, root));
            return;
        }
        let warning = Warning {
            at: at.at(),
            kind: WarningKind::FontFallback {
                family: family.to_string(),
            },
        };
        let path = crate::diagnostic::document_pointer(root, &warning.at, "");
        warnings.push(Diagnostic::from_warning(&warning, path));
    });
    warnings
}

#[cfg(test)]
mod metadata_tests;
#[cfg(test)]
mod tests;
