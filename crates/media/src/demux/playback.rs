//! Place the display index on the same frame grid that native decoding uses.
use super::{Movie, Seek, Track};
use crate::{StreamLength, VideoGrid, evenly_spaced};

#[derive(Clone, Debug)]
pub(super) struct Playback {
    fps: f64,
    frames: u32,
    // One frame number per presentation-order entry. A gap holds the preceding picture.
    starts: Vec<u32>,
}

impl Playback {
    pub(super) fn new(track: &Track) -> Self {
        let tick = 1.0 / f64::from(track.timescale);
        let fps = cadence(track, tick);
        let grid = VideoGrid {
            origin: 0,
            tick,
            fps,
        };
        let frames = StreamLength {
            duration_seconds: Some(track.duration as f64 * tick),
            ..StreamLength::default()
        }
        .frames(fps)
        .expect("a finished track has a duration");
        let mut held = None;
        let starts = track
            .presentation()
            .map(|i| {
                let at = grid.place(Some(track.packets[i].pts), 0, held);
                held = Some(at);
                at.0
            })
            .collect();
        Self {
            fps,
            frames,
            starts,
        }
    }
}

impl Movie {
    pub fn fps(&self) -> f64 {
        self.playback.fps
    }

    pub fn frames(&self) -> u32 {
        self.playback.frames
    }

    /// Seek by presentation frame, including the grid tolerance for rounded timestamps.
    /// Packet ranges and decoder preroll remain in decode order.
    pub fn seek_frame(&self, frame: u32) -> Option<Seek> {
        if frame >= self.frames() {
            return None;
        }
        let at = self
            .playback
            .starts
            .partition_point(|&start| start <= frame);
        let index = self.video.order[at.saturating_sub(1)] as usize;
        self.video.seek(self.video.packets[index].pts)
    }
}

fn cadence(track: &Track, tick: f64) -> f64 {
    if let Some(ns) = track.default_ns {
        // Rounding DefaultDuration to the container's ticks makes 30 fps into 1000/33.
        return 1e9 / ns as f64;
    }
    let total: u64 = track.packets.iter().map(|p| u64::from(p.duration)).sum();
    let count = track.packets.len() as f64;
    let seconds = if total > 0 {
        total as f64
    } else {
        track.duration as f64
    } * tick;
    let average = count / seconds;
    let times = track.presentation().map(|i| track.packets[i].pts);
    if evenly_spaced(times, Some(track.duration), tick) {
        return average;
    }
    let Some(step) = track.frame_duration.filter(|&step| step > 0) else {
        return average;
    };
    // A dropped picture lengthens another sample by a whole grid step. Count the steps
    // over the run so that alternating 33 and 34 ms timestamps don't accumulate drift.
    let steps: u64 = track
        .packets
        .iter()
        .map(|p| (u64::from(p.duration) + u64::from(step) / 2) / u64::from(step))
        .sum();
    average.max(steps as f64 / seconds)
}
