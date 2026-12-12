//! Frame times and the playback range `media_in` and `clip` share: a time in one composition's
//! frames converted to another frame rate, and the content frame a range shows that far in.
//!
//! A time is snapped to the whole frame it is within [`FRAME_SNAP`] of where a float enters:
//! the frame a `time_remap` evaluates, and a rate conversion that can't stay exact. Everything
//! after that compares, wraps and floors that one value as it is, so every node agrees on which
//! side of a frame a time is.

/// `f64` represents integers up to this exactly.
const EXACT_LIMIT: f64 = 9_007_199_254_740_992.0;

/// How far a computed time may sit from a whole frame and still be that frame.
///
/// Times meant to land on a frame, like seconds times a frame rate, miss it by a few `f64`
/// rounding steps, each about 1e-10 of a frame or less over the first million frames (over nine
/// hours at 30 fps).
pub const FRAME_SNAP: f64 = 1e-9;

/// `frame`, or the whole frame it is within [`FRAME_SNAP`] of.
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
    /// A time of whole parts between rates that stand for exact fractions, NTSC rates included,
    /// is scaled by their reduced ratio, so whole frames convert exactly through any depth of
    /// conversions. Any other conversion is float arithmetic, and its result is snapped. Equal
    /// rates leave the time as it is.
    pub fn at_rate(self, from_fps: f64, to_fps: f64) -> Self {
        if from_fps == to_fps {
            return self;
        }
        match (rate_fraction(to_fps), rate_fraction(from_fps)) {
            (Some((to_num, to_den)), Some((from_num, from_den))) => {
                let (scale, unit) = reduce(to_num * from_den, to_den * from_num);
                let (num, den) = (self.num * scale, self.den * unit);
                if self.is_whole() && num.abs() <= EXACT_LIMIT && den <= EXACT_LIMIT {
                    let (num, den) = reduce_signed(num, den);
                    Self { num, den }
                } else {
                    Self::new(num, den).snapped()
                }
            }
            _ => {
                let (scale, unit) = reduce(to_fps, from_fps);
                Self::new(self.num * scale, self.den * unit).snapped()
            }
        }
    }

    /// The whole frame this time is in, floored so a frame shows until the next one starts.
    pub fn whole_frame(self) -> f64 {
        self.value().floor()
    }

    /// Whether both parts are whole, so arithmetic on them below [`EXACT_LIMIT`] is exact.
    fn is_whole(self) -> bool {
        self.num.fract() == 0.0 && self.den.fract() == 0.0
    }

    /// This time, or the whole frame it is within [`FRAME_SNAP`] of.
    fn snapped(self) -> Self {
        let value = self.value();
        let whole = snap_frame(value);
        if whole != value {
            Self::from(whole)
        } else {
            self
        }
    }
}

/// The rate `fps` stands for: the exact `n / 1001` of an NTSC rate such as 29.97, or `fps` as
/// it is.
pub fn exact_rate(fps: f64) -> f64 {
    match rate_fraction(fps) {
        Some((num, den)) if den == 1001.0 => num / den,
        _ => fps,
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

/// `num / den` reduced as [`reduce`] does, keeping the sign of `num`.
fn reduce_signed(num: f64, den: f64) -> (f64, f64) {
    let (magnitude, den) = reduce(num.abs(), den);
    (magnitude.copysign(num), den)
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
    /// The range backwards, then forwards again, showing its first and last samples once a turn.
    PingPong,
}

/// Content frames `[start, start + length)` played from `start`, or backwards from the end.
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
    /// nothing. Played content advances `step` content frames a frame of the composition playing
    /// it. A time before the range shows its first frame. The result is always inside the range.
    ///
    /// With `u` the elapsed time, `L` the range's length and `s` the step:
    ///
    /// - A pass plays the range once. Forward play shows `start + w` at `w` into the pass. Its
    ///   samples are `phase = w mod s` apart from 0 by whole steps, and its last sample is the
    ///   last of them below `L`.
    /// - `reverse` shows the same samples last to first: `phase + last - w`. At matching rates
    ///   `[30, 35)` shows 34, 33, 32, 31 and 30, and at half the rate 34.5, 34, 33.5 and so on.
    /// - Past the content, `hide` shows nothing, `hold` the pass's last sample, and `loop` the
    ///   pass again at `w = u mod L`.
    /// - `ping_pong` plays the pass's samples forward and then back, showing the first and last
    ///   once a turn: over samples 0 to `n - 1` it shows 0, 1, …, `n - 1`, `n - 2`, …, 1, 0, 1 and
    ///   so on, so it is forward play while `u < L`. With `reverse` the reverse leg comes first.
    ///   A pass of one sample shows it throughout.
    pub fn content_time(&self, elapsed: FrameTime, step: FrameTime) -> Option<FrameTime> {
        // NaN compares false, so it is treated as a time before the range.
        let elapsed = if elapsed.num > 0.0 {
            elapsed
        } else {
            FrameTime::from(0.0)
        };
        let Some(length) = self.length else {
            return Some(elapsed.offset(self.start));
        };
        if length.is_nan() || length <= 0.0 {
            return None;
        }
        let step = if step.num > 0.0 && step.value().is_finite() {
            step
        } else {
            FrameTime::from(1.0)
        };
        // The elapsed time, step and length as numerators over one denominator.
        let den = elapsed.den * step.den;
        let pass = Pass {
            step: step.num * elapsed.den,
            length: length * den,
        };
        let elapsed = elapsed.num * step.den;
        let reverse = self.reverse;
        let at = match self.end {
            _ if elapsed < pass.length => pass.at(elapsed, reverse),
            RangeEnd::Hide => return None,
            RangeEnd::Loop => pass.at(elapsed.rem_euclid(pass.length), reverse),
            RangeEnd::Hold => pass.at(pass.last(elapsed.rem_euclid(pass.step)), reverse),
            RangeEnd::PingPong => pass.ping_pong(elapsed, reverse),
        };
        let (at, den) = if at.fract() == 0.0 && den.fract() == 0.0 {
            reduce(at, den)
        } else {
            (at, den)
        };
        Some(FrameTime::new(at, den).offset(self.start))
    }
}

/// One play of a range, in numerators over the denominator [`PlaybackRange::content_time`]
/// picks.
struct Pass {
    step: f64,
    length: f64,
}

impl Pass {
    /// The position shown `into` the pass, `into` being below the length.
    fn at(&self, into: f64, reverse: bool) -> f64 {
        if reverse {
            let phase = into.rem_euclid(self.step);
            phase + self.last(phase) - into
        } else {
            into
        }
    }

    /// The position ping-pong play shows `elapsed` from the start, turning on the first and last
    /// samples of its pass.
    fn ping_pong(&self, elapsed: f64, reverse: bool) -> f64 {
        let phase = elapsed.rem_euclid(self.step);
        let first = self.first(phase);
        let turn = ((self.last(phase) - first) / self.step).round();
        if turn == 0.0 {
            return first;
        }
        let index = ((elapsed - phase) / self.step)
            .round()
            .rem_euclid(2.0 * turn);
        let index = if index <= turn {
            index
        } else {
            2.0 * turn - index
        };
        let index = if reverse { turn - index } else { index };
        first + index * self.step
    }

    /// The first sample of the pass whose samples are `phase` past whole steps. A pass none of
    /// whose samples falls below the length plays as one from 0 does.
    fn first(&self, phase: f64) -> f64 {
        if phase < self.length { phase } else { 0.0 }
    }

    /// The last sample below the length of the pass whose samples are `phase` past whole steps.
    fn last(&self, phase: f64) -> f64 {
        let first = self.first(phase);
        let room = self.length - first;
        // `%` is exact on floats, so a whole `room` and `step` give an exact count.
        let rest = room.rem_euclid(self.step);
        let steps = ((room - rest) / self.step).round() + if rest > 0.0 { 1.0 } else { 0.0 };
        first + (steps - 1.0) * self.step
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

    const WHOLE: FrameTime = FrameTime { num: 1.0, den: 1.0 };

    /// The content times `range` shows over `count` frames of a composition that plays `step`
    /// content frames a frame, the first `offset` of a frame into the range.
    fn sampled(
        range: &PlaybackRange,
        step: FrameTime,
        offset: f64,
        count: u32,
    ) -> Vec<Option<f64>> {
        (0..count)
            .map(|frame| {
                let elapsed = FrameTime::new(step.num * (f64::from(frame) + offset), step.den);
                range.content_time(elapsed, step).map(FrameTime::value)
            })
            .collect()
    }

    fn frames(range: &PlaybackRange, count: u32) -> Vec<Option<f64>> {
        sampled(range, WHOLE, 0.0, count)
    }

    fn all(frames: &[f64]) -> Vec<Option<f64>> {
        frames.iter().copied().map(Some).collect()
    }

    #[test]
    fn ends_fill_the_time_past_the_range() {
        let shown = |end, reverse| frames(&range(30.0, 5.0, reverse, end), 8);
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
            frames(&range(0.0, 4.0, false, RangeEnd::PingPong), 8),
            all(&[0.0, 1.0, 2.0, 3.0, 2.0, 1.0, 0.0, 1.0])
        );
        assert_eq!(
            frames(&range(0.0, 4.0, true, RangeEnd::PingPong), 8),
            all(&[3.0, 2.0, 1.0, 0.0, 1.0, 2.0, 3.0, 2.0])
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
            forward.content_time(FrameTime::new(25.0, 2.0), WHOLE),
            Some(FrameTime::new(13.0, 2.0))
        );
        assert_eq!(forward.content_time((-3.0).into(), WHOLE), Some(4.0.into()));
        // Half a frame in, the pass's samples are 0.5, 1.5, 2.5 and 3.5.
        let reversed = range(0.0, 4.0, true, RangeEnd::Hide);
        assert_eq!(reversed.content_time(0.5.into(), WHOLE), Some(3.5.into()));
        let unbounded = PlaybackRange {
            start: 2.0,
            length: None,
            reverse: false,
            end: RangeEnd::Hide,
        };
        assert_eq!(
            unbounded.content_time(1000.0.into(), WHOLE),
            Some(1002.0.into())
        );
        assert_eq!(
            range(0.0, 0.0, false, RangeEnd::Hold).content_time(0.0.into(), WHOLE),
            None
        );
    }

    #[test]
    fn reverse_and_ping_pong_play_the_samples_forward_play_shows() {
        let half = FrameTime::new(1.0, 2.0);
        let double = FrameTime::from(2.0);
        let shown = |step, reverse, end| sampled(&range(30.0, 5.0, reverse, end), step, 0.0, 12);
        assert_eq!(
            shown(half, true, RangeEnd::Hide),
            [
                &all(&[34.5, 34.0, 33.5, 33.0, 32.5, 32.0, 31.5, 31.0, 30.5, 30.0])[..],
                &[None, None]
            ]
            .concat()
        );
        assert_eq!(
            shown(double, false, RangeEnd::PingPong)[..6],
            all(&[30.0, 32.0, 34.0, 32.0, 30.0, 32.0])
        );
        assert_eq!(
            shown(double, true, RangeEnd::Hold)[..5],
            all(&[34.0, 32.0, 30.0, 30.0, 30.0])
        );
        assert_eq!(
            sampled(&range(0.0, 3.0, false, RangeEnd::PingPong), double, 0.0, 5),
            all(&[0.0, 2.0, 0.0, 2.0, 0.0]),
            "two samples a pass alternate"
        );
        for length in [1.0, 2.0] {
            assert_eq!(
                frames(&range(7.0, length, false, RangeEnd::PingPong), 5),
                if length == 1.0 {
                    all(&[7.0; 5])
                } else {
                    all(&[7.0, 8.0, 7.0, 8.0, 7.0])
                },
                "a range of {length} ping-pongs without repeating its turns"
            );
        }
    }

    #[test]
    fn reverse_mirrors_samples_off_the_range_start() {
        let whole = |times: Vec<Option<f64>>| {
            times
                .into_iter()
                .map(|time| time.map(f64::floor))
                .collect::<Vec<_>>()
        };
        // A clip starting half a frame in, at matching rates.
        let reversed = range(0.0, 3.0, true, RangeEnd::Hide);
        assert_eq!(sampled(&reversed, WHOLE, 0.5, 3), all(&[2.5, 1.5, 0.5]));
        // 24 fps content in 30: the second loop pass starts 0.2 of a frame in.
        let step = WHOLE.at_rate(30.0, 24.0);
        let pass = |reverse| {
            whole(sampled(
                &range(0.0, 3.0, reverse, RangeEnd::Loop),
                step,
                0.0,
                8,
            ))[4..]
                .to_vec()
        };
        assert_eq!(pass(false), all(&[0.0, 1.0, 1.0, 2.0]));
        assert_eq!(pass(true), all(&[2.0, 1.0, 1.0, 0.0]));
    }

    #[test]
    fn every_end_plays_the_samples_of_its_pass() {
        let steps = [
            ("1:1", WHOLE),
            ("2:1", FrameTime::from(2.0)),
            ("1:2", FrameTime::new(1.0, 2.0)),
            ("24 in 30", WHOLE.at_rate(30.0, 24.0)),
            ("29.97 in 30", WHOLE.at_rate(30.0, 30_000.0 / 1001.0)),
        ];
        for length in [1.0, 2.0, 3.0, 5.0] {
            for (ratio, step) in steps {
                for offset in [0.0, 0.5] {
                    let at = |reverse, end| {
                        sampled(&range(10.0, length, reverse, end), step, offset, 40)
                    };
                    let case = format!("length {length}, {ratio}, offset {offset}");
                    let forward = at(false, RangeEnd::Hide);
                    let pass = forward.iter().flatten().copied().collect::<Vec<_>>();
                    let played = pass.len();
                    let mut reversed = pass.clone();
                    reversed.reverse();
                    assert_eq!(at(true, RangeEnd::Hide)[..played], all(&reversed), "{case}");
                    assert!(forward[played..].iter().all(Option::is_none), "{case}");
                    for (reverse, pass) in [(false, &pass), (true, &reversed)] {
                        let held = at(reverse, RangeEnd::Hold);
                        assert_eq!(held[..played], all(pass), "{case}");
                        assert!(
                            held[played..]
                                .iter()
                                // A pass whose first sample is past the content holds its start.
                                .all(|time| *time == Some(pass.last().copied().unwrap_or(10.0))),
                            "{case}"
                        );
                        let ping_pong = at(reverse, RangeEnd::PingPong);
                        assert_eq!(ping_pong[..played], all(pass), "{case}");
                        for time in ping_pong.iter().flatten() {
                            assert!(pass.is_empty() || pass.contains(time), "{case}: {time}");
                        }
                    }
                    // Each loop pass reversed is the reverse loop's pass; the last one shown may be cut off.
                    let looped = at(false, RangeEnd::Loop);
                    let reverse_looped = at(true, RangeEnd::Loop);
                    let passes = (0..40)
                        .map(|frame| ((f64::from(frame) + offset) * step.value() / length).floor());
                    let mut by_pass = std::collections::BTreeMap::<i64, (Vec<_>, Vec<_>)>::new();
                    for ((pass, forward), reverse) in passes.zip(&looped).zip(&reverse_looped) {
                        let entry = by_pass.entry(pass as i64).or_default();
                        entry.0.push(forward.unwrap());
                        entry.1.push(reverse.unwrap());
                    }
                    for (forward, mut reverse) in by_pass.into_values().rev().skip(1) {
                        reverse.reverse();
                        assert_eq!(forward, reverse, "{case}");
                    }
                    for end in [
                        RangeEnd::Hide,
                        RangeEnd::Hold,
                        RangeEnd::Loop,
                        RangeEnd::PingPong,
                    ] {
                        for reverse in [false, true] {
                            for time in at(reverse, end).into_iter().flatten() {
                                assert!((10.0..10.0 + length).contains(&time), "{case}: {time}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn times_are_snapped_where_a_float_enters_and_floored_after() {
        let range = range(0.0, 2.0, false, RangeEnd::Hide);
        let below = FrameTime::from(2.0 - 5e-10);
        assert_eq!(range.content_time(below, WHOLE), Some(below));
        assert_eq!(below.whole_frame(), 1.0);
        // Float arithmetic converting a time to another rate lands it on the frame it means.
        let decimal = FrameTime::from(143.0 * 0.7).at_rate(24.0, 30_000.0 / 1001.0);
        assert_eq!(decimal.value(), 125.0);
    }

    #[test]
    fn whole_frames_convert_exactly_between_rates() {
        let at =
            |frame: f64, from: f64, to: f64| FrameTime::from(frame).at_rate(from, to).whole_frame();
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
        assert_eq!(template.at_rate(29.97, film).whole_frame(), 799.0);
        assert_eq!(FrameTime::from(1.999).whole_frame(), 1.0);
    }
}
