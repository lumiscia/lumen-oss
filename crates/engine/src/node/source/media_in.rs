use std::ops::Range;

use crate::error::{MediaError, RenderError};
use crate::gpu::frame_graph::{Staticness, held};
use crate::media::{AssetKind, ImageResolver, VideoFrameResolver, resolve_as};
use crate::node::{DelegateEvalContext, DelegateEvaluable, NodeId, NodeParams};
use crate::scope::{FrameTime, snap_frame};

use crate::gpu::MediaTextureKey;

/// What playback does once it leaves the source range.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::NodeEnum, lumen_macros::Delegate,
)]
#[repr(i64)]
#[delegate(kind = "enum", expressions)]
pub enum LoopMode {
    #[default]
    Clamp = 0,
    Repeat = 1,
    PingPong = 2,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::NodeEnum, lumen_macros::Delegate,
)]
#[repr(i64)]
#[delegate(kind = "enum", expressions)]
pub enum MediaInSourceKind {
    #[default]
    Image = 0,
    Video = 1,
}

/// How a video's colour relates to its alpha.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::NodeEnum, lumen_macros::Delegate,
)]
#[repr(i64)]
#[delegate(kind = "enum", expressions)]
pub enum AlphaMode {
    /// Colour is independent of alpha; the engine premultiplies it.
    #[default]
    Straight = 0,
    /// Colour is already multiplied by alpha, as in ProRes exports from many editors.
    Premultiplied = 1,
}

#[derive(Debug, Clone)]
pub enum MediaInKind {
    Image {
        image_id: String,
    },
    Video {
        stream_id: String,
        range: Range<u32>,
        speed: f64,
        loop_mode: LoopMode,
        alpha: AlphaMode,
    },
}

/// Binds an external image or video frame as a GPU texture.
#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct MediaInParams {
    /// Type of external media source.
    #[meta(name = "Media type")]
    pub kind: MediaInSourceKind,
    /// External media source: a path or `media` alias, or `asset:<id>` for an asset of the host's.
    #[meta(role = "source_id")]
    #[media(image, video, by = kind)]
    pub source: String,
    /// First source frame to include.
    #[meta(min = 0, step = 1)]
    pub range_start: i64,
    /// First source frame past the range; the source's end when unset.
    #[meta(min = 0, step = 1)]
    pub range_end: Option<i64>,
    /// Playback speed multiplier.
    #[meta(step = 0.1)]
    pub speed: f64,
    /// Behavior when playback leaves the source range.
    #[meta()]
    pub loop_mode: LoopMode,
    /// Whether a video's colour is already multiplied by its alpha. Images ignore it.
    #[meta()]
    pub alpha: AlphaMode,
}

impl Default for MediaInParams {
    fn default() -> Self {
        Self {
            kind: MediaInSourceKind::Image,
            source: String::new(),
            range_start: 0,
            range_end: None,
            speed: 1.0,
            loop_mode: LoopMode::Clamp,
            alpha: AlphaMode::Straight,
        }
    }
}

/// Binds an external image or video frame as a GPU texture.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "media_in", name = "Media In", category = "source")]
pub struct MediaIn {
    pub id: NodeId,
    #[params]
    pub params: MediaInParamsDelegate,
}

impl MediaIn {
    /// What the node shows at `ctx`'s frame.
    pub fn resolve(&self, ctx: &crate::expr::ExpressionContext<'_>) -> crate::Result<MediaInKind> {
        let params = self.params.eval(&DelegateEvalContext::new(self.id, ctx))?;
        Ok(match params.kind {
            MediaInSourceKind::Image => MediaInKind::Image {
                image_id: params.source,
            },
            MediaInSourceKind::Video => MediaInKind::Video {
                stream_id: params.source,
                range: saturate_frame(params.range_start)
                    ..params.range_end.map_or(u32::MAX, saturate_frame),
                speed: params.speed,
                loop_mode: params.loop_mode,
                alpha: params.alpha,
            },
        })
    }
}

fn saturate_frame(frame: i64) -> u32 {
    u32::try_from(frame).unwrap_or(if frame < 0 { 0 } else { u32::MAX })
}

/// The error for a `range` that holds none of the `frame_count` frames of `media_source`.
pub(crate) fn empty_range(media_source: &str, range: &Range<u32>, frame_count: u32) -> MediaError {
    let end = if range.end == u32::MAX {
        String::new()
    } else {
        range.end.to_string()
    };
    MediaError::EmptyRange {
        media_source: media_source.to_string(),
        range: format!("{}..{end}", range.start),
        frame_count,
    }
}

/// The source position at the whole `frame`, by the exact rates and floored. `None` when the speed
/// or a rate isn't a simple fraction, or the whole numbers divided are too large to be exact. A
/// quotient of whole numbers an `f64` holds never rounds up to the next one.
fn exact_source_frame(frame: f64, media_fps: f64, comp_fps: f64, speed: f64) -> Option<f64> {
    const EXACT_LIMIT: f64 = 9_007_199_254_740_992.0;
    let (mut num, mut den) = simple_fraction(speed)?;
    if media_fps != comp_fps {
        let (media_num, media_den) = rate_fraction(media_fps)?;
        let (comp_num, comp_den) = rate_fraction(comp_fps)?;
        num *= media_num;
        den *= comp_num;
        if media_den != comp_den {
            num *= comp_den;
            den *= media_den;
        }
    }
    let position = frame * num;
    (position.abs() < EXACT_LIMIT && den < EXACT_LIMIT).then(|| (position / den).floor())
}

/// The fraction a frame rate stands for. One within 1.5 millionths of `n / 1001` stands for that
/// NTSC rate: the nearest `f32` to it, or a short spelling like 29.97.
fn rate_fraction(fps: f64) -> Option<(f64, f64)> {
    if fps.fract() != 0.0 {
        let num = (fps * 1.001).round() * 1000.0;
        let ntsc = num / 1001.0;
        if (fps - ntsc).abs() <= ntsc * 1.5e-6 {
            return Some((num, 1001.0));
        }
    }
    simple_fraction(fps)
}

/// The simplest fraction within rounding of `value`, such as 7/10 for 0.7, if its denominator is
/// at most 10,000.
fn simple_fraction(value: f64) -> Option<(f64, f64)> {
    let mut whole = value.floor();
    let mut rest = value - whole;
    let (mut last_num, mut last_den) = (1.0, 0.0);
    let (mut num, mut den) = (whole, 1.0);
    // The continued fraction of `value`.
    while rest > 0.0 && (num / den - value).abs() > value.abs() * (4.0 * f64::EPSILON) {
        let inverse = 1.0 / rest;
        whole = inverse.floor();
        rest = inverse - whole;
        (last_num, num) = (num, whole * num + last_num);
        (last_den, den) = (den, whole * den + last_den);
        if den > 10_000.0 {
            return None;
        }
    }
    num.is_finite().then_some((num, den))
}

/// Maps a (possibly fractional) composition frame to the source frame shown at that instant.
/// The source position is floored, so a frame stays on screen until the next one starts.
///
/// `range` is the source frames to play, up to but not including its end, which is clamped to
/// the source's `frame_count`.
///
/// A whole frame at a simple `speed` converts by the exact fractions that the speed and NTSC rates
/// stand for, and any other by the rates as stored, to within `f64` rounding.
pub(crate) fn map_to_source_frame(
    frame: impl Into<FrameTime>,
    composition_fps: f64,
    source_fps: f32,
    frame_count: u32,
    range: &Range<u32>,
    speed: f64,
    loop_mode: LoopMode,
) -> Option<u32> {
    let start = i64::from(range.start);
    let end = i64::from(range.end.min(frame_count));
    if end <= start {
        return None;
    }
    let span = end - start;
    let frame = frame.into();
    // A source rate equal to the composition's as an `f32` is the composition's rate.
    let media_fps =
        if source_fps.is_finite() && source_fps > 0.0 && source_fps != composition_fps as f32 {
            f64::from(source_fps)
        } else {
            composition_fps
        };
    let scale = speed.abs();
    // The exact rates are only for whole frames at simple speeds. Other times and speeds can come
    // from the rates as stored, such as `1s`, a clip's time or `fps / 24`, and land on whole source
    // frames only with the same rates.
    let whole = frame.den() == 1.0 && frame.num().fract() == 0.0;
    let exact = whole
        .then(|| exact_source_frame(frame.num(), media_fps, composition_fps, scale))
        .flatten();
    // The time is divided once, after it is multiplied out, so whole frames convert exactly.
    // Matching rates skip the conversion, which can round a frame just below an integer (e.g.
    // a looped `time_remap` target) up onto the next one. A clip's time is instead the rates as
    // stored times whole numbers, and dividing them back out puts it within a few rounding steps
    // of where it lands, so it is snapped to a whole source frame. A source's rate is an `f32`
    // of the rate it stands for.
    let relative = if let Some(exact) = exact {
        exact
    } else {
        let position = if media_fps == composition_fps {
            (frame.num() * scale) / frame.den()
        } else {
            let media_fps = rate_fraction(media_fps).map_or(media_fps, |(num, den)| num / den);
            (frame.num() * media_fps * scale) / (frame.den() * composition_fps)
        };
        if frame.den() == 1.0 {
            position.floor()
        } else {
            snap_frame(position).floor()
        }
    } as i64;
    let offset = match loop_mode {
        LoopMode::Clamp => relative.clamp(0, span - 1),
        LoopMode::Repeat => relative.rem_euclid(span),
        LoopMode::PingPong => {
            let period = (span * 2 - 2).max(1);
            let offset = relative.rem_euclid(period);
            if offset < span {
                offset
            } else {
                period - offset
            }
        }
    };
    let offset = if speed >= 0.0 {
        offset
    } else {
        span - 1 - offset
    };
    u32::try_from(start + offset).ok()
}

impl MediaIn {
    /// The native size of the media the node shows at `ctx`'s frame. An image's texture may be
    /// smaller. `None` without a media store.
    pub(crate) fn native_size(
        &self,
        ctx: &crate::expr::ExpressionContext<'_>,
    ) -> crate::Result<Option<lumen_gpu::Size>> {
        let Some(media) = ctx.media else {
            return Ok(None);
        };
        let (width, height) = match self.resolve(ctx)? {
            MediaInKind::Image { image_id } => {
                let metadata = resolve_as::<dyn ImageResolver>(media, &image_id)?
                    .1
                    .metadata();
                (metadata.width, metadata.height)
            }
            MediaInKind::Video { stream_id, .. } => {
                let metadata = resolve_as::<dyn VideoFrameResolver>(media, &stream_id)?
                    .1
                    .metadata();
                (metadata.width, metadata.height)
            }
        };
        Ok(Some(lumen_gpu::Size::new(width.max(1), height.max(1))))
    }
}

impl crate::gpu::frame_graph::RecordNode for MediaIn {
    fn programs(&self, programs: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        programs.ingest()?;
        programs.yuv_to_rgba()
    }

    fn record(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
    ) -> crate::Result<crate::gpu::frame_graph::Raster> {
        let media = cx.media().ok_or_else(|| {
            RenderError::evaluating::<MediaIn>(
                self.id,
                "media store is required for media input nodes",
            )
        })?;
        let (kind, fps, mut size) = {
            let expr = cx.expr();
            let size = self
                .native_size(&expr)?
                .unwrap_or_else(|| cx.logical_canvas_size());
            (self.resolve(&expr)?, expr.fps, size)
        };
        let tex = match kind {
            MediaInKind::Image { image_id } => {
                let (identity, resolver) = resolve_as::<dyn ImageResolver>(media, &image_id)?;
                cx.read_source(AssetKind::Image, &image_id, Some(&identity));
                if let Some(details) = resolver.color_warning() {
                    cx.warn(
                        self.id,
                        crate::error::WarningKind::UnsupportedColor {
                            kind: AssetKind::Image,
                            media: image_id.to_string(),
                            details: details.to_string(),
                        },
                    );
                }
                let (texels, shown) = cx.image_size(self.id, &image_id, size)?;
                let key = MediaTextureKey {
                    identity,
                    width: texels.width,
                    height: texels.height,
                };
                let tex = cx.image_texture(key, &resolver.frame()?, texels)?;
                return Ok(crate::gpu::frame_graph::Raster::image(tex, texels, shown));
            }
            MediaInKind::Video {
                stream_id,
                range,
                speed,
                loop_mode,
                alpha,
            } => {
                let (identity, resolver) = resolve_as::<dyn VideoFrameResolver>(media, &stream_id)?;
                cx.ensure_media_fits(&stream_id, size)?;
                // Frames are decoded at their native size and converted into a raster at the
                // render scale.
                size = cx.device_size(size);
                if let Some(details) = resolver.color_warning() {
                    cx.warn(
                        self.id,
                        crate::error::WarningKind::UnsupportedColor {
                            kind: AssetKind::Video,
                            media: stream_id.to_string(),
                            details: details.to_string(),
                        },
                    );
                }
                let metadata = resolver.metadata();
                let source_frame = map_to_source_frame(
                    cx.frame_time(),
                    fps,
                    metadata.fps,
                    metadata.frame_count,
                    &range,
                    speed,
                    loop_mode,
                )
                .ok_or_else(|| empty_range(&stream_id, &range, metadata.frame_count))?;
                cx.video_texture(
                    self.id,
                    &identity,
                    source_frame,
                    || Ok(resolver.frame(source_frame)?),
                    size,
                    alpha,
                )?
            }
        };
        Ok(crate::gpu::frame_graph::Raster::image(tex, size, size))
    }

    // An image changes only with the media store, which `images_changed` watches. Video changes
    // with the frame.
    fn staticness(&self, reads_frame: bool) -> Staticness {
        match self.params.kind {
            MediaInSourceKindDelegate::Image => held(reads_frame),
            _ => Staticness::Never,
        }
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        use crate::node::Deferred;
        let (MediaInSourceKindDelegate::Video, Deferred::Value(start), Some(Deferred::Value(end))) = (
            &self.params.kind,
            &self.params.range_start,
            &self.params.range_end,
        ) else {
            return Vec::new();
        };
        if saturate_frame(*end) > saturate_frame(*start) {
            return Vec::new();
        }
        vec![(
            "range_end",
            format!(
                "must be greater than range_start ({}), got {end}; the range holds no frames",
                (*start).max(0)
            ),
        )]
    }
}

#[cfg(test)]
mod tests {
    use super::{LoopMode, map_to_source_frame};
    use crate::scope::FrameTime;

    struct Row {
        name: &'static str,
        composition_fps: f32,
        source_fps: f32,
        speed: f64,
        mode: LoopMode,
        range: std::ops::Range<u32>,
        frame_count: u32,
        frames: Vec<(f64, u32)>,
    }

    fn forward(name: &'static str, source_fps: f32, frames: Vec<(f64, u32)>) -> Row {
        Row {
            name,
            composition_fps: 30.0,
            source_fps,
            speed: 1.0,
            mode: LoopMode::Clamp,
            range: 0..u32::MAX,
            frame_count: 100,
            frames,
        }
    }

    fn ping_pong(name: &'static str, speed: f64, sources: [u32; 8]) -> Row {
        Row {
            speed,
            mode: LoopMode::PingPong,
            frame_count: 4,
            frames: (0..).map(f64::from).zip(sources).collect(),
            ..forward(name, 30.0, Vec::new())
        }
    }

    #[test]
    fn composition_frames_map_to_source_frames() {
        let rows = [
            forward(
                "lower fps media repeats frames",
                15.0,
                vec![(0.0, 0), (1.0, 0), (2.0, 1), (3.0, 1), (4.0, 2), (5.0, 2)],
            ),
            Row {
                composition_fps: 0.5,
                ..forward(
                    "a composition slower than 1 fps skips frames",
                    30.0,
                    vec![(1.0, 60), (1.5, 90)],
                )
            },
            forward(
                "higher fps media skips frames",
                60.0,
                vec![(0.0, 0), (1.0, 2), (2.0, 4), (2.9, 5)],
            ),
            forward(
                "a fractional frame shows the source frame at that instant",
                30.0,
                vec![(1.0, 1), (1.5, 1), (1.999, 1)],
            ),
            forward(
                "a frame just below a source frame stays on the one before",
                15.0,
                vec![(6.0_f64.next_down(), 2)],
            ),
            Row {
                composition_fps: 24.0,
                speed: 0.96,
                ..forward(
                    "a PAL to film conform plays one source frame per frame",
                    25.0,
                    vec![(1.0, 1), (2.0, 2), (23.0, 23)],
                )
            },
            Row {
                composition_fps: 24.0,
                speed: 0.7,
                frame_count: 2000,
                ..forward(
                    "a decimal speed reaches whole frames, and stays below them just before",
                    24.0,
                    vec![(90.0, 63), (90.0_f64.next_down(), 62), (180.0, 126)],
                )
            },
            Row {
                composition_fps: 24.0,
                frame_count: 2000,
                ..forward(
                    "an NTSC source reaches whole frames",
                    30_000.0 / 1001.0,
                    vec![(800.0, 999), (1001.0, 1250), (1001.0_f64.next_down(), 1249)],
                )
            },
            Row {
                composition_fps: 23.976,
                frame_count: 20_000,
                ..forward(
                    "NTSC rates convert exactly, however they are spelled",
                    30_000.0 / 1001.0,
                    vec![(4.0, 5), (800.0, 1000), (8000.0, 10_000)],
                )
            },
            Row {
                composition_fps: 29.97,
                frame_count: 2000,
                ..forward(
                    "a composition rate of 29.97 is 30000/1001",
                    30.0,
                    vec![(999.0, 999), (1000.0, 1001)],
                )
            },
            Row {
                composition_fps: 24.0,
                speed: 0.7,
                frame_count: 2000,
                ..forward(
                    "an NTSC source at a decimal speed reaches whole frames",
                    30_000.0 / 1001.0,
                    vec![(143.0, 125), (572.0, 500)],
                )
            },
            Row {
                speed: -1.0,
                range: 2..7,
                frame_count: 10,
                ..forward(
                    "negative speed plays the range in reverse and clamps",
                    30.0,
                    vec![(0.0, 6), (3.0, 3), (99.0, 2)],
                )
            },
            Row {
                range: 4..u32::MAX,
                frame_count: 10,
                ..forward(
                    "a range with only a start plays from it to the source's end",
                    30.0,
                    vec![(0.0, 4), (5.0, 9), (50.0, 9)],
                )
            },
            Row {
                range: 2..5,
                mode: LoopMode::Repeat,
                frame_count: 10,
                ..forward(
                    "the range's end is the first frame past it",
                    30.0,
                    vec![(0.0, 2), (2.0, 4), (3.0, 2), (-1.0, 4)],
                )
            },
            Row {
                range: 2..3,
                mode: LoopMode::PingPong,
                frame_count: 10,
                ..forward(
                    "a one-frame range ping-pongs in place",
                    30.0,
                    vec![(0.0, 2), (1.0, 2), (7.0, 2)],
                )
            },
            Row {
                range: 5..50,
                mode: LoopMode::Repeat,
                frame_count: 8,
                ..forward(
                    "a range past the source's end is cut to it",
                    30.0,
                    vec![(0.0, 5), (2.0, 7), (3.0, 5)],
                )
            },
            ping_pong(
                "ping pong bounces off both ends",
                1.0,
                [0, 1, 2, 3, 2, 1, 0, 1],
            ),
            ping_pong(
                "negative ping pong starts at the end",
                -1.0,
                [3, 2, 1, 0, 1, 2, 3, 2],
            ),
        ];
        for row in rows {
            for (frame, expected) in row.frames {
                let mapped = map_to_source_frame(
                    frame,
                    f64::from(row.composition_fps),
                    row.source_fps,
                    row.frame_count,
                    &row.range,
                    row.speed,
                    row.mode,
                );
                assert_eq!(mapped, Some(expected), "{}: frame {frame}", row.name);
            }
        }
    }

    #[test]
    fn an_empty_range_maps_no_frame() {
        for range in [3..3, 20..30] {
            assert_eq!(
                map_to_source_frame(0.0, 30.0, 30.0, 10, &range, 1.0, LoopMode::Clamp),
                None,
                "{range:?}"
            );
        }
    }

    #[test]
    fn times_from_stored_rates_land_on_whole_source_frames() {
        let map = |frame: FrameTime, fps: f32, source_fps, speed| {
            let range = 0..u32::MAX;
            map_to_source_frame(
                frame,
                f64::from(fps),
                source_fps,
                10_000,
                &range,
                speed,
                LoopMode::Clamp,
            )
        };
        let film = 24_000.0 / 1001.0;
        let second = f64::from(29.97_f32);
        assert_eq!(map(second.into(), 29.97, 30.0, 1.0), Some(30));
        assert_eq!(map(second.into(), 29.97, film, 1.001), Some(24));
        // A 24 fps template in a film-rate composition, and a 29.97 one in a 24 fps composition.
        let clip = FrameTime::new(24.0, 24_000.0 / 1001.0);
        assert_eq!(map(clip, 24.0, film, 1.0), Some(1));
        let clip = FrameTime::new(1001.0 * second, 24.0);
        assert_eq!(map(clip, 29.97, film, 1.0), Some(1000));
        for fps in [film, 23.976, 30_000.0 / 1001.0, 29.97] {
            let conformed = f64::from(fps) / 24.0;
            assert_eq!(map(1.0.into(), fps, 24.0, conformed), Some(1), "{fps}");
        }
        let fast = second / 30.0 * 64.0;
        assert_eq!(map(1.0.into(), 29.97, 30.0, fast), Some(64));
        assert_eq!(map(1.0.into(), 29.97, 0.125, second / 0.125), Some(1));
    }

    #[test]
    fn looped_remap_target_keeps_its_source_frame() {
        use crate::node::processing::time_remap::{TimeRemapParams, remap_frame};
        let params = TimeRemapParams {
            frame: 1.0 / 49.0 * 49.0,
            loop_enabled: true,
            loop_start: 1,
            loop_end: 2,
        };
        let target = remap_frame(crate::node::NodeId::new(1), &params).unwrap();
        for fps in [24.0, 30.0, 60.0] {
            assert_eq!(
                map_to_source_frame(
                    target,
                    f64::from(fps),
                    fps,
                    10,
                    &(0..u32::MAX),
                    1.0,
                    LoopMode::Clamp
                ),
                Some(1)
            );
        }
    }
}
