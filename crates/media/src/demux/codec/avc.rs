use crate::demux::{Error, Result, array};

/// Checks an `avcC` record and returns its codec string.
pub(in crate::demux) fn avc(config: &[u8]) -> Result<String> {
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
