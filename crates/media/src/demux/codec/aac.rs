use super::Bits;
use crate::demux::{Error, Result};

/// Checks an AudioSpecificConfig and returns its sample rate and channel count.
pub(in crate::demux) fn aac(config: &[u8]) -> Result<(u32, u32)> {
    let mut bits = Bits {
        data: config,
        at: 0,
    };
    let mut object = bits.read(5)?;
    if object == 31 {
        object = 32 + bits.read(6)?;
    }
    if object != 2 {
        return Err(Error::Unsupported("AAC other than AAC-LC"));
    }
    let rate = match bits.read(4)? {
        15 => bits.read(24)?,
        index => *[
            96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
        ]
        .get(index as usize)
        .ok_or(Error::Invalid("AAC sample rate index"))?,
    };
    let channels = bits.read(4)?;
    if !(1..=2).contains(&channels) {
        return Err(Error::Unsupported("AAC other than mono or stereo"));
    }
    if bits.read(1)? != 0 {
        return Err(Error::Unsupported("AAC with 960-sample frames"));
    }
    if rate == 0 {
        return Err(Error::Invalid("AAC sample rate"));
    }
    Ok((rate, channels))
}
