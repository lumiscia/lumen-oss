//! Finite WebM files, VP9 (including BlockAdditional alpha) and unlaced Opus.
mod seek;
pub use seek::Seek;

use super::{INVALID, MAX_SAMPLES, Movie, Packet, Result, Track, bytes};
use std::ops::Range;

fn vint(d: &[u8], id: bool) -> Result<(u64, usize)> {
    let first = *d.first().ok_or(INVALID)?;
    let n = first.leading_zeros() as usize + 1;
    if n > 8 || (id && n > 4) {
        return Err(INVALID);
    }
    let mut v = uint(d.get(..n).ok_or(INVALID)?)?;
    if !id {
        v &= (1u64 << (7 * n)) - 1;
    }
    Ok((v, n))
}

fn uint(d: &[u8]) -> Result<u64> {
    if d.len() > 8 {
        return Err(INVALID);
    }
    Ok(d.iter().fold(0, |n, &v| n << 8 | u64::from(v)))
}

#[derive(Clone, Copy)]
struct Element<'a> {
    id: u64,
    data: &'a [u8],
    offset: usize,
}

// A range reader needs the declared extent before the element payload is available.
fn header(data: &[u8]) -> Result<(u64, usize, usize)> {
    let (id, a) = vint(data, true)?;
    let (len, b) = vint(&data[a..], false)?;
    if len == (1u64 << (7 * b)) - 1 {
        return Err("unbounded EBML element");
    }
    Ok((id, a + b, usize::try_from(len).map_err(|_| INVALID)?))
}

impl Element<'_> {
    fn children(mut self) -> impl Iterator<Item = Result<Self>> {
        std::iter::from_fn(move || {
            if self.data.is_empty() {
                return None;
            }
            let next = (|| {
                let (id, start, size) = header(self.data)?;
                let data = self.data[start..]
                    .get(..size)
                    .ok_or("truncated or unbounded EBML element")?;
                let item = Element {
                    id,
                    data,
                    offset: self.offset + start,
                };
                self.data = &self.data[start + size..];
                self.offset += start + size;
                Ok(item)
            })();
            if next.is_err() {
                self.data = &[]
            }
            Some(next)
        })
    }

    fn child(self, id: u64) -> Result<Option<Self>> {
        for item in self.children() {
            let e = item?;
            if e.id == id {
                return Ok(Some(e));
            }
        }
        Ok(None)
    }

    fn get(self, id: u64) -> Result<Self> {
        self.child(id)?.ok_or(INVALID)
    }

    fn number(self, id: u64, default: u64) -> Result<u64> {
        self.child(id)?
            .map(|e| uint(e.data))
            .transpose()
            .map(|v| v.unwrap_or(default))
    }
}

struct Stream {
    id: u64,
    track: Track,
    delay: i64,
    default_ns: u64,
    discard_ns: u64,
}

fn tracks(segment: Element) -> Result<(Stream, Option<Stream>)> {
    let mut video = None;
    let mut audio = None;
    for e in segment.get(0x1654ae6b)?.children() {
        let e = e?;
        if e.id != 0xae {
            continue;
        }
        let mut stream = Stream {
            id: uint(e.get(0xd7)?.data)?,
            track: Track::default(),
            delay: 0,
            discard_ns: 0,
            default_ns: e.number(0x23e383, 0)?,
        };
        let t = &mut stream.track;
        match e.get(0x86)?.data {
            b"V_VP9" if video.is_none() => {
                let info = e.get(0xe0)?;
                t.width = uint(info.get(0xb0)?.data)?
                    .try_into()
                    .map_err(|_| INVALID)?;
                t.height = uint(info.get(0xba)?.data)?
                    .try_into()
                    .map_err(|_| INVALID)?;
                // The fixtures use 8-bit profile 0 at up to 1080p30.
                t.codec = "vp09.00.40.08".into();
                t.scale = 1000;
                video = Some(stream);
            }
            b"A_OPUS" if audio.is_none() => {
                t.config = e.get(0x63a2)?.data.to_vec();
                if !t.config.starts_with(b"OpusHead") || t.config.len() < 19 {
                    return Err(INVALID);
                }
                t.channels = u32::from(t.config[9]);
                if !(1..=2).contains(&t.channels) || t.config[18] != 0 {
                    return Err("expected mono or stereo Opus");
                }
                t.codec = "opus".into();
                t.rate = 48000;
                t.scale = 48000;
                stream.delay = to_ticks(e.number(0x56aa, 0)?.into(), t.scale)?;
                audio = Some(stream);
            }
            _ => {}
        }
    }
    Ok((video.ok_or("missing VP9 track")?, audio))
}

fn to_ticks(ns: i128, scale: u32) -> Result<i64> {
    let scaled = ns.checked_mul(i128::from(scale)).ok_or(INVALID)?;
    i64::try_from((scaled + scaled.signum() * 500_000_000) / 1_000_000_000).map_err(|_| INVALID)
}

fn alpha(group: Element) -> Result<Option<Range<usize>>> {
    if let Some(entries) = group.child(0x75a1)? {
        for entry in entries.children() {
            let e = entry?;
            if e.id == 0xa6 && e.number(0xee, 1)? == 1 {
                let data = e.get(0xa5)?;
                return Ok(Some(data.offset..data.offset + data.data.len()));
            }
        }
    }
    Ok(None)
}

// RFC 6716 §3.1. Millisecond block times cannot recover the exact number of samples.
fn opus_samples(packet: &[u8]) -> Result<u32> {
    let toc = *packet.first().ok_or(INVALID)?;
    let config = toc >> 3;
    let samples = match config {
        0..=11 => [480, 960, 1920, 2880][usize::from(config & 3)],
        12..=15 => 480 << (config & 1),
        _ => 120 << (config & 3),
    };
    let frames = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => u32::from(packet.get(1).ok_or(INVALID)? & 63),
    };
    let total = frames * samples;
    if !(1..=5760).contains(&total) {
        return Err("invalid Opus packet duration");
    }
    Ok(total)
}

fn read_cluster(
    cluster: Element,
    unit: u64,
    video: &mut Stream,
    mut audio: Option<&mut Stream>,
) -> Result<()> {
    let base = i128::from(uint(cluster.get(0xe7)?.data)?);
    for item in cluster.children() {
        let item = item?;
        let block = match item.id {
            0xa3 => item,
            0xa0 => item.get(0xa1)?,
            _ => continue,
        };
        let (id, n) = vint(block.data, false)?;
        let is_video = id == video.id;
        let stream = if is_video {
            &mut *video
        } else if let Some(a) = audio.as_deref_mut().filter(|a| a.id == id) {
            a
        } else {
            continue;
        };
        let t = &mut stream.track;
        let delta = i16::from_be_bytes(bytes(block.data, n)?);
        let flags = *block.data.get(n + 2).ok_or(INVALID)?;
        if flags & 6 != 0 {
            return Err("laced WebM blocks are outside the spike");
        }
        let timestamp = (base + i128::from(delta)) * i128::from(unit);
        let pts = to_ticks(timestamp, t.scale)?
            .checked_sub(stream.delay)
            .ok_or(INVALID)?;
        let group = item.id == 0xa0;
        let key = !is_video
            || if group {
                item.child(0xfb)?.is_none()
            } else {
                flags & 128 != 0
            };
        let side = if group { alpha(item)? } else { None };
        if group && let Some(padding) = item.child(0x75a2)? {
            if padding.data.first().is_some_and(|v| v & 128 != 0) {
                return Err("negative discard padding");
            }
            stream.discard_ns = uint(padding.data)?;
        }
        if t.packets.len() >= MAX_SAMPLES || n + 3 >= block.data.len() {
            return Err(INVALID);
        }
        let bytes = block.offset + n + 3..block.offset + block.data.len();
        let duration = if is_video {
            0
        } else {
            opus_samples(&block.data[n + 3..])?
        };
        t.packets.push(Packet {
            bytes,
            alpha: side,
            key,
            pts,
            duration,
        });
    }
    Ok(())
}

pub fn open(file: &[u8]) -> Result<Movie> {
    let segment = Element {
        id: 0,
        offset: 0,
        data: file,
    }
    .get(0x18538067)?;
    let unit = segment.get(0x1549a966)?.number(0x2ad7b1, 1_000_000)?;
    if unit != 1_000_000 {
        return Err("expected millisecond WebM timestamps");
    }
    let (mut video, mut audio) = tracks(segment)?;
    for cluster in segment.children() {
        let cluster = cluster?;
        if cluster.id != 0x1f43b675 {
            continue;
        }
        read_cluster(cluster, unit, &mut video, audio.as_mut())?;
    }
    let start = video.track.packets.first().ok_or(INVALID)?.pts;
    let nominal = if video.default_ns == 0 {
        None
    } else {
        Some(1e9 / video.default_ns as f64)
    };
    finish_video(&mut video, start)?;
    if let Some(stream) = audio.as_mut() {
        let t = &mut stream.track;
        let origin = to_ticks(i128::from(start) * i128::from(unit), t.scale)?;
        let mut next = None;
        for p in &mut t.packets {
            let stamp = p.pts.checked_sub(origin).ok_or(INVALID)?;
            let delta = crate::audio_adjustment(Some(stamp), next, crate::AUDIO_JITTER_SAMPLES);
            p.pts = next.unwrap_or(stamp).checked_add(delta).ok_or(INVALID)?;
            next = Some(p.pts.checked_add(p.duration.into()).ok_or(INVALID)?);
        }
        let trim = to_ticks(stream.discard_ns.into(), t.scale)?;
        t.duration = next.ok_or(INVALID)?.checked_sub(trim).ok_or(INVALID)?;
        if t.duration <= 0 {
            return Err(INVALID);
        }
    }
    Movie::new(video.track, audio.map(|s| s.track), nominal)
}

fn finish_video(video: &mut Stream, start: i64) -> Result<()> {
    let t = &mut video.track;
    let mut last = to_ticks(video.default_ns.into(), t.scale)?;
    for i in 0..t.packets.len() {
        let time = t.packets[i].pts;
        let duration = match t.packets.get(i + 1) {
            Some(next) => next.pts.saturating_sub(time),
            None => last,
        };
        let p = &mut t.packets[i];
        p.pts = time.checked_sub(start).ok_or(INVALID)?;
        p.duration = u32::try_from(duration).map_err(|_| INVALID)?;
        t.duration = p.pts.checked_add(duration).ok_or(INVALID)?;
        if video.default_ns == 0 {
            last = duration;
        }
    }
    Ok(())
}
