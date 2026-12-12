/// How far from a grid line a sample may be and still be on it, unless a time-base tick is longer.
/// Files are often copied between containers, so a fine time base can hold timestamps rounded to a
/// coarser one, commonly 1/1000 or 1/600 s.
const GRID_TOLERANCE_SECONDS: f64 = 0.002;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TimeBase;

    fn base(num: u32, den: u32) -> TimeBase {
        TimeBase::new(num, den).unwrap()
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
}
