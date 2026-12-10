//! Plays a composition template, or the branch on its `source` input, over a window of time.
//!
//! Within the window `[start, start + duration)` the content runs on its own clock:
//!
//! ```text
//! local = (frame - start) * speed * content_fps / fps + offset
//! ```
//!
//! `start` and `duration` count frames of the composition the clip is in, and `offset` counts
//! frames of the content, so a template keeps its timing at any parent frame rate. Outside the
//! window the clip is transparent and nothing upstream of it is recorded, except that
//! `hold` and `loop` keep it showing after the window ends.
//!
//! A template is drawn at its own size from the top-left corner of the parent's canvas; place
//! it with a `transform` node. A template whose `media_output` reads a scene outputs that scene
//! instead, which the walk of the `render_3d` reaching the clip collects in the template's time.

use crate::{
    composition::{CompositionTemplate, TemplateRef},
    error::LumenError,
    expr::ExpressionContext,
    node::{
        ClipPropValue, ClipProps, Deferred, DelegateEvalContext, NodeId, NodeParams, OutputRef,
    },
    scope::{FrameTime, PropValues, Routed, Scope},
};

/// The literal `duration` that plays the content to its end. Other negative literals are
/// rejected, and a negative expression shows nothing.
pub const PLAY_TO_END: f64 = -1.0;

/// What a clip shows after its window ends.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::NodeEnum, lumen_macros::Delegate,
)]
#[repr(i64)]
#[delegate(kind = "enum")]
pub enum ClipEnd {
    #[default]
    Hide = 0,
    Hold = 1,
    Loop = 2,
}

/// Plays a composition template, or its source, over a window of time.
#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct ClipParams {
    /// Template from `compositions` to play; empty plays the `source` input instead. A template
    /// whose `media_output` reads a scene makes the clip output that scene, for a `merge_3d` or
    /// `render_3d` to take.
    #[meta(name = "Composition", constant)]
    pub composition: String,
    /// Frame the clip starts at, in this composition's frames.
    #[meta(name = "Start", step = 1)]
    pub start: f64,
    /// Frames the clip plays for, -1 or at least 0; -1 plays the template to its end, or a source
    /// to the end of this composition.
    #[meta(name = "Duration", min = -1, enforced_min, gap_from = -1, gap_to = 0, step = 1)]
    pub duration: f64,
    /// Frames of the content skipped at the start, in the content's frames.
    #[meta(name = "Offset", step = 1)]
    pub offset: f64,
    /// Playback rate of the content; must be greater than 0.
    #[meta(name = "Speed", step = 0.1)]
    pub speed: f64,
    /// What the clip shows after its window: nothing, its last frame, or the window again.
    #[meta(name = "End", constant)]
    pub end: ClipEnd,
    /// Values for the template's props by name; expressions run in this composition's time.
    #[meta(name = "Props", constant)]
    pub props: ClipProps,
}

impl Default for ClipParams {
    fn default() -> Self {
        Self {
            composition: String::new(),
            start: 0.0,
            duration: PLAY_TO_END,
            offset: 0.0,
            speed: 1.0,
            end: ClipEnd::Hide,
            props: ClipProps::default(),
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
    pub start: f64,
    pub duration: f64,
    /// The content frame the window ends at when it plays its template to the end. `duration` is
    /// the length up to it, converted to this composition's frames.
    pub content_end: Option<f64>,
    pub offset: f64,
    pub speed: f64,
    /// Frames per second of the content and of the composition the clip is in.
    pub content_fps: f64,
    pub fps: f64,
    pub end: ClipEnd,
}

impl ClipWindow {
    /// The content frame shown at `frame`, or `None` while the clip is hidden.
    pub fn local_frame(&self, frame: f64) -> Option<f64> {
        self.local_time(frame.into()).map(FrameTime::value)
    }

    /// The content time shown at `frame`, or `None` while the clip is hidden.
    ///
    /// `hold` freezes on the last whole frame inside the window, and `loop` wraps back to the
    /// window's start. The frame rates scale the numerator and denominator instead of
    /// dividing, so whole frames stay exact. Matching rates leave the denominator alone, which
    /// keeps a frame just below a whole one, as a looped `time_remap` target is. A window that
    /// plays its template to the end from a whole `offset` ends and loops on the content time,
    /// so it ends exactly where the content does. When `speed` is the only fraction in the
    /// product, a content time its rounding moved off a whole frame is put back on it.
    pub(crate) fn local_time(&self, frame: FrameTime) -> Option<FrameTime> {
        let den = frame.den();
        let elapsed = frame.num() - self.start * den;
        // NaN fails both comparisons, so a non-finite window or frame hides the clip.
        let started = elapsed >= 0.0;
        let has_duration = self.duration > 0.0;
        if !started || !has_duration {
            return None;
        }
        let whole_offset = self.offset.fract() == 0.0;
        // Reducing the rates changes how a fractional `offset` rounds when it's added.
        let (content_fps, fps) = if whole_offset || self.content_fps == self.fps {
            self.reduced_rates()
        } else {
            (self.content_fps, self.fps)
        };
        let unit = den * fps;
        let decimal_speed =
            self.speed.fract() != 0.0 && whole_offset && nearest_whole(self.speed).fract() != 0.0;
        // The content time past `offset`, as a numerator and denominator.
        let content = |elapsed: f64| {
            let shown = elapsed * self.speed * content_fps;
            if decimal_speed && elapsed.fract() == 0.0 {
                let frame = nearest_whole(shown / unit);
                if frame.fract() == 0.0 {
                    // Over a whole unit the time stays in it, so a video divides out the rates
                    // as stored, as at every other frame of the clip.
                    return if unit.fract() == 0.0 {
                        (frame * unit, unit)
                    } else {
                        (frame, 1.0)
                    };
                }
            }
            (shown, unit)
        };
        let (shown, unit) = content(elapsed);
        let length = self
            .content_end
            .filter(|_| whole_offset)
            .map(|end| (end - self.offset) * unit);
        let inside = match length {
            Some(length) => shown < length,
            None => elapsed < self.duration * den,
        };
        let (shown, unit) = if inside {
            (shown, unit)
        } else {
            match self.end {
                ClipEnd::Hide => return None,
                ClipEnd::Hold => {
                    let end = nearest_whole(self.start + self.duration).ceil();
                    content((end - 1.0 - self.start).max(0.0) * den)
                }
                ClipEnd::Loop => match length {
                    Some(length) => (shown.rem_euclid(length), unit),
                    None => content(elapsed.rem_euclid(self.duration * den)),
                },
            }
        };
        Some(FrameTime::new(shown + self.offset * unit, unit))
    }

    /// Content frames per frame of the composition the clip is in.
    pub fn rate(&self) -> f64 {
        self.speed * self.content_fps / self.fps
    }

    /// `content_fps` and `fps` divided by the largest number of at least 1 that both are whole
    /// multiples of, so times through nested clips grow only by the rates' ratio, like 2:1 for
    /// 59.94 into 29.97. Rates with no such common factor are returned as they are.
    fn reduced_rates(&self) -> (f64, f64) {
        if self.content_fps == self.fps {
            return (1.0, 1.0);
        }
        // `%` is exact on floats. Once a remainder is below 1, so is every common factor.
        let (mut a, mut b) = (self.content_fps, self.fps);
        while b >= 1.0 {
            (a, b) = (b, a % b);
        }
        if b == 0.0 {
            (self.content_fps / a, self.fps / a)
        } else {
            (self.content_fps, self.fps)
        }
    }
}

/// `value`, or the whole number it is within a few rounding steps of. A decimal `speed`, its
/// product with the elapsed frames and the division by the frame rate each round by at most half
/// a step of `f64::EPSILON`, so this covers them and leaves any other time alone.
fn nearest_whole(value: f64) -> f64 {
    let whole = value.round();
    if (value - whole).abs() <= whole.abs() * (4.0 * f64::EPSILON) {
        whole
    } else {
        value
    }
}

impl Clip {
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
        let number = |value: &Deferred<f64>, name: &str| {
            let number = value.eval(self.id, name, ctx)?;
            if number.is_finite() {
                Ok(number)
            } else {
                Err(self.error(name, "must be finite".to_string()))
            }
        };
        let start = number(&self.params.start, "start")?;
        let plays_to_end = matches!(self.params.duration, Deferred::Value(PLAY_TO_END));
        let duration = number(&self.params.duration, "duration")?.max(0.0);
        let offset = number(&self.params.offset, "offset")?;
        let speed = number(&self.params.speed, "speed")?;
        if speed <= 0.0 {
            return Err(self.error("speed", format!("must be greater than 0, got {speed}")));
        }
        let template = self.template(scope)?.map(|template| template.template);
        let content_fps = template.map_or(scope.scene.timeline.fps, |template| {
            template.scene.timeline.fps
        });
        let window = ClipWindow {
            start,
            duration: 0.0,
            content_end: template
                .filter(|_| plays_to_end)
                .map(|template| f64::from(template.scene.timeline.duration_frames)),
            offset,
            speed,
            content_fps,
            fps: scope.scene.timeline.fps,
            end: DelegateEvalContext::new(self.id, ctx).eval_field("end", &self.params.end)?,
        };
        let duration = if !plays_to_end {
            duration
        } else {
            match template {
                Some(template) => {
                    (f64::from(template.scene.timeline.duration_frames) - offset) / window.rate()
                }
                None => f64::from(scope.scene.timeline.duration_frames) - start,
            }
        };
        Ok(ClipWindow { duration, ..window })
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
        let values = &self.props().0;
        let mut props = PropValues::new();
        for (name, def) in &template.props {
            let value = match values.get(name) {
                None => Ok(def.default.clone()),
                Some(ClipPropValue::Literal(value)) => def.kind.literal(value),
                Some(ClipPropValue::Expr(expr)) => {
                    let value = expr
                        .evaluate(ctx)
                        .map_err(|error| error.located(self.id, &format!("props.{name}")))?;
                    def.kind.check(value)
                }
            }
            .map_err(|details| self.error(&format!("props.{name}"), details))?;
            props.insert(name.clone(), value);
        }
        Ok(props)
    }

    fn error(&self, field: &str, details: String) -> LumenError {
        LumenError::evaluate(details).located(self.id, field)
    }
}

impl crate::gpu::frame_graph::RecordNode for Clip {
    fn programs(&self, programs: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        programs.clip_crop()
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        match self.params.speed {
            Deferred::Value(speed) if speed.is_finite() && speed <= 0.0 => {
                vec![("speed", format!("must be greater than 0, got {speed}"))]
            }
            _ => Vec::new(),
        }
    }

    fn record(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
    ) -> crate::Result<crate::gpu::frame_graph::Raster> {
        cx.record_clip(self)
    }
}

#[cfg(test)]
mod tests {
    use super::{ClipEnd, ClipWindow};
    use crate::{
        node::source::media_in::{LoopMode, map_to_source_frame},
        scope::FrameTime,
    };

    fn window(end: ClipEnd) -> ClipWindow {
        ClipWindow {
            start: 10.0,
            duration: 4.0,
            content_end: None,
            offset: 2.0,
            speed: 0.5,
            content_fps: 30.0,
            fps: 30.0,
            end,
        }
    }

    #[test]
    fn local_frames_follow_start_offset_and_rate() {
        let clip = window(ClipEnd::Hide);
        assert_eq!(clip.local_frame(9.0), None);
        assert_eq!(clip.local_frame(10.0), Some(2.0));
        assert_eq!(clip.local_frame(13.0), Some(3.5));
        assert_eq!(clip.local_frame(14.0), None);
    }

    #[test]
    fn end_modes_hold_the_last_frame_or_loop() {
        assert_eq!(window(ClipEnd::Hold).local_frame(20.0), Some(3.5));
        assert_eq!(window(ClipEnd::Hold).local_frame(9.0), None);
        assert_eq!(window(ClipEnd::Loop).local_frame(15.0), Some(2.5));
        assert_eq!(window(ClipEnd::Loop).local_frame(19.0), Some(2.5));
        let fractional = ClipWindow {
            duration: 66.5,
            ..window(ClipEnd::Hold)
        };
        assert_eq!(fractional.local_frame(100.0), Some(66.0 * 0.5 + 2.0));
    }

    /// A window from frame 0 that plays `frames` of a template at `content_fps` to the end.
    fn to_end(content_fps: f64, fps: f64, frames: f64, end: ClipEnd) -> ClipWindow {
        let clip = ClipWindow {
            start: 0.0,
            offset: 0.0,
            speed: 1.0,
            content_fps,
            fps,
            content_end: Some(frames),
            ..window(end)
        };
        ClipWindow {
            duration: frames / clip.rate(),
            ..clip
        }
    }

    #[test]
    fn whole_frames_survive_a_template_at_another_frame_rate() {
        let source = |clip: &ClipWindow, frame: u32, content_fps: f64, source_fps: f32| {
            let local = clip.local_time(f64::from(frame).into()).unwrap();
            map_to_source_frame(
                local,
                content_fps,
                source_fps,
                1000,
                &(0..u32::MAX),
                1.0,
                LoopMode::Clamp,
            )
        };
        let clip = ClipWindow {
            start: 3.0,
            offset: 4.0,
            ..to_end(24.0, 30.0, 1000.0, ClipEnd::Hide)
        };
        for frame in 3..250 {
            assert_eq!(
                source(&clip, frame, 24.0, 30.0),
                Some(frame - 3 + 5),
                "at {frame}"
            );
        }
        // 24 fps video in a 23.976 fps template on a 24 fps timeline.
        let clip = to_end(f64::from(23.976_f32), 24.0, 48.0, ClipEnd::Hide);
        for frame in 0..48 {
            assert_eq!(
                source(&clip, frame, f64::from(23.976_f32), 24.0),
                Some(frame),
                "at {frame}"
            );
        }
    }

    #[test]
    fn played_to_its_end_a_window_ends_and_loops_on_whole_frames() {
        // Two 240 fps frames loop five times in one 24 fps frame.
        let looped = to_end(240.0, 24.0, 2.0, ClipEnd::Loop);
        assert_eq!(looped.local_frame(1.0), Some(0.0));
        // Seventeen 17 fps frames last seven 7 fps frames.
        let at_end = |end| to_end(17.0, 7.0, 17.0, end).local_frame(7.0);
        // Six 7 fps frames are nine 15 fps frames at speed 0.7, two loops and one frame in.
        let decimal = ClipWindow {
            speed: 0.7,
            duration: 4.0 / (0.7 * 15.0 / 7.0),
            ..to_end(15.0, 7.0, 4.0, ClipEnd::Loop)
        };
        assert_eq!(decimal.local_frame(6.0), Some(1.0));
        // From a fractional offset, nineteen loops of 16.77 frames and 7.77 more.
        let fractional = ClipWindow {
            offset: 0.23,
            speed: 2.0,
            duration: (17.0 - 0.23) / (2.0 * 120.0 / 25.0),
            ..to_end(120.0, 25.0, 17.0, ClipEnd::Loop)
        };
        assert_eq!(fractional.local_frame(34.0).map(f64::floor), Some(8.0));
        assert_eq!(at_end(ClipEnd::Hide), None);
        assert_eq!(at_end(ClipEnd::Loop), Some(0.0));
        assert_eq!(at_end(ClipEnd::Hold).map(f64::floor), Some(14.0));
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
                to_end(content_fps, fps, 1000.0, ClipEnd::Hide)
                    .local_time(time)
                    .unwrap()
            });
            assert_eq!(local.value(), frame, "{chain:?}");
        }
    }

    #[test]
    fn a_fractional_offset_reaches_whole_frames_at_another_frame_rate() {
        let clip = ClipWindow {
            speed: 0.3,
            content_fps: 25.0,
            fps: 30.0,
            start: 0.0,
            offset: 0.5,
            duration: 60.0,
            ..window(ClipEnd::Hide)
        };
        assert_eq!(clip.local_frame(18.0), Some(5.0));
    }

    #[test]
    fn matching_rates_keep_frames_just_below_a_whole_one() {
        let clip = ClipWindow {
            speed: 2.0,
            content_fps: 30.0,
            fps: 30.0,
            start: 0.0,
            offset: 0.0,
            ..window(ClipEnd::Hide)
        };
        let below = 2.0_f64.next_down();
        assert_eq!(clip.local_frame(below), Some(2.0 * below));
        assert!(2.0 * below < 4.0);
        let offset = ClipWindow {
            speed: 1.0,
            offset: below / 2.0,
            ..clip
        };
        assert_eq!(offset.local_frame(0.0), Some(below / 2.0));
        let triple = ClipWindow {
            speed: 3.0,
            duration: 4.0,
            ..clip
        };
        assert_eq!(triple.local_frame(below / 2.0), Some(3.0 * (below / 2.0)));
    }
}
