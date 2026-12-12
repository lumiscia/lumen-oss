//! Frame times and the playback range `media_in` and `clip` share: a time in one composition's
//! frames converted to another frame rate, and the content frame a range shows that far in.

/// `f64` represents integers up to this exactly.
const EXACT_LIMIT: f64 = 9_007_199_254_740_992.0;

/// How far a computed time may sit from a whole frame and still be that frame.
///
/// Times meant to land on a frame, like seconds times a frame rate, miss it by a few `f64`
/// rounding steps, each about 1e-10 of a frame or less over the first million frames (over nine
/// hours at 30 fps).
const FRAME_SNAP: f64 = 1e-9;

/// `frame`, or the whole frame it is within [`FRAME_SNAP`] of. Only for a time that arithmetic
/// may have rounded: a time given just below a whole frame stays there.
pub fn snap_frame(frame: f64) -> f64 {
    let whole = frame.round();
    if (frame - whole).abs() <= FRAME_SNAP {
        whole
    } else {
        frame
    }
}

/// A point in a composition's time, in its frames, as `num / den`.
///
/// Converting between frame rates multiplies the numerator and denominator, so whole frames stay
/// exact through any depth of nested clips and are divided once, where the time is used.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameTime {
    num: f64,
    den: f64,
}

impl FrameTime {
    /// `num / den`. Parts too large to stay exact are divided out.
    pub fn new(num: f64, den: f64) -> Self {
        if num.abs() <= EXACT_LIMIT && den <= EXACT_LIMIT {
            Self { num, den }
        } else {
            Self::from(num / den)
        }
    }

    pub fn num(self) -> f64 {
        self.num
    }

    pub fn den(self) -> f64 {
        self.den
    }

    /// The time in frames.
    pub fn value(self) -> f64 {
        self.num / self.den
    }

    /// This time moved by `frames`.
    pub fn offset(self, frames: f64) -> Self {
        Self::new(self.num + frames * self.den, self.den)
    }

    /// This time in frames at `to_fps`, from frames at `from_fps`.
    ///
    /// Rates that stand for exact fractions, NTSC rates included, scale the time by their reduced
    /// ratio, so whole frames convert exactly through any depth of conversions. Other rates scale
    /// it by `to_fps` and `from_fps` as given, divided by their largest whole common factor.
    /// Equal rates leave the time as it is.
    pub fn at_rate(self, from_fps: f64, to_fps: f64) -> Self {
        if from_fps == to_fps {
            return self;
        }
        let (scale, unit) = match (rate_fraction(to_fps), rate_fraction(from_fps)) {
            (Some((to_num, to_den)), Some((from_num, from_den))) => {
                reduce(to_num * from_den, to_den * from_num)
            }
            _ => reduce(to_fps, from_fps),
        };
        Self::new(self.num * scale, self.den * unit)
    }

    /// The whole frame at `to_fps` this time, in frames at `from_fps`, is in, floored so a frame
    /// shows until the next one starts. A time of whole parts divides exactly. Any other time is
    /// snapped first, so a time computed to land on a frame, such as `frame * 0.7`, isn't left
    /// just below it by rounding.
    pub fn whole_frame_at(self, from_fps: f64, to_fps: f64) -> f64 {
        let converted = self.at_rate(from_fps, to_fps);
        // A quotient of whole numbers an `f64` holds never rounds up to the next one.
        if converted.num.fract() == 0.0 && converted.den.fract() == 0.0 {
            converted.value().floor()
        } else {
            snap_frame(converted.value()).floor()
        }
    }
}

impl From<f64> for FrameTime {
    fn from(frame: f64) -> Self {
        Self {
            num: frame,
            den: 1.0,
        }
    }
}

/// `num / den` with both divided by the largest whole number of at least 1 that both are whole
/// multiples of, or as they are when there is no such number.
fn reduce(num: f64, den: f64) -> (f64, f64) {
    // `%` is exact on floats. Once a remainder is below 1, so is every common factor.
    let (mut a, mut b) = (num, den);
    while b >= 1.0 {
        (a, b) = (b, a % b);
    }
    if b == 0.0 && a >= 1.0 {
        (num / a, den / a)
    } else {
        (num, den)
    }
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

/// The simplest fraction within rounding of `value`, such as 25/2 for 12.5, if its denominator
/// is at most 10,000.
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
    (num.is_finite() && num > 0.0).then_some((num, den))
}

/// What fills the time past the end of a range's content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RangeEnd {
    /// Nothing.
    #[default]
    Hide,
    /// The range's last frame.
    Hold,
    /// The range again from its start.
    Loop,
    /// The range backwards, then forwards again, turning on its first and last frames.
    PingPong,
}

/// Content frames `[start, start + length)` played from `start`, or backwards from the last.
///
/// Both ends are in the content's frames. A range of unknown `length` plays forwards without end;
/// `reverse`, [`RangeEnd::Loop`] and [`RangeEnd::PingPong`] need a length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaybackRange {
    pub start: f64,
    pub length: Option<f64>,
    pub reverse: bool,
    pub end: RangeEnd,
}

impl PlaybackRange {
    /// The content time `elapsed` content frames into the range, or `None` where it shows
    /// nothing. A time before the range shows its first frame.
    ///
    /// The range's last frame is the last whole step from `start` inside it. `reverse` plays the
    /// range from that frame down to `start`, so `[30, 35)` shows 34, 33, 32, 31 and 30. Past the
    /// end, `hold` shows that last frame, which is `start` reversed.
    pub fn content_time(&self, elapsed: FrameTime) -> Option<FrameTime> {
        let den = elapsed.den;
        // NaN compares false, so it is treated as a time before the range.
        let num = if elapsed.num > 0.0 { elapsed.num } else { 0.0 };
        let Some(length) = self.length else {
            return Some(FrameTime::new(num + self.start * den, den));
        };
        if length.is_nan() || length <= 0.0 {
            return None;
        }
        let span = length * den;
        let last = (length.ceil() - 1.0) * den;
        let num = match self.end {
            RangeEnd::Hide if num >= span => return None,
            RangeEnd::Hide => num,
            RangeEnd::Hold => {
                if num >= span {
                    last
                } else {
                    num
                }
            }
            RangeEnd::Loop => num.rem_euclid(span),
            RangeEnd::PingPong => {
                let period = 2.0 * last;
                if period == 0.0 {
                    0.0
                } else {
                    let turn = num.rem_euclid(period);
                    if turn <= last { turn } else { period - turn }
                }
            }
        };
        let num = if self.reverse {
            (last - num).max(0.0)
        } else {
            num
        };
        Some(FrameTime::new(num + self.start * den, den))
    }
}

#[cfg(test)]
mod tests {
    use super::{FrameTime, PlaybackRange, RangeEnd};

    fn range(start: f64, length: f64, reverse: bool, end: RangeEnd) -> PlaybackRange {
        PlaybackRange {
            start,
            length: Some(length),
            reverse,
            end,
        }
    }

    fn frames(range: &PlaybackRange, count: u32) -> Vec<Option<f64>> {
        (0..count)
            .map(|frame| {
                range
                    .content_time(f64::from(frame).into())
                    .map(FrameTime::value)
            })
            .collect()
    }

    #[test]
    fn ends_fill_the_time_past_the_range() {
        let shown = |end, reverse| frames(&range(30.0, 5.0, reverse, end), 8);
        let all = |frames: &[f64]| frames.iter().copied().map(Some).collect::<Vec<_>>();
        let hide = [30.0, 31.0, 32.0, 33.0, 34.0].map(Some);
        assert_eq!(
            shown(RangeEnd::Hide, false),
            [&hide[..], &[None, None, None]].concat()
        );
        assert_eq!(
            shown(RangeEnd::Hold, false),
            all(&[30.0, 31.0, 32.0, 33.0, 34.0, 34.0, 34.0, 34.0])
        );
        assert_eq!(
            shown(RangeEnd::Loop, false),
            all(&[30.0, 31.0, 32.0, 33.0, 34.0, 30.0, 31.0, 32.0])
        );
        assert_eq!(
            shown(RangeEnd::PingPong, false),
            all(&[30.0, 31.0, 32.0, 33.0, 34.0, 33.0, 32.0, 31.0])
        );
        assert_eq!(
            shown(RangeEnd::Hold, true),
            all(&[34.0, 33.0, 32.0, 31.0, 30.0, 30.0, 30.0, 30.0])
        );
        assert_eq!(
            shown(RangeEnd::PingPong, true),
            all(&[34.0, 33.0, 32.0, 31.0, 30.0, 31.0, 32.0, 33.0])
        );
        assert_eq!(
            frames(&range(2.0, 1.0, false, RangeEnd::PingPong), 3),
            all(&[2.0, 2.0, 2.0]),
            "a one-frame range ping-pongs in place"
        );
    }

    #[test]
    fn content_time_keeps_fractions_and_its_denominator() {
        let forward = range(4.0, 10.0, false, RangeEnd::Loop);
        assert_eq!(
            forward.content_time(FrameTime::new(25.0, 2.0)),
            Some(FrameTime::new(13.0, 2.0))
        );
        assert_eq!(forward.content_time((-3.0).into()), Some(4.0.into()));
        let reversed = range(0.0, 4.0, true, RangeEnd::Hide);
        assert_eq!(reversed.content_time(0.5.into()), Some(2.5.into()));
        let unbounded = PlaybackRange {
            start: 2.0,
            length: None,
            reverse: false,
            end: RangeEnd::Hide,
        };
        assert_eq!(unbounded.content_time(1000.0.into()), Some(1002.0.into()));
        assert_eq!(
            range(0.0, 0.0, false, RangeEnd::Hold).content_time(0.0.into()),
            None
        );
    }

    #[test]
    fn whole_frames_convert_exactly_between_rates() {
        let at = |frame: f64, from: f64, to: f64| FrameTime::from(frame).whole_frame_at(from, to);
        let film = f64::from(24_000.0_f32 / 1001.0);
        let ntsc = f64::from(30_000.0_f32 / 1001.0);
        assert_eq!(at(800.0, 24.0, ntsc), 999.0);
        assert_eq!(at(1001.0, 24.0, ntsc), 1250.0);
        assert_eq!(at(8000.0, 23.976, ntsc), 10_000.0);
        assert_eq!(at(1000.0, 29.97, 30.0), 1001.0);
        assert_eq!(at(4.0, film, 24.0), 4.0);
        assert_eq!(at(1.0, 0.5, 30.0), 60.0);
        assert_eq!(at(3.0, 30.0, 15.0), 1.0);
        // Half frames and a decimal rate of whole frames, over an NTSC rate.
        assert_eq!(at(500.5, 24.0, ntsc), 625.0);
        assert_eq!(at(143.0 * 0.7, 24.0, ntsc), 125.0);
        assert_eq!(at(572.0 * 0.7, 24.0, ntsc), 500.0);
        // 29.97 into 59.94 and back.
        let there = FrameTime::from(37.0).at_rate(29.97, 59.94);
        assert_eq!((there.num(), there.den()), (74.0, 1.0));
        assert_eq!(there.at_rate(59.94, 29.97).value(), 37.0);
        // A frame of a 24 fps composition in a 29.97 template, read by a film-rate video.
        let template = FrameTime::from(800.0).at_rate(24.0, 29.97);
        assert_eq!(template.whole_frame_at(29.97, film), 799.0);
        assert_eq!(FrameTime::from(1.999).whole_frame_at(30.0, 30.0), 1.0);
    }
}
