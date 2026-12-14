use crate::demux::{Error, Result};

pub(in crate::demux) struct OpusHead {
    pub channels: u32,
    pub pre_skip: u32,
}

/// RFC 7845 §5.1, channel mapping family 0.
pub(in crate::demux) fn opus_head(head: &[u8]) -> Result<OpusHead> {
    if !head.starts_with(b"OpusHead") || head.len() < 19 {
        return Err(Error::Invalid("OpusHead"));
    }
    if head[8] >> 4 != 0 {
        return Err(Error::Unsupported("OpusHead major version"));
    }
    let channels = u32::from(head[9]);
    let valid_channels = match head[18] {
        0 => channels <= 2,
        1 => channels <= 8,
        // RFC 8486 §3.3 permits an ambisonic order plus optional stereo.
        2 | 3 => (1..=15).any(|n| channels == n * n || channels == n * n + 2),
        _ => true,
    };
    if channels == 0 || !valid_channels {
        return Err(Error::Invalid("OpusHead channel count"));
    }
    if head[18] != 0 {
        let [streams, coupled, mapping @ ..] = &head[19..] else {
            return Err(Error::Invalid("OpusHead channel mapping"));
        };
        let decoded = usize::from(*streams) + usize::from(*coupled);
        let count = usize::from(head[9]);
        let valid = match head[18] {
            // RFC 8486 §3.2 stores a matrix of 16-bit coefficients.
            3 => mapping.len() >= 2 * count * decoded,
            1 | 2 | 255 => mapping
                .get(..count)
                .is_some_and(|map| map.iter().all(|&ch| ch == 255 || usize::from(ch) < decoded)),
            _ => return Err(Error::Unsupported("Opus channel mapping family")),
        };
        if *streams == 0 || coupled > streams || decoded > 255 || !valid {
            return Err(Error::Invalid("OpusHead channel mapping"));
        }
        return Err(Error::Unsupported("Opus other than mono or stereo"));
    }
    Ok(OpusHead {
        channels,
        pre_skip: u16::from_le_bytes([head[10], head[11]]).into(),
    })
}

/// Samples at 48 kHz in one Opus packet, from RFC 6716 §3.1.
pub(in crate::demux) fn opus_samples(packet: &[u8]) -> Result<u32> {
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
