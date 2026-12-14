use super::boxes::{box_header, children, get};
use super::description::{describe, rotation};
use super::index::{edit, for_each_sample, sample_count, timescale};
use super::moov_payload;
use crate::demux::{AudioTrack, Error, Movie, Packet, Result, Track, array, rescale};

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
    let (mut video, mut audio) = (None, AudioTrack::None);
    let mut origin = 0;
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
            b"soun" if enabled && matches!(audio, AudioTrack::None) => false,
            _ => continue,
        };
        let scale = timescale(get(mdia, b"mdhd")?)?;
        let table = get(get(mdia, b"minf")?, b"stbl")?;
        let mut track = match describe(get(table, b"stsd")?, is_video, scale) {
            Err(Error::Unsupported(reason)) if !is_video => {
                audio = AudioTrack::Unsupported(reason);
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
            audio = AudioTrack::Present(track);
        }
    }
    let video = video.ok_or(match audio {
        AudioTrack::None => Error::Missing("video track"),
        _ => Error::AudioOnly,
    })?;
    if let AudioTrack::Present(sound) = &mut audio {
        let start = rescale(origin, video.timescale.into(), sound.timescale.into())?;
        shift_origin(sound, start)?;
        if sound.duration <= 0
            || (start > 0
                && sound
                    .packets
                    .iter()
                    .all(|p| p.pts.saturating_add(i64::from(p.duration)) <= 0))
        {
            audio = AudioTrack::None;
        }
    }
    Movie::new(video, audio)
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

fn index(track: &mut Track, table: &[u8], file_len: u64, shift: i64) -> Result<()> {
    track.packets.reserve_exact(sample_count(table, file_len)?);
    let mut dts = shift;
    for_each_sample(table, file_len, |sample| {
        let out_of_range = Error::Invalid("timestamp out of range");
        let pts = dts
            .checked_add(sample.composition_offset.into())
            .ok_or(out_of_range)?;
        let packet_end = pts
            .checked_add(sample.duration.into())
            .ok_or(out_of_range)?;
        track.duration = track.duration.max(packet_end);
        track.packets.push(Packet {
            bytes: sample.bytes,
            alpha: None,
            pts,
            duration: sample.duration,
            key: sample.key,
        });
        dts = dts
            .checked_add(sample.duration.into())
            .ok_or(out_of_range)?;
        Ok(())
    })?;
    // The shortest step is the base cadence of a clip with dropped frames.
    if track.codec.is_video() {
        let step = track
            .packets
            .iter()
            .map(|p| p.duration)
            .filter(|&d| d > 0)
            .min();
        track.frame_duration = step;
    }
    Ok(())
}
