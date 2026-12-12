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
//! range reads, then [`open_movie`].
use super::{
    Codec, ColorTags, Error, MAX_PACKETS, Movie, Packet, Result, Track, array, codec, rescale,
};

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
    let video = video.ok_or(Error::Missing("video track"))?;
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

/// Returns the type, payload offset and total size of the box at the start of `data`.
fn box_header(data: &[u8], available: u64) -> Result<([u8; 4], usize, u64)> {
    let kind = array::<4>(data, 4)?;
    let (size, start) = match u32::from_be_bytes(array(data, 0)?) {
        0 => (available, 8),
        1 => (u64::from_be_bytes(array(data, 8)?), 16),
        n => (u64::from(n), 8),
    };
    if size < start as u64 {
        return Err(Error::Invalid("box size"));
    }
    if size > available || (data.len() as u64) < start as u64 {
        return Err(Error::Truncated);
    }
    Ok((kind, start, size))
}

fn children(mut data: &[u8]) -> impl Iterator<Item = Result<([u8; 4], &[u8])>> {
    std::iter::from_fn(move || {
        if data.is_empty() {
            return None;
        }
        let item = box_header(data, data.len() as u64).map(|(kind, start, size)| {
            let (this, rest) = data.split_at(size as usize);
            data = rest;
            (kind, &this[start..])
        });
        if item.is_err() {
            data = &[];
        }
        Some(item)
    })
}

fn find<'a>(data: &'a [u8], kind: &[u8; 4]) -> Result<Option<&'a [u8]>> {
    for child in children(data) {
        let (found, payload) = child?;
        if found == *kind {
            return Ok(Some(payload));
        }
    }
    Ok(None)
}

fn get<'a>(data: &'a [u8], kind: &'static [u8; 4]) -> Result<&'a [u8]> {
    find(data, kind)?.ok_or(Error::Missing(std::str::from_utf8(kind).unwrap_or("box")))
}

fn word(data: &[u8], at: usize) -> Result<u32> {
    array(data, at).map(u32::from_be_bytes)
}

fn wide(data: &[u8], at: usize) -> Result<u64> {
    array(data, at).map(u64::from_be_bytes)
}

/// `mvhd` and `mdhd` share their layout up to the timescale.
fn timescale(full_box: &[u8]) -> Result<u32> {
    let at = if full_box.first() == Some(&1) { 20 } else { 12 };
    match word(full_box, at)? {
        0 => Err(Error::Invalid("zero timescale")),
        scale => Ok(scale),
    }
}

fn rotation(tkhd: &[u8]) -> Result<u32> {
    let at = if tkhd.first() == Some(&1) { 52 } else { 40 };
    let entry = |i: usize| word(tkhd, at + 4 * i).map(|v| v as i32);
    const ONE: i32 = 0x10000;
    const MINUS: i32 = -ONE;
    match (entry(0)?, entry(1)?, entry(3)?, entry(4)?) {
        (ONE, 0, 0, ONE) => Ok(0),
        (0, ONE, MINUS, 0) => Ok(90),
        (MINUS, 0, 0, MINUS) => Ok(180),
        (0, MINUS, ONE, 0) => Ok(270),
        _ => Err(Error::Unsupported(
            "track matrices other than quarter-turn rotations",
        )),
    }
}

fn describe(stsd: &[u8], video: bool, scale: u32) -> Result<Track> {
    if word(stsd, 4)? != 1 {
        return Err(Error::Unsupported("several sample descriptions in a track"));
    }
    let (kind, entry) = children(stsd.get(8..).ok_or(Error::Truncated)?)
        .next()
        .ok_or(Error::Missing("sample description"))??;
    match (&kind, video) {
        (b"avc1", true) => {
            let mut track = Track::new(Codec::Avc, scale);
            let width: u32 = u16::from_be_bytes(array(entry, 24)?).into();
            let height: u32 = u16::from_be_bytes(array(entry, 26)?).into();
            if width == 0 || height == 0 {
                return Err(Error::Invalid("zero video size"));
            }
            let boxes = entry.get(78..).ok_or(Error::Truncated)?;
            let config = get(boxes, b"avcC")?;
            track.codec_string = codec::avc(config)?;
            track.config = config.to_vec();
            let (aspect, color) = picture_boxes(boxes);
            let (h_spacing, v_spacing) = aspect.unwrap_or((1, 1));
            track.set_size(
                width,
                height,
                u64::from(width) * u64::from(h_spacing),
                u64::from(height) * u64::from(v_spacing),
            );
            track.color = color;
            Ok(track)
        }
        (b"avc3", true) => Err(Error::Unsupported(
            "H.264 with in-band parameter sets (avc3)",
        )),
        (b"encv" | b"enca", _) => Err(Error::Unsupported("encrypted MP4 tracks")),
        (_, true) => Err(Error::Unsupported("MP4 video other than H.264")),
        (b"mp4a", false) => {
            // QuickTime sound descriptions grow with their version.
            let boxes = match u16::from_be_bytes(array(entry, 8)?) {
                0 => 28,
                1 => 44,
                2 => 64,
                _ => return Err(Error::Unsupported("QuickTime sound description version")),
            };
            let esds = get(entry.get(boxes..).ok_or(Error::Truncated)?, b"esds")?;
            let config = decoder_config(esds.get(4..).ok_or(Error::Truncated)?)?;
            let (rate, channels) = codec::aac(config)?;
            let mut track = Track::new(Codec::Aac, scale);
            track.codec_string = "mp4a.40.2".into();
            track.config = config.to_vec();
            track.sample_rate = rate;
            track.channels = channels;
            // One AAC frame of overlap.
            track.preroll = rescale(1024, scale.into(), rate.into())?;
            Ok(track)
        }
        (_, false) => Err(Error::Unsupported("MP4 audio other than AAC")),
    }
}

/// The pixel aspect ratio from `pasp` and the colour tags from the first `nclx` or `nclc` `colr`
/// box in a visual sample entry. Other colour boxes, such as ICC profiles, and boxes too short to
/// read are passed over, as is anything after a malformed box.
fn picture_boxes(boxes: &[u8]) -> (Option<(u32, u32)>, ColorTags) {
    let (mut aspect, mut color) = (None, None);
    for (kind, payload) in children(boxes).map_while(Result::ok) {
        match &kind {
            b"pasp" if aspect.is_none() => {
                aspect = word(payload, 0).ok().zip(word(payload, 4).ok());
            }
            b"colr" if color.is_none() => {
                let tag = |at| array::<2>(payload, at).map(|b| u64::from(u16::from_be_bytes(b)));
                let full_range = match payload.get(..4) {
                    Some(b"nclx") => payload.get(10).map(|flags| flags & 0x80 != 0),
                    Some(b"nclc") => None,
                    _ => continue,
                };
                if let (Ok(primaries), Ok(transfer), Ok(matrix)) = (tag(4), tag(6), tag(8)) {
                    color = Some(ColorTags::new(primaries, transfer, matrix, full_range));
                }
            }
            _ => {}
        }
    }
    (aspect, color.unwrap_or_default())
}

/// The DecoderSpecificInfo of an MPEG-4 audio ES_Descriptor, ISO/IEC 14496-1 §7.2.6.
fn decoder_config(es: &[u8]) -> Result<&[u8]> {
    let es = descriptor(es, 3)?;
    let flags = *es.get(2).ok_or(Error::Truncated)?;
    let mut at = 3;
    if flags & 0x80 != 0 {
        at += 2;
    }
    if flags & 0x40 != 0 {
        at += 1 + usize::from(*es.get(at).ok_or(Error::Truncated)?);
    }
    if flags & 0x20 != 0 {
        at += 2;
    }
    let config = descriptor(es.get(at..).ok_or(Error::Truncated)?, 4)?;
    if config.first() != Some(&0x40) {
        return Err(Error::Unsupported("MP4 audio other than MPEG-4 AAC"));
    }
    descriptor(config.get(13..).ok_or(Error::Truncated)?, 5)
}

fn descriptor(data: &[u8], tag: u8) -> Result<&[u8]> {
    if data.first() != Some(&tag) {
        return Err(Error::Invalid("ES descriptor tag"));
    }
    let mut size = 0;
    for i in 1..=4 {
        let byte = *data.get(i).ok_or(Error::Truncated)?;
        size = size << 7 | usize::from(byte & 127);
        if byte < 128 {
            return data.get(i + 1..i + 1 + size).ok_or(Error::Truncated);
        }
    }
    Err(Error::Invalid("ES descriptor size"))
}

struct Edit {
    start: i64,
    /// Added to media time to get presentation time.
    shift: i64,
    end: Option<i64>,
}

/// Accepts an optional empty edit followed by one normal edit at rate 1.
fn edit(trak: &[u8], movie_scale: u32, scale: u32) -> Result<Edit> {
    let none = Edit {
        start: 0,
        shift: 0,
        end: None,
    };
    let Some(edts) = find(trak, b"edts")? else {
        return Ok(none);
    };
    let Some(elst) = find(edts, b"elst")? else {
        return Ok(none);
    };
    let long = elst.first() == Some(&1);
    let count = word(elst, 4)? as usize;
    let row_size = if long { 20 } else { 12 };
    if elst.len().saturating_sub(8) / row_size < count {
        return Err(Error::Truncated);
    }
    let mut gap = 0;
    for i in 0..count {
        let row = &elst[8 + i * row_size..];
        let (length, media_time, rate) = if long {
            (wide(row, 0)?, wide(row, 8)? as i64, word(row, 16)?)
        } else {
            (
                word(row, 0)?.into(),
                i64::from(word(row, 4)? as i32),
                word(row, 8)?,
            )
        };
        let length = i64::try_from(length).map_err(|_| Error::Invalid("edit duration"))?;
        let length = rescale(length, scale.into(), movie_scale.into())?;
        if media_time == -1 && i == 0 && count > 1 {
            gap = length;
            continue;
        }
        if media_time < 0 || i + 1 != count {
            return Err(Error::Unsupported(
                "edit lists other than one edit after a gap",
            ));
        }
        if rate != 0x10000 {
            return Err(Error::Unsupported("edit rates other than 1"));
        }
        let end = (length > 0).then(|| gap.checked_add(length)).flatten();
        return Ok(Edit {
            start: gap,
            shift: gap
                .checked_sub(media_time)
                .ok_or(Error::Invalid("edit media time"))?,
            end,
        });
    }
    Ok(none)
}

/// The rows of a full box with a 32-bit entry count.
fn rows<const N: usize>(table: &[u8]) -> Result<&[[u8; N]]> {
    let count = word(table, 4)? as usize;
    let body = table.get(8..).ok_or(Error::Truncated)?;
    let (rows, _) = body.as_chunks::<N>();
    rows.get(..count).ok_or(Error::Truncated)
}

/// Expands run-length rows of (count, value) into exactly `n` values.
fn runs(table: &[u8], n: usize) -> Result<impl Iterator<Item = u32>> {
    let rows = rows::<8>(table)?;
    let mut total = 0usize;
    for row in rows {
        total = total.saturating_add(word(row, 0)? as usize);
    }
    if total != n {
        return Err(Error::Invalid("sample table counts disagree"));
    }
    Ok(rows.iter().flat_map(|row| {
        let [c0, c1, c2, c3, v0, v1, v2, v3] = *row;
        std::iter::repeat_n(
            u32::from_be_bytes([v0, v1, v2, v3]),
            u32::from_be_bytes([c0, c1, c2, c3]) as usize,
        )
    }))
}

fn index(track: &mut Track, table: &[u8], file_len: u64, shift: i64) -> Result<()> {
    if find(table, b"stz2")?.is_some() {
        return Err(Error::Unsupported("compact sample sizes (stz2)"));
    }
    let sizes = get(table, b"stsz")?;
    let fixed = word(sizes, 4)?;
    let n = word(sizes, 8)? as usize;
    if n == 0 {
        return Err(Error::Invalid("track has no samples"));
    }
    if n > MAX_PACKETS {
        return Err(Error::Unsupported("more than 1,048,576 packets in a track"));
    }
    if n as u64 > file_len {
        return Err(Error::Invalid("more samples than file bytes"));
    }
    if fixed == 0 && sizes.len().saturating_sub(12) / 4 < n {
        return Err(Error::Truncated);
    }
    let size = |i: usize| {
        if fixed == 0 {
            word(sizes, 12 + 4 * i)
        } else {
            Ok(fixed)
        }
    };
    let mut durations = runs(get(table, b"stts")?, n)?;
    let mut offsets = find(table, b"ctts")?.map(|t| runs(t, n)).transpose()?;
    let mut sync = find(table, b"stss")?
        .map(rows::<4>)
        .transpose()?
        .map(|r| r.iter().peekable());
    let (chunks, wide_offsets) = match find(table, b"stco")? {
        Some(t) => (t, false),
        None => (get(table, b"co64")?, true),
    };
    let chunk_offsets: Box<dyn Iterator<Item = u64>> = if wide_offsets {
        Box::new(rows::<8>(chunks)?.iter().map(|r| u64::from_be_bytes(*r)))
    } else {
        Box::new(
            rows::<4>(chunks)?
                .iter()
                .map(|r| u32::from_be_bytes(*r).into()),
        )
    };
    let mut layout = rows::<12>(get(table, b"stsc")?)?.iter().peekable();
    if layout
        .peek()
        .is_none_or(|row| word(*row, 0).ok() != Some(1))
    {
        return Err(Error::Invalid(
            "sample-to-chunk table must start at chunk 1",
        ));
    }
    track.packets.reserve_exact(n);
    let mut per_chunk = 0;
    let mut dts = shift;
    for (chunk, mut offset) in (1u64..).zip(chunk_offsets) {
        if let Some(row) = layout.next_if(|row| word(*row, 0).ok() == Some(chunk as u32)) {
            per_chunk = word(row, 4)?;
            if per_chunk == 0 || word(row, 8)? != 1 {
                return Err(Error::Invalid("sample-to-chunk entry"));
            }
            if layout
                .peek()
                .is_some_and(|next| word(*next, 0).is_ok_and(|c| u64::from(c) <= chunk))
            {
                return Err(Error::Invalid("sample-to-chunk order"));
            }
        }
        for _ in 0..per_chunk {
            let i = track.packets.len();
            if i == n {
                return Err(Error::Invalid("chunks hold more samples than stsz"));
            }
            let size = size(i)?;
            let end = offset
                .checked_add(size.into())
                .filter(|&end| end <= file_len && size > 0)
                .ok_or(Error::Invalid("sample outside the file"))?;
            let duration = durations.next().ok_or(Error::Truncated)?;
            let delta = offsets.as_mut().map_or(0, |o| o.next().unwrap_or(0) as i32);
            let key = match sync.as_mut() {
                None => true,
                Some(rows) => rows
                    .next_if(|row| u32::from_be_bytes(**row) as usize == i + 1)
                    .is_some(),
            };
            let pts = dts
                .checked_add(delta.into())
                .ok_or(Error::Invalid("timestamp out of range"))?;
            let packet_end = pts
                .checked_add(duration.into())
                .ok_or(Error::Invalid("timestamp out of range"))?;
            track.duration = track.duration.max(packet_end);
            track.packets.push(Packet {
                bytes: offset..end,
                alpha: None,
                pts,
                duration,
                key,
            });
            offset = end;
            dts = dts
                .checked_add(duration.into())
                .ok_or(Error::Invalid("timestamp out of range"))?;
        }
    }
    if track.packets.len() != n {
        return Err(Error::Invalid("chunks hold fewer samples than stsz"));
    }
    if layout.next().is_some() {
        return Err(Error::Invalid("sample-to-chunk entry past the last chunk"));
    }
    if sync.is_some_and(|mut rows| rows.next().is_some()) {
        return Err(Error::Invalid("sync sample table order"));
    }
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
