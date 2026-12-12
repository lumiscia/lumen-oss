//! Timing rules shared by a streaming decoder and a presentation index.

#[cfg(any(feature = "mp4", feature = "webm"))]
pub mod demux;

const GRID_TOLERANCE_SECONDS: f64 = 0.002;

/// Source timestamps are integer ticks. One grid frame may cover several ticks or several pictures.
#[derive(Clone, Copy, Debug)]
pub struct VideoGrid {
    pub origin: i64,
    pub tick: f64,
    pub fps: f64,
}

impl VideoGrid {
    pub fn timestamp(self, frame: u32) -> i64 {
        self.origin
            .saturating_add((f64::from(frame) / self.fps / self.tick).round() as i64)
    }

    /// The first grid frame to show this sample and whether it landed on the grid line.
    /// The first sample on a line owns it. Pictures between lines can replace each other.
    pub fn place(self, pts: Option<i64>, next: u32, held: Option<(u32, bool)>) -> (u32, bool) {
        let (frame, exact) = if let Some(pts) = pts {
            let position = pts.saturating_sub(self.origin) as f64 * self.tick * self.fps;
            let nearest = position.round();
            let tolerance = (self.tick.max(GRID_TOLERANCE_SECONDS) * self.fps).min(0.5) + 1e-9;
            let on_grid = (position - nearest).abs() <= tolerance;
            let frame = if on_grid { nearest } else { position.ceil() };
            (frame as u32, on_grid && nearest >= 0.0)
        } else {
            (next, true)
        };
        if held.is_some_and(|(last, on_grid)| last > frame || (last == frame && on_grid)) {
            (frame.saturating_add(1), false)
        } else {
            (frame, exact)
        }
    }
}

/// Sorted presentation times, including repeated timestamps. Include the final picture's hold.
pub fn evenly_spaced(times: impl IntoIterator<Item = i64>, end: Option<i64>, tick: f64) -> bool {
    let mut previous = None;
    let (mut shortest, mut longest) = (i64::MAX, i64::MIN);
    for time in times {
        if let Some(last) = previous {
            let gap = time.saturating_sub(last);
            if gap == 0 {
                continue;
            }
            shortest = shortest.min(gap);
            longest = longest.max(gap);
        }
        previous = Some(time);
    }
    if let Some((end, last)) = end.zip(previous) {
        longest = longest.max(end.saturating_sub(last));
    }
    longest.saturating_sub(shortest) as f64 * tick <= 2.0 * tick.max(GRID_TOLERANCE_SECONDS)
}

/// A sample count includes hidden preroll and is only meaningful at the average rate.
pub fn frame_count(
    fps: f64,
    duration_seconds: Option<f64>,
    samples: Option<u64>,
    average: Option<f64>,
    container_us: Option<i64>,
) -> Option<u32> {
    let frames = |seconds: f64| (seconds * fps).round().clamp(1.0, f64::from(u32::MAX)) as u32;
    let presented = duration_seconds.map(frames);
    let explicit = samples.map(|n| u32::try_from(n).unwrap_or(u32::MAX));
    match (explicit, presented) {
        (Some(n), Some(d)) if average.is_none_or(|a| a <= 0.0 || a == fps) => Some(n.min(d)),
        _ => presented.or(explicit),
    }
    .or_else(|| container_us.map(|us| frames(us as f64 / 1_000_000.0)))
}

/// 15 ms at the output rate of 48 kHz.
pub const AUDIO_JITTER_SAMPLES: i64 = 720;

/// Positive means insert silence, negative means trim overlapping samples.
pub fn audio_adjustment(start: Option<i64>, expected: Option<i64>, tolerance: i64) -> i64 {
    let delta = start.zip(expected).map_or(0, |(a, b)| a.saturating_sub(b));
    if delta.saturating_abs() > tolerance {
        delta
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_timestamps_and_duplicates_keep_the_first_picture_on_a_grid_line() {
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
        assert!(evenly_spaced([0, 33, 33, 67], Some(100), grid.tick));
        assert!(!evenly_spaced([0, 33, 67], Some(133), grid.tick));
    }

    #[test]
    fn sample_clock_ignores_jitter_but_preserves_gaps_and_overlaps() {
        let adjust = |start| audio_adjustment(start, Some(48000), AUDIO_JITTER_SAMPLES);
        assert_eq!(adjust(None), 0);
        assert_eq!(adjust(Some(48048)), 0);
        assert_eq!(adjust(Some(49024)), 1024);
        assert_eq!(adjust(Some(46976)), -1024);
    }
}
