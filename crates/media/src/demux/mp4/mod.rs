//! ISO BMFF (MP4 and QuickTime) indexes for H.264 video with optional AAC-LC audio.
//!
//! Supported: non-fragmented files; the first enabled video track, which must be `avc1`; the
//! first enabled sound track, which must be `mp4a` AAC-LC; one sample description per track;
//! `stsz`, `stco` or `co64`, `stts`, `ctts` and `stss`; and edit lists of one normal edit at
//! rate 1, optionally after one empty edit. Quarter-turn rotations are reported and other track
//! matrices rejected. The video sample entry's `pasp` pixel aspect ratio and `nclx` or `nclc`
//! colour tags are read; clean apertures are not.
//!
//! Only the `moov` box needs to cross into the reader. Use [`top_level`] to find it with small
//! range reads, then [`open_movie`]. [`TrackSamples::read`] reads one track's sample tables for any
//! codec and orientation, with the same fragment and edit list restrictions.
use super::{Error, Movie, Result, Track, array, rescale};
use boxes::{box_header, children, find, get};
use description::{describe, rotation, timescale};
use index::{edit, index};

pub use index::Sample;

mod boxes;
mod description;
mod index;

#[cfg(test)]
mod tests;

/// A box header. `start` is where the payload begins and `end` where the box ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxHeader {
    pub kind: [u8; 4],
    pub start: u64,
    pub end: u64,
}

/// Reads the header of the top-level box at `offset`. `header` holds at least 16 bytes from
/// `offset`, or the rest of the file.
pub fn top_level(header: &[u8], offset: u64, file_len: u64) -> Result<BoxHeader> {
    let available = file_len.checked_sub(offset).ok_or(Error::Truncated)?;
    let (kind, start, size) = box_header(header, available)?;
    Ok(BoxHeader {
        kind,
        start: offset + start as u64,
        end: offset + size,
    })
}

/// Indexes a whole file held in memory.
pub fn open(file: &[u8]) -> Result<Movie> {
    let mut rest = file;
    let mut movie = None;
    while !rest.is_empty() {
        let (kind, _, size) = box_header(rest, rest.len() as u64)?;
        let size = size as usize;
        match &kind {
            b"moov" if movie.is_none() => movie = Some(&rest[..size]),
            b"moov" => return Err(Error::Invalid("several moov boxes")),
            b"moof" => return Err(Error::Unsupported("fragmented MP4")),
            _ => {}
        }
        rest = &rest[size..];
    }
    open_movie(movie.ok_or(Error::Missing("moov"))?, file.len() as u64)
}

/// Indexes a whole `moov` box, header included, from a file of `file_len` bytes.
pub fn open_movie(moov: &[u8], file_len: u64) -> Result<Movie> {
    let moov = moov_payload(moov)?;
    let movie_scale = timescale(get(moov, b"mvhd")?)?;
    let (mut video, mut audio) = (None, None);
    let mut origin = 0;
    let mut unsupported_audio = None;
    for child in children(moov) {
        let (kind, trak) = child?;
        if &kind != b"trak" {
            continue;
        }
        let header = get(trak, b"tkhd")?;
        let mdia = get(trak, b"mdia")?;
        let handler = array::<4>(get(mdia, b"hdlr")?, 8)?;
        let enabled = array::<4>(header, 0)?[3] & 1 == 1;
        let is_video = match &handler {
            b"vide" if enabled && video.is_none() => true,
            b"soun" if enabled && audio.is_none() && unsupported_audio.is_none() => false,
            _ => continue,
        };
        let scale = timescale(get(mdia, b"mdhd")?)?;
        let table = get(get(mdia, b"minf")?, b"stbl")?;
        let mut track = match describe(get(table, b"stsd")?, is_video, scale) {
            Err(Error::Unsupported(reason)) if !is_video => {
                unsupported_audio = Some(reason);
                continue;
            }
            result => result?,
        };
        if is_video {
            track.rotation = rotation(header)?;
        }
        let edit = edit(trak, movie_scale, scale)?;
        index(&mut track, table, file_len, edit.shift)?;
        track.start = edit.start;
        if let Some(end) = edit.end {
            track.duration = end;
        }
        if is_video {
            // An edit anchors the stream at the end of its empty lead-in, even if a cut
            // starts between pictures. Without edits, composition delay can shift all PTS.
            origin = if edit.end.is_some() {
                edit.start
            } else {
                track
                    .packets
                    .iter()
                    .map(|p| p.pts)
                    .min()
                    .unwrap_or(0)
                    .max(edit.start)
            };
            shift_origin(&mut track, origin)?;
            video = Some(track);
        } else {
            audio = Some(track);
        }
    }
    let video = video.ok_or(if audio.is_some() || unsupported_audio.is_some() {
        Error::AudioOnly
    } else {
        Error::Missing("video track")
    })?;
    if let Some(sound) = &mut audio {
        let start = rescale(origin, sound.timescale.into(), video.timescale.into())?;
        shift_origin(sound, start)?;
        if sound.duration <= 0
            || (start > 0
                && sound
                    .packets
                    .iter()
                    .all(|p| p.pts.saturating_add(i64::from(p.duration)) <= 0))
        {
            audio = None;
        }
    }
    let mut movie = Movie::new(video, audio)?;
    movie.unsupported_audio = unsupported_audio;
    Ok(movie)
}

fn shift_origin(track: &mut Track, origin: i64) -> Result<()> {
    if origin == 0 {
        return Ok(());
    }
    track.start = (track.start - origin).max(0);
    track.duration -= origin;
    for packet in &mut track.packets {
        packet.pts = packet
            .pts
            .checked_sub(origin)
            .ok_or(Error::Invalid("timestamp out of range"))?;
    }
    Ok(())
}

// free-fn: `open_movie` and `TrackSamples::read` unwrap the `moov` box alike.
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
        // FFmpeg can use a later offset table while the sample walk reads the first.
        let mut offset_tables = 0;
        for child in children(table) {
            if &child?.0 == b"ctts" {
                offset_tables += 1;
            }
        }
        if offset_tables > 1 {
            return Err(Error::Invalid("several ctts boxes"));
        }
        let mut list = Vec::with_capacity(Sample::count(table, file_len)?);
        Sample::each(table, file_len, |sample| {
            list.push(sample);
            Ok(())
        })?;
        Ok(Self {
            timescale: scale,
            samples: list,
        })
    }
}
