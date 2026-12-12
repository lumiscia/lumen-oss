use crate::demux::{Error, Result};
use std::ops::Range;

/// Returns the value, the encoded length, and whether every value bit is set.
pub(super) fn vint(data: &[u8]) -> Result<(u64, usize, bool)> {
    let first = *data.first().ok_or(Error::Truncated)?;
    if first == 0 {
        return Err(Error::Invalid("EBML variable integer longer than 8 bytes"));
    }
    let len = first.leading_zeros() as usize + 1;
    let bytes = data.get(..len).ok_or(Error::Truncated)?;
    let value = bytes.iter().fold(0, |n, &b| n << 8 | u64::from(b)) & (u64::MAX >> (64 - 7 * len));
    Ok((value, len, value == u64::MAX >> (64 - 7 * len)))
}

pub(super) fn uint(data: &[u8]) -> Result<u64> {
    if data.len() > 8 {
        return Err(Error::Invalid("EBML integer longer than 8 bytes"));
    }
    Ok(data.iter().fold(0, |n, &b| n << 8 | u64::from(b)))
}

pub(super) fn int(data: &[u8]) -> Result<i64> {
    let value = uint(data)?;
    let bits = 8 * data.len() as u32;
    Ok(if bits == 0 || bits == 64 {
        value as i64
    } else {
        ((value << (64 - bits)) as i64) >> (64 - bits)
    })
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Head {
    pub(super) id: u32,
    pub(super) len: usize,
    /// `None` for an unknown size.
    pub(super) size: Option<u64>,
}

impl Head {
    pub(super) fn total(self) -> Option<u64> {
        self.size.map(|s| s.saturating_add(self.len as u64))
    }
}

pub(super) fn head(data: &[u8]) -> Result<Head> {
    let first = *data.first().ok_or(Error::Truncated)?;
    let id_len = first.leading_zeros() as usize + 1;
    if id_len > 4 {
        return Err(Error::Invalid("EBML ID longer than 4 bytes"));
    }
    let id = data
        .get(..id_len)
        .ok_or(Error::Truncated)?
        .iter()
        .fold(0, |n, &b| n << 8 | u32::from(b));
    let (size, size_len, unknown) = vint(&data[id_len..])?;
    Ok(Head {
        id,
        len: id_len + size_len,
        size: (!unknown).then_some(size),
    })
}

#[derive(Clone, Copy)]
pub(super) struct Element<'a> {
    pub(super) id: u32,
    pub(super) data: &'a [u8],
    /// File offset of `data`.
    pub(super) offset: u64,
}

impl<'a> Element<'a> {
    pub(super) fn children(self) -> impl Iterator<Item = Result<Element<'a>>> {
        let (mut rest, mut offset) = (self.data, self.offset);
        std::iter::from_fn(move || {
            if rest.is_empty() {
                return None;
            }
            let item = head(rest).and_then(|h| {
                let size = h.size.ok_or(Error::Unsupported(
                    "unknown-size element inside a block or header",
                ))?;
                let end = usize::try_from(size)
                    .ok()
                    .and_then(|s| s.checked_add(h.len))
                    .filter(|&end| end <= rest.len())
                    .ok_or(Error::Truncated)?;
                let child = Element {
                    id: h.id,
                    data: &rest[h.len..end],
                    offset: offset + h.len as u64,
                };
                rest = &rest[end..];
                offset += end as u64;
                Ok(child)
            });
            if item.is_err() {
                rest = &[];
            }
            Some(item)
        })
    }

    pub(super) fn child(self, id: u32) -> Result<Option<Element<'a>>> {
        for child in self.children() {
            let child = child?;
            if child.id == id {
                return Ok(Some(child));
            }
        }
        Ok(None)
    }

    pub(super) fn get(self, id: u32, name: &'static str) -> Result<Element<'a>> {
        self.child(id)?.ok_or(Error::Missing(name))
    }

    pub(super) fn uint(self, id: u32, default: u64) -> Result<u64> {
        self.child(id)?.map_or(Ok(default), |e| uint(e.data))
    }

    pub(super) fn range(self) -> Range<u64> {
        self.offset..self.offset + self.data.len() as u64
    }
}
