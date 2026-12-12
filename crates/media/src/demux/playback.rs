//! Place the display index on the same frame grid that native decoding uses.
use super::{Movie, Seek, Track};
use crate::{StreamLength, VideoGrid, evenly_spaced};

#[derive(Clone, Debug)]
pub(super) struct Playback {
    fps: f64,
    frames: u32,
    origin: i64,
    // One frame number per presentation-order entry. A gap holds the preceding picture.
    starts: Vec<u32>,
}

impl Playback {
    pub(super) fn new(track: &Track) -> Self {
        let tick = 1.0 / f64::from(track.timescale);
        let fps = cadence(track, tick);
        // A cut between pictures can leave a fractional frame of preroll after the
        // edit point. The first retained picture sets the phase of the video grid.
        let origin = if track.start == 0 && track.packets.iter().any(|p| p.pts < 0) {
            track
                .presentation()
                .next()
                .map_or(0, |i| track.packets[i].pts)
        } else {
            0
        };
        let grid = VideoGrid { origin, tick, fps };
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
                let pts = track.packets[i].pts;
                let at = grid.place(Some(pts), 0, held);
                held = Some(at);
                at.0
            })
            .collect();
        Self {
            fps,
            frames,
            origin,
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
        self.video.video_seek(at)
    }

    /// Sample the presentation timestamps directly when an application chooses a different
    /// grid. A VFR picture may start between two frames of the nominal grid.
    pub fn seek_frame_at_rate(&self, frame: u32, fps: f64) -> Option<Seek> {
        if !fps.is_finite() || fps <= 0.0 {
            return None;
        }
        if fps == self.fps() {
            return self.seek_frame(frame);
        }
        let grid = VideoGrid {
            origin: self.playback.origin,
            tick: 1.0 / f64::from(self.video.timescale),
            fps,
        };
        let length = StreamLength {
            duration_seconds: Some(self.video.duration as f64 * grid.tick),
            ..StreamLength::default()
        };
        if frame >= length.frames(fps)? {
            return None;
        }
        let at = self.video.order.partition_point(|&i| {
            let pts = self.video.packets[i as usize].pts;
            grid.place(Some(pts), 0, None).0 <= frame
        });
        self.video.video_seek(at)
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
