//! Isolated bindings for the browser experiment. No renderer or FFmpeg linked.
#![cfg(target_arch = "wasm32")]

use lumen_media::demux::{Movie, Track, mp4, webm};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Index(Movie);

#[wasm_bindgen]
impl Index {
    #[wasm_bindgen(js_name = fromWebM)]
    pub fn from_webm(file: &[u8]) -> Result<Self, JsError> {
        webm::open(file).map(Self).map_err(JsError::new)
    }

    #[wasm_bindgen(js_name = fromMovieBox)]
    pub fn from_movie_box(data: &[u8], size: usize) -> Result<Self, JsError> {
        mp4::open_movie(data, size).map(Self).map_err(JsError::new)
    }

    pub fn frames(&self) -> u32 {
        self.0.frames
    }

    pub fn fps(&self) -> f64 {
        self.0.fps
    }

    pub fn width(&self) -> u32 {
        self.0.video.width
    }

    pub fn height(&self) -> u32 {
        self.0.video.height
    }

    pub fn channels(&self) -> u32 {
        self.0.audio.as_ref().map_or(0, |t| t.channels)
    }

    pub fn rate(&self) -> u32 {
        self.0.audio.as_ref().map_or(0, |t| t.rate)
    }

    pub fn codec(&self, audio: bool) -> Result<String, JsError> {
        Ok(self.track(audio)?.codec.clone())
    }

    pub fn config(&self, audio: bool) -> Result<Vec<u8>, JsError> {
        Ok(self.track(audio)?.config.clone())
    }

    pub fn count(&self, audio: bool) -> Result<usize, JsError> {
        Ok(self.track(audio)?.packets.len())
    }

    pub fn duration(&self, audio: bool) -> Result<f64, JsError> {
        let t = self.track(audio)?;
        Ok(t.micros(t.duration) as f64)
    }

    /// One typed array per batch. Offsets and timestamps are exact up to JS's integer limit.
    pub fn batch(&self, audio: bool, first: usize, count: usize) -> Result<Vec<f64>, JsError> {
        let t = self.track(audio)?;
        let packets = t
            .packets
            .get(first..)
            .ok_or_else(|| JsError::new("bad packet index"))?;
        Ok(encode_batch(t, &packets[..count.min(packets.len())]))
    }

    pub fn seek(&self, frame: u32) -> Result<Vec<u32>, JsError> {
        let (key, target) = self
            .0
            .seek(frame)
            .ok_or_else(|| JsError::new("frame outside timeline"))?;
        Ok(vec![key as u32, target as u32])
    }
}

impl Index {
    fn track(&self, audio: bool) -> Result<&Track, JsError> {
        if audio {
            self.0
                .audio
                .as_ref()
                .ok_or_else(|| JsError::new("no audio"))
        } else {
            Ok(&self.0.video)
        }
    }
}

fn encode_batch(t: &Track, packets: &[lumen_media::demux::Packet]) -> Vec<f64> {
    let mut out = Vec::with_capacity(packets.len() * 7);
    for p in packets {
        let alpha = p.alpha.clone().unwrap_or_default();
        out.extend([
            p.bytes.start as f64,
            p.bytes.end as f64,
            t.micros(p.pts) as f64,
            t.micros(p.duration.into()) as f64,
            u8::from(p.key) as f64,
            alpha.start as f64,
            alpha.end as f64,
        ]);
    }
    out
}

#[wasm_bindgen]
pub struct WebmSeek(webm::Seek);

#[wasm_bindgen]
impl WebmSeek {
    #[wasm_bindgen(constructor)]
    pub fn new(prefix: &[u8], file_len: usize) -> Result<Self, JsError> {
        webm::Seek::new(prefix, file_len)
            .map(Self)
            .map_err(JsError::new)
    }

    pub fn width(&self) -> u32 {
        self.0.video().width
    }

    pub fn height(&self) -> u32 {
        self.0.video().height
    }

    pub fn codec(&self) -> String {
        self.0.video().codec.clone()
    }

    pub fn cues_offset(&self) -> usize {
        self.0.cues_offset
    }

    pub fn extent(&self, offset: usize, header: &[u8]) -> Result<usize, JsError> {
        self.0.extent(offset, header).map_err(JsError::new)
    }

    pub fn load_cues(&mut self, data: &[u8]) -> Result<(), JsError> {
        self.0.load_cues(data).map_err(JsError::new)
    }

    pub fn cluster_offset(&self, frame: u32) -> Result<usize, JsError> {
        self.0.cluster_offset(frame).map_err(JsError::new)
    }

    pub fn cluster_bound(&self, frame: u32) -> usize {
        self.0.cluster_bound(frame)
    }

    pub fn window(&mut self, frame: u32, data: &[u8]) -> Result<Vec<f64>, JsError> {
        let t = self.0.window(frame, data).map_err(JsError::new)?;
        Ok(encode_batch(t, &t.packets))
    }
}

#[wasm_bindgen]
pub fn audio_adjustment(start: i32, expected: i32) -> i32 {
    lumen_media::audio_adjustment(
        Some(start.into()),
        Some(expected.into()),
        lumen_media::AUDIO_JITTER_SAMPLES,
    ) as i32
}

/// Models the Vec<u8> boundary of setVideoFrameYuv. The JS view is valid until the next allocation.
#[wasm_bindgen]
pub struct Planes(Vec<u8>);

#[wasm_bindgen]
impl Planes {
    #[wasm_bindgen(constructor)]
    pub fn new(data: Vec<u8>) -> Self {
        Self(data)
    }

    pub fn offset(&self) -> usize {
        self.0.as_ptr() as usize
    }
}
