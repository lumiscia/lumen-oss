use super::Bits;
use crate::demux::{Error, Result};

/// The first VP9 frame in a packet, which is the shown keyframe for a sync packet.
pub(in crate::demux) struct Vp9Frame {
    pub key: bool,
    pub profile: u32,
}

/// Reads a VP9 uncompressed header far enough to identify keyframes and the profile.
pub(in crate::demux) fn vp9_frame(packet: &[u8]) -> Result<Vp9Frame> {
    let mut bits = Bits {
        data: packet,
        at: 0,
    };
    if bits.read(2)? != 2 {
        return Err(Error::Invalid("VP9 frame marker"));
    }
    let low = bits.read(1)?;
    let profile = bits.read(1)? << 1 | low;
    if profile == 3 && bits.read(1)? != 0 {
        return Err(Error::Invalid("VP9 reserved bit"));
    }
    let shown_existing = bits.read(1)? == 1;
    let key = !shown_existing && bits.read(1)? == 0;
    if key {
        bits.read(2)?;
        if bits.read(24)? != 0x49_83_42 {
            return Err(Error::Invalid("VP9 sync code"));
        }
    }
    Ok(Vp9Frame { key, profile })
}

/// `vp09.PP.LL.DD` for profile 0, 8-bit. The level comes from the WebM CodecPrivate when present,
/// else the smallest level that fits the picture size and rate.
pub(in crate::demux) fn vp9_codec(
    private: &[u8],
    width: u32,
    height: u32,
    fps: f64,
) -> Result<String> {
    let mut level = None;
    let mut rest = private;
    while let [id, len, tail @ ..] = rest {
        let value = tail.get(..usize::from(*len)).ok_or(Error::Truncated)?;
        match (id, value) {
            (1, [profile]) if *profile != 0 => {
                return Err(Error::Unsupported("VP9 profiles other than 0"));
            }
            (2, [l]) => level = Some(*l),
            (3, [depth]) if *depth != 8 => {
                return Err(Error::Unsupported("VP9 bit depths other than 8"));
            }
            (4, [chroma]) if *chroma > 1 => {
                return Err(Error::Unsupported("VP9 chroma other than 4:2:0"));
            }
            _ => {}
        }
        rest = &tail[value.len()..];
    }
    let level = level.unwrap_or_else(|| {
        let size = u64::from(width) * u64::from(height);
        let rate = size as f64 * fps;
        const LEVELS: [(u8, u64, f64); 14] = [
            (10, 36_864, 829_440.0),
            (11, 73_728, 2_764_800.0),
            (20, 122_880, 4_608_000.0),
            (21, 245_760, 9_216_000.0),
            (30, 552_960, 20_736_000.0),
            (31, 983_040, 36_864_000.0),
            (40, 2_228_224, 83_558_400.0),
            (41, 2_228_224, 160_432_128.0),
            (50, 8_912_896, 311_951_360.0),
            (51, 8_912_896, 588_251_136.0),
            (52, 8_912_896, 1_176_502_272.0),
            (60, 35_651_584, 1_176_502_272.0),
            (61, 35_651_584, 2_353_004_544.0),
            (62, 35_651_584, 4_706_009_088.0),
        ];
        LEVELS
            .iter()
            .find(|&&(_, max_size, max_rate)| size <= max_size && rate <= max_rate)
            .map_or(62, |l| l.0)
    });
    Ok(format!("vp09.00.{level:02}.08"))
}
