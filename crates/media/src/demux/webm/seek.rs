//! Video-only seeks on finite, cued, constant-rate WebM. Offsets in the result
//! refer to the cluster slice, so callers can release the rest of the file.
use super::{
    Element, INVALID, MAX_SAMPLES, Result, Stream, finish_video, header, read_cluster, tracks, uint,
};
use crate::{VideoGrid, demux::Track};

const CUES: u64 = 0x1c53bb6b;
const CLUSTER: u64 = 0x1f43b675;

pub struct Seek {
    start: usize,
    end: usize,
    pub cues_offset: usize,
    video: Stream,
    grid: VideoGrid,
    cues: Vec<(u32, usize)>,
}

fn position(base: usize, offset: u64, end: usize) -> Result<usize> {
    base.checked_add(usize::try_from(offset).map_err(|_| INVALID)?)
        .filter(|&v| v < end)
        .ok_or(INVALID)
}

impl Seek {
    /// Only the EBML header, SeekHead, Info and Tracks need to fit in the prefix.
    pub fn new(prefix: &[u8], file_len: usize) -> Result<Self> {
        let (id, head, size) = header(prefix)?;
        if id != 0x1a45dfa3 {
            return Err(INVALID);
        }
        let ebml = head.checked_add(size).ok_or(INVALID)?;
        let (id, head, size) = header(prefix.get(ebml..).ok_or(INVALID)?)?;
        if id != 0x18538067 {
            return Err(INVALID);
        }
        let start = ebml + head;
        let end = start
            .checked_add(size)
            .filter(|&v| v <= file_len)
            .ok_or(INVALID)?;
        let segment = Element {
            id,
            offset: start,
            data: &prefix[start..end.min(prefix.len())],
        };
        if segment.get(0x1549a966)?.number(0x2ad7b1, 1_000_000)? != 1_000_000 {
            return Err("expected millisecond WebM timestamps");
        }
        let (video, _) = tracks(segment)?;
        if video.default_ns == 0 {
            return Err("missing video cadence");
        }
        let grid = VideoGrid {
            origin: 0,
            tick: 0.001,
            fps: 1e9 / video.default_ns as f64,
        };
        for entry in segment.get(0x114d9b74)?.children() {
            let entry = entry?;
            if entry.id == 0x4dbb && uint(entry.get(0x53ab)?.data)? == CUES {
                let cues_offset = position(start, uint(entry.get(0x53ac)?.data)?, end)?;
                return Ok(Self {
                    start,
                    end,
                    cues_offset,
                    video,
                    grid,
                    cues: Vec::new(),
                });
            }
        }
        Err("no Cues in SeekHead")
    }

    /// At most 12 bytes are needed to size either a Cues element or a Cluster.
    pub fn extent(&self, offset: usize, bytes: &[u8]) -> Result<usize> {
        let (id, head, size) = header(bytes)?;
        let expected = if offset == self.cues_offset {
            CUES
        } else {
            CLUSTER
        };
        if id != expected || offset < self.start {
            return Err(INVALID);
        }
        head.checked_add(size)
            .filter(|&n| n <= self.end.saturating_sub(offset))
            .ok_or(INVALID)
    }

    pub fn load_cues(&mut self, data: &[u8]) -> Result<()> {
        if self.extent(self.cues_offset, data)? != data.len() {
            return Err(INVALID);
        }
        let mut cues = Vec::new();
        let root = Element {
            id: 0,
            offset: 0,
            data,
        };
        for point in root.get(CUES)?.children() {
            let point = point?;
            if point.id != 0xbb {
                continue;
            }
            for pos in point.children() {
                let pos = pos?;
                if pos.id != 0xb7 || uint(pos.get(0xf7)?.data)? != self.video.id {
                    continue;
                }
                let time = i64::try_from(uint(point.get(0xb3)?.data)?).map_err(|_| INVALID)?;
                let (frame, exact) = self.grid.place(Some(time), 0, None);
                let offset = position(self.start, uint(pos.get(0xf1)?.data)?, self.end)?;
                if !exact
                    || cues.len() >= MAX_SAMPLES
                    || cues.last().is_some_and(|&(prev, _)| prev >= frame)
                {
                    return Err("expected ordered cues on the video grid");
                }
                cues.push((frame, offset));
                break;
            }
        }
        if !matches!(cues.first(), Some((0, _))) {
            return Err("expected video cues starting at zero");
        }
        self.cues = cues;
        Ok(())
    }

    pub fn video(&self) -> &Track {
        &self.video.track
    }

    pub fn cluster_offset(&self, frame: u32) -> Result<usize> {
        let i = self.cues.partition_point(|&(start, _)| start <= frame);
        Ok(self.cues[i.checked_sub(1).ok_or(INVALID)?].1)
    }

    /// An adjacent cue often marks the end of a cluster. The element header
    /// remains authoritative when cues are sparse or several share one cluster.
    pub fn cluster_bound(&self, frame: u32) -> usize {
        let next = self.cues.partition_point(|&(start, _)| start <= frame);
        self.cues
            .get(next)
            .map_or(self.cues_offset, |&(_, offset)| offset)
    }

    /// Only return a decode window if both its sync packet and target are in this cluster.
    pub fn window(&mut self, frame: u32, data: &[u8]) -> Result<&Track> {
        let offset = self.cluster_offset(frame)?;
        if self.extent(offset, data)? != data.len() {
            return Err(INVALID);
        }
        self.video.track.packets.clear();
        let root = Element {
            id: 0,
            offset: 0,
            data,
        };
        read_cluster(root.get(CLUSTER)?, 1_000_000, &mut self.video, None)?;
        finish_video(&mut self.video, 0)?;
        let packets = &self.video.track.packets;
        let mut key = None;
        for (i, p) in packets.iter().enumerate() {
            if p.key {
                key = Some(i)
            }
            if self.grid.place(Some(p.pts), 0, None) == (frame, true) {
                let start = key.ok_or("missing sync packet")?;
                self.video.track.packets.truncate(i + 1);
                self.video.track.packets.drain(..start);
                return Ok(&self.video.track);
            }
        }
        Err("target requires a full WebM index")
    }
}
