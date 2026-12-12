//! Non-fragmented ISO BMFF with AVC and AAC. Only the movie box needs to cross into WASM.
use super::{INVALID, MAX_SAMPLES, Movie, Packet, Result, Track, bytes};

fn word(data: &[u8], offset: usize) -> Result<u32> {
    Ok(u32::from_be_bytes(bytes(data, offset)?))
}

fn short(data: &[u8], offset: usize) -> Result<u16> {
    Ok(u16::from_be_bytes(bytes(data, offset)?))
}

fn wide(d: &[u8], i: usize) -> Result<u64> {
    Ok(u64::from_be_bytes(bytes(d, i)?))
}

fn header(d: &[u8]) -> Result<([u8; 4], usize, usize)> {
    let remaining = d.len();
    let (size, start) = match word(d, 0)? {
        0 => (remaining, 8),
        1 => (usize::try_from(wide(d, 8)?).map_err(|_| INVALID)?, 16),
        n => (n as usize, 8),
    };
    if size < start || size > remaining {
        return Err(INVALID);
    }
    Ok((bytes(d, 4)?, start, size))
}

fn find<'a>(mut d: &'a [u8], id: &[u8; 4]) -> Result<Option<&'a [u8]>> {
    while !d.is_empty() {
        let (kind, start, size) = header(d)?;
        if kind == *id {
            return Ok(Some(&d[start..size]));
        }
        d = &d[size..];
    }
    Ok(None)
}

fn get<'a>(d: &'a [u8], id: &[u8; 4]) -> Result<&'a [u8]> {
    find(d, id)?.ok_or(INVALID)
}

fn scale(d: &[u8]) -> Result<u32> {
    let n = word(d, if d.first() == Some(&1) { 20 } else { 12 })?;
    if n == 0 {
        return Err(INVALID);
    }
    Ok(n)
}

pub fn open(file: &[u8]) -> Result<Movie> {
    open_movie(get(file, b"moov")?, file.len())
}

pub fn open_movie(mut moov: &[u8], file_len: usize) -> Result<Movie> {
    if find(moov, b"mvex")?.is_some() {
        return Err("fragmented MP4 is outside the spike");
    }
    let timescale = scale(get(moov, b"mvhd")?)?;
    let (mut video, mut audio) = (None, None);
    while !moov.is_empty() {
        let (kind, start, size) = header(moov)?;
        let trak = &moov[start..size];
        moov = &moov[size..];
        if &kind != b"trak" {
            continue;
        }
        let mdia = get(trak, b"mdia")?;
        let is_video = match &bytes::<4>(get(mdia, b"hdlr")?, 8)? {
            b"vide" if video.is_none() => true,
            b"soun" if audio.is_none() => false,
            _ => continue,
        };
        let mut track = Track {
            scale: scale(get(mdia, b"mdhd")?)?,
            ..Track::default()
        };
        let table = get(get(mdia, b"minf")?, b"stbl")?;
        config(&mut track, get(table, b"stsd")?, is_video)?;
        let (shift, limit) = edits(trak, timescale, track.scale)?;
        packets(&mut track, table, file_len, shift)?;
        if let Some(end) = limit {
            track.duration = end;
        }
        if is_video {
            video = Some(track)
        } else {
            audio = Some(track)
        }
    }
    let video = video.ok_or("no AVC track")?;
    let step = video
        .packets
        .iter()
        .map(|p| p.duration)
        .min()
        .ok_or(INVALID)?;
    let rate = f64::from(video.scale) / f64::from(step);
    Movie::new(video, audio, Some(rate))
}

/// One normal edit, optionally preceded by an empty edit. Preserve preroll for the decoder.
fn edits(trak: &[u8], movie: u32, scale: u32) -> Result<(i64, Option<i64>)> {
    let Some(edts) = find(trak, b"edts")? else {
        return Ok((0, None));
    };
    let elst = get(edts, b"elst")?;
    let long = word(elst, 0)? >> 24 == 1;
    let mut gap = 0i64;
    let count = word(elst, 4)?;
    if !(1..=2).contains(&count) {
        return Err("unsupported edit count");
    }
    for i in 0..count as usize {
        let row = elst
            .get(8 + i * if long { 20 } else { 12 }..)
            .ok_or(INVALID)?;
        let (len, pts, rate) = if long {
            (wide(row, 0)?, wide(row, 8)? as i64, word(row, 16)?)
        } else {
            (
                u64::from(word(row, 0)?),
                i64::from(word(row, 4)? as i32),
                word(row, 8)?,
            )
        };
        if rate != 65536 {
            return Err("non-unit edit rate");
        }
        let duration = i64::try_from(
            (u128::from(len) * u128::from(scale) + u128::from(movie / 2)) / u128::from(movie),
        )
        .map_err(|_| INVALID)?;
        if pts == -1 && i == 0 {
            gap = duration;
            continue;
        }
        if pts < 0 || i + 1 != count as usize {
            return Err("unsupported edit sequence");
        }
        return Ok((gap - pts, Some(gap.checked_add(duration).ok_or(INVALID)?)));
    }
    Err(INVALID)
}

fn config(track: &mut Track, d: &[u8], video: bool) -> Result<()> {
    if word(d, 4)? != 1 {
        return Err("multiple sample descriptions");
    }
    let entry = d.get(8..).ok_or(INVALID)?;
    let (kind, start, size) = header(entry)?;
    let e = &entry[start..size];
    match &kind {
        b"avc1" if video => {
            track.width = short(e, 24)?.into();
            track.height = short(e, 26)?.into();
            let cfg = get(e.get(78..).ok_or(INVALID)?, b"avcC")?;
            let [p, c, l] = bytes::<3>(cfg, 1)?;
            track.codec = format!("avc1.{p:02x}{c:02x}{l:02x}");
            track.config = cfg.to_vec();
        }
        b"mp4a" if !video => {
            let esds = get(e.get(28..).ok_or(INVALID)?, b"esds")?;
            let es = descriptor(esds.get(4..).ok_or(INVALID)?, 3)?;
            if es.get(2).is_none_or(|b| b & 0xe0 != 0) {
                return Err("extended ES descriptor");
            }
            let dec = descriptor(&es[3..], 4)?;
            if dec.first() != Some(&0x40) {
                return Err("expected MPEG-4 audio");
            }
            let asc = descriptor(dec.get(13..).ok_or(INVALID)?, 5)?;
            let info = short(asc, 0)?;
            if info >> 11 != 2 {
                return Err("expected AAC-LC");
            }
            track.rate = *[
                96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000,
                7350,
            ]
            .get(((info >> 7) & 15) as usize)
            .ok_or(INVALID)?;
            track.channels = ((info >> 3) & 15).into();
            if !(1..=2).contains(&track.channels) {
                return Err("expected mono or stereo AAC");
            }
            track.codec = "mp4a.40.2".into();
            track.config = asc.to_vec();
        }
        _ => return Err("expected AVC and AAC"),
    }
    Ok(())
}

fn descriptor(data: &[u8], tag: u8) -> Result<&[u8]> {
    if data.first() != Some(&tag) {
        return Err(INVALID);
    }
    let mut n = 0;
    for i in 1..=4 {
        let b = *data.get(i).ok_or(INVALID)?;
        n = (n << 7) | usize::from(b & 127);
        if b < 128 {
            return data.get(i + 1..i + 1 + n).ok_or(INVALID);
        }
    }
    Err(INVALID)
}

fn rows(data: &[u8], width: usize) -> Result<&[u8]> {
    let count = word(data, 4)? as usize;
    let body = &data[8..];
    if count != body.len() / width || !body.len().is_multiple_of(width) {
        return Err(INVALID);
    }
    Ok(body)
}

fn expand(data: &[u8], n: usize) -> Result<Vec<u32>> {
    let mut result = Vec::with_capacity(n);
    for row in rows(data, 8)?.as_chunks::<8>().0 {
        let count = word(row, 0)? as usize;
        if count > n - result.len() {
            return Err(INVALID);
        }
        result.resize(result.len() + count, word(row, 4)?);
    }
    if result.len() != n {
        return Err(INVALID);
    }
    Ok(result)
}

fn packets(track: &mut Track, table: &[u8], file_len: usize, shift: i64) -> Result<()> {
    let sz = get(table, b"stsz")?;
    let fixed = word(sz, 4)? as usize;
    let n = word(sz, 8)? as usize;
    if n == 0 || n > MAX_SAMPLES || n > file_len {
        return Err(INVALID);
    }
    let durations = expand(get(table, b"stts")?, n)?;
    let composition = find(table, b"ctts")?
        .map(|d| Ok((d.first() == Some(&1), expand(d, n)?)))
        .transpose()?;
    let sync = find(table, b"stss")?.map(|d| rows(d, 4)).transpose()?;
    let mut keys = vec![sync.is_none(); n];
    if let Some(rows) = sync {
        for row in rows.as_chunks::<4>().0 {
            let key = word(row, 0)?.checked_sub(1).ok_or(INVALID)?;
            *keys.get_mut(key as usize).ok_or(INVALID)? = true;
        }
    }
    let (offsets, width) = if let Some(d) = find(table, b"stco")? {
        (d, 4)
    } else {
        (get(table, b"co64")?, 8)
    };
    let mut runs = rows(get(table, b"stsc")?, 12)?
        .as_chunks::<12>()
        .0
        .iter()
        .peekable();
    let mut per_chunk = 0;
    let mut dts = shift;
    track.packets.reserve(n);
    for (chunk, off) in rows(offsets, width)?.chunks_exact(width).enumerate() {
        if let Some(&row) = runs.peek()
            && word(row, 0)? as usize == chunk + 1
        {
            if word(row, 8)? != 1 {
                return Err(INVALID);
            }
            per_chunk = word(row, 4)?;
            runs.next();
        }
        if per_chunk == 0 {
            return Err(INVALID);
        }
        let mut offset = if width == 4 {
            word(off, 0)? as usize
        } else {
            usize::try_from(wide(off, 0)?).map_err(|_| INVALID)?
        };
        for _ in 0..per_chunk {
            let i = track.packets.len();
            let duration = *durations.get(i).ok_or(INVALID)?;
            let size = if fixed == 0 {
                word(sz, 12 + i * 4)? as usize
            } else {
                fixed
            };
            let end = offset
                .checked_add(size)
                .filter(|&x| x <= file_len)
                .ok_or(INVALID)?;
            if duration == 0 || size == 0 {
                return Err(INVALID);
            }
            let delta = composition.as_ref().map_or(0, |(signed, v)| {
                if *signed {
                    i64::from(v[i] as i32)
                } else {
                    i64::from(v[i])
                }
            });
            let pts = dts.checked_add(delta).ok_or(INVALID)?;
            track.duration = track
                .duration
                .max(pts.checked_add(duration.into()).ok_or(INVALID)?);
            track.packets.push(Packet {
                pts,
                duration,
                key: keys[i],
                bytes: offset..end,
                alpha: None,
            });
            offset = end;
            dts = dts.checked_add(duration.into()).ok_or(INVALID)?;
        }
    }
    if track.packets.len() != n || runs.next().is_some() {
        return Err(INVALID);
    }
    Ok(())
}
