//! Audio timelines, sources and mixing.
//!
//! The root composition and each template can hold an audio timeline of tracks and clips. The
//! root's plays as written, and a template's plays wherever a `clip` node plays the template,
//! through that clip's start, duration, offset, speed and end, as its frames do. [`plan`]
//! evaluates gains and clip timing every [`CONTROL_FRAMES`] samples into [`AudioPlan`] segments,
//! and [`AudioMixer`] plays them. The browser preview plans the whole timeline once and plays it
//! with [`PlanMixer`], which plays each segment as [`AudioMixer`] does, so the two mix alike.

mod mix;
mod plan;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

pub use mix::{AudioMixer, PlanMixer, PlanSource};
pub use plan::{
    AudioPlan, AudioSegment, AudioVoice, CONTROL_FRAMES, MAX_ACTIVE_CLIPS, MAX_ACTIVE_VOICES,
    MAX_LOOP_RESTARTS, MAX_PLAN_SEGMENTS, MAX_PREVIEW_INTERVALS, MAX_PREVIEW_SEGMENTS, plan,
    preview_plan,
};

use crate::{
    composition::{CompositionTemplate, PropDef, Scene},
    error::MediaError,
    expr::{BuiltinFn, ExprNode, Expression, ExpressionContext, GlobalVar},
    media::AssetKind,
    node::{Deferred, NodeKind},
};

pub const AUDIO_SAMPLE_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: usize = 2;

/// Most times the clips of a composition may play templates that have sound, counting the clips
/// inside the templates they play. A count is of places that can sound, not of those sounding at
/// once, which [`MAX_ACTIVE_CLIPS`] and [`MAX_ACTIVE_VOICES`] bound.
pub const MAX_PLAYED_TEMPLATES: u64 = 4096;

/// Most audio tracks the root or one template may declare.
pub const MAX_AUDIO_TRACKS: usize = 512;

/// Most audio clips the root or one template may hold, however many tracks they are on.
pub const MAX_AUDIO_CLIPS: usize = 8192;

/// How many times the root's clips play a template with sound, counting every clip node on the
/// way down: a template with sound counts once for each clip that plays it, plus what the clips
/// in it play. Templates must not play themselves. Counts saturate.
pub(crate) fn played_templates(
    root: &Scene,
    templates: &BTreeMap<String, CompositionTemplate>,
) -> u64 {
    fn plays(scene: &Scene) -> impl Iterator<Item = &str> {
        scene.graph.nodes.values().filter_map(|node| match node {
            NodeKind::Clip(clip) => clip.template_name(),
            _ => None,
        })
    }
    // The count for each template, found children first so a template shared by many clips is
    // counted once.
    let mut counts: HashMap<&str, u64> = HashMap::new();
    let mut stack: Vec<&str> = plays(root).collect();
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
        let pending: Vec<&str> = plays(&template.scene)
            .filter(|name| !counts.contains_key(name))
            .collect();
        if !pending.is_empty() {
            stack.extend(pending);
            continue;
        }
        let inside = plays(&template.scene)
            .map(|name| counts[name])
            .fold(0, u64::saturating_add);
        let sounds = template
            .audio
            .as_ref()
            .is_some_and(|audio| !audio.clips.is_empty());
        counts.insert(
            name,
            if sounds || inside > 0 {
                inside.saturating_add(1)
            } else {
                0
            },
        );
        stack.pop();
    }
    plays(root)
        .map(|name| counts[name])
        .fold(0, u64::saturating_add)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioTimeline {
    pub tracks: Vec<AudioTrack>,
    pub clips: Vec<AudioClip>,
}

impl AudioTimeline {
    /// What stops the timeline from playing as written: repeated ids, clips on tracks it doesn't
    /// declare, fixed gains that aren't finite and at least 0, gain expressions that read what
    /// audio has no value for, clips without a duration or loop length, speeds that aren't
    /// finite and positive, and pans outside -1 to 1. `props` are the props of the
    /// template the timeline is in, or `None` at the root. Each problem comes with a JSON pointer,
    /// from the timeline, to the entry at fault.
    pub(crate) fn problems(
        &self,
        props: Option<&BTreeMap<String, PropDef>>,
    ) -> Vec<(String, String)> {
        let mut problems = Vec::new();
        if self.tracks.len() > MAX_AUDIO_TRACKS {
            problems.push((
                "/tracks".to_string(),
                format!(
                    "{} tracks, and at most {MAX_AUDIO_TRACKS} are supported in one composition",
                    self.tracks.len()
                ),
            ));
        }
        if self.clips.len() > MAX_AUDIO_CLIPS {
            problems.push((
                "/clips".to_string(),
                format!(
                    "{} clips, and at most {MAX_AUDIO_CLIPS} are supported in one composition",
                    self.clips.len()
                ),
            ));
        }
        let mut tracks = HashSet::new();
        for (index, track) in self.tracks.iter().enumerate() {
            if !tracks.insert(track.id.as_str()) {
                problems.push((
                    format!("/tracks/{index}/id"),
                    format!("duplicate track id `{}`", track.id),
                ));
            }
            if let Some(problem) = track.gain.problem(props) {
                problems.push((
                    format!("/tracks/{index}/gain"),
                    format!("track `{}` gain {problem}", track.id),
                ));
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
        for (index, clip) in self.clips.iter().enumerate() {
            if !clips.insert(clip.id.as_str()) {
                problems.push((
                    format!("/clips/{index}/id"),
                    format!("duplicate clip id `{}`", clip.id),
                ));
            }
            if !tracks.contains(clip.track_id.as_str()) {
                problems.push((
                    format!("/clips/{index}/track_id"),
                    format!(
                        "clip `{}` names unknown track `{}`; declared tracks: {declared}",
                        clip.id, clip.track_id
                    ),
                ));
            }
            if let Some(problem) = clip.gain.problem(props) {
                problems.push((
                    format!("/clips/{index}/gain"),
                    format!("clip `{}` gain {problem}", clip.id),
                ));
            }
            if let Deferred::Expr(expression) = &clip.source_id {
                let problem = crate::composition::media_expression_problem(
                    expression,
                    &[AssetKind::Audio],
                    props,
                )
                .or_else(|| crate::composition::prop_problem(expression, props));
                if let Some(problem) = problem {
                    problems.push((
                        format!("/clips/{index}/source_id"),
                        format!("clip `{}` source: {problem}", clip.id),
                    ));
                }
            }
            if clip.duration_ms == 0 {
                problems.push((
                    format!("/clips/{index}/duration_ms"),
                    format!("clip `{}` duration must be greater than zero", clip.id),
                ));
            }
            if !(clip.speed.is_finite() && clip.speed > 0.0) {
                problems.push((
                    format!("/clips/{index}/speed"),
                    format!(
                        "clip `{}` speed must be a finite number greater than 0, got {}",
                        clip.id, clip.speed
                    ),
                ));
            }
            if clip.loop_ms == Some(0) {
                problems.push((
                    format!("/clips/{index}/loop_ms"),
                    format!("clip `{}` loop must be greater than zero", clip.id),
                ));
            }
            if !(-1.0..=1.0).contains(&clip.pan) {
                problems.push((
                    format!("/clips/{index}/pan"),
                    format!(
                        "clip `{}` pan must be from -1 to 1, got {}",
                        clip.id, clip.pan
                    ),
                ));
            }
        }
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

#[derive(Debug, Clone, PartialEq, lumen_macros::MediaSources)]
pub struct AudioClip {
    pub id: String,
    /// The media's name, or in a template a bare `prop('name')` of an asset prop that holds
    /// audio or a video, whose sound plays.
    #[media(audio)]
    pub source_id: Deferred<String>,
    pub track_id: String,
    pub start_ms: u64,
    pub duration_ms: u64,
    pub source_start_ms: u64,
    pub gain: AudioGain,
    /// How long the clip takes to rise from silence at its start, and to fall to silence at its
    /// end, on its curves. Each is at most the clip's duration, and where the two overlap their
    /// gains multiply.
    pub fade_in_ms: u64,
    pub fade_out_ms: u64,
    pub fade_in_curve: FadeCurve,
    pub fade_out_curve: FadeCurve,
    /// Source time played per second of the clip, resampling so pitch follows. Finite and
    /// greater than 0.
    pub speed: f64,
    /// Plays the source range backwards: the range the clip covers, or the loop.
    pub reverse: bool,
    /// Milliseconds of source, from `source_start_ms`, that repeat until the clip ends.
    pub loop_ms: Option<u64>,
    /// Equal-power stereo pan from -1, left, to 1, right, as the Web Audio stereo panner places
    /// a stereo source: 0 leaves both channels as they are, and panning one way folds the other
    /// channel in.
    pub pan: f64,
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
    /// that reads a node, a glyph or text, or a prop the template doesn't declare.
    fn problem(&self, props: Option<&BTreeMap<String, PropDef>>) -> Option<String> {
        let expression = match self {
            Self::Value(gain) if gain.is_finite() && *gain >= 0.0 => return None,
            Self::Value(_) => return Some("must be a finite number of at least 0".to_string()),
            Self::Expr(expression) => expression,
        };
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
                ExprNode::Builtin(builtin, _) if builtin.reads_media() => {
                    format!(
                        "reads `{}`, which only timing expressions may",
                        builtin.name()
                    )
                }
                _ => return,
            };
            problem.get_or_insert(read);
        });
        let source = &expression.source;
        match problem {
            Some(read) => Some(format!(
                "`={source}` {read}; an audio gain reads only `frame`, `time`, `fps`, `width`, `height` and props"
            )),
            None => crate::composition::prop_problem(expression, props),
        }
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

pub fn ms_to_sample(ms: u64) -> u64 {
    ((ms as u128 * u128::from(AUDIO_SAMPLE_RATE)) / 1_000) as u64
}

#[cfg(test)]
mod tests;
