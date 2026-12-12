//! Audio timelines, sources and mixing.
//!
//! The root composition and each template can hold an audio timeline of tracks and clips. A clip
//! plays a media file, or places a composition's own audio timeline, as a `clip` node places its
//! frames; a template's audio plays only where an audio clip places it. [`plan`] compiles the
//! timelines into sample-accurate placements once and evaluates animated gains every
//! [`CONTROL_FRAMES`] samples into [`AudioPlan`] segments, and [`AudioMixer`] plays them. The
//! browser preview plans the whole timeline once and plays it with [`PlanMixer`], which plays
//! each segment as [`AudioMixer`] does, so the two mix alike.

mod mix;
mod plan;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

pub use lumen_media::frames::RangeEnd;
pub use mix::{AudioMixer, PlanMixer, PlanSource};
pub use plan::{
    AudioPlan, AudioSegment, AudioVoice, CONTROL_FRAMES, Envelope, MAX_ACTIVE_CLIPS,
    MAX_ACTIVE_VOICES, MAX_LOOP_RESTARTS, MAX_PLAN_SEGMENTS, MAX_PREVIEW_INTERVALS,
    MAX_PREVIEW_SEGMENTS, PlacementFade, plan, preview_plan,
};

use crate::{
    composition::{CompositionTemplate, PropDef},
    error::{At, GraphValidationError, LumenError, MediaError},
    expr::{BuiltinFn, ExprNode, Expression, ExpressionContext, GlobalVar},
    media::AssetKind,
    node::{
        ClipPropValue, ClipProps, Deferred, MediaParam, MediaSource, compositing::clip::PLAY_TO_END,
    },
    scope::FrameTime,
};

pub const AUDIO_SAMPLE_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: usize = 2;

/// Most placements of compositions the root's audio may make, counting those inside the
/// compositions it places: a composition counts once for each audio clip that places it, plus
/// what its own audio places.
pub const MAX_AUDIO_PLACEMENTS: u64 = 4096;

/// Most audio tracks the root or one template may declare.
pub const MAX_AUDIO_TRACKS: usize = 512;

/// Most audio clips the root or one template may hold, however many tracks they are on.
pub const MAX_AUDIO_CLIPS: usize = 8192;

/// How many placements of compositions the root's audio makes, counting each placement inside
/// what it places. Compositions must not place themselves. Counts saturate.
pub(crate) fn audio_placements(
    root: Option<&AudioTimeline>,
    templates: &BTreeMap<String, CompositionTemplate>,
) -> u64 {
    fn places(audio: Option<&AudioTimeline>) -> impl Iterator<Item = &str> {
        audio
            .into_iter()
            .flat_map(|audio| &audio.clips)
            .filter_map(AudioClip::placed_composition)
    }
    // The count inside each template, found children first so a shared template is counted once.
    let mut counts: HashMap<&str, u64> = HashMap::new();
    let mut stack: Vec<&str> = places(root).collect();
    while let Some(&name) = stack.last() {
        if counts.contains_key(name) {
            stack.pop();
            continue;
        }
        let Some(template) = templates.get(name) else {
            counts.insert(name, 0);
            stack.pop();
            continue;
        };
        let audio = template.audio.as_ref();
        let pending: Vec<&str> = places(audio)
            .filter(|name| !counts.contains_key(name))
            .collect();
        if !pending.is_empty() {
            stack.extend(pending);
            continue;
        }
        let inside = places(audio)
            .map(|name| counts[name].saturating_add(1))
            .fold(0, u64::saturating_add);
        counts.insert(name, inside);
        stack.pop();
    }
    places(root)
        .map(|name| counts[name].saturating_add(1))
        .fold(0, u64::saturating_add)
}

/// Whether template `name`, or a composition its audio places, has a clip of a media file.
pub(crate) fn sounds(name: &str, templates: &BTreeMap<String, CompositionTemplate>) -> bool {
    let mut seen = HashSet::new();
    let mut stack = vec![name];
    while let Some(name) = stack.pop() {
        if !seen.insert(name) {
            continue;
        }
        let clips = templates
            .get(name)
            .and_then(|template| template.audio.as_ref())
            .map_or(&[][..], |audio| &audio.clips);
        for clip in clips {
            match clip.placed_composition() {
                Some(placed) => stack.push(placed),
                None => return true,
            }
        }
    }
    false
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioTimeline {
    pub tracks: Vec<AudioTrack>,
    pub clips: Vec<AudioClip>,
}

impl AudioTimeline {
    /// What stops the timeline from playing as written: repeated ids, clips on tracks it doesn't
    /// declare, fixed gains that aren't finite and at least 0, gain expressions that read what
    /// audio has no value for, times that aren't finite or are out of range, speeds that aren't
    /// finite and positive, pans outside -1 to 1, and playback a clip can't do. `template` is the
    /// template the timeline is in and `props` its props, or `None` at the root. `compositions`
    /// tells how long the content a clip places is.
    pub(crate) fn problems(
        &self,
        template: Option<&str>,
        props: Option<&BTreeMap<String, PropDef>>,
        compositions: &BTreeMap<String, CompositionTemplate>,
    ) -> Vec<LumenError> {
        let at = At::default().in_template(template);
        let mut problems = Vec::new();
        let mut invalid = |field: String, details: String| {
            problems.push(
                GraphValidationError::InvalidAudio {
                    at: at.clone(),
                    field: format!("/audio{field}").into(),
                    details,
                }
                .into(),
            );
        };
        if self.tracks.len() > MAX_AUDIO_TRACKS {
            invalid(
                "/tracks".to_string(),
                format!(
                    "{} tracks, and at most {MAX_AUDIO_TRACKS} are supported in one composition",
                    self.tracks.len()
                ),
            );
        }
        if self.clips.len() > MAX_AUDIO_CLIPS {
            invalid(
                "/clips".to_string(),
                format!(
                    "{} clips, and at most {MAX_AUDIO_CLIPS} are supported in one composition",
                    self.clips.len()
                ),
            );
        }
        let mut tracks = HashSet::new();
        for (index, track) in self.tracks.iter().enumerate() {
            if !tracks.insert(track.id.as_str()) {
                invalid(
                    format!("/tracks/{index}/id"),
                    format!("duplicate track id `{}`", track.id),
                );
            }
            if let Some(problem) = track.gain.problem(props) {
                invalid(
                    format!("/tracks/{index}/gain"),
                    format!("track `{}` gain {problem}", track.id),
                );
            }
        }
        let declared = match self.tracks.as_slice() {
            [] => "none".to_string(),
            tracks => tracks
                .iter()
                .map(|track| format!("`{}`", track.id))
                .collect::<Vec<_>>()
                .join(", "),
        };
        let mut clips = HashSet::new();
        let mut unknown_length = Vec::new();
        for (index, clip) in self.clips.iter().enumerate() {
            let id = &clip.id;
            if !clips.insert(id.as_str()) {
                invalid(
                    format!("/clips/{index}/id"),
                    format!("duplicate clip id `{id}`"),
                );
            }
            if !tracks.contains(clip.track_id.as_str()) {
                invalid(
                    format!("/clips/{index}/track_id"),
                    format!(
                        "clip `{id}` names unknown track `{}`; declared tracks: {declared}",
                        clip.track_id
                    ),
                );
            }
            if let Some(problem) = clip.gain.problem(props) {
                invalid(
                    format!("/clips/{index}/gain"),
                    format!("clip `{id}` gain {problem}"),
                );
            }
            for (key, seconds) in [
                ("fade_in_seconds", clip.fade_in_seconds),
                ("fade_out_seconds", clip.fade_out_seconds),
            ] {
                if !(seconds.is_finite() && seconds >= 0.0) {
                    invalid(
                        format!("/clips/{index}/{key}"),
                        format!(
                            "clip `{id}` {key} must be a finite number of at least 0, got {seconds}"
                        ),
                    );
                }
            }
            match &clip.content {
                AudioContent::Media(media) => {
                    for (key, problem) in media.problems(props) {
                        invalid(
                            format!("/clips/{index}/{key}"),
                            format!("clip `{id}` {problem}"),
                        );
                    }
                    if media.on_end == RangeEnd::Loop && media.range_end_seconds.is_none() {
                        unknown_length.push((
                            index,
                            format!(
                                "clip `{id}` loops its range, which needs the range's length; set `range_end_seconds`"
                            ),
                        ));
                    }
                }
                AudioContent::Composition(placement) => {
                    for (key, problem) in placement.problems(props) {
                        invalid(
                            format!("/clips/{index}/{key}"),
                            format!("clip `{id}` {problem}"),
                        );
                    }
                    let has_length = placement.range_end_frame.is_some()
                        || compositions
                            .get(&placement.composition)
                            .is_none_or(|placed| placed.has_duration);
                    if placement.on_end == RangeEnd::Loop && !has_length {
                        unknown_length.push((
                            index,
                            format!(
                                "clip `{id}` loops composition `{}`, which needs the content's length, and the template has no duration of its own; set `range_end_frame`",
                                placement.composition
                            ),
                        ));
                    }
                }
            }
        }
        problems.extend(unknown_length.into_iter().map(|(index, details)| {
            GraphValidationError::UnknownLength {
                at: at.clone(),
                field: format!("/audio/clips/{index}/on_end").into(),
                details,
            }
            .into()
        }));
        problems
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioTrack {
    pub id: String,
    pub muted: bool,
    pub solo: bool,
    /// Scales every clip on the track.
    pub gain: AudioGain,
}

/// A clip of an audio timeline: what it plays, on which track, at what gain, and its fades.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioClip {
    pub id: String,
    pub track_id: String,
    pub gain: AudioGain,
    /// How long the clip takes to rise from silence at its start, and to fall to silence at its
    /// end, on its curves. Each is at most the clip's duration, and where the two overlap their
    /// gains multiply. A clip placing a composition fades everything it places.
    pub fade_in_seconds: f64,
    pub fade_out_seconds: f64,
    pub fade_in_curve: FadeCurve,
    pub fade_out_curve: FadeCurve,
    pub content: AudioContent,
}

/// What an audio clip plays.
#[derive(Debug, Clone, PartialEq)]
pub enum AudioContent {
    Media(MediaAudio),
    Composition(CompositionAudio),
}

impl AudioClip {
    /// The composition this clip places, if it places one.
    pub fn placed_composition(&self) -> Option<&str> {
        match &self.content {
            AudioContent::Composition(placement) => Some(&placement.composition),
            AudioContent::Media(_) => None,
        }
    }

    /// Calls `f` with the media source of a clip that plays a media file.
    pub fn for_each_media_source<'a>(&'a self, f: &mut dyn FnMut(MediaSource<'a>)) {
        if let AudioContent::Media(media) = &self.content {
            media.for_each_media_source(f);
        }
    }
}

/// A clip of a media file, timed in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaAudio {
    /// The media's name, or in a template a bare `prop('name')` of an asset prop that holds
    /// audio or a video, whose sound plays.
    pub source: Deferred<String>,
    /// Where the clip starts in the timeline it is in, and how long it plays.
    pub start_seconds: f64,
    pub duration_seconds: f64,
    /// The source's range: where play starts, and the end it stops or loops at. Without an end
    /// the clip plays on through the source.
    pub range_start_seconds: f64,
    pub range_end_seconds: Option<f64>,
    /// What plays once the range runs out: silence, or the range again. A range played to its
    /// end without `range_end_seconds` plays silence past the source's end.
    pub on_end: RangeEnd,
    /// Plays the range backwards: the range to `range_end_seconds`, or without it the source the
    /// clip covers.
    pub reverse: bool,
    /// Source time played per second of the clip, resampling so pitch follows. Finite and
    /// greater than 0.
    pub speed: f64,
    /// Equal-power stereo pan from -1, left, to 1, right, as the Web Audio stereo panner places
    /// a stereo source: 0 leaves both channels as they are, and panning one way folds the other
    /// channel in.
    pub pan: f64,
}

impl MediaAudio {
    /// The clip's media param, `source`.
    pub const MEDIA_PARAMS: &[MediaParam] = &[MediaParam {
        param: "source",
        kinds: &[AssetKind::Audio],
    }];

    /// Calls `f` with the clip's source.
    pub fn for_each_media_source<'a>(&'a self, f: &mut dyn FnMut(MediaSource<'a>)) {
        f(MediaSource::new(&Self::MEDIA_PARAMS[0], &self.source));
    }

    /// What is wrong with the clip's source, times, speed, pan and end, each with its key.
    fn problems(&self, props: Option<&BTreeMap<String, PropDef>>) -> Vec<(&'static str, String)> {
        let mut problems = Vec::new();
        if let Deferred::Expr(expression) = &self.source {
            let problem = crate::composition::media_expression_problem(
                expression,
                &[AssetKind::Audio],
                props,
            )
            .or_else(|| crate::composition::prop_problem(expression, props));
            if let Some(problem) = problem {
                problems.push(("source", format!("source: {problem}")));
            }
        }
        for (key, seconds) in [
            ("start_seconds", self.start_seconds),
            ("range_start_seconds", self.range_start_seconds),
        ] {
            if !(seconds.is_finite() && seconds >= 0.0) {
                problems.push((
                    key,
                    format!("{key} must be a finite number of at least 0, got {seconds}"),
                ));
            }
        }
        if !(self.duration_seconds.is_finite() && seconds_to_sample(self.duration_seconds) >= 1.0) {
            problems.push((
                "duration_seconds",
                format!(
                    "duration_seconds must be finite and at least one sample long, got {}",
                    self.duration_seconds
                ),
            ));
        }
        if let Some(end) = self.range_end_seconds
            && !(end.is_finite()
                && seconds_to_sample(end) > seconds_to_sample(self.range_start_seconds))
        {
            problems.push((
                "range_end_seconds",
                format!(
                    "range_end_seconds must be later than range_start_seconds ({}), got {end}; the range holds no sound",
                    self.range_start_seconds
                ),
            ));
        }
        if !matches!(self.on_end, RangeEnd::Hide | RangeEnd::Loop) {
            problems.push((
                "on_end",
                "on_end of a clip of a media file is `hide` or `loop`".to_string(),
            ));
        }
        if !(self.speed.is_finite() && self.speed > 0.0) {
            problems.push((
                "speed",
                format!(
                    "speed must be a finite number greater than 0, got {}",
                    self.speed
                ),
            ));
        }
        if !(-1.0..=1.0).contains(&self.pan) {
            problems.push(("pan", format!("pan must be from -1 to 1, got {}", self.pan)));
        }
        problems
    }
}

/// A placement of a composition's own audio timeline, with the meanings a `clip` node's params
/// have: the parent frames it plays over, and the content frames it plays from them.
#[derive(Debug, Clone, PartialEq)]
pub struct CompositionAudio {
    pub composition: String,
    /// Values for the template's props by name; expressions run in this composition's time.
    pub props: ClipProps,
    /// Frame of the composition the clip is in where it starts, and how many frames it plays:
    /// -1 plays it to the end of that composition.
    pub start_frame: Deferred<f64>,
    pub duration_frames: Deferred<f64>,
    /// The content's frames it plays from, and the frame the range ends before: the template's
    /// end when unset.
    pub range_start_frame: Deferred<f64>,
    pub range_end_frame: Option<Deferred<f64>>,
    /// What plays once the range runs out: silence (`hide` and `hold`), or the range again.
    pub on_end: RangeEnd,
}

impl CompositionAudio {
    /// The timing params by key, each an expression or a literal.
    pub(crate) fn timing(&self) -> [(&'static str, Option<&Deferred<f64>>); 4] {
        [
            ("start_frame", Some(&self.start_frame)),
            ("duration_frames", Some(&self.duration_frames)),
            ("range_start_frame", Some(&self.range_start_frame)),
            ("range_end_frame", self.range_end_frame.as_ref()),
        ]
    }

    /// What is wrong with the times and the end, each with its key: literals that aren't finite
    /// or are out of range, and expressions reading props `props` doesn't declare.
    fn problems(&self, props: Option<&BTreeMap<String, PropDef>>) -> Vec<(String, String)> {
        let mut problems = Vec::new();
        for (key, value) in self.timing() {
            match value {
                Some(Deferred::Value(frames)) if !frames.is_finite() => {
                    problems.push((
                        key.to_string(),
                        format!("{key} must be finite, got {frames}"),
                    ));
                }
                Some(Deferred::Expr(expression)) => {
                    if let Some(problem) = crate::composition::prop_problem(expression, props) {
                        problems.push((key.to_string(), format!("{key}: {problem}")));
                    }
                }
                _ => {}
            }
        }
        if let Deferred::Value(duration) = self.duration_frames
            && duration < 0.0
            && duration != PLAY_TO_END
        {
            problems.push((
                "duration_frames".to_string(),
                format!("duration_frames must be -1 or at least 0, got {duration}"),
            ));
        }
        if let (Deferred::Value(start), Some(Deferred::Value(end))) =
            (&self.range_start_frame, &self.range_end_frame)
            && end <= start
        {
            problems.push((
                "range_end_frame".to_string(),
                format!(
                    "range_end_frame must be greater than range_start_frame ({start}), got {end}; the range holds no frames"
                ),
            ));
        }
        for (name, value) in &self.props.0 {
            if let ClipPropValue::Expr(expression) = value
                && let Some(problem) = expression_problem(expression, props)
            {
                let key = format!("props/{}", crate::diagnostic::escape(name));
                problems.push((key, format!("prop `{name}` {problem}")));
            }
        }
        if self.on_end == RangeEnd::PingPong {
            problems.push((
                "on_end".to_string(),
                "precomposition audio can't play ping-pong yet; on_end of a clip of a composition is `hide`, `hold` or `loop`".to_string(),
            ));
        }
        problems
    }
}

/// The shape of a fade, as gain against how far through the fade it is, from 0 at its silent end
/// to 1. A clip fading out over the stretch another fades in over, on the same curve, crossfades
/// into it: the two equal-power gains keep the power of uncorrelated sound, and the two gains of
/// the other curves sum to 1, which keeps the level of correlated sound.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FadeCurve {
    /// `sin(x · π/2)`.
    #[default]
    EqualPower,
    /// `x`.
    Linear,
    /// `(1 - cos(x · π)) / 2`, which starts and ends flat.
    SCurve,
}

impl FadeCurve {
    /// The gain `x` of the way through the fade, for `x` in `[0, 1]`.
    pub fn gain(self, x: f64) -> f64 {
        match self {
            Self::EqualPower => (x * std::f64::consts::FRAC_PI_2).sin(),
            Self::Linear => x,
            Self::SCurve => (1.0 - (x * std::f64::consts::PI).cos()) / 2.0,
        }
    }
}

/// A gain: a fixed number, or an expression evaluated at the frame of the composition the
/// timeline is in. An expression's value below 0, or NaN, is silence.
#[derive(Debug, Clone, PartialEq)]
pub enum AudioGain {
    Value(f32),
    Expr(Expression),
}

impl From<f32> for AudioGain {
    fn from(gain: f32) -> Self {
        Self::Value(gain)
    }
}

impl AudioGain {
    /// Whether this is a fixed gain of 0 or less, which silences what it scales.
    pub(crate) fn is_silent(&self) -> bool {
        matches!(self, Self::Value(gain) if *gain <= 0.0)
    }

    pub(crate) fn eval(&self, ctx: &ExpressionContext<'_>) -> crate::Result<f64> {
        let expression = match self {
            Self::Value(gain) => return Ok(f64::from(*gain)),
            Self::Expr(expression) => expression,
        };
        let value = expression.evaluate(ctx)?;
        let gain = value.as_f64().ok_or_else(|| {
            crate::error::LumenError::evaluate(format!(
                "`={}` must be a number, got {} `{}`",
                expression.source,
                value.type_name(),
                value.as_string()
            ))
        })?;
        Ok(if gain.is_nan() {
            0.0
        } else {
            gain.clamp(0.0, f64::from(f32::MAX))
        })
    }

    /// Why this gain can't play: a fixed gain that isn't finite and at least 0, or an expression
    /// [`expression_problem`] rejects.
    fn problem(&self, props: Option<&BTreeMap<String, PropDef>>) -> Option<String> {
        match self {
            Self::Value(gain) if gain.is_finite() && *gain >= 0.0 => None,
            Self::Value(_) => Some("must be a finite number of at least 0".to_string()),
            Self::Expr(expression) => expression_problem(expression, props),
        }
    }
}

/// Why an expression of an audio timeline, which runs without a graph, can't run: it reads a
/// node, a glyph or text, or a prop the template doesn't declare.
fn expression_problem(
    expression: &Expression,
    props: Option<&BTreeMap<String, PropDef>>,
) -> Option<String> {
    let mut problem = None;
    crate::expr::functions::visit(expression.ast(), &mut |node| {
        let read = match node {
            ExprNode::Node(id) | ExprNode::PropertyValue(id, _) => format!("reads node {id}"),
            ExprNode::Global(
                global @ (GlobalVar::Glyph
                | GlobalVar::Word
                | GlobalVar::Line
                | GlobalVar::Span
                | GlobalVar::GlyphCount
                | GlobalVar::WordCount
                | GlobalVar::LineCount
                | GlobalVar::SpanCount),
            ) => format!(
                "reads `{}`, which only text glyph params have",
                global.name()
            ),
            ExprNode::Global(global @ (GlobalVar::Instance | GlobalVar::InstanceCount)) => {
                format!(
                    "reads `{}`, which only the per-copy params of an instance node have",
                    global.name()
                )
            }
            ExprNode::Builtin(BuiltinFn::InstanceData, _) => {
                "reads `instance_data`, which only the per-copy params of an `instance_2d` have"
                    .to_string()
            }
            ExprNode::Builtin(builtin @ (BuiltinFn::TextWidth | BuiltinFn::TextHeight), _) => {
                format!("measures text with `{}`", builtin.name())
            }
            _ => return,
        };
        problem.get_or_insert(read);
    });
    let source = &expression.source;
    match problem {
        Some(read) => Some(format!(
            "`={source}` {read}; an audio expression reads only `frame`, `time`, `fps`, `width`, `height`, props and the `media_*` functions"
        )),
        None => crate::composition::prop_problem(expression, props),
    }
}

/// Samples at [`AUDIO_SAMPLE_RATE`], one list per channel, all the same length.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioBuffer {
    channels: Vec<Vec<f32>>,
}

impl AudioBuffer {
    /// Panics if the channels differ in length.
    pub fn from_channels(channels: Vec<Vec<f32>>) -> Self {
        if let Some(first) = channels.first() {
            assert!(
                channels.iter().all(|channel| channel.len() == first.len()),
                "audio channels must be the same length"
            );
        }
        Self { channels }
    }

    pub fn channel_count(&self) -> usize {
        self.channels.len()
    }

    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    pub fn channels(&self) -> &[Vec<f32>] {
        &self.channels
    }

    pub fn interleaved_f32(&self) -> Vec<f32> {
        let frames = self.frames();
        let channels = self.channel_count();
        let mut output = Vec::with_capacity(frames.saturating_mul(channels));
        for frame in 0..frames {
            for channel in 0..channels {
                output.push(self.channels[channel][frame]);
            }
        }
        output
    }
}

pub trait AudioResolver: Send + Sync {
    /// How long the source plays in seconds, when it is known.
    fn duration_seconds(&self) -> Option<f64> {
        None
    }

    /// `frames` frames from `start_sample`, at [`AUDIO_SAMPLE_RATE`]. A source that ends early
    /// returns fewer, or pads with silence.
    fn resolve_range(
        &self,
        start_sample: u64,
        frames: usize,
    ) -> Result<Arc<AudioBuffer>, MediaError>;
}

impl<T: AudioResolver + ?Sized> AudioResolver for Arc<T> {
    fn duration_seconds(&self) -> Option<f64> {
        (**self).duration_seconds()
    }

    fn resolve_range(
        &self,
        start_sample: u64,
        frames: usize,
    ) -> Result<Arc<AudioBuffer>, MediaError> {
        (**self).resolve_range(start_sample, frames)
    }
}

/// Seconds as the nearest 48 kHz sample.
pub fn seconds_to_sample(seconds: f64) -> f64 {
    (seconds * f64::from(AUDIO_SAMPLE_RATE)).round()
}

/// `frames` frames at `fps` in 48 kHz samples, exact for whole frames at the rates
/// [`FrameTime::at_rate`] converts exactly, NTSC rates included.
pub fn frames_to_samples(frames: f64, fps: f64) -> f64 {
    FrameTime::from(frames)
        .at_rate(fps, f64::from(AUDIO_SAMPLE_RATE))
        .value()
}

#[cfg(test)]
mod tests;
