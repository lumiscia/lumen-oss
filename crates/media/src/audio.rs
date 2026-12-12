use crate::{Rounding, TimeBase, rescale};
use std::num::NonZeroU32;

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
