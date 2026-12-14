use super::ebml::{Element, int, vint};
use super::{BLOCK_GROUP, NANOS, OPUS_RATE, Reader};
use crate::demux::AudioTrack;
use crate::demux::{Error, Packet, Result, Track, array, codec, rescale};
use crate::{AUDIO_TIME_BASE, Rounding, TimeBase, checked_rescale};
use std::ops::Range;

impl Reader {
    pub(super) fn block(&mut self, element: Element) -> Result<()> {
        let group = element.id == BLOCK_GROUP;
        let block = if group {
            element.get(0xa1, "Block")?
        } else {
            element
        };
        let (number, n, _) = vint(block.data)?;
        let relative = i16::from_be_bytes(array(block.data, n)?);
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
        let AudioTrack::Present(audio) = &mut self.audio else {
            return Ok(());
        };
        if audio.number != number {
            return Ok(());
        }
        if audio.discard.is_some() {
            return Err(Error::Unsupported(
                "DiscardPadding before the last audio block",
            ));
        }
        laces(block.data, payload, flags, &mut self.laces)?;
        let video = self.video.as_ref().ok_or(Error::Missing("Cluster"))?;
        let samples = match u32::try_from(video.step)
            .ok()
            .and_then(|step| TimeBase::new(step, video.track.timescale))
        {
            Some(from) => checked_rescale(raw, from, AUDIO_TIME_BASE, Rounding::Nearest)
                .ok_or(Error::Invalid("block timestamp"))?,
            None => {
                let ticks = i64::try_from(video.step)
                    .ok()
                    .and_then(|step| raw.checked_mul(step))
                    .ok_or(Error::Invalid("block timestamp"))?;
                rescale(ticks, video.track.timescale.into(), OPUS_RATE.into())?
            }
        };
        let stamp = samples
            .checked_sub(audio.delay)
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
            audio.discard = Some(rescale(ns, NANOS, OPUS_RATE.into())?);
        }
        Ok(())
    }
}

/// Fills missing durations and moves the timeline to start at `origin`. The final picture lasts
/// its BlockDuration, then DefaultDuration, then until the Segment Duration, then as long as the
/// picture before it.
pub(super) fn finish_video(track: &mut Track, origin: i64, info_end: Option<i64>) -> Result<()> {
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
