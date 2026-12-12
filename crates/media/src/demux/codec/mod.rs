//! Codec configuration checks. Only 8-bit 4:2:0 video and mono or stereo audio pass.
use super::{Error, Result};

mod aac;
mod avc;
mod opus;
mod vp9;

pub(super) use aac::aac;
pub(super) use avc::avc;
pub(super) use opus::{opus_head, opus_samples};
pub(super) use vp9::{vp9_codec, vp9_frame};

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn read(&mut self, n: u32) -> Result<u32> {
        let mut value = 0;
        for _ in 0..n {
            let byte = *self.data.get(self.at / 8).ok_or(Error::Truncated)?;
            value = value << 1 | u32::from(byte >> (7 - self.at % 8) & 1);
            self.at += 1;
        }
        Ok(value)
    }
}
