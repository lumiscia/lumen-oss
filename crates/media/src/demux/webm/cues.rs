//! Video seeks from WebM Cues, reading one cue window instead of the whole file.
//!
//! The steps are: [`Cued::new`] with a prefix through Tracks, [`Cued::cues_size`] on the bytes
//! at [`Cued::cues_offset`], [`Cued::load_cues`], then [`Cued::window`] on the bytes of
//! [`Cued::range`]. The timeline starts at the first video cue, which matches a full index
//! when the first video block is cued, as muxers do. Audio needs the full index.
use super::{CUES, Element, Error, Packet, Reader, Result, Track, Video, finish_video, head};
use crate::demux::MAX_PACKETS;
use std::ops::Range;

/// The largest Cluster element header.
const CLUSTER_HEADER: u64 = 12;

#[derive(Clone, Copy)]
struct Cue {
    /// Ticks from the first cue.
    pts: i64,
    cluster: u64,
    /// An upper bound on the cued block's offset, from CueRelativePosition.
    block: Option<u64>,
}

pub struct Cued {
    reader: Reader,
    cues: u64,
    /// Where cluster data ends: the Cues when they follow the clusters, else the Segment end.
    clusters_end: u64,
    points: Vec<Cue>,
    origin: i64,
    retry: Option<(i64, u64)>,
}

impl Cued {
    /// `prefix` starts at the file start and holds the SeekHead, Info and Tracks.
    pub fn new(prefix: &[u8], file_len: u64) -> Result<Self> {
        let mut reader = Reader::new(prefix, file_len)?;
        reader.headers_only = true;
        reader.feed(&prefix[reader.position() as usize..])?;
        reader.headers_only = false;
        if reader.info.is_none() || reader.entries.is_none() {
            return Err(Error::Truncated);
        }
        let cues = reader.cues.ok_or(Error::Unsupported("WebM without Cues"))?;
        reader.start()?;
        reader.audio = None;
        if reader.video.is_none() {
            return Err(Error::Missing("video track"));
        }
        let clusters_end = if cues > reader.pos {
            cues
        } else {
            reader.segment.end
        };
        Ok(Self {
            reader,
            cues,
            clusters_end,
            points: Vec::new(),
            origin: 0,
            retry: None,
        })
    }

    fn state(&mut self) -> Result<&mut Video> {
        self.reader
            .video
            .as_mut()
            .ok_or(Error::Missing("video track"))
    }

    /// Codec, configuration, size and timescale. The track holds no packets.
    pub fn video(&self) -> Option<&Track> {
        self.reader.video.as_ref().map(|v| &v.track)
    }

    pub fn cues_offset(&self) -> u64 {
        self.cues
    }

    /// The size of the Cues element, from at least 12 bytes at [`Cued::cues_offset`].
    pub fn cues_size(&self, header: &[u8]) -> Result<u64> {
        let h = head(header)?;
        if h.id != CUES {
            return Err(Error::Missing("Cues at the SeekHead position"));
        }
        h.total()
            .filter(|&t| t <= self.reader.segment.end - self.cues)
            .ok_or(Error::Invalid("Cues size"))
    }

    /// `cues` is the whole Cues element.
    pub fn load_cues(&mut self, cues: &[u8]) -> Result<()> {
        if self.cues_size(cues)? != cues.len() as u64 {
            return Err(Error::Truncated);
        }
        let h = head(cues)?;
        let element = Element {
            id: CUES,
            data: &cues[h.len..],
            offset: self.cues + h.len as u64,
        };
        let segment = self.reader.segment.clone();
        let video = self.state()?;
        let (number, step) = (video.number, video.step as i64);
        let mut points: Vec<Cue> = Vec::new();
        for point in element.children() {
            let point = point?;
            if point.id != 0xbb {
                continue;
            }
            let time = point.uint(0xb3, u64::MAX)?;
            for positions in point.children() {
                let positions = positions?;
                if positions.id != 0xb7 || positions.uint(0xf7, 0)? != number {
                    continue;
                }
                let cluster = segment
                    .start
                    .checked_add(positions.uint(0xf1, u64::MAX)?)
                    .filter(|at| segment.contains(at))
                    .ok_or(Error::Invalid("CueClusterPosition"))?;
                let block = match positions.child(0xf0)? {
                    Some(relative) => {
                        let relative = super::uint(relative.data)?;
                        Some(
                            cluster
                                .saturating_add(CLUSTER_HEADER)
                                .saturating_add(relative),
                        )
                    }
                    None => None,
                };
                let pts = i64::try_from(time)
                    .ok()
                    .and_then(|t| t.checked_mul(step))
                    .ok_or(Error::Invalid("CueTime"))?;
                match points.last() {
                    Some(last) if last.pts > pts => {
                        return Err(Error::Invalid("Cues out of order"));
                    }
                    Some(last) if last.pts == pts => {}
                    _ if points.len() >= MAX_PACKETS => {
                        return Err(Error::Unsupported("too many cues"));
                    }
                    _ => points.push(Cue {
                        pts,
                        cluster,
                        block,
                    }),
                }
                break;
            }
        }
        let origin = points.first().ok_or(Error::Missing("video cues"))?.pts;
        for point in &mut points {
            point.pts -= origin;
        }
        self.origin = origin;
        self.points = points;
        Ok(())
    }

    /// The bytes to read for a seek to `time` ticks: from the cluster of the latest cue at or
    /// before `time` through the next cued block in a later cluster, or to the end of the
    /// clusters. Without CueRelativePosition read into the next cluster. After
    /// [`Error::Truncated`], calling this again extends the same window through the next element.
    pub fn range(&self, time: i64) -> Result<Range<u64>> {
        if time < 0 {
            return Err(Error::Invalid("negative seek time"));
        }
        let at = self.points.partition_point(|cue| cue.pts <= time);
        let start = self
            .points
            .get(at.saturating_sub(1))
            .ok_or(Error::Missing("video cues"))?
            .cluster;
        let end = self.points[at..]
            .iter()
            .find(|cue| cue.cluster > start)
            .map_or(self.clusters_end, |cue| {
                cue.block
                    .unwrap_or_else(|| cue.cluster.saturating_add(64 * 1024))
            })
            .min(self.clusters_end);
        let retry = self
            .retry
            .filter(|&(t, _)| t == time)
            .map_or(0, |(_, end)| end);
        Ok(start..end.max(retry).min(self.clusters_end))
    }

    /// The packets from the last sync packet through the target at `time`, with file offsets.
    /// `data` holds the bytes from `offset`, usually [`Cued::range`]. [`Error::Truncated`] means
    /// a later video block may still precede `time`: read through the next cue and retry.
    /// The target's duration is nominal when the next picture lies outside `data`.
    pub fn window(&mut self, time: i64, offset: u64, data: &[u8]) -> Result<Vec<Packet>> {
        if !(self.reader.segment.start..self.clusters_end).contains(&offset) {
            return Err(Error::Invalid("cue window outside the clusters"));
        }
        let end = offset
            .checked_add(data.len() as u64)
            .ok_or(Error::Truncated)?;
        let complete = end >= self.clusters_end
            || self.points.iter().any(|cue| {
                cue.pts > time
                    && cue.cluster >= offset
                    && cue.block.is_some_and(|block| block <= end)
            });
        self.reader.pos = offset;
        self.reader.cluster = None;
        self.state()?.track.packets.clear();
        self.retry = None;
        let progress = self.reader.feed(data)?;
        let info_end = self.reader.segment_end_ticks();
        let origin = self.origin;
        let track = &mut self.state()?.track;
        let mut packets = std::mem::take(&mut track.packets);
        let after = packets.partition_point(|p| p.pts.saturating_sub(origin) <= time);
        if after == packets.len() && !complete {
            if let super::Progress::Need(bytes) = progress {
                self.retry = Some((
                    time,
                    self.reader.position().saturating_add(bytes.max(64 * 1024)),
                ));
            }
            return Err(Error::Truncated);
        }
        let pts = packets
            .get(after.wrapping_sub(1))
            .ok_or(Error::Invalid("cue window starts after the target"))?
            .pts;
        let target = packets.partition_point(|p| p.pts < pts);
        let first = packets[..=target]
            .iter()
            .rposition(|p| p.key)
            .ok_or(Error::Invalid("no sync packet in the cue window"))?;
        // Keep the next picture so the target's duration does not fall back to a default.
        packets.truncate(target + 2);
        let mut window = Track {
            packets,
            ..track.clone()
        };
        let final_end = if end >= self.clusters_end {
            info_end
        } else {
            None
        };
        finish_video(&mut window, origin, final_end)?;
        window.packets.truncate(target + 1);
        window.packets.drain(..first);
        Ok(window.packets)
    }
}
