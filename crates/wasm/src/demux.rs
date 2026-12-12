//! Container indexes for browser decoding. JS keeps the compressed file and passes in only the
//! byte ranges an index asks for; packets come back as file offsets and microsecond times, so no
//! decoded pixels or PCM cross the boundary. WebM input can include compressed payloads.

use lumen_media::demux::{BATCH_STRIDE, Error, Movie, Seek, Track, mp4, webm};
use wasm_bindgen::prelude::*;

/// The first read, enough for an EBML and Segment header or several MP4 box headers.
const PROBE_BYTES: u64 = 4096;
/// The longest WebM prefix read before the Segment's contents.
const MAX_WEBM_PREFIX: u64 = 64 * 1024;
/// The largest `moov` box read whole. Two full tracks of indexed samples fit well within it.
const MAX_MOOV_BYTES: u64 = 256 * 1024 * 1024;
/// MP4 box headers are at most this long.
const BOX_HEADER_BYTES: u64 = 16;
const EBML_MAGIC: [u8; 4] = [0x1a, 0x45, 0xdf, 0xa3];

const _: () = assert!(BATCH_STRIDE == 7, "update the MediaIndex::write_batch docs");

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
    Done(Box<Movie>),
    Failed,
}

/// Indexes an MP4 (H.264, optional AAC-LC) or WebM (VP9 with optional alpha, optional Opus) file
/// from byte ranges that JS reads. The container is detected from the first bytes. MP4 reads only
/// top-level box headers and the `moov` box; WebM reads its elements in order and skips the ones
/// the index does not need.
///
/// Until `feed` returns true, read at least `needed()` bytes starting at `position()` (fewer only
/// at the end of the file) and pass them to `feed`; reading more is allowed and saves round
/// trips. Then call `finish`. A malformed or unsupported file leaves the indexer failed.
#[wasm_bindgen]
pub struct MediaIndexer {
    file_len: u64,
    stage: Stage,
    need: u64,
}

#[wasm_bindgen]
impl MediaIndexer {
    #[wasm_bindgen(constructor)]
    pub fn new(file_length: f64) -> Result<MediaIndexer, JsError> {
        let file_len = offset(file_length)
            .ok_or_else(|| JsError::new("file length must be a safe non-negative integer"))?;
        Ok(Self {
            file_len,
            stage: Stage::Probe,
            need: PROBE_BYTES.min(file_len),
        })
    }

    /// The file offset where the next `feed` input starts.
    pub fn position(&self) -> f64 {
        self.pos() as f64
    }

    /// The fewest bytes the next `feed` accepts. Zero once indexing is done.
    pub fn needed(&self) -> f64 {
        self.need as f64
    }

    /// Indexes `data`, the file's bytes from `position()`. Returns true when `finish` is ready.
    pub fn feed(&mut self, data: &[u8]) -> Result<bool, JsError> {
        let base = match &self.stage {
            Stage::Done(_) => return Err(JsError::new("the media index is already complete")),
            Stage::Failed => return Err(JsError::new("the media indexer failed earlier")),
            _ => self.pos(),
        };
        let available = self.file_len - base;
        let data = &data[..data
            .len()
            .min(usize::try_from(available).unwrap_or(usize::MAX))];
        if (data.len() as u64) < self.need {
            return Err(JsError::new(&format!(
                "expected at least {} bytes at offset {base}, got {}",
                self.need,
                data.len()
            )));
        }
        let stage = std::mem::replace(&mut self.stage, Stage::Failed);
        let (stage, need) = self.advance(stage, base, data).map_err(js_error)?;
        self.stage = stage;
        self.need = need;
        Ok(matches!(self.stage, Stage::Done(_)))
    }

    /// The finished index. Throws before `feed` returns true.
    pub fn finish(self) -> Result<MediaIndex, JsError> {
        match self.stage {
            Stage::Done(movie) => Ok(MediaIndex(*movie)),
            _ => Err(JsError::new("the media index is not complete")),
        }
    }
}

impl MediaIndexer {
    fn pos(&self) -> u64 {
        match &self.stage {
            Stage::Probe => 0,
            Stage::Mp4 { pos } | Stage::Moov { pos, .. } => *pos,
            Stage::Webm(reader) => reader.position(),
            Stage::Done(_) | Stage::Failed => self.file_len,
        }
    }

    fn advance(&self, stage: Stage, base: u64, data: &[u8]) -> Result<(Stage, u64), Error> {
        match stage {
            Stage::Probe if data.starts_with(&EBML_MAGIC) => {
                match webm::Reader::new(data, self.file_len) {
                    Ok(reader) => self.webm(Box::new(reader), base, data),
                    Err(Error::Truncated)
                        if (data.len() as u64) < self.file_len.min(MAX_WEBM_PREFIX) =>
                    {
                        let need = (self.need * 2).min(self.file_len).min(MAX_WEBM_PREFIX);
                        Ok((Stage::Probe, need))
                    }
                    Err(error) => Err(error),
                }
            }
            Stage::Probe => self.mp4(0, base, data),
            Stage::Mp4 { pos } => self.mp4(pos, base, data),
            Stage::Moov { pos, end } => self.moov(pos, end, base, data),
            Stage::Webm(reader) => self.webm(reader, base, data),
            Stage::Done(_) | Stage::Failed => unreachable!("feed rejects finished indexers"),
        }
    }

    /// Walks top-level boxes from `pos` until the `moov` box.
    fn mp4(&self, mut pos: u64, base: u64, data: &[u8]) -> Result<(Stage, u64), Error> {
        loop {
            if pos >= self.file_len {
                return Err(Error::Missing("moov"));
            }
            let need = BOX_HEADER_BYTES.min(self.file_len - pos);
            let rest = slice_from(data, pos - base);
            if (rest.len() as u64) < need {
                return Ok((Stage::Mp4 { pos }, need));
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

    fn moov(&self, pos: u64, end: u64, base: u64, data: &[u8]) -> Result<(Stage, u64), Error> {
        let size = end - pos;
        match slice_from(data, pos - base).get(..size as usize) {
            Some(moov) => Ok((
                Stage::Done(Box::new(mp4::open_movie(moov, self.file_len)?)),
                0,
            )),
            None => Ok((Stage::Moov { pos, end }, size)),
        }
    }

    fn webm(
        &self,
        mut reader: Box<webm::Reader>,
        base: u64,
        data: &[u8],
    ) -> Result<(Stage, u64), Error> {
        match reader.feed(slice_from(data, reader.position() - base))? {
            webm::Progress::Done => Ok((Stage::Done(Box::new(reader.finish()?)), 0)),
            webm::Progress::Need(need) => {
                let need = need.min(self.file_len.saturating_sub(reader.position()));
                Ok((Stage::Webm(reader), need))
            }
        }
    }
}

/// An indexed movie: one video track and an optional audio track. Times are microseconds from the
/// start of the presentation. Methods taking `audio` read the audio track when it is true and
/// throw when the movie has none.
#[wasm_bindgen]
pub struct MediaIndex(Movie);

#[wasm_bindgen]
impl MediaIndex {
    pub fn fps(&self) -> f64 {
        self.0.fps()
    }

    pub fn frames(&self) -> u32 {
        self.0.frames()
    }

    /// Coded width, before rotation.
    pub fn width(&self) -> u32 {
        self.0.video.width
    }

    /// Coded height, before rotation.
    pub fn height(&self) -> u32 {
        self.0.video.height
    }

    /// Display width before rotation, after the container's pixel aspect ratio. One side of the
    /// coded size grows to reach that ratio; square pixels keep the coded size.
    #[wasm_bindgen(js_name = displayWidth)]
    pub fn display_width(&self) -> u32 {
        self.0.video.display_width
    }

    /// Display height before rotation, after the container's pixel aspect ratio.
    #[wasm_bindgen(js_name = displayHeight)]
    pub fn display_height(&self) -> u32 {
        self.0.video.display_height
    }

    /// Clockwise display rotation in degrees: 0, 90, 180 or 270.
    pub fn rotation(&self) -> u32 {
        self.0.video.rotation
    }

    /// The container's colour primaries as a WebCodecs `VideoColorPrimaries`. Undefined when the
    /// container leaves them unspecified or names primaries WebCodecs has no value for.
    #[wasm_bindgen(js_name = colorPrimaries)]
    pub fn color_primaries(&self) -> Option<String> {
        let name = match self.0.video.color.primaries? {
            1 => "bt709",
            5 => "bt470bg",
            6 => "smpte170m",
            9 => "bt2020",
            12 => "smpte432",
            _ => return None,
        };
        Some(name.into())
    }

    /// The container's transfer characteristics as a WebCodecs `VideoTransferCharacteristics`,
    /// or undefined.
    #[wasm_bindgen(js_name = colorTransfer)]
    pub fn color_transfer(&self) -> Option<String> {
        let name = match self.0.video.color.transfer? {
            1 => "bt709",
            6 => "smpte170m",
            8 => "linear",
            13 => "iec61966-2-1",
            16 => "pq",
            18 => "hlg",
            _ => return None,
        };
        Some(name.into())
    }

    /// The container's matrix coefficients as a WebCodecs `VideoMatrixCoefficients`, or undefined.
    #[wasm_bindgen(js_name = colorMatrix)]
    pub fn color_matrix(&self) -> Option<String> {
        let name = match self.0.video.color.matrix? {
            0 => "rgb",
            1 => "bt709",
            5 => "bt470bg",
            6 => "smpte170m",
            9 => "bt2020-ncl",
            _ => return None,
        };
        Some(name.into())
    }

    /// Whether the container tags samples as full range. Undefined when it leaves range out.
    #[wasm_bindgen(js_name = fullRange)]
    pub fn full_range(&self) -> Option<bool> {
        self.0.video.color.full_range
    }

    /// Video packets may carry a VP9 alpha stream.
    pub fn alpha(&self) -> bool {
        self.0.video.alpha
    }

    #[wasm_bindgen(js_name = unsupportedAudio)]
    pub fn unsupported_audio(&self) -> Option<String> {
        self.0.unsupported_audio.map(str::to_owned)
    }

    #[wasm_bindgen(js_name = hasAudio)]
    pub fn has_audio(&self) -> bool {
        self.0.audio.is_some()
    }

    /// Zero without audio.
    pub fn channels(&self) -> u32 {
        self.0.audio.as_ref().map_or(0, |audio| audio.channels)
    }

    /// Zero without audio.
    #[wasm_bindgen(js_name = sampleRate)]
    pub fn sample_rate(&self) -> u32 {
        self.0.audio.as_ref().map_or(0, |audio| audio.sample_rate)
    }

    /// The WebCodecs codec string, such as `avc1.64001f`, `mp4a.40.2`, `vp09.00.21.08` or `opus`.
    pub fn codec(&self, audio: bool) -> Result<String, JsError> {
        Ok(self.track(audio)?.codec_string.clone())
    }

    /// The WebCodecs `description`: `avcC`, an AudioSpecificConfig or `OpusHead`. Empty for VP9,
    /// which takes no description.
    pub fn config(&self, audio: bool) -> Result<Vec<u8>, JsError> {
        Ok(self.track(audio)?.config.clone())
    }

    /// First playable audio time in microseconds after an empty edit.
    #[wasm_bindgen(js_name = audioStart)]
    pub fn audio_start(&self) -> Result<f64, JsError> {
        let track = self.track(true)?;
        Ok(track.micros(track.start) as f64)
    }

    /// End of presentation in microseconds. Trim decoded PCM to [audioStart, duration), including
    /// packets that overlap either boundary.
    pub fn duration(&self, audio: bool) -> Result<f64, JsError> {
        let track = self.track(audio)?;
        Ok(track.micros(track.duration) as f64)
    }

    /// Packets in decode order.
    #[wasm_bindgen(js_name = packetCount)]
    pub fn packet_count(&self, audio: bool) -> Result<u32, JsError> {
        Ok(self.track(audio)?.packets.len() as u32)
    }

    /// Up to `count` packets from index `first` in decode order, seven numbers each: byte start,
    /// byte end, timestamp, duration, 1 for a sync packet else 0, alpha byte start and alpha byte
    /// end (both 0 without alpha). Empty past the last packet.
    #[wasm_bindgen(js_name = writeBatch)]
    pub fn write_batch(&self, audio: bool, first: u32, count: u32) -> Result<Vec<f64>, JsError> {
        let track = self.track(audio)?;
        let first = first as usize;
        let mut out = Vec::new();
        track.write_batch(first..first.saturating_add(count as usize), &mut out);
        Ok(out)
    }

    /// `[first, target]`: decode packets `first..=target` to show video frame `frame`. Undefined
    /// past the last frame.
    #[wasm_bindgen(js_name = seekFrame)]
    pub fn seek_frame(&self, frame: u32) -> Option<Vec<u32>> {
        self.0.seek_frame(frame).map(seek_pair)
    }

    #[wasm_bindgen(js_name = previousSync)]
    pub fn previous_sync(&self, before: u32) -> Option<u32> {
        self.0.video.previous_sync(before)
    }

    /// Seek on the requested grid without rounding through the nominal frame rate.
    #[wasm_bindgen(js_name = seekFrameAtRate)]
    pub fn seek_frame_at_rate(&self, frame: u32, fps: f64) -> Option<Vec<u32>> {
        self.0.seek_frame_at_rate(frame, fps).map(seek_pair)
    }

    /// `[first, target]`: decode audio packets `first..=target`, decoder preroll included, to
    /// reach the packet playing at `time` microseconds. Undefined outside the presentation.
    #[wasm_bindgen(js_name = seekAudio)]
    pub fn seek_audio(&self, time: f64) -> Result<Option<Vec<u32>>, JsError> {
        let track = self.track(true)?;
        if !time.is_finite() || time < 0.0 {
            return Ok(None);
        }
        let ticks = (time * f64::from(track.timescale) / 1e6).round() as i64;
        Ok(track.seek(ticks).map(seek_pair))
    }
}

impl MediaIndex {
    fn track(&self, audio: bool) -> Result<&Track, JsError> {
        if !audio {
            return Ok(&self.0.video);
        }
        self.0
            .audio
            .as_ref()
            .ok_or_else(|| JsError::new("the media has no audio track"))
    }
}

fn seek_pair(seek: Seek) -> Vec<u32> {
    vec![seek.first as u32, seek.target as u32]
}

fn slice_from(data: &[u8], at: u64) -> &[u8] {
    usize::try_from(at)
        .ok()
        .and_then(|at| data.get(at..))
        .unwrap_or_default()
}

/// A JS number that is a whole byte offset JS can represent exactly.
fn offset(value: f64) -> Option<u64> {
    const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
    (value.fract() == 0.0 && (0.0..=MAX_SAFE_INTEGER).contains(&value)).then_some(value as u64)
}

fn js_error(error: Error) -> JsError {
    JsError::new(&error.to_string())
}
