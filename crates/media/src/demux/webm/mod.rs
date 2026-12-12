//! WebM indexes for VP9 video, optionally with alpha, and optional Opus audio.
//!
//! Supported: one Segment; the first enabled video track, which must be VP9 profile 0; the first
//! enabled audio track, which must be Opus with channel mapping family 0; SimpleBlocks and
//! BlockGroups; laced audio; unknown-size Segments and Clusters as written by live recorders;
//! VP9 alpha in BlockAdditional ID 1; Opus CodecDelay, SeekPreRoll and a final DiscardPadding;
//! any TimestampScale; DisplayWidth, DisplayHeight and the Colour element's matrix, range,
//! transfer and primaries, but not PixelCrop. Tracks with ContentEncodings, laced video, video
//! timestamps that go backwards and DiscardPadding before the last audio block are rejected.
//!
//! [`Reader`] indexes a file element by element, so a host can stream it through a small buffer.
//! Skipped elements such as Cues are passed over by offset without being read. [`Cued`] seeks
//! video from the Cues and one cue window without a full index.
//!
//! Track timelines start at the first video block. VP9 keyframes must be flagged by the container
//! and by the bitstream. Opus timestamps follow packet durations, since block timestamps are
//! coarser than a sample; a block more than one timestamp unit off the running sum starts a gap
//! or overlap.

mod cues;
pub use cues::Cued;

use super::{Codec, ColorTags, Error, Movie, Packet, Result, Track, codec, rescale};
use std::ops::Range;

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
/// The most bytes read whole for SeekHead, Info or Tracks.
const HEADER_LIMIT: u64 = 1 << 20;

/// Returns the value, the encoded length, and whether every value bit is set.
fn vint(data: &[u8]) -> Result<(u64, usize, bool)> {
    let first = *data.first().ok_or(Error::Truncated)?;
    if first == 0 {
        return Err(Error::Invalid("EBML variable integer longer than 8 bytes"));
    }
    let len = first.leading_zeros() as usize + 1;
    let bytes = data.get(..len).ok_or(Error::Truncated)?;
    let value = bytes.iter().fold(0, |n, &b| n << 8 | u64::from(b)) & (u64::MAX >> (64 - 7 * len));
    Ok((value, len, value == u64::MAX >> (64 - 7 * len)))
}

fn uint(data: &[u8]) -> Result<u64> {
    if data.len() > 8 {
        return Err(Error::Invalid("EBML integer longer than 8 bytes"));
    }
    Ok(data.iter().fold(0, |n, &b| n << 8 | u64::from(b)))
}

fn int(data: &[u8]) -> Result<i64> {
    let value = uint(data)?;
    let bits = 8 * data.len() as u32;
    Ok(if bits == 0 || bits == 64 {
        value as i64
    } else {
        ((value << (64 - bits)) as i64) >> (64 - bits)
    })
}

#[derive(Clone, Copy, Debug)]
struct Head {
    id: u32,
    len: usize,
    /// `None` for an unknown size.
    size: Option<u64>,
}

impl Head {
    fn total(self) -> Option<u64> {
        self.size.map(|s| s.saturating_add(self.len as u64))
    }
}

fn head(data: &[u8]) -> Result<Head> {
    let first = *data.first().ok_or(Error::Truncated)?;
    let id_len = first.leading_zeros() as usize + 1;
    if id_len > 4 {
        return Err(Error::Invalid("EBML ID longer than 4 bytes"));
    }
    let id = data
        .get(..id_len)
        .ok_or(Error::Truncated)?
        .iter()
        .fold(0, |n, &b| n << 8 | u32::from(b));
    let (size, size_len, unknown) = vint(&data[id_len..])?;
    Ok(Head {
        id,
        len: id_len + size_len,
        size: (!unknown).then_some(size),
    })
}

#[derive(Clone, Copy)]
struct Element<'a> {
    id: u32,
    data: &'a [u8],
    /// File offset of `data`.
    offset: u64,
}

impl<'a> Element<'a> {
    fn children(self) -> impl Iterator<Item = Result<Element<'a>>> {
        let (mut rest, mut offset) = (self.data, self.offset);
        std::iter::from_fn(move || {
            if rest.is_empty() {
                return None;
            }
            let item = head(rest).and_then(|h| {
                let size = h.size.ok_or(Error::Unsupported(
                    "unknown-size element inside a block or header",
                ))?;
                let end = usize::try_from(size)
                    .ok()
                    .and_then(|s| s.checked_add(h.len))
                    .filter(|&end| end <= rest.len())
                    .ok_or(Error::Truncated)?;
                let child = Element {
                    id: h.id,
                    data: &rest[h.len..end],
                    offset: offset + h.len as u64,
                };
                rest = &rest[end..];
                offset += end as u64;
                Ok(child)
            });
            if item.is_err() {
                rest = &[];
            }
            Some(item)
        })
    }

    fn child(self, id: u32) -> Result<Option<Element<'a>>> {
        for child in self.children() {
            let child = child?;
            if child.id == id {
                return Ok(Some(child));
            }
        }
        Ok(None)
    }

    fn get(self, id: u32, name: &'static str) -> Result<Element<'a>> {
        self.child(id)?.ok_or(Error::Missing(name))
    }

    fn uint(self, id: u32, default: u64) -> Result<u64> {
        self.child(id)?.map_or(Ok(default), |e| uint(e.data))
    }

    fn range(self) -> Range<u64> {
        self.offset..self.offset + self.data.len() as u64
    }
}

struct Info {
    /// Nanoseconds per raw timestamp unit.
    scale: u64,
    duration: Option<f64>,
}

fn info(element: Element) -> Result<Info> {
    let scale = element.uint(0x2a_d7b1, 1_000_000)?;
    if scale == 0 {
        return Err(Error::Invalid("zero TimestampScale"));
    }
    let duration = match element.child(0x4489)?.map(|e| e.data) {
        None => None,
        Some(&[a, b, c, d]) => Some(f64::from(f32::from_be_bytes([a, b, c, d]))),
        Some(&[a, b, c, d, e, f, g, h]) => Some(f64::from_be_bytes([a, b, c, d, e, f, g, h])),
        Some(_) => return Err(Error::Invalid("Duration size")),
    };
    Ok(Info {
        scale,
        duration: duration.filter(|d| d.is_finite() && *d > 0.0),
    })
}

struct VideoEntry {
    number: u64,
    track: Track,
    private: Vec<u8>,
    default_ns: u64,
}

struct AudioEntry {
    number: u64,
    track: Track,
    delay_ns: Option<u64>,
    pre_skip: u32,
    preroll_ns: u64,
}

fn tracks(element: Element) -> Result<(VideoEntry, Option<AudioEntry>)> {
    let (mut video, mut audio) = (None, None);
    for entry in element.children() {
        let entry = entry?;
        if entry.id != 0xae || entry.uint(0xb9, 1)? == 0 {
            continue;
        }
        let kind = entry.uint(0x83, 0)?;
        let wanted = match kind {
            1 => video.is_none(),
            2 => audio.is_none(),
            _ => false,
        };
        if !wanted {
            continue;
        }
        let number = entry.uint(0xd7, 0)?;
        if number == 0 {
            return Err(Error::Invalid("zero TrackNumber"));
        }
        if entry.child(0x6d80)?.is_some() {
            return Err(Error::Unsupported("compressed or encrypted WebM tracks"));
        }
        let codec_id = entry.get(0x86, "CodecID")?.data;
        let private = entry.child(0x63a2)?.map_or(&[][..], |e| e.data);
        if kind == 1 {
            if codec_id != b"V_VP9" {
                return Err(Error::Unsupported("WebM video other than VP9"));
            }
            let settings = entry.get(0xe0, "Video")?;
            let mut track = Track::new(Codec::Vp9, 0);
            let size = |id, name| {
                settings
                    .get(id, name)
                    .and_then(|e| uint(e.data))
                    .and_then(|v| u32::try_from(v).map_err(|_| Error::Invalid("video size")))
            };
            let width = size(0xb0, "PixelWidth")?;
            let height = size(0xba, "PixelHeight")?;
            if width == 0 || height == 0 {
                return Err(Error::Invalid("zero video size"));
            }
            // Every DisplayUnit but 4 (unknown) makes DisplayWidth to DisplayHeight the aspect.
            let (aspect_width, aspect_height) = match settings.uint(0x54b2, 0)? {
                0..=3 => (
                    settings.uint(0x54b0, width.into())?,
                    settings.uint(0x54ba, height.into())?,
                ),
                _ => (0, 0),
            };
            track.set_size(width, height, aspect_width, aspect_height);
            if let Some(colour) = settings.child(0x55b0)? {
                let full_range = match colour.uint(0x55b9, 0)? {
                    1 => Some(false),
                    2 => Some(true),
                    _ => None,
                };
                track.color = ColorTags::new(
                    colour.uint(0x55bb, 2)?,
                    colour.uint(0x55ba, 2)?,
                    colour.uint(0x55b1, 2)?,
                    full_range,
                );
            }
            track.alpha = settings.uint(0x53c0, 0)? == 1;
            video = Some(VideoEntry {
                number,
                track,
                private: private.to_vec(),
                default_ns: entry.uint(0x23_e383, 0)?,
            });
        } else {
            if codec_id != b"A_OPUS" {
                return Err(Error::Unsupported("WebM audio other than Opus"));
            }
            let head = codec::opus_head(private)?;
            let mut track = Track::new(Codec::Opus, OPUS_RATE);
            track.codec_string = "opus".into();
            track.config = private.to_vec();
            track.channels = head.channels;
            track.sample_rate = OPUS_RATE;
            audio = Some(AudioEntry {
                number,
                track,
                delay_ns: entry.child(0x56aa)?.map(|e| uint(e.data)).transpose()?,
                pre_skip: head.pre_skip,
                preroll_ns: entry.uint(0x56bb, 80_000_000)?,
            });
        }
    }
    Ok((video.ok_or(Error::Missing("video track"))?, audio))
}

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
    entries: Option<(VideoEntry, Option<AudioEntry>)>,
    video: Option<Video>,
    audio: Option<Audio>,
    cues: Option<u64>,
    /// Stop before the first Cluster. Used to read headers only.
    headers_only: bool,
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
            audio: None,
            cues: None,
            headers_only: false,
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
                if self.headers_only {
                    return Ok(Progress::Done);
                }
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
                (false, SEEK_HEAD | INFO | TRACKS) => {
                    if total > HEADER_LIMIT {
                        return Err(Error::Unsupported("SeekHead, Info or Tracks over 1 MiB"));
                    }
                    true
                }
                (true, TIMESTAMP | SIMPLE_BLOCK | BLOCK_GROUP) => true,
                (false, CUES) => {
                    self.cues.get_or_insert(self.pos);
                    false
                }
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
            SEEK_HEAD => {
                for seek in element.children() {
                    let seek = seek?;
                    if seek.id != 0x4dbb {
                        continue;
                    }
                    if seek.get(0x53ab, "SeekID")?.data == CUES.to_be_bytes() {
                        let at = seek.uint(0x53ac, u64::MAX)?;
                        let at = self
                            .segment
                            .start
                            .checked_add(at)
                            .filter(|&at| at < self.segment.end);
                        self.cues = Some(at.ok_or(Error::Invalid("Cues position"))?);
                    }
                }
            }
            INFO => self.info = Some(info(element)?),
            TRACKS => self.entries = Some(tracks(element)?),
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
        let (video, audio) = self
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

    fn block(&mut self, element: Element) -> Result<()> {
        let group = element.id == BLOCK_GROUP;
        let block = if group {
            element.get(0xa1, "Block")?
        } else {
            element
        };
        let (number, n, _) = vint(block.data)?;
        let relative = i16::from_be_bytes(super::array(block.data, n)?);
        let flags = *block.data.get(n + 2).ok_or(Error::Truncated)?;
        let base = self
            .cluster
            .as_ref()
            .and_then(|c| c.base)
            .ok_or(Error::Missing("Cluster Timestamp before its blocks"))?;
        let raw = base
            .checked_add(relative.into())
            .ok_or(Error::Invalid("block timestamp"))?;
        let payload = n + 3;
        if let Some(video) = self.video.as_mut().filter(|v| v.number == number) {
            if flags & 6 != 0 {
                return Err(Error::Unsupported("laced WebM video"));
            }
            let frame = block.data.get(payload..).filter(|p| !p.is_empty());
            let frame = codec::vp9_frame(frame.ok_or(Error::Invalid("empty video block"))?)?;
            if frame.profile != 0 {
                return Err(Error::Unsupported("VP9 profiles other than 0"));
            }
            let marked = if group {
                element.child(0xfb)?.is_none()
            } else {
                flags & 0x80 != 0
            };
            let pts = raw
                .checked_mul(video.step as i64)
                .ok_or(Error::Invalid("block timestamp"))?;
            let track = &mut video.track;
            if track.packets.last().is_some_and(|last| last.pts > pts) {
                return Err(Error::Unsupported("VP9 timestamps that go backwards"));
            }
            let duration = if group {
                let ticks = element.uint(0x9b, 0)?.saturating_mul(video.step);
                u32::try_from(ticks).map_err(|_| Error::Invalid("BlockDuration"))?
            } else {
                0
            };
            let alpha = if track.alpha && group {
                alpha(element)?
            } else {
                None
            };
            return track.push(Packet {
                bytes: block.offset + payload as u64..block.range().end,
                alpha,
                pts,
                duration,
                key: marked && frame.key,
            });
        }
        let Some(audio) = self.audio.as_mut().filter(|a| a.number == number) else {
            return Ok(());
        };
        if audio.discard.is_some() {
            return Err(Error::Unsupported(
                "DiscardPadding before the last audio block",
            ));
        }
        laces(block.data, payload, flags, &mut self.laces)?;
        let scale = self.info.as_ref().map_or(1_000_000, |i| i.scale);
        let samples = i128::from(raw) * i128::from(scale) * i128::from(OPUS_RATE);
        let half = samples.signum() * i128::from(NANOS / 2);
        let stamp = i64::try_from((samples + half) / i128::from(NANOS))
            .ok()
            .and_then(|s| s.checked_sub(audio.delay))
            .ok_or(Error::Invalid("block timestamp"))?;
        let track = &mut audio.track;
        let expected = track.packets.last().map(|p| p.pts + i64::from(p.duration));
        let mut pts = match expected {
            Some(next) if stamp.abs_diff(next) <= audio.tolerance as u64 => next,
            _ => stamp,
        };
        for lace in &self.laces {
            let duration = codec::opus_samples(&block.data[lace.clone()])?;
            track.push(Packet {
                bytes: block.offset + lace.start as u64..block.offset + lace.end as u64,
                alpha: None,
                pts,
                duration,
                key: true,
            })?;
            pts = pts.saturating_add(duration.into());
        }
        if group && let Some(padding) = element.child(0x75a2)? {
            let ns = int(padding.data)?;
            if ns < 0 {
                return Err(Error::Unsupported("negative DiscardPadding"));
            }
            audio.discard = Some(rescale(ns, OPUS_RATE.into(), NANOS)?);
        }
        Ok(())
    }

    fn segment_end_ticks(&self) -> Option<i64> {
        let step = self.video.as_ref()?.step;
        self.info
            .as_ref()?
            .duration
            .map(|d| (d * step as f64).round() as i64)
    }

    /// Builds the index after [`Progress::Done`].
    pub fn finish(mut self) -> Result<Movie> {
        let info_end = self.segment_end_ticks();
        let video = self.video.take().ok_or(Error::Missing("Cluster"))?;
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
        Movie::new(track, audio)
    }
}

/// Fills missing durations and moves the timeline to start at `origin`. The final picture lasts
/// its BlockDuration, then DefaultDuration, then until the Segment Duration, then as long as the
/// picture before it.
fn finish_video(track: &mut Track, origin: i64, info_end: Option<i64>) -> Result<()> {
    let count = track.packets.len();
    for i in 0..count {
        let pts = track.packets[i].pts;
        if track.packets[i].duration == 0 {
            let next = match track.packets.get(i + 1) {
                Some(next) => Some(next.pts.saturating_sub(pts)),
                None => track
                    .frame_duration
                    .map(i64::from)
                    .or(info_end.map(|end| end - pts).filter(|&d| d > 0))
                    .or(i.checked_sub(1).map(|j| track.packets[j].duration.into())),
            };
            let duration = next.ok_or(Error::Invalid("unknown duration for the only picture"))?;
            track.packets[i].duration =
                u32::try_from(duration).map_err(|_| Error::Invalid("picture duration"))?;
        }
        track.packets[i].pts = pts.saturating_sub(origin);
    }
    let last = track.packets.last().ok_or(Error::Missing("video blocks"))?;
    track.duration = last.pts.saturating_add(last.duration.into());
    Ok(())
}

/// The alpha stream of a BlockGroup, when it has one.
fn alpha(group: Element) -> Result<Option<Range<u64>>> {
    let Some(additions) = group.child(0x75a1)? else {
        return Ok(None);
    };
    for more in additions.children() {
        let more = more?;
        if more.id == 0xa6 && more.uint(0xee, 1)? == 1 {
            let data = more.get(0xa5, "BlockAdditional")?;
            return Ok((!data.data.is_empty()).then(|| data.range()));
        }
    }
    Ok(None)
}

/// Splits a block payload into its laced frames, RFC 9559 §10.3.
fn laces(block: &[u8], payload: usize, flags: u8, out: &mut Vec<Range<usize>>) -> Result<()> {
    out.clear();
    let lacing = (flags >> 1) & 3;
    if lacing == 0 {
        if payload >= block.len() {
            return Err(Error::Invalid("empty block"));
        }
        out.push(payload..block.len());
        return Ok(());
    }
    let count = usize::from(*block.get(payload).ok_or(Error::Truncated)?) + 1;
    let mut at = payload + 1;
    let mut sizes = Vec::with_capacity(count);
    match lacing {
        1 => {
            for _ in 1..count {
                let mut size = 0usize;
                loop {
                    let byte = *block.get(at).ok_or(Error::Truncated)?;
                    at += 1;
                    size += usize::from(byte);
                    if byte != 255 {
                        break;
                    }
                }
                sizes.push(size);
            }
        }
        3 => {
            let mut size = 0i64;
            for i in 1..count {
                let (value, len, _) = vint(block.get(at..).ok_or(Error::Truncated)?)?;
                at += len;
                size = if i == 1 {
                    value as i64
                } else {
                    size + value as i64 - ((1 << (7 * len - 1)) - 1)
                };
                sizes.push(usize::try_from(size).map_err(|_| Error::Invalid("EBML lace size"))?);
            }
        }
        _ => {}
    }
    let body = block.len().checked_sub(at).ok_or(Error::Truncated)?;
    if lacing == 2 {
        if body % count != 0 {
            return Err(Error::Invalid("fixed lace sizes"));
        }
        sizes.resize(count - 1, body / count);
    }
    let known: usize = sizes
        .iter()
        .try_fold(0usize, |sum, &s| sum.checked_add(s))
        .ok_or(Error::Invalid("lace sizes"))?;
    sizes.push(
        body.checked_sub(known)
            .ok_or(Error::Invalid("lace sizes exceed the block"))?,
    );
    for size in sizes {
        if size == 0 {
            return Err(Error::Invalid("empty lace"));
        }
        out.push(at..at + size);
        at += size;
    }
    Ok(())
}
