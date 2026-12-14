use super::mp4::{self, MoovSearch};
use super::playback::Playback;
use super::{Error, Result, Track, slice_from, webm};

/// The first read, enough for an EBML and Segment header or several MP4 box headers.
const PROBE_BYTES: u64 = 4096;
/// The longest WebM prefix read before the Segment's contents.
const MAX_WEBM_PREFIX: u64 = 64 * 1024;
/// The largest `moov` box read whole. Two full tracks of indexed samples fit well within it.
const MAX_MOOV_BYTES: u64 = 256 * 1024 * 1024;
const EBML_MAGIC: [u8; 4] = [0x1a, 0x45, 0xdf, 0xa3];

/// A movie's sound, beside its picture.
#[derive(Clone, Debug)]
pub enum AudioTrack<T = Track> {
    /// The first enabled sound track.
    Present(T),
    /// Why the first enabled sound track was left out: it is well formed but outside the
    /// supported subset.
    Unsupported(&'static str),
    /// No enabled sound track, or one with nothing to play inside the presentation.
    None,
}

impl<T> AudioTrack<T> {
    pub fn track(&self) -> Option<&T> {
        match self {
            Self::Present(track) => Some(track),
            _ => None,
        }
    }

    pub fn unsupported(&self) -> Option<&'static str> {
        match self {
            Self::Unsupported(reason) => Some(reason),
            _ => None,
        }
    }

    pub(super) fn try_map<U>(self, map: impl FnOnce(T) -> Result<U>) -> Result<AudioTrack<U>> {
        Ok(match self {
            Self::Present(track) => AudioTrack::Present(map(track)?),
            Self::Unsupported(reason) => AudioTrack::Unsupported(reason),
            Self::None => AudioTrack::None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Movie {
    pub video: Track,
    pub audio: AudioTrack,
    pub(super) playback: Playback,
}

impl Movie {
    pub(super) fn new(video: Track, audio: AudioTrack) -> Result<Self> {
        let video = video.finish()?;
        Ok(Self {
            playback: Playback::new(&video),
            video,
            audio: audio.try_map(Track::finish)?,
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
            Stage::Probe => self.mp4(0, data),
            Stage::Mp4 { pos } => self.mp4(pos, data),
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

    /// Walks top-level boxes from `pos`, where `data` starts, until the `moov` box.
    fn mp4(self, pos: u64, data: &[u8]) -> Result<Indexing> {
        match mp4::find_moov(data, pos, self.file_len)? {
            MoovSearch::Found(moov) if moov.end - moov.start > MAX_MOOV_BYTES => {
                Err(Error::Unsupported("moov box larger than 256 MiB"))
            }
            MoovSearch::Found(moov) => self.moov(moov.start, moov.end, pos, data),
            MoovSearch::Read { pos, len } => self.next(Stage::Mp4 { pos }, len),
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
