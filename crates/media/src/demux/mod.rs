//! Container indexes for browser playback: MP4 with H.264 and AAC-LC, WebM with VP9 and Opus.
//!
//! Readers never copy sample data. A [`Packet`] holds byte ranges into the original file, so a
//! host keeps the file in its own memory and passes in only what an index needs: the `moov` box
//! for MP4, or WebM elements as they stream past. [`Indexer`] asks for those ranges one at a time
//! for either container. [`Track::write_batch`] flattens packet metadata into one `f64` array per
//! call for a WASM boundary.
//!
//! Every reader rejects input outside its documented subset with [`Error::Unsupported`] instead
//! of guessing, except a sound track, which is left out and named in [`Movie::unsupported_audio`]
//! so the picture still plays. Track timelines start at zero. Keep preroll packets for decoding.
//! Clip decoded PCM to `[start, duration)` in track ticks, including the audible part of a packet
//! that straddles either end of an edit.

mod codec;
pub mod mp4;
mod playback;
mod track;
pub mod webm;

pub use track::{BATCH_STRIDE, MAX_PACKETS, Seek, Track};

use std::{fmt, ops::Range};

/// The first read, enough for an EBML and Segment header or several MP4 box headers.
const PROBE_BYTES: u64 = 4096;
/// The longest WebM prefix read before the Segment's contents.
const MAX_WEBM_PREFIX: u64 = 64 * 1024;
/// The largest `moov` box read whole. Two full tracks of indexed samples fit well within it.
const MAX_MOOV_BYTES: u64 = 256 * 1024 * 1024;
/// MP4 box headers are at most this long.
const BOX_HEADER_BYTES: u64 = 16;
const EBML_MAGIC: [u8; 4] = [0x1a, 0x45, 0xdf, 0xa3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The input ends inside a structure that the reader needs whole.
    Truncated,
    /// The input breaks the container or codec format.
    Invalid(&'static str),
    /// A required box or element is absent.
    Missing(&'static str),
    /// Well-formed input outside the supported subset.
    Unsupported(&'static str),
    /// Sound with no video track: an audio file, or a movie whose only track is sound.
    AudioOnly,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("truncated media container"),
            Self::Invalid(why) => write!(f, "invalid media container: {why}"),
            Self::Missing(what) => write!(f, "invalid media container: missing {what}"),
            Self::Unsupported(what) => write!(f, "unsupported media: {what}"),
            Self::AudioOnly => f.write_str("the file holds sound and no video track"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Avc,
    Aac,
    Vp9,
    Opus,
}

impl Codec {
    pub fn is_video(self) -> bool {
        matches!(self, Self::Avc | Self::Vp9)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub bytes: Range<u64>,
    /// The VP9 alpha plane, a second VP9 stream carried as WebM BlockAdditional ID 1.
    pub alpha: Option<Range<u64>>,
    /// Presentation time in track ticks.
    pub pts: i64,
    /// Ticks until the next presented packet. Video durations are nominal.
    pub duration: u32,
    /// Decoding can start here without earlier packets.
    pub key: bool,
}

/// A container's colour tags, as ISO/IEC 23091-2 code points. A tag is `None` when the container
/// leaves it out or marks it unspecified, so the decoder's reading of the bitstream applies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColorTags {
    pub primaries: Option<u8>,
    pub transfer: Option<u8>,
    pub matrix: Option<u8>,
    pub full_range: Option<bool>,
}

impl ColorTags {
    fn new(primaries: u64, transfer: u64, matrix: u64, full_range: Option<bool>) -> Self {
        // 2 is unspecified for every tag; 0 is reserved for primaries and transfer.
        let code = |value: u64, reserved: bool| {
            u8::try_from(value)
                .ok()
                .filter(|&v| v != 2 && !(reserved && v == 0))
        };
        Self {
            primaries: code(primaries, true),
            transfer: code(transfer, true),
            matrix: code(matrix, false),
            full_range,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Movie {
    pub video: Track,
    pub audio: Option<Track>,
    /// Why the first sound track was left out: it is well formed but outside the supported subset.
    pub unsupported_audio: Option<&'static str>,
    playback: playback::Playback,
}

impl Movie {
    fn new(video: Track, audio: Option<Track>) -> Result<Self> {
        let video = video.finish()?;
        Ok(Self {
            playback: playback::Playback::new(&video),
            video,
            unsupported_audio: None,
            audio: audio.map(Track::finish).transpose()?,
        })
    }
}

/// Indexes an MP4 (H.264, optional AAC-LC) or WebM (VP9 with optional alpha, optional Opus) file
/// from byte ranges that a host reads. The container is detected from the first bytes. MP4 reads
/// only top-level box headers and the `moov` box; WebM reads its elements in order and skips the
/// ones the index does not need.
///
/// Read at least [`Indexer::needed`] bytes starting at [`Indexer::position`] (fewer only at the
/// end of the file) and pass them to [`Indexer::feed`] until it returns the movie. Reading more is
/// allowed and saves round trips.
pub struct Indexer {
    file_len: u64,
    stage: Stage,
    need: u64,
}

enum Stage {
    /// Nothing read yet.
    Probe,
    /// Walking MP4 top-level boxes; the next header starts here.
    Mp4 {
        pos: u64,
    },
    /// The `moov` box spans `pos..end`.
    Moov {
        pos: u64,
        end: u64,
    },
    Webm(Box<webm::Reader>),
}

/// What [`Indexer::feed`] leaves.
pub enum Indexing {
    /// Feed the indexer again.
    More(Indexer),
    Done(Box<Movie>),
}

impl Indexer {
    pub fn new(file_len: u64) -> Self {
        Self {
            file_len,
            stage: Stage::Probe,
            need: PROBE_BYTES.min(file_len),
        }
    }

    /// The file offset where the next [`Indexer::feed`] input starts.
    pub fn position(&self) -> u64 {
        match &self.stage {
            Stage::Probe => 0,
            Stage::Mp4 { pos } | Stage::Moov { pos, .. } => *pos,
            Stage::Webm(reader) => reader.position(),
        }
    }

    /// The fewest bytes the next [`Indexer::feed`] uses.
    pub fn needed(&self) -> u64 {
        self.need
    }

    /// Indexes `data`, the file's bytes from [`Indexer::position`]. Bytes past the end of the file
    /// are ignored, and fewer than [`Indexer::needed`] change nothing.
    pub fn feed(mut self, data: &[u8]) -> Result<Indexing> {
        let base = self.position();
        let available = self.file_len - base;
        let data = &data[..data
            .len()
            .min(usize::try_from(available).unwrap_or(usize::MAX))];
        if (data.len() as u64) < self.need {
            return Ok(Indexing::More(self));
        }
        match std::mem::replace(&mut self.stage, Stage::Probe) {
            Stage::Probe if data.starts_with(&EBML_MAGIC) => {
                match webm::Reader::new(data, self.file_len) {
                    Ok(reader) => self.webm(Box::new(reader), base, data),
                    Err(Error::Truncated)
                        if (data.len() as u64) < self.file_len.min(MAX_WEBM_PREFIX) =>
                    {
                        let need = (self.need * 2).min(self.file_len).min(MAX_WEBM_PREFIX);
                        self.next(Stage::Probe, need)
                    }
                    Err(error) => Err(error),
                }
            }
            Stage::Probe if !is_iso_box(data, self.file_len) && is_audio_file(data) => {
                Err(Error::AudioOnly)
            }
            Stage::Probe => self.mp4(0, base, data),
            Stage::Mp4 { pos } => self.mp4(pos, base, data),
            Stage::Moov { pos, end } => self.moov(pos, end, base, data),
            Stage::Webm(reader) => self.webm(reader, base, data),
        }
    }

    fn next(self, stage: Stage, need: u64) -> Result<Indexing> {
        Ok(Indexing::More(Self {
            stage,
            need,
            ..self
        }))
    }

    /// Walks top-level boxes from `pos` until the `moov` box.
    fn mp4(self, mut pos: u64, base: u64, data: &[u8]) -> Result<Indexing> {
        loop {
            if pos >= self.file_len {
                return Err(Error::Missing("moov"));
            }
            let need = BOX_HEADER_BYTES.min(self.file_len - pos);
            let rest = slice_from(data, pos - base);
            if (rest.len() as u64) < need {
                return self.next(Stage::Mp4 { pos }, need);
            }
            let header = mp4::top_level(rest, pos, self.file_len)?;
            match &header.kind {
                b"moov" if header.end - pos > MAX_MOOV_BYTES => {
                    return Err(Error::Unsupported("moov box larger than 256 MiB"));
                }
                b"moov" => return self.moov(pos, header.end, base, data),
                b"moof" => return Err(Error::Unsupported("fragmented MP4")),
                _ => pos = header.end,
            }
        }
    }

    fn moov(self, pos: u64, end: u64, base: u64, data: &[u8]) -> Result<Indexing> {
        let size = end - pos;
        match slice_from(data, pos - base).get(..size as usize) {
            Some(moov) => Ok(Indexing::Done(Box::new(mp4::open_movie(
                moov,
                self.file_len,
            )?))),
            None => self.next(Stage::Moov { pos, end }, size),
        }
    }

    fn webm(self, mut reader: Box<webm::Reader>, base: u64, data: &[u8]) -> Result<Indexing> {
        match reader.feed(slice_from(data, reader.position() - base))? {
            webm::Progress::Done => Ok(Indexing::Done(Box::new(reader.finish()?))),
            webm::Progress::Need(need) => {
                let need = need.min(self.file_len.saturating_sub(reader.position()));
                self.next(Stage::Webm(reader), need)
            }
        }
    }
}

/// Whether `head` starts with a top-level ISO box header: a size that fits the file and a printable
/// type. A movie can begin with any box, of any size, so this is checked before audio signatures.
fn is_iso_box(head: &[u8], file_len: u64) -> bool {
    let (Some(size), Some(kind)) = (head.get(..4), head.get(4..8)) else {
        return false;
    };
    let size = u64::from(u32::from_be_bytes([size[0], size[1], size[2], size[3]]));
    (size <= 1 || (8..=file_len).contains(&size)) && kind.iter().all(|b| (32..=126).contains(b))
}

/// Whether `head` starts a WAV, FLAC, MP3 or ADTS AAC file, or an Ogg file whose first stream
/// is Opus, Vorbis or FLAC: files that hold sound and no picture.
fn is_audio_file(head: &[u8]) -> bool {
    let ogg_codec = slice_from(head, 28);
    let wav = head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WAVE");
    let ogg = head.starts_with(b"OggS")
        && [&b"OpusHead"[..], b"\x01vorbis", b"\x7fFLAC"]
            .iter()
            .any(|magic| ogg_codec.starts_with(magic));
    // An MPEG audio or ADTS frame header.
    let frame_sync = matches!(head, [0xff, second, ..] if second & 0xe0 == 0xe0);
    wav || ogg || frame_sync || head.starts_with(b"fLaC") || head.starts_with(b"ID3")
}

fn slice_from(data: &[u8], at: u64) -> &[u8] {
    usize::try_from(at)
        .ok()
        .and_then(|at| data.get(at..))
        .unwrap_or_default()
}

fn array<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N]> {
    data.get(at..)
        .and_then(|rest| rest.first_chunk::<N>())
        .copied()
        .ok_or(Error::Truncated)
}

/// `value * to / from`, rounded half away from zero.
fn rescale(value: i64, to: u64, from: u64) -> Result<i64> {
    let scaled = i128::from(value) * i128::from(to);
    let from = i128::from(from);
    if from == 0 {
        return Err(Error::Invalid("zero timescale"));
    }
    i64::try_from((scaled + scaled.signum() * (from / 2)) / from)
        .map_err(|_| Error::Invalid("timestamp out of range"))
}
