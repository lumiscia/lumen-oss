//! WebM indexes for VP9 video, optionally with alpha, and optional Opus audio.
//!
//! Supported: one Segment; the first enabled video track, which must be VP9 profile 0; the first
//! enabled audio track, which must be Opus with channel mapping family 0; SimpleBlocks and
//! BlockGroups; laced audio; unknown-size Segments and Clusters as written by live recorders;
//! VP9 alpha in BlockAdditional ID 1; Opus CodecDelay, SeekPreRoll and a final DiscardPadding;
//! any TimestampScale; DisplayWidth, DisplayHeight and the Colour element's matrix, range,
//! transfer and primaries, but not PixelCrop. A video track with ContentEncodings, laced video,
//! video timestamps that go backwards and DiscardPadding before the last audio block are
//! rejected. A well-formed audio track outside the subset is left out and named in
//! [`Movie::unsupported_audio`].
//!
//! [`Reader`] indexes a file element by element, so a host can stream it through a small buffer.
//! Skipped elements such as SeekHead and Cues are passed over by offset without being read.
//!
//! Track timelines start at the first video block. VP9 keyframes must be flagged by the container
//! and by the bitstream. Opus timestamps follow packet durations, since block timestamps are
//! coarser than a sample; a block more than one timestamp unit off the running sum starts a gap
//! or overlap.

use super::{Error, Movie, Result, Track, codec, rescale};
use blocks::finish_video;
use ebml::{Element, head, uint};
use std::ops::Range;
use tracks::{Entries, Info, info};

mod blocks;
mod ebml;
mod tracks;

#[cfg(test)]
mod tests;

const EBML: u32 = 0x1a45_dfa3;
const SEGMENT: u32 = 0x1853_8067;
const SEEK_HEAD: u32 = 0x114d_9b74;
const INFO: u32 = 0x1549_a966;
const TRACKS: u32 = 0x1654_ae6b;
const CLUSTER: u32 = 0x1f43_b675;
const CUES: u32 = 0x1c53_bb6b;
const LEVEL_ONE: [u32; 8] = [
    SEEK_HEAD,
    INFO,
    TRACKS,
    CLUSTER,
    CUES,
    0x1254_c367,
    0x1043_a770,
    0x1941_a469,
];
const TIMESTAMP: u32 = 0xe7;
const SIMPLE_BLOCK: u32 = 0xa3;
const BLOCK_GROUP: u32 = 0xa0;
const NANOS: u64 = 1_000_000_000;
const OPUS_RATE: u32 = 48_000;
/// The most bytes read whole for Info or Tracks.
const HEADER_LIMIT: u64 = 1 << 20;

struct Video {
    number: u64,
    track: Track,
    /// Video ticks per raw timestamp unit.
    step: u64,
}

struct Audio {
    number: u64,
    track: Track,
    /// Codec delay in samples, subtracted from block timestamps.
    delay: i64,
    /// Samples per raw timestamp unit, rounded up.
    tolerance: i64,
    /// Samples trimmed from the end of the last block.
    discard: Option<i64>,
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

struct Cluster {
    end: Option<u64>,
    base: Option<i64>,
}

/// Progress after [`Reader::feed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Call again with at least this many bytes from [`Reader::position`].
    Need(u64),
    Done,
}

/// Indexes a WebM file from consecutive byte ranges.
pub struct Reader {
    segment: Range<u64>,
    pos: u64,
    cluster: Option<Cluster>,
    info: Option<Info>,
    entries: Option<Entries>,
    video: Option<Video>,
    unsupported_audio: Option<&'static str>,
    audio: Option<Audio>,
    laces: Vec<Range<usize>>,
}

/// Indexes a whole file held in memory.
pub fn open(file: &[u8]) -> Result<Movie> {
    let mut reader = Reader::new(file, file.len() as u64)?;
    let start = reader.position() as usize;
    match reader.feed(&file[start..])? {
        Progress::Done => reader.finish(),
        Progress::Need(_) => Err(Error::Truncated),
    }
}

impl Reader {
    /// `prefix` holds the start of the file, through the EBML header and the Segment header.
    pub fn new(prefix: &[u8], file_len: u64) -> Result<Self> {
        let ebml = head(prefix)?;
        if ebml.id != EBML {
            return Err(Error::Invalid("not an EBML file"));
        }
        let ebml_end = ebml
            .total()
            .ok_or(Error::Invalid("unknown-size EBML header"))?;
        let header = Element {
            id: EBML,
            data: usize::try_from(ebml_end)
                .ok()
                .and_then(|end| prefix.get(ebml.len..end))
                .ok_or(Error::Truncated)?,
            offset: ebml.len as u64,
        };
        let doc_type = header.child(0x4282)?.map_or(&b"matroska"[..], |e| e.data);
        if doc_type != b"webm" && doc_type != b"matroska" {
            return Err(Error::Unsupported("EBML documents other than WebM"));
        }
        if header.uint(0x42f7, 1)? != 1 || header.uint(0x4285, 1)? > 4 {
            return Err(Error::Unsupported("EBML read version"));
        }
        if header.uint(0x42f2, 4)? > 4 || header.uint(0x42f3, 8)? > 8 {
            return Err(Error::Unsupported("EBML ID or size length"));
        }
        let segment = head(&prefix[ebml_end as usize..])?;
        if segment.id != SEGMENT {
            return Err(Error::Missing("Segment"));
        }
        let start = ebml_end + segment.len as u64;
        let end = match segment.size {
            Some(size) => start
                .checked_add(size)
                .ok_or(Error::Invalid("Segment size"))?,
            None => file_len,
        };
        if end > file_len || start > end {
            return Err(Error::Truncated);
        }
        Ok(Self {
            segment: start..end,
            pos: start,
            cluster: None,
            info: None,
            entries: None,
            video: None,
            unsupported_audio: None,
            audio: None,
            laces: Vec::new(),
        })
    }

    /// The file offset where the next [`Reader::feed`] input must start.
    pub fn position(&self) -> u64 {
        self.pos
    }

    /// Consumes whole elements from `data`, which starts at [`Reader::position`]. Elements the
    /// index does not need are skipped by offset, so the next position may lie past `data`.
    pub fn feed(&mut self, data: &[u8]) -> Result<Progress> {
        let base = self.pos;
        loop {
            if let Some(cluster) = &self.cluster
                && cluster.end.is_some_and(|end| end <= self.pos)
            {
                self.cluster = None;
            }
            let remaining = self.segment.end - self.pos;
            if remaining == 0 {
                return Ok(Progress::Done);
            }
            let rest = usize::try_from(self.pos - base)
                .ok()
                .and_then(|at| data.get(at..))
                .unwrap_or_default();
            let head = match head(rest) {
                Err(Error::Truncated) => return Ok(Progress::Need(remaining.min(12))),
                other => other?,
            };
            if self.cluster.is_some() && LEVEL_ONE.contains(&head.id) {
                if self.cluster.as_ref().is_some_and(|c| c.end.is_some()) {
                    return Err(Error::Invalid("level 1 element inside a Cluster"));
                }
                self.cluster = None;
            }
            let limit = self
                .cluster
                .as_ref()
                .and_then(|c| c.end)
                .unwrap_or(self.segment.end);
            if head.id == CLUSTER && self.cluster.is_none() {
                self.start()?;
                let end = head.total().map(|t| self.pos + t);
                if end.is_some_and(|end| end > limit) {
                    return Err(Error::Invalid("Cluster crosses the Segment end"));
                }
                self.cluster = Some(Cluster { end, base: None });
                self.pos += head.len as u64;
                continue;
            }
            if matches!(head.id, EBML | SEGMENT) {
                return Err(Error::Unsupported("several Segments"));
            }
            let total = head.total().ok_or(Error::Unsupported(
                "unknown-size elements other than Segment and Cluster",
            ))?;
            let end = self.pos.checked_add(total).filter(|&end| end <= limit);
            let end = end.ok_or(Error::Invalid("element crosses its parent"))?;
            let whole = match (self.cluster.is_some(), head.id) {
                (false, INFO | TRACKS) => {
                    if total > HEADER_LIMIT {
                        return Err(Error::Unsupported("Info or Tracks over 1 MiB"));
                    }
                    true
                }
                (true, TIMESTAMP | SIMPLE_BLOCK | BLOCK_GROUP) => true,
                _ => false,
            };
            if whole {
                let Some(bytes) = usize::try_from(total).ok().and_then(|t| rest.get(..t)) else {
                    return Ok(Progress::Need(total));
                };
                let element = Element {
                    id: head.id,
                    data: &bytes[head.len..],
                    offset: self.pos + head.len as u64,
                };
                self.element(element)?;
            }
            self.pos = end;
        }
    }

    fn element(&mut self, element: Element) -> Result<()> {
        match element.id {
            INFO => self.info = Some(info(element)?),
            TRACKS => self.entries = Some(Entries::parse(element)?),
            TIMESTAMP => {
                let base = i64::try_from(uint(element.data)?)
                    .map_err(|_| Error::Invalid("Cluster timestamp"))?;
                if let Some(cluster) = &mut self.cluster {
                    cluster.base = Some(base);
                }
            }
            _ => self.block(element)?,
        }
        Ok(())
    }

    /// Builds the tracks at the first Cluster, once Info and Tracks are known.
    fn start(&mut self) -> Result<()> {
        if self.video.is_some() {
            return Ok(());
        }
        let info = self
            .info
            .as_ref()
            .ok_or(Error::Missing("Info before the first Cluster"))?;
        let Entries {
            video,
            audio,
            unsupported_audio,
        } = self
            .entries
            .take()
            .ok_or(Error::Missing("Tracks before the first Cluster"))?;
        let common = gcd(NANOS, info.scale);
        let mut track = video.track;
        track.timescale = (NANOS / common) as u32;
        if video.default_ns > 0 {
            track.default_ns = Some(video.default_ns);
            let ticks = rescale(video.default_ns as i64, track.timescale.into(), NANOS)?;
            track.frame_duration = u32::try_from(ticks).ok().filter(|&d| d > 0);
        }
        let fps = match video.default_ns {
            0 => 30.0,
            ns => NANOS as f64 / ns as f64,
        };
        track.codec_string = codec::vp9_codec(&video.private, track.width, track.height, fps)?;
        self.video = Some(Video {
            number: video.number,
            track,
            step: info.scale / common,
        });
        self.unsupported_audio = unsupported_audio;
        if let Some(audio) = audio {
            let delay = match audio.delay_ns {
                Some(ns) => rescale(ns as i64, OPUS_RATE.into(), NANOS)?,
                None => audio.pre_skip.into(),
            };
            let mut track = audio.track;
            track.preroll = rescale(audio.preroll_ns.min(NANOS) as i64, OPUS_RATE.into(), NANOS)?;
            self.audio = Some(Audio {
                number: audio.number,
                track,
                delay,
                tolerance: rescale(info.scale as i64, OPUS_RATE.into(), NANOS)? + 1,
                discard: None,
            });
        }
        Ok(())
    }

    /// Builds the index after [`Progress::Done`].
    pub fn finish(mut self) -> Result<Movie> {
        let video = self.video.take().ok_or(Error::Missing("Cluster"))?;
        let info_end = self
            .info
            .as_ref()
            .and_then(|info| info.duration)
            .map(|d| (d * video.step as f64).round() as i64);
        let mut track = video.track;
        let origin = track
            .packets
            .first()
            .ok_or(Error::Missing("video blocks"))?
            .pts;
        finish_video(&mut track, origin, info_end)?;
        let audio = match self.audio.take() {
            None => None,
            Some(audio) => {
                let mut audio_track = audio.track;
                let shift = rescale(origin, OPUS_RATE.into(), track.timescale.into())?;
                for p in &mut audio_track.packets {
                    p.pts = p.pts.saturating_sub(shift);
                }
                let last = audio_track
                    .packets
                    .last()
                    .ok_or(Error::Missing("audio blocks"))?;
                audio_track.duration = last
                    .pts
                    .saturating_add(last.duration.into())
                    .saturating_sub(audio.discard.unwrap_or(0));
                Some(audio_track)
            }
        };
        let mut movie = Movie::new(track, audio)?;
        movie.unsupported_audio = self.unsupported_audio;
        Ok(movie)
    }
}
