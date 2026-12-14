use super::OPUS_RATE;
use super::ebml::{Element, uint};
use crate::demux::{Codec, ColorTags, Error, Result, Track, codec};

pub(super) struct Info {
    /// Nanoseconds per raw timestamp unit.
    pub(super) scale: u64,
    pub(super) duration: Option<f64>,
}

pub(super) fn info(element: Element) -> Result<Info> {
    let scale = element.uint(0x2a_d7b1, 1_000_000)?;
    if scale == 0 {
        return Err(Error::Invalid("zero TimestampScale"));
    }
    let duration = match element.child(0x4489)?.map(|e| e.data) {
        None => None,
        Some(&[a, b, c, d]) => Some(f64::from(f32::from_be_bytes([a, b, c, d]))),
        Some(&[a, b, c, d, e, f, g, h]) => Some(f64::from_be_bytes([a, b, c, d, e, f, g, h])),
        Some(_) => return Err(Error::Invalid("Duration size")),
    };
    Ok(Info {
        scale,
        duration: duration.filter(|d| d.is_finite() && *d > 0.0),
    })
}

pub(super) struct VideoEntry {
    pub(super) number: u64,
    pub(super) track: Track,
    pub(super) private: Vec<u8>,
    pub(super) default_ns: u64,
}

pub(super) struct AudioEntry {
    pub(super) number: u64,
    pub(super) track: Track,
    pub(super) delay_ns: Option<u64>,
    pub(super) pre_skip: u32,
    pub(super) preroll_ns: u64,
}

pub(super) struct Entries {
    pub(super) video: VideoEntry,
    pub(super) audio: Option<AudioEntry>,
    /// Why the first enabled audio track can't be indexed, when it is well formed but unsupported.
    pub(super) unsupported_audio: Option<&'static str>,
}

impl Entries {
    pub(super) fn parse(element: Element) -> Result<Self> {
        let (mut video, mut audio, mut unsupported_audio) = (None, None, None);
        for entry in element.children() {
            let entry = entry?;
            if entry.id != 0xae || entry.uint(0xb9, 1)? == 0 {
                continue;
            }
            let kind = entry.uint(0x83, 0)?;
            let wanted = match kind {
                1 => video.is_none(),
                2 => audio.is_none() && unsupported_audio.is_none(),
                _ => false,
            };
            if !wanted {
                continue;
            }
            let number = entry.uint(0xd7, 0)?;
            if number == 0 {
                return Err(Error::Invalid("zero TrackNumber"));
            }
            let codec_id = entry.get(0x86, "CodecID")?.data;
            let private = entry.child(0x63a2)?.map_or(&[][..], |e| e.data);
            if kind == 2 {
                let mut delay_ns = None;
                let mut preroll_ns = 80_000_000;
                let mut encoded = false;
                for field in entry.children() {
                    let field = field?;
                    match field.id {
                        0x56aa => delay_ns = Some(uint(field.data)?),
                        0x56bb => preroll_ns = uint(field.data)?,
                        0x6d80 => encoded = true,
                        _ => {}
                    }
                }
                if encoded {
                    unsupported_audio = Some("compressed or encrypted WebM tracks");
                    continue;
                }
                if codec_id != b"A_OPUS" {
                    unsupported_audio = Some("WebM audio other than Opus");
                    continue;
                }
                match AudioEntry::opus(number, private, delay_ns, preroll_ns) {
                    Ok(entry) => audio = Some(entry),
                    Err(Error::Unsupported(reason)) => unsupported_audio = Some(reason),
                    Err(error) => return Err(error),
                }
            } else {
                if entry.child(0x6d80)?.is_some() {
                    return Err(Error::Unsupported("compressed or encrypted WebM tracks"));
                }
                if codec_id != b"V_VP9" {
                    return Err(Error::Unsupported("WebM video other than VP9"));
                }
                let settings = entry.get(0xe0, "Video")?;
                let mut track = Track::new(Codec::Vp9, 0);
                let size = |id, name| {
                    settings
                        .get(id, name)
                        .and_then(|e| uint(e.data))
                        .and_then(|v| u32::try_from(v).map_err(|_| Error::Invalid("video size")))
                };
                let width = size(0xb0, "PixelWidth")?;
                let height = size(0xba, "PixelHeight")?;
                if width == 0 || height == 0 {
                    return Err(Error::Invalid("zero video size"));
                }
                // Every DisplayUnit but 4 (unknown) makes DisplayWidth to DisplayHeight the aspect.
                let (aspect_width, aspect_height) = match settings.uint(0x54b2, 0)? {
                    0..=3 => (
                        settings.uint(0x54b0, width.into())?,
                        settings.uint(0x54ba, height.into())?,
                    ),
                    _ => (0, 0),
                };
                track.set_size(width, height, aspect_width, aspect_height);
                if let Some(colour) = settings.child(0x55b0)? {
                    let full_range = match colour.uint(0x55b9, 0)? {
                        1 => Some(false),
                        2 => Some(true),
                        _ => None,
                    };
                    track.color = ColorTags::new(
                        colour.uint(0x55bb, 2)?,
                        colour.uint(0x55ba, 2)?,
                        colour.uint(0x55b1, 2)?,
                        full_range,
                    );
                }
                track.alpha = settings.uint(0x53c0, 0)? == 1;
                video = Some(VideoEntry {
                    number,
                    track,
                    private: private.to_vec(),
                    default_ns: entry.uint(0x23_e383, 0)?,
                });
            }
        }
        let video = video.ok_or(if audio.is_some() || unsupported_audio.is_some() {
            Error::AudioOnly
        } else {
            Error::Missing("video track")
        })?;
        Ok(Entries {
            video,
            audio,
            unsupported_audio,
        })
    }
}

impl AudioEntry {
    fn opus(number: u64, private: &[u8], delay_ns: Option<u64>, preroll_ns: u64) -> Result<Self> {
        let head = codec::opus_head(private)?;
        let mut track = Track::new(Codec::Opus, OPUS_RATE);
        track.codec_string = "opus".into();
        track.config = private.to_vec();
        track.channels = head.channels;
        track.sample_rate = OPUS_RATE;
        Ok(AudioEntry {
            number,
            track,
            delay_ns,
            pre_skip: head.pre_skip,
            preroll_ns,
        })
    }
}
