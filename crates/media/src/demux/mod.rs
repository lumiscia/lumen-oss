//! Readers for the preview experiment. Packet bytes stay in the host's backing buffer.
#[cfg(feature = "mp4")]
pub mod mp4;
#[cfg(feature = "webm")]
pub mod webm;

use crate::VideoGrid;
use std::ops::Range;

pub type Result<T> = std::result::Result<T, &'static str>;
const MAX_SAMPLES: usize = 2_000_000;
const INVALID: &str = "invalid or truncated container";

#[derive(Debug)]
pub struct Packet {
    pub bytes: Range<usize>,
    pub alpha: Option<Range<usize>>,
    pub key: bool,
    pub pts: i64,
    pub duration: u32,
}

#[derive(Debug, Default)]
pub struct Track {
    pub codec: String,
    pub config: Vec<u8>,
    pub packets: Vec<Packet>,
    pub scale: u32,
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    pub rate: u32,
    pub duration: i64,
}

impl Track {
    pub fn micros(&self, ticks: i64) -> i64 {
        (ticks as f64 * 1_000_000.0 / f64::from(self.scale)).round() as i64
    }
}

#[derive(Debug)]
pub struct Movie {
    pub video: Track,
    pub audio: Option<Track>,
    pub fps: f64,
    pub frames: u32,
    presentation: Vec<(u32, usize)>,
}

impl Movie {
    fn new(video: Track, audio: Option<Track>, nominal: Option<f64>) -> Result<Self> {
        if video.scale == 0
            || video.width == 0
            || video.height == 0
            || video.duration <= 0
            || !video.packets.first().is_some_and(|p| p.key)
        {
            return Err("missing video timing or first keyframe");
        }
        let mut order: Vec<_> = video
            .packets
            .iter()
            .enumerate()
            .filter(|(_, p)| (0..video.duration).contains(&p.pts))
            .map(|(i, p)| (p.pts, i))
            .collect();
        if order.is_empty() {
            return Err("no presented video samples");
        }
        order.sort_unstable();
        let tick = 1.0 / video.scale as f64;
        let seconds = video.duration as f64 * tick;
        let average = order.len() as f64 / seconds;
        let regular = crate::evenly_spaced(order.iter().map(|e| e.0), Some(video.duration), tick);
        let fps = match nominal {
            Some(rate) if !regular && rate > average && rate < 1.0 / tick => rate,
            Some(rate) if regular && (seconds * rate - order.len() as f64).abs() < 0.5 => rate,
            _ => average,
        };
        let frames = crate::frame_count(
            fps,
            Some(seconds),
            Some(order.len() as u64),
            Some(average),
            None,
        )
        .ok_or(INVALID)?;
        let grid = VideoGrid {
            origin: 0,
            tick,
            fps,
        };
        let mut held = None;
        let mut presentation = Vec::with_capacity(order.len());
        for (time, index) in order {
            let line = grid.place(Some(time), 0, held);
            held = Some(line);
            presentation.push((line.0, index));
        }
        Ok(Self {
            video,
            audio,
            fps,
            frames,
            presentation,
        })
    }

    /// Decode from the preceding sync packet, then match decoder output by presentation timestamp.
    pub fn seek(&self, frame: u32) -> Option<(usize, usize)> {
        if frame >= self.frames {
            return None;
        }
        let at = self
            .presentation
            .partition_point(|&(start, _)| start <= frame);
        let target = self.presentation[at.checked_sub(1)?].1;
        let key = self.video.packets[..=target].iter().rposition(|p| p.key)?;
        Some((key, target))
    }
}

fn bytes<const N: usize>(data: &[u8], offset: usize) -> Result<[u8; N]> {
    data.get(offset..)
        .and_then(|s| s.get(..N))
        .ok_or(INVALID)?
        .try_into()
        .map_err(|_| INVALID)
}
