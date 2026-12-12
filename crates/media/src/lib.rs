//! Timing rules shared by Lumen's media readers: where video samples land on a stream's frame
//! grid, how many frames a stream holds, and where audio samples land on the 48 kHz output clock.
//! Readers bring their own container timestamps, so these rules hold whichever demuxer read them.

use std::num::NonZeroU32;

#[cfg(feature = "demux")]
pub mod demux;

/// How far from a grid line a sample may be and still be on it, unless a time-base tick is longer.
/// Files are often copied between containers, so a fine time base can hold timestamps rounded to a
/// coarser one, commonly 1/1000 or 1/600 s.
const GRID_TOLERANCE_SECONDS: f64 = 0.002;

/// Seconds per timestamp tick, as a fraction with a nonzero numerator and denominator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeBase {
    num: u32,
    den: u32,
}

impl TimeBase {
    pub const fn new(num: u32, den: u32) -> Option<Self> {
        if num == 0 || den == 0 {
            None
        } else {
            Some(Self { num, den })
        }
    }

    /// One tick per sample at `rate` samples a second.
    pub const fn per_second(rate: NonZeroU32) -> Self {
        Self {
            num: 1,
            den: rate.get(),
        }
    }

    pub const fn num(self) -> u32 {
        self.num
    }

    pub const fn den(self) -> u32 {
        self.den
    }

    pub fn seconds(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }
}

/// How [`rescale`] rounds a time that falls between ticks of the new time base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    /// To the nearest tick, halves away from zero.
    Nearest,
    /// To the next tick toward positive infinity.
    Up,
    /// To the previous tick toward negative infinity.
    Down,
}

/// `value` ticks of `from` as ticks of `to`, computed exactly and saturating at the `i64` range.
/// Rounding matches FFmpeg's `av_rescale_rnd` for representable results and ordinary timestamps.
/// Here `i64::MIN` is a number, so readers must filter any missing-timestamp sentinel first.
pub fn rescale(value: i64, from: TimeBase, to: TimeBase, rounding: Rounding) -> i64 {
    // |value| <= 2^63 and each product of two u32s is < 2^64, so this stays below 2^127.
    let numerator = i128::from(value) * (i128::from(from.num) * i128::from(to.den));
    let denominator = i128::from(from.den) * i128::from(to.num);
    let floor = numerator.div_euclid(denominator);
    let remainder = numerator.rem_euclid(denominator);
    let rounded = match rounding {
        Rounding::Down => floor,
        Rounding::Up => floor + i128::from(remainder != 0),
        Rounding::Nearest => {
            let twice = remainder * 2;
            let up = if numerator >= 0 {
                twice >= denominator
            } else {
                twice > denominator
            };
            floor + i128::from(up)
        }
    };
    i64::try_from(rounded).unwrap_or(if rounded < 0 { i64::MIN } else { i64::MAX })
}

/// A stream's frame grid. Source timestamps are integer ticks counted from `origin`, the stream's
/// first presentation time. One grid frame may cover several ticks or several samples.
#[derive(Clone, Copy, Debug)]
pub struct VideoGrid {
    pub origin: i64,
    /// Seconds per tick.
    pub tick: f64,
    pub fps: f64,
}

impl VideoGrid {
    /// The timestamp of grid frame `frame`'s line.
    pub fn timestamp(self, frame: u32) -> i64 {
        let seconds = f64::from(frame) / self.fps;
        self.origin
            .saturating_add((seconds / self.tick).round() as i64)
    }

    /// The grid frame a sample at `pts` starts at, and whether it is the one on that frame's grid
    /// line. A sample on a line starts there, any other at the next line after it. A sample with no
    /// timestamp follows the last one, at `next`. `held` is the placement of the sample before it:
    /// the first sample on a line keeps it, so a later one that lands on or before it moves to the
    /// next frame, off the grid.
    pub fn place(self, pts: Option<i64>, next: u32, held: Option<(u32, bool)>) -> (u32, bool) {
        let (frame, on_grid) = self.grid_frame(pts, next);
        let taken = held
            .is_some_and(|(last, last_on_grid)| last > frame || (last_on_grid && last == frame));
        if taken {
            (frame.saturating_add(1), false)
        } else {
            (frame, on_grid)
        }
    }

    fn grid_frame(self, pts: Option<i64>, next: u32) -> (u32, bool) {
        let Some(pts) = pts else {
            return (next, true);
        };
        let elapsed = pts.saturating_sub(self.origin) as f64 * self.tick;
        let position = elapsed * self.fps;
        let nearest = position.round();
        let tolerance = (self.tick.max(GRID_TOLERANCE_SECONDS) * self.fps).min(0.5) + 1e-9;
        let on_grid = (position - nearest).abs() <= tolerance;
        let frame = if on_grid { nearest } else { position.ceil() };
        (
            frame.clamp(0.0, f64::from(u32::MAX)) as u32,
            on_grid && nearest >= 0.0,
        )
    }
}

/// Whether samples at the sorted presentation `times` are evenly spaced, to within a tick or 2 ms,
/// as a constant frame rate stream's are whatever its average says. Repeated times count once. The
/// last sample's hold to the stream's `end` counts when it is longer than the other gaps. A
/// variable frame rate stream's samples start on the grid of its base rate instead.
pub fn evenly_spaced(times: impl IntoIterator<Item = i64>, end: Option<i64>, tick: f64) -> bool {
    let mut last = None;
    let (mut shortest, mut longest) = (i64::MAX, i64::MIN);
    for time in times {
        if let Some(last) = last {
            let gap = time.saturating_sub(last);
            if gap == 0 {
                continue;
            }
            shortest = shortest.min(gap);
            longest = longest.max(gap);
        }
        last = Some(time);
    }
    if let Some((end, last)) = end.zip(last) {
        longest = longest.max(end.saturating_sub(last));
    }
    let tolerance = tick.max(GRID_TOLERANCE_SECONDS);
    longest.saturating_sub(shortest) as f64 * tick <= 2.0 * tolerance
}

/// What a video stream reports about its length.
#[derive(Clone, Copy, Debug, Default)]
pub struct StreamLength {
    /// The stream's presented duration.
    pub duration_seconds: Option<f64>,
    /// The samples the stream holds, including preroll that an edit list hides.
    pub samples: Option<u64>,
    /// The rate the stream's samples average.
    pub average_fps: Option<f64>,
    /// The container's duration, which other streams can lengthen.
    pub container_us: Option<i64>,
}

impl StreamLength {
    /// The stream's frame count at `fps`, capped by what its duration holds. A stream-copied cut
    /// keeps preroll samples that an edit list hides, and the stream still counts them. Samples are
    /// frames only at their average rate, so at any other rate the duration alone counts. Only a
    /// stream with neither falls back to the container's duration.
    pub fn frames(self, fps: f64) -> Option<u32> {
        let frames = |seconds: f64| (seconds * fps).round().clamp(1.0, f64::from(u32::MAX)) as u32;
        let presented = self.duration_seconds.map(frames);
        let explicit = self
            .samples
            .map(|samples| u32::try_from(samples).unwrap_or(u32::MAX));
        let at_average = self
            .average_fps
            .is_none_or(|average| average <= 0.0 || average == fps);
        match (explicit, presented) {
            (Some(explicit), Some(presented)) if at_average => Some(explicit.min(presented)),
            (explicit, presented) => presented.or(explicit),
        }
        .or_else(|| {
            self.container_us
                .map(|duration| frames(duration as f64 / 1_000_000.0))
        })
    }
}

/// The audio output rate. Audio positions count samples at this rate.
pub const AUDIO_RATE: NonZeroU32 = NonZeroU32::new(48_000).unwrap();

/// The audio output clock's time base.
pub const AUDIO_TIME_BASE: TimeBase = TimeBase::per_second(AUDIO_RATE);

/// How far, in output samples, a frame's timestamp may be from the samples before it without being
/// a gap: 15 ms. Vorbis frames are stamped off by up to a quarter of their block.
pub const AUDIO_JITTER_SAMPLES: i64 = 720;

/// How a frame that starts at `start` moves to meet a clock at `expected`: positive inserts that
/// much silence, negative trims that many overlapping samples, and zero continues the clock, which
/// within `tolerance` absorbs rounded timestamps.
pub fn audio_adjustment(start: Option<i64>, expected: Option<i64>, tolerance: i64) -> i64 {
    let delta = start
        .zip(expected)
        .map_or(0, |(start, expected)| start.saturating_sub(expected));
    if delta.saturating_abs() > tolerance {
        delta
    } else {
        0
    }
}

/// Maps an audio stream's timestamps onto the output clock, whose position 0 is the playback
/// start: the first video frame, so audio lines up with the video of the same file, or the
/// container's first timestamp when there is no video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioTimeline {
    time_base: TimeBase,
    /// The playback start, in output samples.
    origin: i64,
    /// How far a timestamp may be from the sample clock, in output samples, before it is a gap or
    /// an overlap and not rounding: one tick of the stream, or the jitter allowance if longer.
    tolerance: i64,
}

impl AudioTimeline {
    /// A timeline for a stream in `time_base` whose playback starts at `start` ticks of
    /// `start_time_base`.
    pub fn new(time_base: TimeBase, start: i64, start_time_base: TimeBase) -> Self {
        Self {
            time_base,
            origin: rescale(start, start_time_base, AUDIO_TIME_BASE, Rounding::Nearest),
            tolerance: rescale(1, time_base, AUDIO_TIME_BASE, Rounding::Nearest)
                .max(AUDIO_JITTER_SAMPLES),
        }
    }

    /// The tolerance in samples at the source `rate`.
    pub fn source_tolerance(&self, rate: NonZeroU32) -> i64 {
        source_samples(self.tolerance, rate, Rounding::Nearest)
    }

    /// Where the stream timestamp `pts` falls, in samples at the source `rate` after position 0.
    pub fn source_position(&self, pts: i64, rate: NonZeroU32) -> i64 {
        let source = TimeBase::per_second(rate);
        rescale(pts, self.time_base, source, Rounding::Nearest).saturating_sub(source_samples(
            self.origin,
            rate,
            Rounding::Nearest,
        ))
    }

    /// The stream timestamp of output `position`.
    pub fn timestamp(&self, position: i64) -> i64 {
        rescale(
            position.saturating_add(self.origin),
            AUDIO_TIME_BASE,
            self.time_base,
            Rounding::Nearest,
        )
    }
}

/// `output` samples as samples at the source `rate`.
pub fn source_samples(output: i64, rate: NonZeroU32, rounding: Rounding) -> i64 {
    rescale(
        output,
        AUDIO_TIME_BASE,
        TimeBase::per_second(rate),
        rounding,
    )
}

/// Where a resampled run that begins at source sample `source` starts on the output clock.
/// Resampled output falls on whole output samples only from a source sample that is one too, so the
/// run starts at the last such sample at or before `source`, with `padding` source samples of
/// silence ahead of the first frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResampleStart {
    pub padding: u32,
    /// The run's first output sample.
    pub position: i64,
}

impl ResampleStart {
    pub fn new(source: i64, rate: NonZeroU32) -> Self {
        let rate = i64::from(rate.get());
        let output_rate = i64::from(AUDIO_RATE.get());
        let divisor = gcd(rate, output_rate);
        let period = rate / divisor;
        let padding = source.rem_euclid(period);
        Self {
            // `period` divides a u32 rate, so it and `padding` fit a u32.
            padding: padding as u32,
            position: source
                .div_euclid(period)
                .saturating_mul(output_rate / divisor),
        }
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(num: u32, den: u32) -> TimeBase {
        TimeBase::new(num, den).unwrap()
    }

    fn rate(rate: u32) -> NonZeroU32 {
        NonZeroU32::new(rate).unwrap()
    }

    #[test]
    fn rescale_rounds_halves_away_from_zero_and_directed_modes_by_sign() {
        let half = base(1, 2);
        let whole = base(1, 1);
        let cases = [
            (3, Rounding::Nearest, 2),
            (-3, Rounding::Nearest, -2),
            (1, Rounding::Nearest, 1),
            (-1, Rounding::Nearest, -1),
            (3, Rounding::Up, 2),
            (-3, Rounding::Up, -1),
            (3, Rounding::Down, 1),
            (-3, Rounding::Down, -2),
        ];
        for (value, rounding, expected) in cases {
            assert_eq!(
                rescale(value, half, whole, rounding),
                expected,
                "{value} {rounding:?}"
            );
        }
        assert_eq!(
            rescale(i64::MAX, base(1, 1), base(1, u32::MAX), Rounding::Nearest),
            i64::MAX
        );
        assert_eq!(
            rescale(i64::MIN, base(1, 1), base(1, u32::MAX), Rounding::Nearest),
            i64::MIN
        );
    }

    #[test]
    fn rounded_timestamps_and_duplicates_keep_the_first_sample_on_a_grid_line() {
        let grid = VideoGrid {
            origin: 17,
            tick: 0.001,
            fps: 30.0,
        };
        assert_eq!(grid.timestamp(1), 50);
        let held = grid.place(Some(51), 0, None);
        assert_eq!(held, (1, true));
        assert_eq!(grid.place(Some(51), 2, Some(held)), (2, false));
        assert_eq!(grid.place(None, 3, None), (3, true));
        // Before the origin is frame 0, but not on its line.
        assert_eq!(grid.place(Some(0), 0, None), (0, false));
        assert!(evenly_spaced([0, 33, 33, 67], Some(100), grid.tick));
        assert!(!evenly_spaced([0, 33, 67], Some(133), grid.tick));
    }

    /// NTSC rates in a 1/90000 time base, the 1/600 QuickTime base and a 1/15360 base whose ticks
    /// don't divide a 29.97 frame.
    #[test]
    fn grid_lines_round_trip_in_awkward_time_bases() {
        let grids = [
            (base(1, 90_000), 30_000.0 / 1001.0),
            (base(1, 600), 24_000.0 / 1001.0),
            (base(1, 15_360), 30_000.0 / 1001.0),
            (base(1001, 60_000), 60_000.0 / 1001.0),
            (base(1, 1000), 25.0),
        ];
        for (time_base, fps) in grids {
            let grid = VideoGrid {
                origin: -1234,
                tick: time_base.seconds(),
                fps,
            };
            for frame in (0..100_000).step_by(997) {
                assert_eq!(
                    grid.place(Some(grid.timestamp(frame)), 0, None),
                    (frame, true),
                    "{time_base:?} frame {frame}"
                );
            }
        }
    }

    #[test]
    fn frame_counts_cap_samples_by_duration_only_at_the_average_rate() {
        let length = StreamLength {
            duration_seconds: Some(2.0),
            samples: Some(62),
            average_fps: Some(30.0),
            container_us: Some(10_000_000),
        };
        assert_eq!(length.frames(30.0), Some(60));
        assert_eq!(length.frames(60.0), Some(120));
        let samples_only = StreamLength {
            samples: Some(62),
            ..StreamLength::default()
        };
        assert_eq!(samples_only.frames(30.0), Some(62));
        let container = StreamLength {
            container_us: Some(1_001_000),
            ..StreamLength::default()
        };
        assert_eq!(container.frames(30.0), Some(30));
        assert_eq!(StreamLength::default().frames(30.0), None);
    }

    #[test]
    fn sample_clock_ignores_jitter_but_preserves_gaps_and_overlaps() {
        let adjust = |start| audio_adjustment(start, Some(48_000), AUDIO_JITTER_SAMPLES);
        assert_eq!(adjust(None), 0);
        assert_eq!(adjust(Some(48_048)), 0);
        assert_eq!(adjust(Some(49_024)), 1024);
        assert_eq!(adjust(Some(46_976)), -1024);
    }

    #[test]
    fn audio_timestamps_count_from_the_playback_start() {
        // Video starting at 1/30 s in a 1/90000 base, AAC in a 1/44100 base.
        let timeline = AudioTimeline::new(base(1, 44_100), 3000, base(1, 90_000));
        assert_eq!(timeline.source_position(1470, rate(44_100)), 0);
        assert_eq!(timeline.source_position(0, rate(44_100)), -1470);
        assert_eq!(timeline.timestamp(0), 1470);
        // A 1/44100 tick is under the jitter allowance, 720 output samples or 661.5 source ones.
        assert_eq!(timeline.source_tolerance(rate(44_100)), 662);
        let coarse = AudioTimeline::new(base(1, 10), 0, base(1, 1));
        assert_eq!(coarse.source_tolerance(rate(48_000)), 4800);
    }

    #[test]
    fn resampled_runs_start_on_a_whole_output_sample() {
        assert_eq!(
            ResampleStart::new(i64::MIN, rate(44_100)).position,
            i64::MIN
        );
        assert_eq!(
            ResampleStart::new(i64::MAX, rate(44_100)).position,
            i64::MAX
        );
        assert_eq!(
            ResampleStart::new(441, rate(44_100)),
            ResampleStart {
                padding: 0,
                position: 480
            }
        );
        assert_eq!(
            ResampleStart::new(445, rate(44_100)),
            ResampleStart {
                padding: 4,
                position: 480
            }
        );
        assert_eq!(
            ResampleStart::new(-1, rate(44_100)),
            ResampleStart {
                padding: 146,
                position: -160
            }
        );
        assert_eq!(
            ResampleStart::new(12_345, rate(48_000)),
            ResampleStart {
                padding: 0,
                position: 12_345
            }
        );
        assert_eq!(source_samples(160, rate(44_100), Rounding::Up), 147);
        assert_eq!(source_samples(1, rate(44_100), Rounding::Up), 1);
    }
}
