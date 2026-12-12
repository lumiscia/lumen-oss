use crate::demux::{Error, Result, array};

/// Returns the type, payload offset and total size of the box at the start of `data`.
pub(super) fn box_header(data: &[u8], available: u64) -> Result<([u8; 4], usize, u64)> {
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

pub(super) fn children(mut data: &[u8]) -> impl Iterator<Item = Result<([u8; 4], &[u8])>> {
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

pub(super) fn find<'a>(data: &'a [u8], kind: &[u8; 4]) -> Result<Option<&'a [u8]>> {
    for child in children(data) {
        let (found, payload) = child?;
        if found == *kind {
            return Ok(Some(payload));
        }
    }
    Ok(None)
}

pub(super) fn get<'a>(data: &'a [u8], kind: &'static [u8; 4]) -> Result<&'a [u8]> {
    find(data, kind)?.ok_or(Error::Missing(std::str::from_utf8(kind).unwrap_or("box")))
}

pub(super) fn word(data: &[u8], at: usize) -> Result<u32> {
    array(data, at).map(u32::from_be_bytes)
}

pub(super) fn wide(data: &[u8], at: usize) -> Result<u64> {
    array(data, at).map(u64::from_be_bytes)
}
