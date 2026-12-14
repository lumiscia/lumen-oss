//! ISO BMFF (MP4 and QuickTime) indexes for H.264 video with optional AAC-LC audio.
//!
//! Supported: non-fragmented files; the first enabled video track, which must be `avc1`; the
//! first enabled sound track, which must be `mp4a` AAC-LC; one sample description per track;
//! `stsz`, `stco` or `co64`, `stts`, `ctts` and `stss`; and edit lists of one normal edit at
//! rate 1, optionally after one empty edit. Quarter-turn rotations are reported and other track
//! matrices rejected. The video sample entry's `pasp` pixel aspect ratio and `nclx` or `nclc`
//! colour tags are read; clean apertures are not.
//!
//! Only the `moov` box needs to cross into the reader. Use [`find_moov`] to find it with small
//! range reads, then `open_movie`. [`TrackSamples::read`] reads one track's sample tables for any
//! codec and orientation, with the same fragment and edit list restrictions.
use super::{Error, Result, array, slice_from};
use boxes::{box_header, children, find, get};
use index::{edit, for_each_sample, sample_count, timescale};
use std::ops::Range;

pub use index::Sample;
#[cfg(feature = "demux")]
pub use movie::{open, open_movie};

mod boxes;
#[cfg(feature = "demux")]
mod description;
mod index;
#[cfg(feature = "demux")]
mod movie;

#[cfg(all(test, feature = "demux"))]
mod tests;

/// MP4 box headers are at most this long.
const BOX_HEADER_BYTES: u64 = 16;

/// Where [`find_moov`] found the `moov` box, or where it has to read next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoovSearch {
    /// The whole `moov` box, header included, spans these file offsets.
    Found(Range<u64>),
    /// Read at least `len` bytes from `pos` and search again from there.
    Read { pos: u64, len: u64 },
}

/// Walks the top-level box headers in `data`, the file's bytes from `pos`, up to the `moov` box.
/// Fails on a fragmented file, and on a file that ends before a `moov` box.
pub fn find_moov(data: &[u8], mut pos: u64, file_len: u64) -> Result<MoovSearch> {
    let base = pos;
    loop {
        if pos >= file_len {
            return Err(Error::Missing("moov"));
        }
        let need = BOX_HEADER_BYTES.min(file_len - pos);
        let header = slice_from(data, pos - base);
        if (header.len() as u64) < need {
            return Ok(MoovSearch::Read { pos, len: need });
        }
        let (kind, _, size) = box_header(header, file_len - pos)?;
        match &kind {
            b"moov" => return Ok(MoovSearch::Found(pos..pos + size)),
            b"moof" => return Err(Error::Unsupported("fragmented MP4")),
            _ => pos += size,
        }
    }
}

/// The payload of a whole `moov` box, header included.
fn moov_payload(moov: &[u8]) -> Result<&[u8]> {
    let (kind, start, size) = box_header(moov, moov.len() as u64)?;
    if &kind != b"moov" {
        return Err(Error::Missing("moov"));
    }
    if size != moov.len() as u64 {
        return Err(Error::Invalid("moov size"));
    }
    let moov = &moov[start..];
    if find(moov, b"mvex")?.is_some() {
        return Err(Error::Unsupported("fragmented MP4"));
    }
    Ok(moov)
}

/// One track's sample tables, read independently of the codec and matrix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackSamples {
    /// The media timescale from `mdhd`.
    pub timescale: u32,
    /// Decode order. Edits are not applied.
    pub samples: Vec<Sample>,
}

impl TrackSamples {
    /// Reads the sample tables of the track whose `tkhd` holds `track_id`, from a whole `moov` box
    /// of a file of `file_len` bytes. Fails if no track or several tracks hold that ID.
    pub fn read(moov: &[u8], file_len: u64, track_id: u32) -> Result<Self> {
        let mut found = None;
        let moov = moov_payload(moov)?;
        for child in children(moov) {
            let (kind, trak) = child?;
            if &kind != b"trak" {
                continue;
            }
            let header = get(trak, b"tkhd")?;
            let id_at = match header.first() {
                Some(0) => 12,
                Some(1) => 20,
                _ => continue,
            };
            if u32::from_be_bytes(array(header, id_at)?) != track_id {
                continue;
            }
            if found.is_some() {
                return Err(Error::Invalid("several tracks with one ID"));
            }
            found = Some(trak);
        }
        let trak = found.ok_or(Error::Missing("track"))?;
        let mdia = get(trak, b"mdia")?;
        let scale = timescale(get(mdia, b"mdhd")?)?;
        // Repeated edits can replay the same sample bytes with different composition offsets.
        edit(trak, timescale(get(moov, b"mvhd")?)?, scale)?;
        let table = get(get(mdia, b"minf")?, b"stbl")?;
        let mut list = Vec::with_capacity(sample_count(table, file_len)?);
        for_each_sample(table, file_len, |sample| {
            list.push(sample);
            Ok(())
        })?;
        Ok(Self {
            timescale: scale,
            samples: list,
        })
    }
}
