//! Audio tracks, media clips in seconds and composition placements in frames.
use serde::{Deserialize, Deserializer, de::Error as _};
use serde_json::Value;
#[cfg(feature = "metadata")]
use serde_json::json;

use super::{
    LoadExpression, Object, StringParam, Target, TimingJson, classify_string, dotted, present,
};
use crate::{
    audio::{
        AudioClip, AudioContent, AudioGain, AudioTimeline, AudioTrack, CompositionAudio, FadeCurve,
        MediaAudio, RangeEnd,
    },
    error::{At, DocumentError, GraphValidationError, LumenError},
    expr::{Expression, quoted_source},
    node::{ClipProps, Deferred, compositing::clip::PLAY_TO_END, playback::PlaybackEnd},
};

#[cfg(feature = "metadata")]
pub(super) fn schema_defs() -> [(&'static str, Value); 6] {
    [
        ("audio", AudioJson::schema()),
        ("audioTrack", AudioTrackJson::schema()),
        ("audioClip", AudioClipJson::schema()),
        ("mediaAudioClip", AudioClipJson::media_schema()),
        ("compositionAudioClip", AudioClipJson::composition_schema()),
        ("audioFadeCurve", fade_curve_schema()),
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AudioJson {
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
    on_end: Option<PlaybackEnd>,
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

fn audio_expression(
    source: &str,
    pointer: impl FnOnce() -> String,
    errors: &mut Vec<LumenError>,
) -> Option<Expression> {
    Expression::parse(source)
        .map_err(|error| {
            let error = error.to_string();
            let source = quoted_source(source, &error);
            let pointer = pointer();
            errors.push(
                DocumentError::Invalid {
                    at: At::default(),
                    details: format!("`{}`: `={source}`: {error}", dotted(&pointer)),
                    pointer,
                }
                .into(),
            );
        })
        .ok()
}

/// An audio timeline, adding the expressions that don't parse, and the keys a clip of its kind
/// doesn't take, to `errors`. A load expression is added to `loads` at the root, and is an error
/// in a template, which has no `loads`.
pub(super) fn audio_timeline(
    audio: &AudioJson,
    mut loads: Option<&mut Vec<LoadExpression>>,
    errors: &mut Vec<LumenError>,
) -> AudioTimeline {
    let gain = |gain: &GainJson, list: &str, index: usize, errors: &mut Vec<LumenError>| match gain
    {
        GainJson::Value(value) => AudioGain::Value(*value),
        GainJson::Expr(source) => {
            audio_expression(source, || format!("/audio/{list}/{index}/gain"), errors)
                .map_or(AudioGain::Value(0.0), AudioGain::Expr)
        }
    };
    let tracks = (audio.tracks.iter().enumerate())
        .map(|(index, track)| AudioTrack {
            id: track.id.clone(),
            muted: track.muted,
            solo: track.solo,
            gain: gain(&track.gain, "tracks", index, errors),
        })
        .collect();
    // Invalid timelines are rejected before load expressions use their clip indices.
    let clips = (audio.clips.iter().enumerate())
        .filter_map(|(index, clip)| {
            let gain = gain(&clip.gain, "clips", index, errors);
            Some(AudioClip {
                id: clip.id.clone(),
                track_id: clip.track_id.clone(),
                gain,
                fade_in_seconds: clip.fade_in_seconds.unwrap_or(0.0),
                fade_out_seconds: clip.fade_out_seconds.unwrap_or(0.0),
                fade_in_curve: clip.fade_in_curve,
                fade_out_curve: clip.fade_out_curve,
                content: audio_content(clip, index, loads.as_deref_mut(), errors)?,
            })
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
) -> Option<AudioContent> {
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
            if matches!(clip.on_end, Some(PlaybackEnd::Hold | PlaybackEnd::PingPong)) {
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
                return None;
            };
            Some(AudioContent::Media(MediaAudio {
                source: audio_source(source, index, errors),
                start_seconds,
                duration_seconds: duration.value(Target::ClipDuration(index), loads, errors),
                range_start_seconds: clip.range_start_seconds.unwrap_or(0.0),
                range_end_seconds: clip.range_end_seconds,
                on_end: clip.on_end.map_or(RangeEnd::Hide, RangeEnd::from),
                reverse: clip.reverse.unwrap_or(false),
                speed: clip.speed.unwrap_or(1.0),
                pan: clip.pan.unwrap_or(0.0),
            }))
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
            let mut frames = |key: &str, value: Option<&Value>| {
                let value = value?;
                if let Some(number) = value.as_f64() {
                    return Some(Deferred::Value(number));
                }
                if let Some(StringParam::Expression(source)) =
                    value.as_str().and_then(classify_string)
                {
                    return match crate::expr::Expression::parse(source) {
                        Ok(expression) => Some(Deferred::Expr(Box::new(expression))),
                        Err(error) => {
                            invalid(key, format!("`{key}`: `={source}`: {error}"));
                            None
                        }
                    };
                }
                invalid(
                    key,
                    format!("`{key}` must be a number or an `=expression`, got {value}"),
                );
                None
            };
            let start_frame = frames("start_frame", clip.start_frame.as_ref());
            let duration_frames = frames("duration_frames", clip.duration_frames.as_ref());
            let range_start_frame = frames("range_start_frame", clip.range_start_frame.as_ref());
            let range_end_frame = frames("range_end_frame", clip.range_end_frame.as_ref());
            Some(AudioContent::Composition(CompositionAudio {
                composition: composition.clone(),
                props,
                start_frame: start_frame.unwrap_or(Deferred::Value(0.0)),
                duration_frames: duration_frames.unwrap_or(Deferred::Value(PLAY_TO_END)),
                range_start_frame: range_start_frame.unwrap_or(Deferred::Value(0.0)),
                range_end_frame,
                on_end: clip.on_end.map_or(RangeEnd::Hide, RangeEnd::from),
            }))
        }
        (source, _) => {
            let details = if source.is_some() {
                "sets both `source` and `composition`; a clip plays a media file or a composition"
            } else {
                "sets neither `source` nor `composition`; name the media file or the composition it plays"
            };
            invalid("composition", details.to_string());
            None
        }
    }
}

/// An audio clip's `source`: a name, or an `=expression` that validation narrows to a bare
/// prop read. An expression that doesn't parse is added to `errors`.
fn audio_source(source: &str, index: usize, errors: &mut Vec<LumenError>) -> Deferred<String> {
    match classify_string(source) {
        Some(StringParam::Expression(expression)) => audio_expression(
            expression,
            || format!("/audio/clips/{index}/source"),
            errors,
        )
        .map_or_else(
            || Deferred::Value(String::new()),
            |e| Deferred::Expr(Box::new(e)),
        ),
        Some(StringParam::EscapedLiteral(text)) => Deferred::Value(text.to_string()),
        None => Deferred::Value(source.to_string()),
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
