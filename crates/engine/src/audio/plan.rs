//! What each audio clip plays where, in root samples, with its gains evaluated.
//!
//! A plan compiles the root's audio timeline once: a clip of a media file becomes a voice, and a
//! clip of a composition places that template's own timeline, compiled in the instance's scope,
//! at an offset in samples. What is static is resolved there: sources, asset props, placement
//! times, track mute and solo, and fixed gains. Planning a control interval then finds what
//! sounds in it through each timeline's span index, follows a looping placement only into the
//! restarts the interval reaches, and evaluates only the gains that are animated.
//!
//! Times are exact: frames become samples as exact fractions, seconds round once to the nearest
//! sample, and placements add their offsets in samples.

use std::{borrow::Cow, collections::HashMap};

use super::{
    AUDIO_SAMPLE_RATE, AudioClip, AudioContent, AudioGain, AudioTimeline, AudioTrack,
    CompositionAudio, FadeCurve, RangeEnd, frames_to_samples, seconds_to_sample,
};
use crate::{
    composition::{Composition, TemplateRef},
    error::{LumenError, MediaError},
    expr::ExpressionValue,
    media::{MediaLocation, MediaStore},
    node::{
        ClipPropValue, Deferred,
        compositing::clip::{PLAY_TO_END, PropFailure, bind_props},
    },
    scope::{FrameTime, MAX_GRAPH_DEPTH, Scope},
};

/// Root samples between the points where gains are evaluated. Gains move linearly between them,
/// so they change without zipper noise, and they are evaluated at least once per frame up to
/// 93 fps.
pub const CONTROL_FRAMES: u64 = 512;

/// Most placements of compositions one control interval may be inside at once while finding what
/// sounds, counting each restart of a loop in it separately.
pub const MAX_ACTIVE_CLIPS: usize = 1024;

/// Most clips of media files one control interval may sound.
pub const MAX_ACTIVE_VOICES: usize = 1024;

/// Most times a looping placement may restart within one control interval.
pub const MAX_LOOP_RESTARTS: u64 = 32;

/// Most segments one call of [`plan`] may return, 36 MB of segments. The server plans 30 s at a
/// time, so this allows about 178 clips with animated gains sounding throughout.
pub const MAX_PLAN_SEGMENTS: usize = 500_000;

/// Most segments the browser preview's plan of the whole timeline may hold.
pub const MAX_PREVIEW_SEGMENTS: usize = 200_000;

/// Most control intervals the browser preview's plan may cover, about 3 hours.
pub const MAX_PREVIEW_INTERVALS: u64 = 1 << 20;

const SAMPLE_RATE: f64 = AUDIO_SAMPLE_RATE as f64;

/// What the mixer plays: the voices, the segments of root samples each plays, and the fades of
/// the placements segments play inside.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioPlan {
    pub voices: Vec<AudioVoice>,
    pub segments: Vec<AudioSegment>,
    pub envelopes: Vec<Envelope>,
}

/// A clip of a media file as one instance plays it: a clip of the root's timeline, or of a
/// template's for one chain of placements.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioVoice {
    pub source: String,
    /// The source sample at the start of the clip's range.
    pub source_start: f64,
    /// The clip's length and its fades, in samples.
    pub duration: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    pub fade_in_curve: FadeCurve,
    pub fade_out_curve: FadeCurve,
    /// Source samples the clip moves through per sample of its own.
    pub speed: f64,
    /// Whether the clip plays its range backwards.
    pub reverse: bool,
    /// Source samples in the clip's range, when it has an end.
    pub range_length: Option<f64>,
    /// Whether the range repeats until the clip ends.
    pub loops: bool,
    /// Equal-power stereo pan, from -1, left, to 1, right.
    pub pan: f64,
    /// Where the composition has the clip, for the failure of a source that can't be read.
    pub at: MediaLocation,
}

/// The fades of the placements a segment plays inside, which multiply its gain.
#[derive(Debug, Clone, PartialEq)]
pub struct Envelope(pub Vec<PlacementFade>);

/// A placement's fades: over `fade_in` samples from root sample `start`, and over `fade_out`
/// samples to its end, `duration` samples on.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacementFade {
    pub start: f64,
    pub duration: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    pub fade_in_curve: FadeCurve,
    pub fade_out_curve: FadeCurve,
}

/// Root samples `start + i` for `i` in `0..frames`, where a voice plays its clip at
/// `position + i` samples from the clip's start, at a gain moving linearly from `gain[0]` at
/// `i = 0` to `gain[1]` at `i = frames`, inside the placements of `envelope`. Only positions in
/// `[from, to)` sound: the clip, cut by its range and by the placements that play it.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioSegment {
    pub voice: usize,
    pub start: u64,
    pub frames: u64,
    pub position: f64,
    pub from: f64,
    pub to: f64,
    pub gain: [f64; 2],
    pub envelope: Option<usize>,
}

/// What sounds in root samples `[start, start + frames)`. Every control interval that overlaps
/// them is planned whole, so a sample is planned alike whatever range asks for it. `media` is
/// what expressions that measure text use. A plan of more than [`MAX_PLAN_SEGMENTS`] segments
/// fails instead of growing; plan shorter ranges.
pub fn plan(
    composition: &Composition,
    media: Option<&dyn MediaStore>,
    start: u64,
    frames: u64,
) -> crate::Result<AudioPlan> {
    plan_within(composition, media, start, frames, MAX_PLAN_SEGMENTS)
}

pub(super) fn plan_within(
    composition: &Composition,
    media: Option<&dyn MediaStore>,
    start: u64,
    frames: u64,
    max_segments: usize,
) -> crate::Result<AudioPlan> {
    if frames == 0 || !composition.has_audio() {
        return Ok(AudioPlan::default());
    }
    let last = start.saturating_add(frames - 1) / CONTROL_FRAMES;
    let window = planned_window(start / CONTROL_FRAMES, last);
    let compiled = Compiled::new(composition, media, Some(window))?;
    let mut planner = Planner::new(&compiled);
    for interval in start / CONTROL_FRAMES..=last {
        planner.interval(interval * CONTROL_FRAMES)?;
        if planner.plan.segments.len() > max_segments {
            return Err(limit(format!(
                "planning samples {start} to {} makes more than {max_segments} segments by sample {}. Animated gains split the sound into a segment every {CONTROL_FRAMES} samples, so animate fewer clips or mix a shorter range",
                start.saturating_add(frames),
                interval * CONTROL_FRAMES,
            )));
        }
    }
    Ok(planner.finish())
}

#[cfg(test)]
pub(super) fn clips_examined(
    composition: &Composition,
    start: u64,
    frames: u64,
) -> crate::Result<usize> {
    let last = start.saturating_add(frames - 1) / CONTROL_FRAMES;
    let compiled = Compiled::new(
        composition,
        None,
        Some(planned_window(start / CONTROL_FRAMES, last)),
    )?;
    let mut planner = Planner::new(&compiled);
    for interval in start / CONTROL_FRAMES..=last {
        planner.interval(interval * CONTROL_FRAMES)?;
    }
    Ok(planner.examined)
}

/// What sounds over the root's whole timeline, which the browser preview plays and loops. A
/// timeline of more than [`MAX_PREVIEW_INTERVALS`] control intervals, or sounds that make more
/// than [`MAX_PREVIEW_SEGMENTS`] segments, fail instead of building a plan that large.
pub fn preview_plan(
    composition: &Composition,
    media: Option<&dyn MediaStore>,
) -> crate::Result<AudioPlan> {
    preview_plan_within(composition, media, MAX_PREVIEW_SEGMENTS)
}

pub(super) fn preview_plan_within(
    composition: &Composition,
    media: Option<&dyn MediaStore>,
    max_segments: usize,
) -> crate::Result<AudioPlan> {
    if !composition.has_audio() {
        return Ok(AudioPlan::default());
    }
    let timeline = composition.timeline();
    let samples = frames_to_samples(f64::from(timeline.duration_frames), timeline.fps());
    let intervals = (samples.ceil() as u64).div_ceil(CONTROL_FRAMES);
    if intervals > MAX_PREVIEW_INTERVALS {
        return Err(limit(format!(
            "the preview plans at most {MAX_PREVIEW_INTERVALS} control intervals of {CONTROL_FRAMES} samples ({:.0} s), and this timeline is {:.0} s",
            (MAX_PREVIEW_INTERVALS * CONTROL_FRAMES) as f64 / SAMPLE_RATE,
            samples / SAMPLE_RATE,
        )));
    }
    let compiled = Compiled::new(composition, media, None)?;
    let mut planner = Planner::new(&compiled);
    for interval in 0..intervals {
        planner.interval(interval * CONTROL_FRAMES)?;
        if planner.plan.segments.len() > max_segments {
            return Err(limit(format!(
                "the preview plan of the whole timeline has more than {max_segments} segments by {:.0} s. Animated gains split the sound into a segment every {CONTROL_FRAMES} samples, so animate fewer clips or shorten the composition",
                ((interval + 1) * CONTROL_FRAMES) as f64 / SAMPLE_RATE,
            )));
        }
    }
    Ok(planner.finish())
}

/// The root samples control intervals `first..=last` plan.
fn planned_window(first: u64, last: u64) -> Window {
    (
        (first * CONTROL_FRAMES) as f64,
        (last.saturating_add(1) * CONTROL_FRAMES) as f64,
    )
}

/// Samples `[start, end)` of a timeline that a plan can sound, or `None` for all of them.
type Window = (f64, f64);

/// Whether samples `[start, end)` of a timeline lie outside `window`, by more than a sample so
/// rounding never drops what plays at its edge.
fn outside(window: Option<Window>, start: f64, end: f64) -> bool {
    window.is_some_and(|(low, high)| end < low - 1.0 || start > high + 1.0)
}

fn limit(details: String) -> LumenError {
    MediaError::AudioLimit { details }.into()
}

/// Spans of samples, found by where they overlap a query. Their indices are sorted by start, and
/// a binary tree is laid over them with each range's middle as its node, so a query skips every
/// range whose spans all end before it.
pub(super) struct SpanIndex {
    by_start: Vec<usize>,
    /// The start and end of the span at each place of `by_start`.
    spans: Vec<(f64, f64)>,
    /// The latest end among the spans of the range each place of `by_start` is the middle of.
    latest_end: Vec<f64>,
}

impl SpanIndex {
    pub(super) fn new(spans: impl IntoIterator<Item = (f64, f64)>) -> Self {
        let mut keyed: Vec<(usize, (f64, f64))> = spans.into_iter().enumerate().collect();
        keyed.sort_unstable_by(|(a, (a_start, _)), (b, (b_start, _))| {
            a_start.total_cmp(b_start).then(a.cmp(b))
        });
        let (by_start, spans): (Vec<usize>, Vec<(f64, f64)>) = keyed.into_iter().unzip();
        let mut latest_end = vec![0.0; spans.len()];
        fn fill(spans: &[(f64, f64)], latest_end: &mut [f64], from: usize, to: usize) -> f64 {
            if from >= to {
                return f64::NEG_INFINITY;
            }
            let middle = from + (to - from) / 2;
            let latest = spans[middle]
                .1
                .max(fill(spans, latest_end, from, middle))
                .max(fill(spans, latest_end, middle + 1, to));
            latest_end[middle] = latest;
            latest
        }
        fill(&spans, &mut latest_end, 0, spans.len());
        Self {
            by_start,
            spans,
            latest_end,
        }
    }

    /// The spans, in the order they were given, that reach somewhere in `[low, high]`, counting
    /// in `looked_at` the places of the tree the search looked at.
    pub(super) fn overlapping(&self, low: f64, high: f64, looked_at: &mut usize) -> Vec<usize> {
        let mut found = Vec::new();
        let mut ranges = vec![(0, self.spans.len())];
        while let Some((from, to)) = ranges.pop() {
            if from >= to {
                continue;
            }
            let middle = from + (to - from) / 2;
            if self.latest_end[middle] < low {
                continue;
            }
            *looked_at += 1;
            let (start, end) = self.spans[middle];
            ranges.push((from, middle));
            if start <= high {
                if end >= low {
                    found.push(self.by_start[middle]);
                }
                ranges.push((middle + 1, to));
            }
        }
        found.sort_unstable();
        found
    }
}

/// The root's audio timeline compiled, and the voices its clips of media files play.
struct Compiled<'a> {
    composition: &'a Composition,
    media: Option<&'a dyn MediaStore>,
    root: Option<Timeline<'a>>,
    voices: Vec<AudioVoice>,
}

/// An audio timeline as one instance of its composition plays it: the clips that can sound, with
/// their times in samples of the timeline.
struct Timeline<'a> {
    scope: Scope<'a>,
    /// Whether a placement on the way sets a prop by expression, so the scope's props change
    /// with time.
    animated: bool,
    items: Vec<Item<'a>>,
    spans: SpanIndex,
}

struct Item<'a> {
    track: &'a AudioTrack,
    clip: &'a AudioClip,
    /// The track's and the clip's gains multiplied, when both are fixed.
    fixed_gain: Option<f64>,
    /// The sample of the timeline the clip starts at, and how many it plays.
    start: f64,
    duration: f64,
    kind: ItemKind<'a>,
}

enum ItemKind<'a> {
    /// A clip of a media file: its voice, and the position of the clip its range runs out at.
    Voice {
        voice: usize,
        end: f64,
    },
    Placement(Box<Placement<'a>>),
}

/// A clip that places a composition's timeline.
struct Placement<'a> {
    /// Tells placements apart, for the envelopes of their fades.
    id: usize,
    placement: &'a CompositionAudio,
    template: TemplateRef<'a>,
    /// The template's sample at the placement's start, and how many samples of the template its
    /// range plays, when that is known.
    content_start: f64,
    content_length: Option<f64>,
    loops: bool,
    fade_in: f64,
    fade_out: f64,
    timeline: Timeline<'a>,
}

impl<'a> Compiled<'a> {
    /// The root's timeline, compiled only where it can sound in `window`.
    fn new(
        composition: &'a Composition,
        media: Option<&'a dyn MediaStore>,
        window: Option<Window>,
    ) -> crate::Result<Self> {
        let mut compiled = Self {
            composition,
            media,
            root: None,
            voices: Vec::new(),
        };
        let mut placements = 0;
        if let Some(audio) = composition.audio() {
            let root = Scope::root(composition);
            compiled.root =
                Some(compiled.timeline(audio, root, false, 0, window, &mut placements)?);
        }
        Ok(compiled)
    }

    /// `audio` compiled in `scope`, `depth` placements below the root, leaving out clips that
    /// play only outside `window` of its samples.
    fn timeline(
        &mut self,
        audio: &'a AudioTimeline,
        scope: Scope<'a>,
        animated: bool,
        depth: u32,
        window: Option<Window>,
        placements: &mut usize,
    ) -> crate::Result<Timeline<'a>> {
        if depth > MAX_GRAPH_DEPTH {
            return Err(limit(format!(
                "audio clips place compositions more than {MAX_GRAPH_DEPTH} deep"
            )));
        }
        let has_solo = audio.tracks.iter().any(|track| track.solo);
        let mut items = Vec::new();
        for (index, clip) in audio.clips.iter().enumerate() {
            let track = (audio.tracks.iter())
                .find(|track| track.id == clip.track_id)
                .ok_or_else(|| MediaError::UnknownAudioTrack {
                    clip: clip.id.clone(),
                    track: clip.track_id.clone(),
                })?;
            if track.muted
                || (has_solo && !track.solo)
                || track.gain.is_silent()
                || clip.gain.is_silent()
            {
                continue;
            }
            let fixed_gain = match (&track.gain, &clip.gain) {
                (AudioGain::Value(track), AudioGain::Value(clip)) => {
                    Some(f64::from(*track) * f64::from(*clip))
                }
                _ => None,
            };
            let item = |start, duration, kind| Item {
                track,
                clip,
                fixed_gain,
                start,
                duration,
                kind,
            };
            match &clip.content {
                AudioContent::Media(media) => {
                    let start = seconds_to_sample(media.start_seconds);
                    let duration = seconds_to_sample(media.duration_seconds).max(1.0);
                    if outside(window, start, start + duration) {
                        continue;
                    }
                    let range_start = seconds_to_sample(media.range_start_seconds);
                    let range_length = media
                        .range_end_seconds
                        .map(|end| (seconds_to_sample(end) - range_start).max(1.0));
                    let loops = media.on_end == RangeEnd::Loop && range_length.is_some();
                    let end = match range_length {
                        Some(length) if !loops => (length / media.speed).min(duration),
                        _ => duration,
                    };
                    self.voices.push(AudioVoice {
                        source: clip_source(&scope, &media.source),
                        source_start: range_start,
                        duration,
                        fade_in: seconds_to_sample(clip.fade_in_seconds).min(duration),
                        fade_out: seconds_to_sample(clip.fade_out_seconds).min(duration),
                        fade_in_curve: clip.fade_in_curve,
                        fade_out_curve: clip.fade_out_curve,
                        speed: media.speed,
                        reverse: media.reverse,
                        range_length,
                        loops,
                        pan: media.pan,
                        at: MediaLocation::AudioClip {
                            template: scope.template_name().map(str::to_string),
                            track: clip.track_id.clone(),
                            clip: clip.id.clone(),
                            index,
                            prop: None,
                        },
                    });
                    let voice = self.voices.len() - 1;
                    items.push(item(start, duration, ItemKind::Voice { voice, end }));
                }
                AudioContent::Composition(placement) => {
                    let Some(placed) = self.placement(clip, placement, &scope)? else {
                        continue;
                    };
                    let end = placed.start + placed.duration;
                    if outside(window, placed.start, end) {
                        continue;
                    }
                    let loops =
                        placement.on_end == RangeEnd::Loop && placed.content_length.is_some();
                    // The template's samples that play where the placement meets the window.
                    let window = match window {
                        Some((low, high)) if !loops => Some((
                            placed.content_start + low.max(placed.start) - placed.start,
                            placed.content_start + high.min(end) - placed.start,
                        )),
                        _ => None,
                    };
                    let Some(audio) = &placed.template.template.audio else {
                        continue;
                    };
                    let animated = animated
                        || (placement.props.0.values())
                            .any(|value| matches!(value, ClipPropValue::Expr(_)));
                    let child = Scope::template(self.composition, placed.template, placed.props);
                    let timeline =
                        self.timeline(audio, child, animated, depth + 1, window, placements)?;
                    if timeline.items.is_empty() {
                        continue;
                    }
                    *placements += 1;
                    let duration = placed.duration;
                    items.push(item(
                        placed.start,
                        duration,
                        ItemKind::Placement(Box::new(Placement {
                            id: *placements,
                            placement,
                            template: placed.template,
                            content_start: placed.content_start,
                            content_length: placed.content_length,
                            loops,
                            fade_in: seconds_to_sample(clip.fade_in_seconds).min(duration),
                            fade_out: seconds_to_sample(clip.fade_out_seconds).min(duration),
                            timeline,
                        })),
                    ));
                }
            }
        }
        let spans = SpanIndex::new(
            items
                .iter()
                .map(|item| (item.start, item.start + item.duration)),
        );
        Ok(Timeline {
            scope,
            animated,
            items,
            spans,
        })
    }

    /// Where `placement`, clip `clip` of the timeline of `scope`, plays, and the props of the
    /// instance. `None` when it plays nothing.
    fn placement(
        &self,
        clip: &'a AudioClip,
        placement: &'a CompositionAudio,
        scope: &Scope<'a>,
    ) -> crate::Result<Option<Placed<'a>>> {
        let fail = |details: String| {
            let error = LumenError::evaluate(format!("audio clip `{}` {details}", clip.id));
            match scope.template_name() {
                Some(template) => {
                    LumenError::evaluate(format!("composition `{template}`: {error}"))
                }
                None => error,
            }
        };
        let template = self
            .composition
            .template(&placement.composition)
            .ok_or_else(|| {
                fail(format!(
                    "places composition `{}`, which is not defined in `compositions`",
                    placement.composition
                ))
            })?;
        let ctx = scope.expr_context(FrameTime::from(0.0), self.media);
        let frames = |value: &Deferred<f64>, key: &str| -> crate::Result<f64> {
            let number = match value {
                Deferred::Value(number) => *number,
                Deferred::Expr(expression) => expression
                    .evaluate(&ctx)
                    .map_err(|error| fail(format!("{key}: {error}")))?
                    .as_f64()
                    .ok_or_else(|| fail(format!("{key} must be a number")))?,
            };
            if number.is_finite() {
                Ok(number)
            } else {
                Err(fail(format!("{key} must be finite, got {number}")))
            }
        };
        let fps = scope.scene.timeline.fps();
        let start_frame = frames(&placement.start_frame, "start_frame")?;
        let duration_frames = match placement.duration_frames {
            Deferred::Value(PLAY_TO_END) => {
                f64::from(scope.scene.timeline.duration_frames) - start_frame
            }
            ref duration => frames(duration, "duration_frames")?.max(0.0),
        };
        let range_start = frames(&placement.range_start_frame, "range_start_frame")?;
        let range_end = match &placement.range_end_frame {
            Some(end) => Some(frames(end, "range_end_frame")?),
            None => None,
        };
        let content = template.template;
        let content_fps = content.scene.timeline.fps();
        let length = match range_end {
            Some(end) => Some(end - range_start),
            None if content.has_duration => {
                Some(f64::from(content.scene.timeline.duration_frames) - range_start)
            }
            None => None,
        };
        let start = frames_to_samples(start_frame, fps);
        let duration = frames_to_samples(duration_frames, fps);
        let content_length = length.map(|length| frames_to_samples(length, content_fps));
        if duration <= 0.0 || content_length.is_some_and(|length| length <= 0.0) {
            return Ok(None);
        }
        let props_ctx = scope.expr_context(FrameTime::from(start_frame), self.media);
        let props =
            bind_props(
                &placement.props,
                content,
                &props_ctx,
                &|field, failure| match failure {
                    PropFailure::Evaluate(error) => fail(format!("{field}: {error}")),
                    PropFailure::Invalid(details) => fail(format!("{field}: {details}")),
                },
            )?;
        Ok(Some(Placed {
            template,
            props,
            start,
            duration,
            content_start: frames_to_samples(range_start, content_fps),
            content_length,
        }))
    }
}

/// Where a placement plays: its start and duration in samples of the timeline it is in, and the
/// template's samples its range starts at and plays, with the props of the instance.
struct Placed<'a> {
    template: TemplateRef<'a>,
    props: crate::scope::PropValues,
    start: f64,
    duration: f64,
    content_start: f64,
    content_length: Option<f64>,
}

/// One timeline on the way from the root to what is being planned, for one restart of each loop
/// on the way.
struct Level<'t, 'a> {
    timeline: &'t Timeline<'a>,
    /// The root sample where the timeline's sample 0 is.
    base: f64,
    /// The placement that plays this timeline, the root sample it starts at, and which restart
    /// of its loop this is. `None` at the root.
    placed: Option<(&'t Item<'a>, &'t Placement<'a>, f64, i64)>,
}

/// The state of planning one range.
struct Planner<'c, 'a> {
    compiled: &'c Compiled<'a>,
    /// The voice of the plan each compiled voice is, once it has sounded.
    voices: Vec<Option<usize>>,
    /// The envelope of each chain of placements and restarts that has fades.
    envelopes: HashMap<Vec<(usize, i64)>, usize>,
    /// The last segment of each voice, which the next may extend.
    last_segments: HashMap<usize, usize>,
    /// Clips sounding, and placements entered, in the interval being planned.
    sounding: usize,
    entered: usize,
    /// Clips of audio timelines looked at so far, to check an interval's work follows what sounds.
    examined: usize,
    plan: AudioPlan,
}

/// `x` rounded up to a whole sample, or to the one it is within rounding error of.
fn ceil_sample(x: f64) -> f64 {
    let whole = x.round();
    if (x - whole).abs() <= 1e-6 {
        whole
    } else {
        x.ceil()
    }
}

impl<'c, 'a> Planner<'c, 'a> {
    fn new(compiled: &'c Compiled<'a>) -> Self {
        Self {
            compiled,
            voices: vec![None; compiled.voices.len()],
            envelopes: HashMap::new(),
            last_segments: HashMap::new(),
            sounding: 0,
            entered: 0,
            examined: 0,
            plan: AudioPlan::default(),
        }
    }

    /// The plan, its segments in the document order of their clips, so the mixer sums a sample
    /// alike whatever range was planned.
    fn finish(self) -> AudioPlan {
        let mut order = vec![0; self.plan.voices.len()];
        for (compiled, planned) in self.voices.iter().enumerate() {
            if let Some(planned) = planned {
                order[*planned] = compiled;
            }
        }
        let mut plan = self.plan;
        plan.segments
            .sort_by_key(|segment| (order[segment.voice], segment.start));
        plan
    }

    /// Plans root samples `[start, start + CONTROL_FRAMES)`.
    fn interval(&mut self, start: u64) -> crate::Result<()> {
        self.sounding = 0;
        self.entered = 0;
        let Some(root) = &self.compiled.root else {
            return Ok(());
        };
        let mut levels = vec![Level {
            timeline: root,
            base: 0.0,
            placed: None,
        }];
        let range = (start as f64, start.saturating_add(CONTROL_FRAMES) as f64);
        self.walk(&mut levels, (f64::NEG_INFINITY, f64::INFINITY), range)
    }

    /// Plans what the last of `levels` plays in the root samples `window` lets through and
    /// `range` asks for.
    fn walk(
        &mut self,
        levels: &mut Vec<Level<'c, 'a>>,
        window: (f64, f64),
        range: (f64, f64),
    ) -> crate::Result<()> {
        let level = levels.last().expect("the root is the first level");
        let (timeline, base) = (level.timeline, level.base);
        let (low, high) = (window.0.max(range.0), window.1.min(range.1));
        if low >= high {
            return Ok(());
        }
        for index in timeline
            .spans
            .overlapping(low - base, high - base, &mut self.examined)
        {
            let item = &timeline.items[index];
            let start = base + item.start;
            let shown = (window.0.max(start), window.1.min(start + item.duration));
            match &item.kind {
                ItemKind::Voice { voice, end } => {
                    let cut = (shown.0, shown.1.min(start + end));
                    self.play(levels, item, *voice, start, cut, range)?;
                }
                ItemKind::Placement(placement) => {
                    self.enter(levels, item, placement, start, shown, range)?;
                }
            }
        }
        Ok(())
    }

    /// Plans what `placement`, starting at root sample `start` and shown over `shown`, plays in
    /// `range`, once for each restart of its loop there.
    fn enter(
        &mut self,
        levels: &mut Vec<Level<'c, 'a>>,
        item: &'c Item<'a>,
        placement: &'c Placement<'a>,
        start: f64,
        shown: (f64, f64),
        range: (f64, f64),
    ) -> crate::Result<()> {
        let reach = (shown.0.max(range.0), shown.1.min(range.1));
        if reach.0 >= reach.1 {
            return Ok(());
        }
        let passes = match placement.content_length {
            Some(length) if placement.loops => {
                let first = ((reach.0 - start) / length).floor().max(0.0);
                let last = (((reach.1 - start) / length).ceil() - 1.0).max(first);
                if last - first >= MAX_LOOP_RESTARTS as f64 {
                    return Err(limit(format!(
                        "audio clip `{}` restarts its loop more than {MAX_LOOP_RESTARTS} times within {CONTROL_FRAMES} samples around sample {}. Loop a longer range",
                        item.clip.id, range.0
                    )));
                }
                (first as i64..=last as i64)
                    .map(|repeat| {
                        let at = start + repeat as f64 * length;
                        (repeat, at, (shown.0.max(at), shown.1.min(at + length)))
                    })
                    .collect()
            }
            length => {
                let end = length.map_or(shown.1, |length| shown.1.min(start + length));
                vec![(0, start, (shown.0, end))]
            }
        };
        for (repeat, at, window) in passes {
            if window.0 >= window.1 {
                continue;
            }
            self.entered += 1;
            if self.entered > MAX_ACTIVE_CLIPS {
                return Err(limit(format!(
                    "more than {MAX_ACTIVE_CLIPS} placements of compositions are playing sound at once around sample {}, counting each restart of a loop. Place fewer at a time",
                    range.0
                )));
            }
            levels.push(Level {
                timeline: &placement.timeline,
                base: at - placement.content_start,
                placed: Some((item, placement, start, repeat)),
            });
            let walked = self.walk(levels, window, range);
            levels.pop();
            walked?;
        }
        Ok(())
    }

    /// Adds the segment voice `voice` plays in `range`: clip `item` of the last of `levels`,
    /// whose position 0 is root sample `start`, sounding over the root samples `window`.
    fn play(
        &mut self,
        levels: &[Level<'c, 'a>],
        item: &'c Item<'a>,
        voice: usize,
        start: f64,
        window: (f64, f64),
        range: (f64, f64),
    ) -> crate::Result<()> {
        let (from, to) = ((window.0 - start).max(0.0), window.1 - start);
        let first = ceil_sample(start + from).max(range.0);
        let end = ceil_sample(start + to).min(range.1);
        if !(from < to && first < end) {
            return Ok(());
        }
        let frames = (end - first) as u64;
        let first = first as u64;
        let gain = [
            self.gain(levels, item, first as f64)?,
            self.gain(levels, item, (first + frames) as f64)?,
        ];
        let envelope = self.envelope(levels);
        let voice = *self.voices[voice].get_or_insert_with(|| {
            self.plan.voices.push(self.compiled.voices[voice].clone());
            self.plan.voices.len() - 1
        });
        self.push(AudioSegment {
            voice,
            start: first,
            frames,
            position: (first as f64 - start).max(from),
            from,
            to,
            gain,
            envelope,
        })
    }

    /// The gains of `item` and of the placements on the way to it multiplied, at root sample
    /// `sample`.
    fn gain(&self, levels: &[Level<'c, 'a>], item: &Item<'a>, sample: f64) -> crate::Result<f64> {
        let items = (levels.iter().skip(1))
            .map(|level| level.placed.expect("only the root has no placement").0)
            .chain([item]);
        let mut gain = 1.0;
        for (depth, item) in items.enumerate() {
            gain *= match item.fixed_gain {
                Some(fixed) => fixed,
                None => {
                    let scope = self.scope_at(levels, depth, sample)?;
                    let local = sample - levels[depth].base;
                    self.item_gain(&scope, item, local)?
                }
            };
        }
        Ok(gain)
    }

    /// The scope of `levels[depth]` at root sample `sample`: its props are what each placement
    /// on the way sets at the time it is at then.
    fn scope_at(
        &self,
        levels: &[Level<'c, 'a>],
        depth: usize,
        sample: f64,
    ) -> crate::Result<Cow<'c, Scope<'a>>> {
        let timeline = levels[depth].timeline;
        if !timeline.animated {
            return Ok(Cow::Borrowed(&timeline.scope));
        }
        let composition = self.compiled.composition;
        let mut scope = Scope::root(composition);
        for (above, level) in levels[..=depth].iter().enumerate().skip(1) {
            let (_, placement, _, _) = level.placed.expect("only the root has no placement");
            let parent = &levels[above - 1];
            let frame = (sample - parent.base) * scope.scene.timeline.fps() / SAMPLE_RATE;
            let ctx = scope.expr_context(FrameTime::from(frame), self.compiled.media);
            let props = bind_props(
                &placement.placement.props,
                placement.template.template,
                &ctx,
                &|field, failure| match failure {
                    PropFailure::Evaluate(error) => {
                        LumenError::evaluate(format!("audio placement {field}: {error}"))
                    }
                    PropFailure::Invalid(details) => {
                        LumenError::evaluate(format!("audio placement {field}: {details}"))
                    }
                },
            )?;
            scope = Scope::template(composition, placement.template, props);
        }
        Ok(Cow::Owned(scope))
    }

    /// The track's and the clip's gain of `item` multiplied, at sample `sample` of the timeline
    /// `scope` is the instance of.
    fn item_gain(&self, scope: &Scope<'_>, item: &Item<'_>, sample: f64) -> crate::Result<f64> {
        let frame = sample * scope.scene.timeline.fps() / SAMPLE_RATE;
        let ctx = scope.expr_context(FrameTime::from(frame), self.compiled.media);
        let located = |what: String| {
            move |error: LumenError| {
                let error = LumenError::evaluate(format!("audio {what} gain: {error}"));
                match scope.template_name() {
                    Some(template) => {
                        LumenError::evaluate(format!("composition `{template}`: {error}"))
                    }
                    None => error,
                }
            }
        };
        let track_gain =
            (item.track.gain.eval(&ctx)).map_err(located(format!("track `{}`", item.track.id)))?;
        let clip_gain =
            (item.clip.gain.eval(&ctx)).map_err(located(format!("clip `{}`", item.clip.id)))?;
        Ok(track_gain * clip_gain)
    }

    /// The envelope of the placements on the way, when any of them fades.
    fn envelope(&mut self, levels: &[Level<'c, 'a>]) -> Option<usize> {
        let placed = levels.iter().filter_map(|level| level.placed);
        if !placed
            .clone()
            .any(|(_, placement, _, _)| placement.fade_in > 0.0 || placement.fade_out > 0.0)
        {
            return None;
        }
        let key = placed
            .clone()
            .map(|(_, placement, _, repeat)| (placement.id, repeat))
            .collect();
        let envelopes = &mut self.plan.envelopes;
        Some(*self.envelopes.entry(key).or_insert_with(|| {
            let fades = placed
                .filter(|(_, placement, _, _)| placement.fade_in > 0.0 || placement.fade_out > 0.0)
                .map(|(item, placement, start, _)| PlacementFade {
                    start,
                    duration: item.duration,
                    fade_in: placement.fade_in,
                    fade_out: placement.fade_out,
                    fade_in_curve: item.clip.fade_in_curve,
                    fade_out_curve: item.clip.fade_out_curve,
                })
                .collect();
            envelopes.push(Envelope(fades));
            envelopes.len() - 1
        }))
    }

    /// Adds `segment`, extending the voice's last segment instead when it continues it at the
    /// same fixed gain.
    fn push(&mut self, segment: AudioSegment) -> crate::Result<()> {
        self.sounding += 1;
        if self.sounding > MAX_ACTIVE_VOICES {
            return Err(limit(format!(
                "more than {MAX_ACTIVE_VOICES} clips are sounding at once around sample {}",
                segment.start
            )));
        }
        if let Some(&last) = self.last_segments.get(&segment.voice) {
            let previous = &mut self.plan.segments[last];
            let continues = previous.start + previous.frames == segment.start
                && previous.from == segment.from
                && previous.to == segment.to
                && previous.envelope == segment.envelope
                && previous.gain[0] == previous.gain[1]
                && previous.gain == segment.gain
                && (previous.position + previous.frames as f64 - segment.position).abs() <= 1e-6;
            if continues {
                previous.frames += segment.frames;
                return Ok(());
            }
        }
        self.last_segments
            .insert(segment.voice, self.plan.segments.len());
        self.plan.segments.push(segment);
        Ok(())
    }
}

/// The name of the media a clip plays in `scope`: its own, or the asset prop of the template
/// instance it reads, which validation leaves as the only expression a source can be.
fn clip_source(scope: &Scope<'_>, source: &Deferred<String>) -> String {
    match source {
        Deferred::Value(name) => name.clone(),
        Deferred::Expr(expression) => crate::composition::bare_prop_read(expression)
            .and_then(|name| scope.props.as_deref()?.get(name))
            .map(ExpressionValue::as_string)
            .unwrap_or_default(),
    }
}
