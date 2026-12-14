use super::boxes::{find, get, wide, word};
use crate::demux::{Error, MAX_PACKETS, Packet, Result, Track, rescale};
use std::ops::Range;

pub(super) struct Edit {
    pub(super) start: i64,
    /// Added to media time to get presentation time.
    pub(super) shift: i64,
    pub(super) end: Option<i64>,
}

/// Accepts an optional empty edit followed by one normal edit at rate 1.
pub(super) fn edit(trak: &[u8], movie_scale: u32, scale: u32) -> Result<Edit> {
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

pub(super) fn index(track: &mut Track, table: &[u8], file_len: u64, shift: i64) -> Result<()> {
    track.packets.reserve_exact(Sample::count(table, file_len)?);
    let mut dts = shift;
    Sample::each(table, file_len, |sample| {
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

/// One sample from a track's sample tables, in decode order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub bytes: Range<u64>,
    /// Ticks from this sample's decode time to the next one's.
    pub duration: u32,
    /// Ticks from decode to presentation time, from `ctts`, read as signed for either version.
    pub composition_offset: i32,
    /// Decoding can start here without earlier samples.
    pub key: bool,
}

impl Sample {
    /// The number of samples in `stsz`.
    pub(super) fn count(table: &[u8], file_len: u64) -> Result<usize> {
        if find(table, b"stz2")?.is_some() {
            return Err(Error::Unsupported("compact sample sizes (stz2)"));
        }
        let n = word(get(table, b"stsz")?, 8)? as usize;
        if n == 0 {
            return Err(Error::Invalid("track has no samples"));
        }
        if n > MAX_PACKETS {
            return Err(Error::Unsupported("more than 1,048,576 packets in a track"));
        }
        if n as u64 > file_len {
            return Err(Error::Invalid("more samples than file bytes"));
        }
        Ok(n)
    }

    /// Passes each sample of an `stbl` box to `each`, in decode order, after checking that `stsz`,
    /// `stts`, `ctts`, `stss`, `stsc` and the chunk offsets agree. Only the first sample description
    /// may be referenced.
    pub(super) fn each(
        table: &[u8],
        file_len: u64,
        mut each: impl FnMut(Sample) -> Result<()>,
    ) -> Result<()> {
        let n = Self::count(table, file_len)?;
        let sizes = get(table, b"stsz")?;
        let fixed = word(sizes, 4)?;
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
        let mut per_chunk = 0;
        let mut i = 0;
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
                if i == n {
                    return Err(Error::Invalid("chunks hold more samples than stsz"));
                }
                let size = size(i)?;
                let end = offset
                    .checked_add(size.into())
                    .filter(|&end| end <= file_len && size > 0)
                    .ok_or(Error::Invalid("sample outside the file"))?;
                i += 1;
                each(Self {
                    bytes: offset..end,
                    duration: durations.next().ok_or(Error::Truncated)?,
                    composition_offset: offsets
                        .as_mut()
                        .map_or(0, |o| o.next().unwrap_or(0) as i32),
                    key: match sync.as_mut() {
                        None => true,
                        Some(rows) => rows
                            .next_if(|row| u32::from_be_bytes(**row) as usize == i)
                            .is_some(),
                    },
                })?;
                offset = end;
            }
        }
        if i != n {
            return Err(Error::Invalid("chunks hold fewer samples than stsz"));
        }
        if layout.next().is_some() {
            return Err(Error::Invalid("sample-to-chunk entry past the last chunk"));
        }
        if sync.is_some_and(|mut rows| rows.next().is_some()) {
            return Err(Error::Invalid("sync sample table order"));
        }
        Ok(())
    }
}
