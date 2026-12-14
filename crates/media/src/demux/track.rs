use super::{Error, MAX_PACKETS, Result};
use crate::{Rounding, TimeBase, rescale};
use std::ops::Range;

/// The longest display side a pixel aspect ratio may stretch a picture to.
const MAX_DISPLAY_SIDE: u32 = 65_535;

/// `f64` values per packet written by [`Track::write_batch`].
pub const BATCH_STRIDE: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Avc,
    Aac,
    Vp9,
    Opus,
}

impl Codec {
    pub fn is_video(self) -> bool {
        matches!(self, Self::Avc | Self::Vp9)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub bytes: Range<u64>,
    /// The VP9 alpha plane, a second VP9 stream carried as WebM BlockAdditional ID 1.
    pub alpha: Option<Range<u64>>,
    /// Presentation time in track ticks.
    pub pts: i64,
    /// Ticks until the next presented packet. Video durations are nominal.
    pub duration: u32,
    /// Decoding can start here without earlier packets.
    pub key: bool,
}

/// A container's colour tags, as ISO/IEC 23091-2 code points. A tag is `None` when the container
/// leaves it out or marks it unspecified, so the decoder's reading of the bitstream applies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColorTags {
    pub primaries: Option<u8>,
    pub transfer: Option<u8>,
    pub matrix: Option<u8>,
    pub full_range: Option<bool>,
}

impl ColorTags {
    pub(super) fn new(
        primaries: u64,
        transfer: u64,
        matrix: u64,
        full_range: Option<bool>,
    ) -> Self {
        // 2 is unspecified for every tag; 0 is reserved for primaries and transfer.
        let code = |value: u64, reserved: bool| {
            u8::try_from(value)
                .ok()
                .filter(|&v| v != 2 && !(reserved && v == 0))
        };
        Self {
            primaries: code(primaries, true),
            transfer: code(transfer, true),
            matrix: code(matrix, false),
            full_range,
        }
    }
}

/// Packets `first..=target`, in decode order, produce the sample presented at a seek time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seek {
    pub first: usize,
    pub target: usize,
}

#[derive(Clone, Debug)]
pub struct Track {
    pub codec: Codec,
    /// The WebCodecs codec string, such as `avc1.64001f`, `mp4a.40.2`, `vp09.00.21.08` or `opus`.
    pub codec_string: String,
    /// The WebCodecs `description`: `avcC`, an AudioSpecificConfig or `OpusHead`. Empty for VP9.
    pub config: Vec<u8>,
    pub timescale: u32,
    /// First playable tick after any empty edit. Earlier packets only prime the decoder.
    pub start: i64,
    /// The end of presentation in ticks.
    pub duration: i64,
    /// Decode order.
    pub packets: Vec<Packet>,
    /// Coded video size, before rotation. Zero for audio.
    pub width: u32,
    pub height: u32,
    /// The size pictures show at before rotation, after the container's pixel aspect ratio. One
    /// side grows to reach that ratio, so square pixels leave the coded size. Zero for audio.
    pub display_width: u32,
    pub display_height: u32,
    /// Colour tags from the container. Empty for audio.
    pub color: ColorTags,
    /// Clockwise display rotation in degrees: 0, 90, 180 or 270.
    pub rotation: u32,
    /// Packets may carry a VP9 alpha stream.
    pub alpha: bool,
    /// The nominal frame duration in ticks: WebM DefaultDuration, or the shortest MP4 sample.
    pub frame_duration: Option<u32>,
    /// WebM stores a nanosecond cadence even when timestamps use millisecond ticks.
    pub(super) default_ns: Option<u64>,
    /// Zero for video.
    pub channels: u32,
    pub sample_rate: u32,
    /// Audio decoded before a seek target to settle the decoder, in ticks.
    pub preroll: i64,
    /// Presented video packets sorted by timestamp, then decode order.
    pub(super) order: Vec<u32>,
    /// Sync packets in decode order.
    sync: Vec<u32>,
}

impl Track {
    /// Sets the coded size and the display size for a display aspect ratio of `aspect_width` to
    /// `aspect_height`. A zero or out-of-range ratio leaves square pixels.
    pub(super) fn set_size(
        &mut self,
        width: u32,
        height: u32,
        aspect_width: u64,
        aspect_height: u64,
    ) {
        (self.width, self.height) = (width, height);
        (self.display_width, self.display_height) = (width, height);
        if aspect_width == 0 || aspect_height == 0 {
            return;
        }
        let (w, h) = (u128::from(width), u128::from(height));
        let (aw, ah) = (u128::from(aspect_width), u128::from(aspect_height));
        let divide = |n: u128, d: u128| u32::try_from((2 * n + d) / (2 * d)).ok();
        let display = match (aw * h).cmp(&(ah * w)) {
            std::cmp::Ordering::Greater => divide(h * aw, ah).map(|dw| (dw, height)),
            std::cmp::Ordering::Less => divide(w * ah, aw).map(|dh| (width, dh)),
            std::cmp::Ordering::Equal => None,
        };
        if let Some(size) =
            display.filter(|&(dw, dh)| dw <= MAX_DISPLAY_SIDE && dh <= MAX_DISPLAY_SIDE)
        {
            (self.display_width, self.display_height) = size;
        }
    }

    pub(super) fn new(codec: Codec, timescale: u32) -> Self {
        Self {
            codec,
            codec_string: String::new(),
            config: Vec::new(),
            timescale,
            start: 0,
            duration: 0,
            packets: Vec::new(),
            width: 0,
            height: 0,
            display_width: 0,
            display_height: 0,
            color: ColorTags::default(),
            rotation: 0,
            alpha: false,
            frame_duration: None,
            default_ns: None,
            channels: 0,
            sample_rate: 0,
            preroll: 0,
            order: Vec::new(),
            sync: Vec::new(),
        }
    }

    pub(super) fn push(&mut self, packet: Packet) -> Result<()> {
        if self.packets.len() >= MAX_PACKETS {
            return Err(Error::Unsupported("more than 1,048,576 packets in a track"));
        }
        self.packets.push(packet);
        Ok(())
    }

    /// Checks the decode entry point and builds the presentation order.
    pub(super) fn finish(mut self) -> Result<Self> {
        if self.timescale == 0 || self.duration <= 0 {
            return Err(Error::Invalid("track has no duration"));
        }
        let first = self
            .packets
            .first()
            .ok_or(Error::Invalid("track has no packets"))?;
        if !first.key {
            return Err(Error::Invalid("track does not start with a sync packet"));
        }
        if self.codec.is_video() {
            // A cut can start at an open GOP whose leading pictures need an earlier sync
            // packet. Retain them in decode order, but never select them for display.
            let mut earliest_sync = first.pts;
            let mut order = Vec::with_capacity(self.packets.len());
            for (i, packet) in self.packets.iter().enumerate() {
                if packet.key {
                    self.sync.push(i as u32);
                    earliest_sync = earliest_sync.min(packet.pts);
                }
                if (earliest_sync.max(self.start)..self.duration).contains(&packet.pts) {
                    order.push(i as u32);
                }
            }
            order.sort_by_key(|&i| self.packets[i as usize].pts);
            self.order = order;
            if self.order.is_empty() {
                return Err(Error::Invalid("no video packet inside the presentation"));
            }
        } else {
            if self.packets.windows(2).any(|w| w[1].pts < w[0].pts) {
                return Err(Error::Unsupported("audio timestamps out of order"));
            }
            if !self.packets.iter().any(|p| {
                p.pts < self.duration && p.pts.saturating_add(i64::from(p.duration)) > self.start
            }) {
                return Err(Error::Invalid("no audio packet inside the presentation"));
            }
        }
        Ok(self)
    }

    /// Packets to decode for the sample presented at `time` ticks, or `None` outside the
    /// presentation. The earliest picture also covers any lead-in before it. Of pictures sharing
    /// a timestamp, the first decoded one is the target. Video decoding starts at the latest
    /// sync packet that is not presented after the target. Audio starts [`Track::preroll`] early.
    pub fn seek(&self, time: i64) -> Option<Seek> {
        if !(0..self.duration).contains(&time) {
            return None;
        }
        let packets = &self.packets;
        if !self.codec.is_video() {
            if time < self.start {
                return None;
            }
            let target = packets.partition_point(|p| p.pts <= time).checked_sub(1)?;
            let limit = packets[target].pts.saturating_sub(self.preroll);
            let first = packets
                .partition_point(|p| p.pts <= limit)
                .saturating_sub(1);
            return Some(Seek { first, target });
        }
        let at = self
            .order
            .partition_point(|&i| packets[i as usize].pts <= time);
        self.video_seek(at)
    }

    /// Both timestamp and frame seeks choose the first decoded picture at a repeated PTS.
    pub(super) fn video_seek(&self, at: usize) -> Option<Seek> {
        let i = *self.order.get(at.saturating_sub(1))? as usize;
        let pts = self.packets[i].pts;
        let first_at_pts =
            self.order[..at].partition_point(|&i| self.packets[i as usize].pts < pts);
        let target = self.order[first_at_pts] as usize;
        let end = self.sync.partition_point(|&key| key as usize <= target);
        let first = self.sync[..end]
            .iter()
            .rev()
            .map(|&key| key as usize)
            .find(|&key| self.packets[key].pts <= pts)?;
        Some(Seek { first, target })
    }

    /// An earlier decoder entry point when a browser refuses an AVC recovery point.
    pub fn previous_sync(&self, before: u32) -> Option<u32> {
        let end = self.sync.partition_point(|&key| key < before);
        end.checked_sub(1).map(|i| self.sync[i])
    }

    /// Presented video packet indices in display order. Empty for audio, which presents in
    /// decode order.
    pub fn presentation(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.order.iter().map(|&i| i as usize)
    }

    /// Ticks to microseconds, rounded half away from zero.
    pub fn micros(&self, ticks: i64) -> i64 {
        const MICROS: TimeBase = TimeBase::new(1, 1_000_000).unwrap();
        TimeBase::new(1, self.timescale)
            .map_or(0, |tick| rescale(ticks, tick, MICROS, Rounding::Nearest))
    }

    /// Appends [`BATCH_STRIDE`] values per packet in `range`: byte start, byte end, pts and
    /// duration in microseconds, 1 for a sync packet, alpha start and alpha end (both 0 without
    /// alpha). Offsets and times are exact below 2^53.
    pub fn write_batch(&self, range: Range<usize>, out: &mut Vec<f64>) {
        let end = range.end.min(self.packets.len());
        let packets = self.packets.get(range.start..end).unwrap_or_default();
        out.reserve(packets.len() * BATCH_STRIDE);
        for p in packets {
            let alpha = p.alpha.clone().unwrap_or(0..0);
            out.extend([
                p.bytes.start as f64,
                p.bytes.end as f64,
                self.micros(p.pts) as f64,
                self.micros(p.duration.into()) as f64,
                f64::from(u8::from(p.key)),
                alpha.start as f64,
                alpha.end as f64,
            ]);
        }
    }
}
