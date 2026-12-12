use super::boxes::{children, get, word};
use crate::demux::{Codec, ColorTags, Error, Result, Track, array, codec, rescale};

/// `mvhd` and `mdhd` share their layout up to the timescale.
pub(super) fn timescale(full_box: &[u8]) -> Result<u32> {
    let at = if full_box.first() == Some(&1) { 20 } else { 12 };
    match word(full_box, at)? {
        0 => Err(Error::Invalid("zero timescale")),
        scale => Ok(scale),
    }
}

pub(super) fn rotation(tkhd: &[u8]) -> Result<u32> {
    let at = if tkhd.first() == Some(&1) { 52 } else { 40 };
    let entry = |i: usize| word(tkhd, at + 4 * i).map(|v| v as i32);
    const ONE: i32 = 0x10000;
    const MINUS: i32 = -ONE;
    match (entry(0)?, entry(1)?, entry(3)?, entry(4)?) {
        (ONE, 0, 0, ONE) => Ok(0),
        (0, ONE, MINUS, 0) => Ok(90),
        (MINUS, 0, 0, MINUS) => Ok(180),
        (0, MINUS, ONE, 0) => Ok(270),
        _ => Err(Error::Unsupported(
            "track matrices other than quarter-turn rotations",
        )),
    }
}

pub(super) fn describe(stsd: &[u8], video: bool, scale: u32) -> Result<Track> {
    if word(stsd, 4)? != 1 {
        return Err(Error::Unsupported("several sample descriptions in a track"));
    }
    let (kind, entry) = children(stsd.get(8..).ok_or(Error::Truncated)?)
        .next()
        .ok_or(Error::Missing("sample description"))??;
    match (&kind, video) {
        (b"avc1", true) => {
            let mut track = Track::new(Codec::Avc, scale);
            let width: u32 = u16::from_be_bytes(array(entry, 24)?).into();
            let height: u32 = u16::from_be_bytes(array(entry, 26)?).into();
            if width == 0 || height == 0 {
                return Err(Error::Invalid("zero video size"));
            }
            let boxes = entry.get(78..).ok_or(Error::Truncated)?;
            let config = get(boxes, b"avcC")?;
            track.codec_string = codec::avc(config)?;
            track.config = config.to_vec();
            let (aspect, color) = picture_boxes(boxes);
            let (h_spacing, v_spacing) = aspect.unwrap_or((1, 1));
            track.set_size(
                width,
                height,
                u64::from(width) * u64::from(h_spacing),
                u64::from(height) * u64::from(v_spacing),
            );
            track.color = color;
            Ok(track)
        }
        (b"avc3", true) => Err(Error::Unsupported(
            "H.264 with in-band parameter sets (avc3)",
        )),
        (b"encv" | b"enca", _) => Err(Error::Unsupported("encrypted MP4 tracks")),
        (_, true) => Err(Error::Unsupported("MP4 video other than H.264")),
        (b"mp4a", false) => {
            // QuickTime sound descriptions grow with their version.
            let boxes = match u16::from_be_bytes(array(entry, 8)?) {
                0 => 28,
                1 => 44,
                2 => 64,
                _ => return Err(Error::Unsupported("QuickTime sound description version")),
            };
            let esds = get(entry.get(boxes..).ok_or(Error::Truncated)?, b"esds")?;
            let config = decoder_config(esds.get(4..).ok_or(Error::Truncated)?)?;
            let (rate, channels) = codec::aac(config)?;
            let mut track = Track::new(Codec::Aac, scale);
            track.codec_string = "mp4a.40.2".into();
            track.config = config.to_vec();
            track.sample_rate = rate;
            track.channels = channels;
            // One AAC frame of overlap.
            track.preroll = rescale(1024, scale.into(), rate.into())?;
            Ok(track)
        }
        (_, false) => Err(Error::Unsupported("MP4 audio other than AAC")),
    }
}

/// The pixel aspect ratio from `pasp` and the colour tags from the first `nclx` or `nclc` `colr`
/// box in a visual sample entry. Other colour boxes, such as ICC profiles, and boxes too short to
/// read are passed over, as is anything after a malformed box.
fn picture_boxes(boxes: &[u8]) -> (Option<(u32, u32)>, ColorTags) {
    let (mut aspect, mut color) = (None, None);
    for (kind, payload) in children(boxes).map_while(Result::ok) {
        match &kind {
            b"pasp" if aspect.is_none() => {
                aspect = word(payload, 0).ok().zip(word(payload, 4).ok());
            }
            b"colr" if color.is_none() => {
                let tag = |at| array::<2>(payload, at).map(|b| u64::from(u16::from_be_bytes(b)));
                let full_range = match payload.get(..4) {
                    Some(b"nclx") => payload.get(10).map(|flags| flags & 0x80 != 0),
                    Some(b"nclc") => None,
                    _ => continue,
                };
                if let (Ok(primaries), Ok(transfer), Ok(matrix)) = (tag(4), tag(6), tag(8)) {
                    color = Some(ColorTags::new(primaries, transfer, matrix, full_range));
                }
            }
            _ => {}
        }
    }
    (aspect, color.unwrap_or_default())
}

/// The DecoderSpecificInfo of an MPEG-4 audio ES_Descriptor, ISO/IEC 14496-1 §7.2.6.
fn decoder_config(es: &[u8]) -> Result<&[u8]> {
    let es = descriptor(es, 3)?;
    let flags = *es.get(2).ok_or(Error::Truncated)?;
    let mut at = 3;
    if flags & 0x80 != 0 {
        at += 2;
    }
    if flags & 0x40 != 0 {
        at += 1 + usize::from(*es.get(at).ok_or(Error::Truncated)?);
    }
    if flags & 0x20 != 0 {
        at += 2;
    }
    let config = descriptor(es.get(at..).ok_or(Error::Truncated)?, 4)?;
    if config.first() != Some(&0x40) {
        return Err(Error::Unsupported("MP4 audio other than MPEG-4 AAC"));
    }
    descriptor(config.get(13..).ok_or(Error::Truncated)?, 5)
}

fn descriptor(data: &[u8], tag: u8) -> Result<&[u8]> {
    if data.first() != Some(&tag) {
        return Err(Error::Invalid("ES descriptor tag"));
    }
    let mut size = 0;
    for i in 1..=4 {
        let byte = *data.get(i).ok_or(Error::Truncated)?;
        size = size << 7 | usize::from(byte & 127);
        if byte < 128 {
            return data.get(i + 1..i + 1 + size).ok_or(Error::Truncated);
        }
    }
    Err(Error::Invalid("ES descriptor size"))
}
