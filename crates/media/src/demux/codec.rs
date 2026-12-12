//! Codec configuration checks. Only 8-bit 4:2:0 video and mono or stereo audio pass.
use super::{Error, Result, array};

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

/// Checks an `avcC` record and returns its codec string.
pub(super) fn avc(config: &[u8]) -> Result<String> {
    let [version, profile, compatibility, level, length, sps] = array(config, 0)?;
    if version != 1 {
        return Err(Error::Invalid("avcC version"));
    }
    if length & 3 == 2 {
        return Err(Error::Invalid("three-byte AVC NAL lengths"));
    }
    if !matches!(profile, 66 | 77 | 100) {
        return Err(Error::Unsupported(
            "H.264 profiles other than Baseline, Main and High",
        ));
    }
    let pps = parameter_sets(config, 6, sps & 31)?;
    parameter_sets(config, pps + 1, *config.get(pps).ok_or(Error::Truncated)?)?;
    Ok(format!("avc1.{profile:02x}{compatibility:02x}{level:02x}"))
}

/// Returns the offset after `count` length-prefixed parameter sets.
fn parameter_sets(config: &[u8], mut at: usize, count: u8) -> Result<usize> {
    if count == 0 {
        return Err(Error::Invalid("avcC without parameter sets"));
    }
    for _ in 0..count {
        let size = usize::from(u16::from_be_bytes(array(config, at)?));
        if size == 0 {
            return Err(Error::Invalid("empty AVC parameter set"));
        }
        at += 2 + size;
        if at > config.len() {
            return Err(Error::Truncated);
        }
    }
    Ok(at)
}

/// Checks an AudioSpecificConfig and returns its sample rate and channel count.
pub(super) fn aac(config: &[u8]) -> Result<(u32, u32)> {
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

pub(super) struct OpusHead {
    pub channels: u32,
    pub pre_skip: u32,
}

/// RFC 7845 §5.1, channel mapping family 0.
pub(super) fn opus_head(head: &[u8]) -> Result<OpusHead> {
    if !head.starts_with(b"OpusHead") || head.len() < 19 {
        return Err(Error::Invalid("OpusHead"));
    }
    if head[8] >> 4 != 0 {
        return Err(Error::Unsupported("OpusHead major version"));
    }
    let channels = u32::from(head[9]);
    if head[18] != 0 || !(1..=2).contains(&channels) {
        return Err(Error::Unsupported("Opus other than mono or stereo"));
    }
    Ok(OpusHead {
        channels,
        pre_skip: u16::from_le_bytes([head[10], head[11]]).into(),
    })
}

/// Samples at 48 kHz in one Opus packet, from RFC 6716 §3.1.
pub(super) fn opus_samples(packet: &[u8]) -> Result<u32> {
    let toc = *packet.first().ok_or(Error::Invalid("empty Opus packet"))?;
    let config = toc >> 3;
    let per_frame = match config {
        0..=11 => [480, 960, 1920, 2880][usize::from(config & 3)],
        12..=15 => 480 << (config & 1),
        _ => 120 << (config & 3),
    };
    let frames = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => u32::from(packet.get(1).ok_or(Error::Truncated)? & 63),
    };
    let total = frames * per_frame;
    if !(1..=5760).contains(&total) {
        return Err(Error::Invalid("Opus packet duration"));
    }
    Ok(total)
}

/// The first VP9 frame in a packet, which is the shown keyframe for a sync packet.
pub(super) struct Vp9Frame {
    pub key: bool,
    pub profile: u32,
}

/// Reads a VP9 uncompressed header far enough to identify keyframes and the profile.
pub(super) fn vp9_frame(packet: &[u8]) -> Result<Vp9Frame> {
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
pub(super) fn vp9_codec(private: &[u8], width: u32, height: u32, fps: f64) -> Result<String> {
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
