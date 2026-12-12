//! Plays a composition template, or the branch on its `source` input, over a window of time.
//!
//! The clip shows over `[start_frame, start_frame + duration_frames)` of the composition it is in.
//! Within that window its content runs on its own clock from `range_start_frame`, at the content's
//! frame rate, and `on_end` fills the window once the content's range runs out. Outside the window
//! the clip is transparent and nothing upstream of it is recorded.
//!
//! The start and duration count frames of the composition the clip is in, and the range counts
//! frames of the content, so a template keeps its timing at any parent frame rate.
//!
//! A template is drawn at its own size from the top-left corner of the parent's canvas; place
//! it with a `transform` node. A template whose `media_output` reads a scene outputs that scene
//! instead, which the walk of the `render_3d` reaching the clip collects in the template's time.

use lumen_media::frames::PlaybackRange;

use crate::{
    composition::{CompositionTemplate, TemplateRef},
    error::LumenError,
    expr::ExpressionContext,
    node::{
        ClipPropValue, ClipProps, Deferred, DelegateEvalContext, NodeId, NodeParams, OutputRef,
        playback::PlaybackEnd,
    },
    scope::{FrameTime, PropValues, Routed, Scope},
};

/// The literal `duration_frames` that shows the clip to the end of the composition it is in. Other
/// negative literals are rejected, and a negative expression shows nothing.
pub const PLAY_TO_END: f64 = -1.0;

/// Plays a composition template, or its source, over a window of time.
#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct ClipParams {
    /// Template from `compositions` to play; empty plays the `source` input instead. A template
    /// whose `media_output` reads a scene makes the clip output that scene, for a `merge_3d` or
    /// `render_3d` to take.
    #[meta(name = "Composition", constant)]
    pub composition: String,
    /// Values for the template's props by name; expressions run in this composition's time.
    #[meta(name = "Props", constant)]
    pub props: ClipProps,
    /// Frame the clip starts at, in this composition's frames.
    #[meta(name = "Start", step = 1)]
    pub start_frame: f64,
    /// Frames the clip shows for, -1 or at least 0; -1 shows it to the end of this composition.
    #[meta(name = "Duration", min = -1, enforced_min, gap_from = -1, gap_to = 0, step = 1)]
    pub duration_frames: f64,
    /// First frame of the content to play, in the content's frames.
    #[meta(name = "Range start", step = 1)]
    pub range_start_frame: f64,
    /// Content frame the range ends before; the template's end when unset.
    #[meta(name = "Range end", step = 1)]
    pub range_end_frame: Option<f64>,
    /// Plays the frames forward play shows in reverse order, from the range's last to
    /// `range_start_frame`. A literal.
    #[meta(name = "Reverse", constant)]
    pub reverse: bool,
    /// What fills the clip's duration once the range runs out: nothing, its last frame, the
    /// range again, or the range back and forth, showing its first and last frames once a turn.
    /// A literal.
    #[meta(name = "On end", constant)]
    pub on_end: PlaybackEnd,
}

impl Default for ClipParams {
    fn default() -> Self {
        Self {
            composition: String::new(),
            props: ClipProps::default(),
            start_frame: 0.0,
            duration_frames: PLAY_TO_END,
            range_start_frame: 0.0,
            range_end_frame: None,
            reverse: false,
            on_end: PlaybackEnd::Hide,
        }
    }
}

/// Plays a composition template, or its source, over a window of time.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "clip", name = "Clip", category = "compositing")]
pub struct Clip {
    pub id: NodeId,
    #[params]
    pub params: ClipParamsDelegate,
    /// The branch to play when no `composition` is set.
    #[input(optional)]
    pub source: Option<OutputRef>,
}

/// When a clip shows and at which of its content's frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipWindow {
    /// The frames of the composition the clip is in that it shows over.
    pub start: f64,
    pub duration: f64,
    /// Frames per second of the content and of the composition the clip is in.
    pub content_fps: f64,
    pub fps: f64,
    /// The content frames played from the window's start.
    pub range: PlaybackRange,
}

impl ClipWindow {
    /// The content frame shown at `frame`, or `None` while the clip is hidden.
    pub fn local_frame(&self, frame: f64) -> Option<f64> {
        self.local_time(frame.into()).map(FrameTime::value)
    }

    /// The content time shown at `frame`, or `None` while the clip is hidden.
    pub(crate) fn local_time(&self, frame: FrameTime) -> Option<FrameTime> {
        let elapsed = frame.offset(-self.start);
        // NaN fails both comparisons, so a non-finite window or frame hides the clip.
        let inside = elapsed.num() >= 0.0 && elapsed.num() < self.duration * elapsed.den();
        if !inside {
            return None;
        }
        self.range.content_time(
            elapsed.at_rate(self.fps, self.content_fps),
            FrameTime::from(1.0).at_rate(self.fps, self.content_fps),
        )
    }

    /// Content frames per frame of the composition the clip is in.
    pub fn rate(&self) -> f64 {
        self.content_fps / self.fps
    }
}

impl Clip {
    /// The params that place the clip and its content in time, which take only values known
    /// before the first frame.
    pub const TIMING_PARAMS: &[&str] = &[
        "start_frame",
        "duration_frames",
        "range_start_frame",
        "range_end_frame",
        "reverse",
        "on_end",
    ];

    /// The template this clip plays, if it names one.
    pub fn template_name(&self) -> Option<&str> {
        match &self.params.composition {
            Deferred::Value(name) if !name.is_empty() => Some(name),
            _ => None,
        }
    }

    /// The prop values this clip sets, by name.
    pub fn props(&self) -> &ClipProps {
        static EMPTY: ClipProps = ClipProps(std::collections::BTreeMap::new());
        match &self.params.props {
            Deferred::Value(props) => props,
            Deferred::Expr(_) => &EMPTY,
        }
    }

    /// The template this clip plays in `scope`, or `None` when it plays its source.
    pub(crate) fn template<'a>(&self, scope: &Scope<'a>) -> crate::Result<Option<TemplateRef<'a>>> {
        let Some(name) = self.template_name() else {
            return Ok(None);
        };
        scope.root.template(name).map(Some).ok_or_else(|| {
            self.error(
                "composition",
                format!("composition `{name}` is not defined in `compositions`"),
            )
        })
    }

    /// The size of the canvas the clip's content is drawn on: its template's, or `scope`'s when it
    /// plays its source.
    #[cfg(feature = "3d")]
    pub(crate) fn content_canvas(&self, scope: &Scope<'_>) -> crate::Result<lumen_gpu::Size> {
        let settings = match self.template(scope)? {
            Some(template) => &template.template.scene.render_settings,
            None => &scope.scene.render_settings,
        };
        Ok(lumen_gpu::Size::new(
            settings.width.max(1),
            settings.height.max(1),
        ))
    }

    /// When the clip shows in `scope`, evaluated at `ctx`'s frame.
    pub(crate) fn window(
        &self,
        scope: &Scope<'_>,
        ctx: &ExpressionContext<'_>,
    ) -> crate::Result<ClipWindow> {
        let eval = DelegateEvalContext::new(self.id, ctx);
        let number = |value: &Deferred<f64>, name: &str| {
            let number = value.eval(self.id, name, ctx)?;
            if number.is_finite() {
                Ok(number)
            } else {
                Err(self.error(name, "must be finite".to_string()))
            }
        };
        let start = number(&self.params.start_frame, "start_frame")?;
        let range_start = number(&self.params.range_start_frame, "range_start_frame")?;
        let range_end = match &self.params.range_end_frame {
            Some(end) => Some(number(end, "range_end_frame")?),
            None => None,
        };
        let reverse = eval.eval_field("reverse", &self.params.reverse)?;
        let end = eval.eval_field("on_end", &self.params.on_end)?;
        let template = self.template(scope)?.map(|template| template.template);
        let length = match (range_end, template) {
            (Some(range_end), _) => Some(range_end - range_start),
            (None, Some(template)) if template.has_duration => {
                Some(f64::from(template.scene.timeline.duration_frames) - range_start)
            }
            _ => None,
        };
        let duration = if matches!(self.params.duration_frames, Deferred::Value(PLAY_TO_END)) {
            f64::from(scope.scene.timeline.duration_frames) - start
        } else {
            number(&self.params.duration_frames, "duration_frames")?.max(0.0)
        };
        Ok(ClipWindow {
            start,
            duration,
            content_fps: template.map_or(scope.scene.timeline.fps(), |template| {
                template.scene.timeline.fps()
            }),
            fps: scope.scene.timeline.fps(),
            range: PlaybackRange {
                start: range_start,
                length,
                reverse,
                end: end.into(),
            },
        })
    }

    /// What the clip shows at `frame` in `scope`: its content's output in the content's own
    /// frame and scope, or `None` while it is hidden.
    pub(crate) fn route<'a>(
        &self,
        scope: &Scope<'a>,
        frame: FrameTime,
        media: Option<&dyn crate::media::MediaStore>,
    ) -> crate::Result<Option<Routed<'a>>> {
        let ctx = scope.expr_context(frame, media);
        let Some(local) = self.window(scope, &ctx)?.local_time(frame) else {
            return Ok(None);
        };
        let Some(template) = self.template(scope)? else {
            return Ok(self.source.map(|source| Routed {
                input: source,
                frame: local,
                scope: scope.clone(),
                instance: Some(self.id),
            }));
        };
        let props = self.instance_props(template.template, &ctx)?;
        let child = Scope::template(scope.root, template, props);
        let Some(crate::node::NodeKind::MediaOutput(output)) = child.node(child.output) else {
            unreachable!("a scope's output is a media output node");
        };
        Ok(output.source.map(|source| Routed {
            input: source,
            frame: local,
            scope: child,
            instance: Some(self.id),
        }))
    }

    /// The template's props for this instance: each value this clip sets, evaluated at `ctx`,
    /// or the template's default.
    pub(crate) fn instance_props(
        &self,
        template: &CompositionTemplate,
        ctx: &ExpressionContext<'_>,
    ) -> crate::Result<PropValues> {
        bind_props(
            self.props(),
            template,
            ctx,
            &|field, failure| match failure {
                PropFailure::Evaluate(error) => error.located(self.id, field),
                PropFailure::Invalid(details) => self.error(field, details),
            },
        )
    }

    fn error(&self, field: &str, details: String) -> LumenError {
        LumenError::evaluate(details).located(self.id, field)
    }
}

impl crate::gpu::frame_graph::RecordNode for Clip {
    fn programs(&self, programs: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        programs.clip_crop()
    }

    fn record(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
    ) -> crate::Result<crate::gpu::frame_graph::Raster> {
        cx.record_clip(self)
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        let (Deferred::Value(start), Some(Deferred::Value(end))) =
            (&self.params.range_start_frame, &self.params.range_end_frame)
        else {
            return Vec::new();
        };
        if end > start {
            return Vec::new();
        }
        vec![(
            "range_end_frame",
            format!(
                "must be greater than range_start_frame ({start}), got {end}; the range holds no frames"
            ),
        )]
    }
}

/// Why a prop of a template instance has no value.
pub(crate) enum PropFailure {
    /// Its expression failed.
    Evaluate(LumenError),
    /// Its value isn't of the prop's kind.
    Invalid(String),
}

/// The props of an instance of `template` that `values` sets: each value evaluated at `ctx`, or
/// the template's default. `fail` makes the error for the field `props.<name>`.
pub(crate) fn bind_props(
    values: &ClipProps,
    template: &CompositionTemplate,
    ctx: &ExpressionContext<'_>,
    fail: &dyn Fn(&str, PropFailure) -> LumenError,
) -> crate::Result<PropValues> {
    let mut props = PropValues::new();
    for (name, def) in &template.props {
        let field = format!("props.{name}");
        let value = match values.0.get(name) {
            None => Ok(def.default.clone()),
            Some(ClipPropValue::Literal(value)) => def.kind.literal(value),
            Some(ClipPropValue::Expr(expr)) => {
                let value = expr
                    .evaluate(ctx)
                    .map_err(|error| fail(&field, PropFailure::Evaluate(error)))?;
                def.kind.check(value)
            }
        }
        .map_err(|details| fail(&field, PropFailure::Invalid(details)))?;
        props.insert(name.clone(), value);
    }
    Ok(props)
}

/// Why a clip can't reverse or loop content of unknown length.
pub(crate) fn unknown_length(plays_template: bool) -> String {
    let content = if plays_template {
        "the template has no duration of its own"
    } else {
        "a `source` input has no length"
    };
    format!("needs the content's length, and {content}; set `range_end_frame`")
}

#[cfg(test)]
mod tests {
    use lumen_media::frames::{PlaybackRange, RangeEnd};

    use super::ClipWindow;
    use crate::{
        node::{playback::PlaybackEnd, source::media_in::VideoPlayback},
        scope::FrameTime,
    };

    fn window(length: Option<f64>, reverse: bool, end: RangeEnd) -> ClipWindow {
        ClipWindow {
            start: 10.0,
            duration: 8.0,
            content_fps: 30.0,
            fps: 30.0,
            range: PlaybackRange {
                start: 2.0,
                length,
                reverse,
                end,
            },
        }
    }

    fn shown(clip: &ClipWindow, frames: std::ops::Range<u32>) -> Vec<Option<f64>> {
        frames.map(|frame| clip.local_frame(frame.into())).collect()
    }

    #[test]
    fn local_frames_follow_start_range_and_rate() {
        let clip = window(None, false, RangeEnd::Hide);
        assert_eq!(clip.local_frame(9.0), None);
        assert_eq!(clip.local_frame(10.0), Some(2.0));
        assert_eq!(clip.local_frame(13.5), Some(5.5));
        assert_eq!(clip.local_frame(18.0), None, "the duration ends the window");
        let half = ClipWindow {
            content_fps: 15.0,
            ..clip
        };
        assert_eq!(half.local_frame(13.0), Some(3.5));
    }

    #[test]
    fn end_fills_the_duration_once_the_range_runs_out() {
        let frames = |reverse, end| shown(&window(Some(3.0), reverse, end), 10..19);
        let some = |frames: &[f64]| frames.iter().copied().map(Some).collect::<Vec<_>>();
        assert_eq!(
            frames(false, RangeEnd::Hide),
            [some(&[2.0, 3.0, 4.0]), vec![None; 6]].concat()
        );
        assert_eq!(
            frames(false, RangeEnd::Hold),
            [some(&[2.0, 3.0, 4.0, 4.0, 4.0, 4.0, 4.0, 4.0]), vec![None]].concat()
        );
        assert_eq!(
            frames(false, RangeEnd::Loop),
            [some(&[2.0, 3.0, 4.0, 2.0, 3.0, 4.0, 2.0, 3.0]), vec![None]].concat()
        );
        assert_eq!(
            frames(true, RangeEnd::PingPong),
            [some(&[4.0, 3.0, 2.0, 3.0, 4.0, 3.0, 2.0, 3.0]), vec![None]].concat()
        );
    }

    /// A window from frame 0 that plays a template at `content_fps` from its start.
    fn template(content_fps: f64, fps: f64) -> ClipWindow {
        ClipWindow {
            start: 0.0,
            duration: 1000.0,
            content_fps,
            fps,
            ..window(None, false, RangeEnd::Hide)
        }
    }

    #[test]
    fn whole_frames_survive_a_template_at_another_frame_rate() {
        let source = |clip: &ClipWindow, frame: u32, content_fps: f64, source_fps: f64| {
            let local = clip.local_time(f64::from(frame).into()).unwrap();
            let playback = VideoPlayback {
                range: 0..u32::MAX,
                reverse: false,
                end: PlaybackEnd::Hold,
            };
            playback
                .source_frame("clip.mp4", local, content_fps, 1000, source_fps)
                .unwrap()
        };
        let clip = ClipWindow {
            start: 3.0,
            range: PlaybackRange {
                start: 4.0,
                ..template(24.0, 30.0).range
            },
            ..template(24.0, 30.0)
        };
        for frame in 3..250 {
            assert_eq!(
                source(&clip, frame, 24.0, 30.0),
                Some(frame - 3 + 5),
                "at {frame}"
            );
        }
        // 24 fps video in a 23.976 fps template on a 24 fps timeline.
        let clip = ClipWindow {
            range: PlaybackRange {
                start: 0.0,
                ..clip.range
            },
            ..template(f64::from(23.976_f32), 24.0)
        };
        for frame in 0..48 {
            assert_eq!(
                source(&clip, frame, f64::from(23.976_f32), 24.0),
                Some(frame),
                "at {frame}"
            );
        }
    }

    #[test]
    fn whole_frames_survive_nested_clips_back_to_the_same_rate() {
        let chains: [(f64, &[f32]); 2] = [
            (37.0, &[29.97, 59.94, 29.97]),
            (
                19.0,
                &[25.0, 120.0, 240.0, 120.0, 240.0, 120.0, 240.0, 24.0, 25.0],
            ),
        ];
        for (frame, chain) in chains {
            let local = chain.windows(2).fold(FrameTime::from(frame), |time, pair| {
                let (content_fps, fps) = (f64::from(pair[1]), f64::from(pair[0]));
                let clip = ClipWindow {
                    range: PlaybackRange {
                        start: 0.0,
                        ..template(content_fps, fps).range
                    },
                    ..template(content_fps, fps)
                };
                clip.local_time(time).unwrap()
            });
            assert_eq!(local.value(), frame, "{chain:?}");
        }
    }
}
