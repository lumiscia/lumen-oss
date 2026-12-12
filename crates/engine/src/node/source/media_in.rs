use std::ops::Range;

use lumen_media::frames::PlaybackRange;

use crate::error::{MediaError, RenderError};
use crate::gpu::frame_graph::{Staticness, held};
use crate::media::{AssetKind, ImageResolver, VideoFrameResolver, resolve_as};
use crate::node::playback::PlaybackEnd;
use crate::node::{DelegateEvalContext, DelegateEvaluable, NodeId, NodeParams};
use crate::scope::FrameTime;

use crate::gpu::MediaTextureKey;

/// What a `media_in` shows: the kind its source is declared as, or the asset prop it reads holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::StructuralHash)]
pub enum MediaInSourceKind {
    #[default]
    Image,
    Video,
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
        playback: VideoPlayback,
        alpha: AlphaMode,
    },
}

/// Which of a video's frames play, and how.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoPlayback {
    /// The source frames to play, up to but not including the end, which is clamped to the
    /// source's frame count.
    pub range: Range<u32>,
    pub reverse: bool,
    pub end: PlaybackEnd,
}

/// Binds an external image or video frame as a GPU texture.
#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct MediaInParams {
    /// A declared `image` or `video` asset, or an asset prop that holds one.
    #[meta(role = "source_id")]
    #[media(image, video)]
    pub source: String,
    /// First source frame of the range.
    #[meta(min = 0, step = 1)]
    pub range_start_frame: i64,
    /// Source frame the range ends before; the source's end when unset.
    #[meta(min = 0, step = 1)]
    pub range_end_frame: Option<i64>,
    /// Plays the frames forward play shows in reverse order, from the range's last to
    /// `range_start_frame`. A literal.
    #[meta(constant)]
    pub reverse: bool,
    /// What shows once playback is past the range: nothing, its last frame, the range again, or
    /// the range back and forth, showing its first and last frames once a turn. A literal.
    #[meta(constant)]
    pub on_end: PlaybackEnd,
    /// Whether a video's colour is already multiplied by its alpha. Images ignore it.
    #[meta()]
    pub alpha: AlphaMode,
}

impl Default for MediaInParams {
    fn default() -> Self {
        Self {
            source: String::new(),
            range_start_frame: 0,
            range_end_frame: None,
            reverse: false,
            on_end: PlaybackEnd::Hold,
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
    /// Set from the composition's `assets` when it is built.
    pub kind: MediaInSourceKind,
}

/// The params only a video plays by, which a `media_in` showing an image leaves unset.
const PLAYBACK_PARAMS: [&str; 4] = ["range_start_frame", "range_end_frame", "reverse", "on_end"];

impl MediaIn {
    /// What the node shows at `ctx`'s frame.
    pub fn resolve(&self, ctx: &crate::expr::ExpressionContext<'_>) -> crate::Result<MediaInKind> {
        let params = self.params.eval(&DelegateEvalContext::new(self.id, ctx))?;
        Ok(match self.kind {
            MediaInSourceKind::Image => MediaInKind::Image {
                image_id: params.source,
            },
            MediaInSourceKind::Video => MediaInKind::Video {
                stream_id: params.source,
                playback: VideoPlayback {
                    range: saturate_frame(params.range_start_frame)
                        ..params.range_end_frame.map_or(u32::MAX, saturate_frame),
                    reverse: params.reverse,
                    end: params.on_end,
                },
                alpha: params.alpha,
            },
        })
    }
}

impl MediaIn {
    /// The params that place the video in time, which take only values known before the first
    /// frame.
    pub const TIMING_PARAMS: &[&str] = &[
        "source",
        "range_start_frame",
        "range_end_frame",
        "reverse",
        "on_end",
    ];

    /// The playback params set to other than their defaults.
    pub(crate) fn playback_params_set(&self) -> Vec<&'static str> {
        let defaults = MediaInParamsDelegate::default().json_properties();
        self.params
            .json_properties()
            .into_iter()
            .filter(|(id, value)| {
                PLAYBACK_PARAMS.contains(id)
                    && !defaults
                        .iter()
                        .any(|(default, set)| default == id && set == value)
            })
            .map(|(id, _)| id)
            .collect()
    }
}

fn saturate_frame(frame: i64) -> u32 {
    u32::try_from(frame).unwrap_or(if frame < 0 { 0 } else { u32::MAX })
}

impl VideoPlayback {
    /// The frame of `stream_id` shown at `time`, a time of the composition at `fps`, or `None`
    /// while it shows nothing. The video has `frame_count` frames at `source_fps`, its rate at
    /// full precision. A range holding none of them is an error.
    ///
    /// The time is converted to the video's frames by the rates' exact fractions, NTSC rates
    /// included, played through the range as a `clip` plays its content, and floored, so a frame
    /// stays on screen until the next one starts.
    pub(crate) fn source_frame(
        &self,
        stream_id: &str,
        time: FrameTime,
        fps: f64,
        frame_count: u32,
        source_fps: f64,
    ) -> Result<Option<u32>, MediaError> {
        let start = self.range.start;
        let end = self.range.end.min(frame_count);
        if end <= start {
            return Err(self.empty_range(stream_id, frame_count));
        }
        // A source rate equal to the composition's as an `f32` is the composition's rate.
        let source_fps =
            if source_fps.is_finite() && source_fps > 0.0 && source_fps as f32 != fps as f32 {
                source_fps
            } else {
                fps
            };
        let range = PlaybackRange {
            start: f64::from(start),
            length: Some(f64::from(end - start)),
            reverse: self.reverse,
            end: self.end.into(),
        };
        let step = FrameTime::from(1.0).at_rate(fps, source_fps);
        Ok(range
            .content_time(time.at_rate(fps, source_fps), step)
            .map(|frame| frame.whole_frame() as u32))
    }

    /// The error for a range that holds none of the `frame_count` frames of `media_source`.
    fn empty_range(&self, media_source: &str, frame_count: u32) -> MediaError {
        let end = if self.range.end == u32::MAX {
            String::new()
        } else {
            self.range.end.to_string()
        };
        MediaError::EmptyRange {
            media_source: media_source.to_string(),
            range: format!("{}..{end}", self.range.start),
            frame_count,
        }
    }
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
                playback,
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
                let Some(source_frame) = playback.source_frame(
                    &stream_id,
                    cx.frame_time(),
                    fps,
                    resolver.metadata().frame_count,
                    resolver.exact_fps(),
                )?
                else {
                    return Ok(cx.transparent(size));
                };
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
        match self.kind {
            MediaInSourceKind::Image => held(reads_frame),
            MediaInSourceKind::Video => Staticness::Never,
        }
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        use crate::node::Deferred;
        let (Deferred::Value(start), Some(Deferred::Value(end))) =
            (&self.params.range_start_frame, &self.params.range_end_frame)
        else {
            return Vec::new();
        };
        if saturate_frame(*end) > saturate_frame(*start) {
            return Vec::new();
        }
        vec![(
            "range_end_frame",
            format!(
                "must be greater than range_start_frame ({}), got {end}; the range holds no frames",
                (*start).max(0)
            ),
        )]
    }
}

#[cfg(test)]
mod tests {
    use super::VideoPlayback;
    use crate::{node::playback::PlaybackEnd, scope::FrameTime};

    struct Row {
        name: &'static str,
        composition_fps: f32,
        source_fps: f64,
        playback: VideoPlayback,
        frame_count: u32,
        frames: Vec<(f64, Option<u32>)>,
    }

    fn map(row: &Row, frame: impl Into<FrameTime>) -> Option<u32> {
        row.playback
            .source_frame(
                "clip.mp4",
                frame.into(),
                f64::from(row.composition_fps),
                row.frame_count,
                row.source_fps,
            )
            .unwrap()
    }

    fn playback(range: std::ops::Range<u32>, reverse: bool, end: PlaybackEnd) -> VideoPlayback {
        VideoPlayback {
            range,
            reverse,
            end,
        }
    }

    fn forward(name: &'static str, source_fps: f64, frames: Vec<(f64, u32)>) -> Row {
        Row {
            name,
            composition_fps: 30.0,
            source_fps,
            playback: playback(0..u32::MAX, false, PlaybackEnd::Hold),
            frame_count: 100,
            frames: frames
                .into_iter()
                .map(|(frame, source)| (frame, Some(source)))
                .collect(),
        }
    }

    fn ranged(name: &'static str, playback: VideoPlayback, frames: Vec<(f64, u32)>) -> Row {
        Row {
            playback,
            frame_count: 10,
            ..forward(name, 30.0, frames)
        }
    }

    fn ping_pong(name: &'static str, reverse: bool, sources: [u32; 8]) -> Row {
        Row {
            frame_count: 4,
            ..ranged(
                name,
                playback(0..u32::MAX, reverse, PlaybackEnd::PingPong),
                (0..).map(f64::from).zip(sources).collect(),
            )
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
            Row {
                composition_fps: 24.0,
                frame_count: 2000,
                ..forward(
                    "an NTSC source reaches whole frames",
                    30_000.0 / 1001.0,
                    vec![(800.0, 999), (1001.0, 1250)],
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
            forward(
                "a rate whose f32 metadata is rounded converts exactly",
                10.0 / 3.0,
                vec![(9.0, 1), (18.0, 2), (17.0, 1)],
            ),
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
                frame_count: 100,
                ..ranged(
                    "reverse plays the half-open range from its last frame and holds the first",
                    playback(30..35, true, PlaybackEnd::Hold),
                    vec![(0.0, 34), (1.0, 33), (4.0, 30), (99.0, 30)],
                )
            },
            ranged(
                "a range with only a start plays from it to the source's end",
                playback(4..u32::MAX, false, PlaybackEnd::Hold),
                vec![(0.0, 4), (5.0, 9), (50.0, 9)],
            ),
            ranged(
                "the range's end is the first frame past it, and a time before it shows its start",
                playback(2..5, false, PlaybackEnd::Loop),
                vec![(0.0, 2), (2.0, 4), (3.0, 2), (-1.0, 2)],
            ),
            ranged(
                "a one-frame range ping-pongs in place",
                playback(2..3, false, PlaybackEnd::PingPong),
                vec![(0.0, 2), (1.0, 2), (7.0, 2)],
            ),
            Row {
                frame_count: 8,
                ..ranged(
                    "a range past the source's end is cut to it",
                    playback(5..50, false, PlaybackEnd::Loop),
                    vec![(0.0, 5), (2.0, 7), (3.0, 5)],
                )
            },
            ping_pong(
                "ping pong bounces off both ends",
                false,
                [0, 1, 2, 3, 2, 1, 0, 1],
            ),
            ping_pong(
                "reversed ping pong starts at the end",
                true,
                [3, 2, 1, 0, 1, 2, 3, 2],
            ),
            Row {
                frames: vec![(2.0, Some(4)), (3.0, None), (50.0, None)],
                ..ranged(
                    "hide shows nothing past the range",
                    playback(2..5, false, PlaybackEnd::Hide),
                    Vec::new(),
                )
            },
        ];
        for row in rows {
            for &(frame, expected) in &row.frames {
                assert_eq!(map(&row, frame), expected, "{}: frame {frame}", row.name);
            }
        }
    }

    #[test]
    fn an_empty_range_is_an_error() {
        for range in [3..3, 20..30] {
            let playback = playback(range.clone(), false, PlaybackEnd::Hold);
            let error = playback
                .source_frame("clip.mp4", 0.0.into(), 30.0, 10, 30.0)
                .unwrap_err();
            assert!(
                error.to_string().contains("holds none of the 10 frames"),
                "{range:?}: {error}"
            );
        }
    }
}
