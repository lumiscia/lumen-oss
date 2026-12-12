use std::{
    cell::{Ref, RefCell, RefMut},
    collections::{HashMap, HashSet},
};

use lumen_engine::{
    audio::{AudioPlan, PlanMixer},
    composition::Composition,
    media::{
        AssetKind, ChromaSubsampling, ColorPrimaries, FrameRequirements, MediaMetadata, Rotation,
        TransferFunction, VideoFrameRequirement, VideoMetadata, YuvChroma, YuvColor, YuvFormat,
        YuvFrame, YuvLayout, YuvMatrix, YuvPlane, collect_frame_requirements,
    },
};
use serde::Serialize;
use wasm_bindgen::prelude::*;

use crate::{
    install_panic_hook,
    media::{WasmMediaStore, file_kind, metadata_unavailable},
    renderer::{SubmittedWorkDone, SurfaceCompositionRenderer},
    utils::{js_error, js_parse_error, raw_frame_from_rgba, validate_rgba_len},
};

fn parse_file_kind(name: &str) -> Result<AssetKind, JsValue> {
    file_kind(name).ok_or_else(|| {
        JsValue::from_str(&format!(
            "unknown file kind `{name}`, expected `model`, `environment` or `lut`"
        ))
    })
}

/// Composition frames decoded ahead of the playhead unless `setLookahead` says otherwise.
const DEFAULT_LOOKAHEAD_FRAMES: u32 = 8;

/// The frames `start..end` a playback covers. One that loops wraps round to `start`.
#[derive(Debug, Clone, Copy)]
struct PlaybackRange {
    start: u32,
    end: u32,
    looping: bool,
}

/// The media missing for the playhead's frame, then for each frame of the decode-ahead window in
/// the order it plays, leaving out what an earlier entry already names.
#[derive(Debug, Default, Serialize)]
struct FramePlan {
    now: FrameRequirements,
    ahead: Vec<FrameRequirements>,
}

/// The GPU device is created once per controller and kept across composition and media changes.
enum GpuSlot {
    Empty,
    Pending,
    Ready(Box<SurfaceCompositionRenderer>),
}

struct PreviewState {
    composition: Option<Composition>,
    gpu: GpuSlot,
    gpu_generation: u64,
    render_canvas: Option<JsValue>,
    width: usize,
    height: usize,
    duration_frames: u32,
    fps: f64,
    current_frame: u32,
    /// Kept across loads and `clear`.
    render_scale: f32,
    /// Kept across loads and `clear`.
    lookahead: u32,
    /// Kept across loads and `clear`. Without one, lookahead wraps round the timeline.
    playback_range: Option<PlaybackRange>,
}

impl Default for PreviewState {
    fn default() -> Self {
        Self {
            composition: None,
            gpu: GpuSlot::Empty,
            gpu_generation: 0,
            render_canvas: None,
            width: 0,
            height: 0,
            duration_frames: 0,
            fps: 30.0,
            current_frame: 0,
            render_scale: 1.0,
            lookahead: DEFAULT_LOOKAHEAD_FRAMES,
            playback_range: None,
        }
    }
}

impl PreviewState {
    /// Unloads everything and destroys the GPU device; an in-flight device request is discarded.
    fn clear(&mut self) {
        self.composition = None;
        self.gpu = GpuSlot::Empty;
        self.gpu_generation = self.gpu_generation.wrapping_add(1);
        self.render_canvas = None;
        self.width = 0;
        self.height = 0;
        self.duration_frames = 0;
        self.current_frame = 0;
    }

    /// Replaces the loaded composition and parks the playhead on frame 0.
    fn install_composition(&mut self, composition: Composition) {
        self.width = composition.render_settings().width as usize;
        self.height = composition.render_settings().height as usize;
        self.duration_frames = composition.timeline().duration_frames;
        self.fps = composition.timeline().fps();
        self.composition = Some(composition);
        self.invalidate_renderer();
        self.current_frame = 0;
    }

    /// Replaces the media store's protected frames with what the playhead needs. Requirements that
    /// cannot be resolved yet (e.g. unregistered streams) protect nothing.
    fn refresh_pins(&self, media: &WasmMediaStore) -> Result<(), JsValue> {
        let protected = self
            .composition
            .as_ref()
            .and_then(|composition| {
                collect_frame_requirements(composition, media, self.current_frame).ok()
            })
            .map_or_else(Vec::new, |requirements| requirements.videos);
        media
            .protect_video_frames(&protected)
            .map_err(JsValue::from_str)
    }

    fn ready(&self) -> bool {
        self.composition.is_some()
    }

    /// The frames played after the playhead, as far as the lookahead reaches: wrapped round a
    /// looping range or the whole timeline, and stopping at the end of a range that doesn't loop.
    fn decode_ahead_frames(&self) -> impl Iterator<Item = u32> + '_ {
        let current = i64::from(self.current_frame);
        let (start, end, looping) = match self.playback_range {
            Some(range) => (i64::from(range.start), i64::from(range.end), range.looping),
            None => (0, i64::from(self.duration_frames), true),
        };
        // The playhead is already in the plan. Visit each other frame at most once.
        let first = (current + 1).max(start);
        let remaining = if looping {
            end - start - i64::from((start..end).contains(&current))
        } else {
            end - first
        };
        (0..remaining.min(i64::from(self.lookahead))).map(move |offset| {
            let position = first + offset;
            if position >= end {
                (start + (position - start).rem_euclid(end - start)) as u32
            } else {
                position as u32
            }
        })
    }

    /// What to load for the playhead and decode ahead of it. Records the window's video frames in
    /// the media store, so eviction keeps them. A frame whose requirements can't be collected yet
    /// ends the window.
    fn plan(&self, media: &WasmMediaStore) -> Result<FramePlan, JsValue> {
        let composition = self
            .composition
            .as_ref()
            .ok_or_else(|| JsValue::from_str("composition not loaded"))?;
        let mut planned = Planned::default();
        let now = collect_frame_requirements(composition, media, self.current_frame)
            .map_err(|error| js_error(&error))?;
        let now = planned.missing(media, now);
        let mut window: HashMap<String, HashMap<u32, u32>> = HashMap::new();
        let mut ahead = Vec::new();
        for (step, frame) in (1..).zip(self.decode_ahead_frames()) {
            let Ok(requirements) = collect_frame_requirements(composition, media, frame) else {
                break;
            };
            for video in &requirements.videos {
                let frames = window.entry(video.stream_id.clone()).or_default();
                for frame in &video.frames {
                    frames.entry(*frame).or_insert(step);
                }
            }
            let missing = planned.missing(media, requirements);
            if !missing.images.is_empty() || !missing.videos.is_empty() {
                ahead.push(missing);
            }
        }
        media.set_decode_ahead(window).map_err(JsValue::from_str)?;
        Ok(FramePlan { now, ahead })
    }

    fn invalidate_renderer(&mut self) {
        if let GpuSlot::Ready(renderer) = &mut self.gpu {
            renderer.invalidate();
        }
    }

    fn clamp_frame(&self, frame: u32) -> u32 {
        if self.duration_frames == 0 {
            0
        } else {
            frame.min(self.duration_frames - 1)
        }
    }
}

/// What a plan already names, so each image and video frame is loaded once.
#[derive(Default)]
struct Planned {
    images: HashSet<String>,
    videos: HashSet<(String, u32)>,
}

impl Planned {
    /// `requirements` without what the store holds or the plan already names.
    fn missing(
        &mut self,
        media: &WasmMediaStore,
        requirements: FrameRequirements,
    ) -> FrameRequirements {
        let images = requirements
            .images
            .into_iter()
            .filter(|image| !media.has_image(image) && self.images.insert(image.clone()))
            .collect();
        let videos = requirements
            .videos
            .into_iter()
            .filter_map(|video| {
                let frames: Vec<u32> = video
                    .frames
                    .into_iter()
                    .filter(|frame| {
                        !media.has_video_frame(&video.stream_id, *frame)
                            && self.videos.insert((video.stream_id.clone(), *frame))
                    })
                    .collect();
                (!frames.is_empty()).then_some(VideoFrameRequirement {
                    stream_id: video.stream_id,
                    frames,
                })
            })
            .collect();
        FrameRequirements { images, videos }
    }
}

#[cfg(not(target_arch = "wasm32"))]
type PreviewSource = Vec<f32>;
#[cfg(target_arch = "wasm32")]
use crate::audio::PreviewSource;

/// The loaded composition's audio plan and the sources it plays, which the page decodes and sends.
/// Kept apart from [`PreviewState`], so mixing never waits on a render that holds it.
#[derive(Default)]
struct PreviewAudio {
    mixer: PlanMixer<PreviewSource>,
    /// Counts the plans the mixer has been given that differ from the one before.
    revision: u32,
}

#[wasm_bindgen]
pub struct LumenPreviewController {
    state: RefCell<PreviewState>,
    media: WasmMediaStore,
    audio: RefCell<PreviewAudio>,
}

impl LumenPreviewController {
    /// The composition `composition_json` describes, with the metadata of the media the page has
    /// given, each read as the kind the composition declares it as: audio from `mixer`'s
    /// sources, and videos and images from the media store.
    fn parse_composition(
        &self,
        composition_json: &str,
        mixer: &PlanMixer<PreviewSource>,
    ) -> Result<Composition, lumen_engine::json::ParseError> {
        let root = lumen_engine::json::read_document(composition_json)?;
        lumen_engine::json::parse_value_with_metadata(&root, &mut |name, kind| match kind {
            AssetKind::Audio => (mixer.source(name))
                .map(|samples| MediaMetadata {
                    duration_seconds: Some((samples.len() / 2) as f64 / 48_000.0),
                    ..MediaMetadata::default()
                })
                .ok_or_else(|| metadata_unavailable(name, kind)),
            kind => self.media.metadata(name, kind),
        })
    }
}

#[wasm_bindgen]
impl LumenPreviewController {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        install_panic_hook();
        Self {
            state: RefCell::new(PreviewState::default()),
            media: WasmMediaStore::default(),
            audio: RefCell::default(),
        }
    }

    #[wasm_bindgen(js_name = "loadComposition")]
    pub fn load_composition(&self, composition_json: &str) -> Result<(), JsValue> {
        let audio = self.audio_mut()?;
        let composition = self
            .parse_composition(composition_json, &audio.mixer)
            .map_err(|e| js_parse_error(&e))?;
        drop(audio);

        self.update_state(|state| state.install_composition(composition))?;
        let state = self.state()?;
        tracing::debug!(
            target: "lumen_wasm",
            width = state.width,
            height = state.height,
            duration_frames = state.duration_frames,
            fps = state.fps,
            "preview loaded composition"
        );
        Ok(())
    }

    /// Plans the loaded composition's audio over its whole timeline for `mixAudio`, and returns
    /// the plan's revision, which changes only when the plan does, or `undefined` when the
    /// composition makes no sound.
    #[wasm_bindgen(js_name = "planAudio")]
    pub fn plan_audio(&self) -> Result<Option<u32>, JsValue> {
        let plan = match self.state()?.composition.as_ref() {
            Some(composition) if composition.has_audio() => {
                lumen_engine::audio::preview_plan(composition, Some(&self.media))
                    .map_err(|error| js_error(&error))?
            }
            _ => AudioPlan::default(),
        };
        let mut audio = self.audio_mut()?;
        if audio.mixer.set_plan(plan) {
            audio.revision = audio.revision.wrapping_add(1);
        }
        Ok((!audio.mixer.plan().segments.is_empty()).then_some(audio.revision))
    }

    /// Holds `samples`, decoded interleaved stereo at 48 kHz, as the audio source `id`, which
    /// `mixAudio` reads from then on.
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = "setAudioSource")]
    pub fn set_audio_source(
        &self,
        id: String,
        samples: js_sys::Float32Array,
    ) -> Result<(), JsValue> {
        self.audio_mut()?
            .mixer
            .set_source(id, PreviewSource::new(samples));
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_audio_source(&self, id: String, samples: Vec<f32>) -> Result<(), JsValue> {
        self.audio_mut()?.mixer.set_source(id, samples);
        Ok(())
    }

    /// Drops the audio source `id`, whose clips then play silent.
    #[wasm_bindgen(js_name = "removeAudioSource")]
    pub fn remove_audio_source(&self, id: &str) -> Result<(), JsValue> {
        self.audio_mut()?.mixer.remove_source(id);
        Ok(())
    }

    /// `frames` frames of the planned audio, interleaved stereo and clamped to `[-1, 1]`.
    /// `pieces` holds three numbers for each run of the timeline to play: the output frame it
    /// starts at, the timeline sample it starts from, and its frames. The rest is silent.
    #[wasm_bindgen(js_name = "mixAudio")]
    pub fn mix_audio(&self, pieces: &[f64], frames: u32) -> Result<Vec<f32>, JsValue> {
        let frames = frames as usize;
        let whole = |value: f64| {
            // Up to `Number.MAX_SAFE_INTEGER`, so the sum of two fits.
            (value >= 0.0 && value.fract() == 0.0 && value <= 9_007_199_254_740_991.0)
                .then_some(value as u64)
        };
        let (runs, []) = pieces.as_chunks::<3>() else {
            return Err(JsValue::from_str("mixAudio pieces come in threes"));
        };
        let runs = runs
            .iter()
            .map(|run| {
                let [at, start, count] = run.map(whole);
                match (at, start, count) {
                    (Some(at), Some(start), Some(count)) if at + count <= frames as u64 => {
                        Some([at, start, count])
                    }
                    _ => None,
                }
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                JsValue::from_str(&format!(
                    "mixAudio pieces must be whole numbers of at least 0 that fit in {frames} frames"
                ))
            })?;
        let audio = self
            .audio
            .try_borrow()
            .map_err(|_| JsValue::from_str("preview audio is busy"))?;
        Ok(audio.mixer.mix_pieces(&runs, frames))
    }

    #[wasm_bindgen(js_name = "setLogLevel")]
    pub fn set_log_level(&self, level: &str) -> Result<(), JsValue> {
        crate::set_log_level(level).map_err(|error| JsValue::from_str(&error))?;
        tracing::debug!(target: "lumen_wasm", level, "set log level");
        Ok(())
    }

    /// Unloads the composition, its audio plan and media, and destroys the GPU device. Audio
    /// sources stay until they are removed.
    pub fn clear(&self) -> Result<(), JsValue> {
        self.update_state(PreviewState::clear)?;
        self.audio_mut()?.mixer = PlanMixer::default();
        self.change_media(WasmMediaStore::clear)
    }

    #[wasm_bindgen(js_name = "setFrame")]
    pub fn set_frame(&self, frame: u32) -> Result<(), JsValue> {
        self.update_state(|state| state.current_frame = state.clamp_frame(frame))
    }

    #[wasm_bindgen(js_name = "currentFrame")]
    pub fn current_frame(&self) -> Result<u32, JsValue> {
        Ok(self.state()?.current_frame)
    }

    /// The composition's width, which expressions see whatever the render scale.
    pub fn width(&self) -> Result<u32, JsValue> {
        Ok(self.state()?.width as u32)
    }

    /// The composition's height, which expressions see whatever the render scale.
    pub fn height(&self) -> Result<u32, JsValue> {
        Ok(self.state()?.height as u32)
    }

    /// Renders each canvas pixel at `scale` device pixels from the next frame, 1 by default, so
    /// frames are `outputWidth` by `outputHeight` and look like the full render scaled. It is kept
    /// across loads and does not compile the composition again. Fails unless `scale` is finite and
    /// above 0.
    #[wasm_bindgen(js_name = "setRenderScale")]
    pub fn set_render_scale(&self, scale: f32) -> Result<(), JsValue> {
        if !(scale.is_finite() && scale > 0.0) {
            return Err(JsValue::from_str(&format!(
                "render scale must be a finite number above 0, got {scale}"
            )));
        }
        let mut state = self.state_mut()?;
        state.render_scale = scale;
        if let GpuSlot::Ready(renderer) = &mut state.gpu {
            renderer.set_render_scale(scale)?;
        }
        Ok(())
    }

    #[wasm_bindgen(js_name = "renderScale")]
    pub fn render_scale(&self) -> Result<f32, JsValue> {
        Ok(self.state()?.render_scale)
    }

    /// The width of rendered frames: the composition's width at the render scale, rounded up.
    #[wasm_bindgen(js_name = "outputWidth")]
    pub fn output_width(&self) -> Result<u32, JsValue> {
        Ok(self.output_size()?.width)
    }

    /// The height of rendered frames: the composition's height at the render scale, rounded up.
    #[wasm_bindgen(js_name = "outputHeight")]
    pub fn output_height(&self) -> Result<u32, JsValue> {
        Ok(self.output_size()?.height)
    }

    #[wasm_bindgen(js_name = "durationFrames")]
    pub fn duration_frames(&self) -> Result<u32, JsValue> {
        Ok(self.state()?.duration_frames)
    }

    pub fn fps(&self) -> Result<f64, JsValue> {
        Ok(self.state()?.fps)
    }

    #[wasm_bindgen(js_name = "renderNow")]
    pub async fn render_now(&self, canvas: JsValue) -> Result<(), JsValue> {
        if !self.state()?.ready() {
            return Err(JsValue::from_str("composition not loaded"));
        }
        self.render_current_frame(&canvas).await
    }

    #[wasm_bindgen(js_name = "frameRequirements")]
    pub fn frame_requirements(&self, frame: u32) -> Result<String, JsValue> {
        let state = self.state()?;
        validate_frame(&state, frame)?;
        let composition = state
            .composition
            .as_ref()
            .ok_or_else(|| JsValue::from_str("composition not loaded"))?;
        let requirements = collect_frame_requirements(composition, &self.media, frame)
            .map_err(|error| js_error(&error))?;
        serde_json::to_string(&requirements).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// What the playhead's frame needs that isn't loaded, then what each frame of the
    /// decode-ahead window adds, as the JSON of `{ now, ahead }`: `now` is the frame requirements
    /// to load before rendering, and `ahead` the requirements to load next, in order. The media
    /// store keeps the window's frames over others when it evicts.
    #[wasm_bindgen(js_name = "planFrames")]
    pub fn plan_frames(&self) -> Result<String, JsValue> {
        let plan = self.state()?.plan(&self.media)?;
        serde_json::to_string(&plan).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// How many composition frames after the playhead `planFrames` decodes ahead: 8 by default,
    /// and none for a count that isn't above 0.
    #[wasm_bindgen(js_name = "setLookahead")]
    pub fn set_lookahead(&self, frames: f64) -> Result<(), JsValue> {
        self.state_mut()?.lookahead = if frames.is_finite() && frames >= 1.0 {
            frames.min(f64::from(u32::MAX)) as u32
        } else {
            0
        };
        Ok(())
    }

    /// Limits the decode-ahead window to the frames `start..end`, wrapping round to `start` when
    /// `looping` and stopping at `end` otherwise.
    #[wasm_bindgen(js_name = "setPlaybackRange")]
    pub fn set_playback_range(&self, start: u32, end: u32, looping: bool) -> Result<(), JsValue> {
        self.state_mut()?.playback_range = Some(PlaybackRange {
            start,
            end,
            looping,
        });
        Ok(())
    }

    /// Lets the decode-ahead window wrap round the whole timeline again.
    #[wasm_bindgen(js_name = "clearPlaybackRange")]
    pub fn clear_playback_range(&self) -> Result<(), JsValue> {
        self.state_mut()?.playback_range = None;
        Ok(())
    }

    #[wasm_bindgen(js_name = "removeImageSource")]
    pub fn remove_image_source(&self, image_id: &str) -> Result<(), JsValue> {
        self.change_media(|media| media.remove_image(image_id))?;
        self.reset_renderer()
    }

    /// Forgets the model, environment map or LUT file `source` names under `kind`, which is
    /// `"model"`, `"environment"` or `"lut"`. The next render frees the GPU copy of every model and
    /// environment map and loads again those it still uses.
    #[wasm_bindgen(js_name = "removeFile")]
    pub fn remove_file(&self, kind: &str, source: &str) -> Result<(), JsValue> {
        let kind = parse_file_kind(kind)?;
        self.change_media(|media| media.remove_file(kind, source))?;
        self.reset_renderer()
    }

    #[wasm_bindgen(js_name = "removeVideoSource")]
    pub fn remove_video_source(&self, stream_id: &str) -> Result<(), JsValue> {
        self.change_media(|media| media.remove_video(stream_id))?;
        self.reset_renderer()
    }

    #[wasm_bindgen(js_name = "removeFontFamily")]
    pub fn remove_font_family(&self, font_family: &str) -> Result<(), JsValue> {
        self.change_media(|media| media.remove_font(font_family))?;
        self.reset_renderer()
    }

    #[wasm_bindgen(js_name = "hasImage")]
    pub fn has_image(&self, image_id: &str) -> bool {
        self.media.has_image(image_id)
    }

    /// Whether a file of `kind` (`"model"`, `"environment"` or `"lut"`) is stored under `source`.
    #[wasm_bindgen(js_name = "hasFile")]
    pub fn has_file(&self, kind: &str, source: &str) -> bool {
        file_kind(kind).is_some_and(|kind| self.media.has_file(kind, source))
    }

    #[wasm_bindgen(js_name = "hasVideoFrame")]
    pub fn has_video_frame(&self, stream_id: &str, frame: u32) -> bool {
        self.media.has_video_frame(stream_id, frame)
    }

    /// Sets the byte budget shared by all cached video frames; frames needed at the playhead are
    /// kept even when they exceed it.
    #[wasm_bindgen(js_name = "setVideoFrameCacheBytes")]
    pub fn set_video_frame_cache_bytes(&self, bytes: u32) -> Result<(), JsValue> {
        self.change_media(|media| media.set_video_frame_cache_bytes(bytes as usize))
    }

    #[wasm_bindgen(js_name = "setImage")]
    pub fn set_image(
        &self,
        image_id: &str,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<(), JsValue> {
        if width == 0 || height == 0 {
            return Err(JsValue::from_str("image dimensions must be > 0"));
        }
        if !validate_rgba_len(width, height, rgba.len()) {
            return Err(JsValue::from_str("invalid image rgba buffer length"));
        }
        let frame = raw_frame_from_rgba(width, height, rgba).map_err(|e| JsValue::from_str(&e))?;
        self.change_media(|media| media.set_image(image_id.to_string(), frame))?;
        self.reset_renderer()
    }

    /// Stores a model (`.glb`), environment map (`.hdr` or `.exr`) or `.cube` LUT file under the
    /// `source` a node names, by `kind`: `"model"`, `"environment"` or `"lut"`. Throws, with the
    /// `media` failure a render would give, on a file that isn't one the engine can read.
    #[wasm_bindgen(js_name = "setFile")]
    pub fn set_file(&self, kind: &str, source: &str, data: Vec<u8>) -> Result<(), JsValue> {
        let kind = parse_file_kind(kind)?;
        match kind {
            #[cfg(feature = "3d")]
            AssetKind::Model => lumen_engine::node::scene::check_model(source, &data)
                .map_err(|error| js_error(&error.into()))?,
            #[cfg(feature = "3d")]
            AssetKind::Environment => lumen_engine::node::scene::check_environment(source, &data)
                .map_err(|error| js_error(&error.into()))?,
            AssetKind::Lut => lumen_engine::node::processing::color_grade::check_lut(source, &data)
                .map_err(|error| js_error(&error.into()))?,
            _ => {}
        }
        self.change_media(|media| media.set_file(kind, source.to_string(), data))?;
        self.reset_renderer()
    }

    #[wasm_bindgen(js_name = "setFont")]
    pub fn set_font(&self, font_family: &str, data: Vec<u8>) -> Result<(), JsValue> {
        self.change_media(|media| media.set_font(font_family.to_string(), data))?;
        self.reset_renderer()
    }

    #[wasm_bindgen(js_name = "setVideoFrame")]
    pub fn set_video_frame(
        &self,
        stream_id: &str,
        frame: u32,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<(), JsValue> {
        if width == 0 || height == 0 {
            return Err(JsValue::from_str("video frame dimensions must be > 0"));
        }
        if !validate_rgba_len(width, height, rgba.len()) {
            return Err(JsValue::from_str("invalid video rgba buffer length"));
        }
        let image = raw_frame_from_rgba(width, height, rgba).map_err(|e| JsValue::from_str(&e))?;
        self.change_media(|media| media.set_video_frame(stream_id.to_string(), frame, image))
    }

    /// Stores a frame copied from a `VideoFrame` in its native YUV `format` (a WebCodecs pixel
    /// format name), for the renderer to convert. `width` and `height` are the copied size before
    /// `rotation`, in degrees clockwise. `offsets` and `strides` are what `copyTo` returned.
    /// `matrix` is the source's tagged WebCodecs matrix; without a known one, the engine's rule for
    /// untagged video picks it from the height. `full_range` describes the copied samples.
    /// `display_width` and `display_height` are the size the frame shows at, after rotation and
    /// the source's pixel aspect ratio. `primaries` and `transfer` are the source's tagged
    /// WebCodecs primaries and transfer: BT.2020 and Display P3 (`smpte432`) primaries convert to
    /// BT.709 and PQ and HLG tone-map to SDR, as a render does; any other or missing tag reads as
    /// BT.709 SDR, and a render of the stream warns of a tag it reads so, as `linear`, once.
    #[wasm_bindgen(js_name = "setVideoFrameYuv")]
    #[allow(clippy::too_many_arguments)]
    pub fn set_video_frame_yuv(
        &self,
        stream_id: &str,
        frame: u32,
        width: u32,
        height: u32,
        format: &str,
        data: Vec<u8>,
        offsets: Vec<u32>,
        strides: Vec<u32>,
        matrix: Option<String>,
        full_range: bool,
        rotation: u32,
        display_width: u32,
        display_height: u32,
        primaries: Option<String>,
        transfer: Option<String>,
    ) -> Result<(), JsValue> {
        if display_width == 0 || display_height == 0 {
            return Err(JsValue::from_str("video dimensions must be > 0"));
        }
        let input = YuvInput {
            width,
            height,
            format,
            offsets: &offsets,
            strides: &strides,
            matrix: matrix.as_deref(),
            primaries: primaries.as_deref(),
            transfer: transfer.as_deref(),
            full_range,
            rotation,
        };
        let color_warning = unsupported_color(&input);
        let yuv = yuv_frame(input, data).map_err(|e| JsValue::from_str(&e))?;
        self.change_media(|media| {
            media.set_video_frame_yuv(
                stream_id.to_string(),
                frame,
                yuv,
                (display_width, display_height),
                color_warning,
            )
        })
    }

    #[wasm_bindgen(js_name = "setVideoMetadata")]
    pub fn set_video_metadata(
        &self,
        stream_id: &str,
        width: u32,
        height: u32,
        frame_count: u32,
        fps: f64,
    ) -> Result<(), JsValue> {
        if width == 0 || height == 0 {
            return Err(JsValue::from_str("video dimensions must be > 0"));
        }
        if !fps.is_finite() || fps <= 0.0 {
            return Err(JsValue::from_str("video fps must be a finite value > 0"));
        }
        let metadata = VideoMetadata {
            width,
            height,
            frame_count,
            fps: fps as f32,
        };
        self.change_media(|media| media.set_video_metadata(stream_id.to_string(), metadata, fps))?;
        self.reset_renderer()
    }
}

// State borrows are never held across an `.await`, so commands always apply, even while a
// render is creating the GPU device.
impl LumenPreviewController {
    /// Zero by zero until a composition loads.
    fn output_size(&self) -> Result<lumen_gpu::Size, JsValue> {
        let state = self.state()?;
        let Some(composition) = &state.composition else {
            return Ok(lumen_gpu::Size::new(0, 0));
        };
        lumen_engine::gpu::output_size(composition, state.render_scale)
            .map_err(|error| js_error(&error))
    }

    fn state(&self) -> Result<Ref<'_, PreviewState>, JsValue> {
        self.state
            .try_borrow()
            .map_err(|_| JsValue::from_str("preview controller is busy"))
    }

    fn audio_mut(&self) -> Result<RefMut<'_, PreviewAudio>, JsValue> {
        self.audio
            .try_borrow_mut()
            .map_err(|_| JsValue::from_str("preview audio is busy"))
    }

    fn state_mut(&self) -> Result<RefMut<'_, PreviewState>, JsValue> {
        self.state
            .try_borrow_mut()
            .map_err(|_| JsValue::from_str("preview controller is busy"))
    }

    /// Applies a playback state change, then re-derives the protected frames from it.
    fn update_state<T>(&self, update: impl FnOnce(&mut PreviewState) -> T) -> Result<T, JsValue> {
        let mut state = self.state_mut()?;
        let result = update(&mut state);
        state.refresh_pins(&self.media)?;
        Ok(result)
    }

    /// Applies a media change, then re-derives the protected frames so registration, removal and
    /// timing changes take effect. Every playback and media change ends this way, so a change
    /// starts from protected frames that match the current playhead.
    fn change_media(
        &self,
        change: impl FnOnce(&WasmMediaStore) -> Result<(), &'static str>,
    ) -> Result<(), JsValue> {
        let state = self.state()?;
        change(&self.media).map_err(JsValue::from_str)?;
        state.refresh_pins(&self.media)
    }

    fn reset_renderer(&self) -> Result<(), JsValue> {
        self.state_mut()?.invalidate_renderer();
        Ok(())
    }

    /// Renders the latest state to the most recently requested canvas, resolving once the GPU
    /// has finished the frame. The GPU device is requested without holding the state borrow; if
    /// `clear` ran meanwhile the new device is destroyed and nothing is rendered. Nothing is
    /// rendered either while another call is still creating the device.
    async fn render_current_frame(&self, canvas: &JsValue) -> Result<(), JsValue> {
        let pending_generation = {
            let mut state = self.state_mut()?;
            state.render_canvas = Some(canvas.clone());
            match state.gpu {
                GpuSlot::Ready(_) => None,
                GpuSlot::Pending => return Ok(()),
                GpuSlot::Empty => {
                    state.gpu = GpuSlot::Pending;
                    Some(state.gpu_generation)
                }
            }
        };
        if let Some(generation) = pending_generation {
            tracing::debug!(target: "lumen_wasm", "create preview GPU device");
            let created = SurfaceCompositionRenderer::new(canvas).await;
            let mut state = self.state_mut()?;
            if state.gpu_generation != generation {
                return Ok(());
            }
            let scale = state.render_scale;
            let created = created.and_then(|mut renderer| {
                renderer.set_render_scale(scale)?;
                Ok(renderer)
            });
            state.gpu = match created {
                Ok(renderer) => GpuSlot::Ready(Box::new(renderer)),
                Err(error) => {
                    state.gpu = GpuSlot::Empty;
                    return Err(error);
                }
            };
        }

        // Frames submitted faster than the GPU finishes them queue up in the browser, which
        // then blocks for seconds at a time. Waiting here holds a playing preview to the GPU's pace.
        if let Some(done) = self.submit_current_frame(canvas)? {
            done.await;
        }
        Ok(())
    }

    /// Renders the latest state with the device that is ready, if one is.
    fn submit_current_frame(&self, canvas: &JsValue) -> Result<Option<SubmittedWorkDone>, JsValue> {
        let mut guard = self.state_mut()?;
        let frame = guard.current_frame;
        let canvas = guard
            .render_canvas
            .clone()
            .unwrap_or_else(|| canvas.clone());
        let state = &mut *guard;
        let GpuSlot::Ready(renderer) = &mut state.gpu else {
            return Ok(None);
        };
        let composition = state
            .composition
            .as_ref()
            .ok_or_else(|| JsValue::from_str("composition not loaded"))?;
        tracing::trace!(target: "lumen_wasm", frame, "render preview frame");
        let size = renderer.render_frame(&canvas, composition, frame, &self.media)?;
        tracing::trace!(
            target: "lumen_wasm",
            frame,
            width = size.width,
            height = size.height,
            "rendered preview frame"
        );
        Ok(Some(renderer.submitted_work_done()))
    }
}

impl Default for LumenPreviewController {
    fn default() -> Self {
        Self::new()
    }
}

fn validate_frame(state: &PreviewState, frame: u32) -> Result<(), JsValue> {
    if state.duration_frames == 0 {
        return Ok(());
    }
    if frame >= state.duration_frames {
        return Err(JsValue::from_str("frame index out of range"));
    }
    Ok(())
}

struct YuvInput<'a> {
    width: u32,
    height: u32,
    format: &'a str,
    offsets: &'a [u32],
    strides: &'a [u32],
    matrix: Option<&'a str>,
    primaries: Option<&'a str>,
    transfer: Option<&'a str>,
    full_range: bool,
    rotation: u32,
}

/// How a WebCodecs YUV pixel format lays out its planes.
struct YuvKind {
    subsampling: ChromaSubsampling,
    depth: u8,
    interleaved: bool,
    alpha: bool,
}

/// The layout of a WebCodecs YUV pixel format. Samples deeper than 8 bits are 16-bit little-endian
/// with the value in the low bits.
fn yuv_kind(format: &str) -> Option<YuvKind> {
    if format == "NV12" {
        return Some(YuvKind {
            subsampling: ChromaSubsampling::Yuv420,
            depth: 8,
            interleaved: true,
            alpha: false,
        });
    }
    let rest = format.strip_prefix('I')?;
    let subsampling = match rest.get(..3)? {
        "420" => ChromaSubsampling::Yuv420,
        "422" => ChromaSubsampling::Yuv422,
        "444" => ChromaSubsampling::Yuv444,
        _ => return None,
    };
    let (alpha, depth) = match &rest[3..] {
        "" => (false, 8),
        "A" => (true, 8),
        "P10" => (false, 10),
        "P12" => (false, 12),
        "AP10" => (true, 10),
        "AP12" => (true, 12),
        _ => return None,
    };
    Some(YuvKind {
        subsampling,
        depth,
        interleaved: false,
        alpha,
    })
}

/// The matrix a WebCodecs `VideoMatrixCoefficients` tag names, or the engine's untagged rule when the
/// tag is missing or not one the engine converts with.
fn yuv_matrix(tag: Option<&str>, height: u32) -> YuvMatrix {
    match tag {
        Some("bt709") => YuvMatrix::Bt709,
        Some("bt470bg" | "smpte170m") => YuvMatrix::Bt601,
        Some("bt2020-ncl") => YuvMatrix::Bt2020,
        _ => YuvMatrix::untagged(height),
    }
}

/// The colour a source's WebCodecs tags describe, read as a render reads FFmpeg's: primaries and
/// transfers the engine doesn't convert read as BT.709 and SDR.
fn yuv_color(input: &YuvInput<'_>) -> YuvColor {
    let primaries = match input.primaries {
        Some("bt2020") => ColorPrimaries::Bt2020,
        Some("smpte432") => ColorPrimaries::DisplayP3,
        _ => ColorPrimaries::Bt709,
    };
    let transfer = match input.transfer {
        Some("pq") => TransferFunction::Pq,
        Some("hlg") => TransferFunction::Hlg,
        _ => TransferFunction::Sdr,
    };
    YuvColor {
        primaries,
        transfer,
        ..YuvColor::sdr(yuv_matrix(input.matrix, input.height), input.full_range)
    }
}

/// The tags of `input` that `yuv_color` reads without converting, worded as a render's warning
/// of them. Missing tags ask for nothing.
fn unsupported_color(input: &YuvInput<'_>) -> Option<String> {
    let transfer = input
        .transfer
        .filter(|tag| !matches!(*tag, "bt709" | "smpte170m" | "iec61966-2-1" | "pq" | "hlg"))
        .map(|tag| format!("its `{tag}` transfer is read as SDR"));
    let primaries = input
        .primaries
        .filter(|tag| {
            !matches!(
                *tag,
                "bt709" | "bt470bg" | "smpte170m" | "bt2020" | "smpte432"
            )
        })
        .map(|tag| format!("its `{tag}` primaries are read as BT.709"));
    let notes: Vec<_> = [transfer, primaries].into_iter().flatten().collect();
    (!notes.is_empty()).then(|| {
        format!(
            "{}, which the renderer doesn't convert",
            notes.join(" and ")
        )
    })
}

fn yuv_frame(input: YuvInput<'_>, data: Vec<u8>) -> Result<YuvFrame, String> {
    let color = yuv_color(&input);
    let YuvInput {
        width,
        height,
        format,
        offsets,
        strides,
        rotation,
        ..
    } = input;
    let kind =
        yuv_kind(format).ok_or_else(|| format!("unsupported video frame format {format}"))?;
    let rotation = Rotation::from_degrees(rotation)
        .ok_or_else(|| format!("unsupported video frame rotation {rotation}"))?;
    let planes = 2 + usize::from(!kind.interleaved) + usize::from(kind.alpha);
    if offsets.len() != planes || strides.len() != planes {
        return Err(format!(
            "{format} has {planes} planes, got {} offsets and {} strides",
            offsets.len(),
            strides.len()
        ));
    }
    let mut places = offsets
        .iter()
        .zip(strides)
        .map(|(offset, stride)| YuvPlane {
            offset: *offset as usize,
            stride: *stride as usize,
        });
    let mut next = || places.next().expect("plane count is checked");
    let luma = next();
    let chroma = if kind.interleaved {
        YuvChroma::Interleaved(next())
    } else {
        YuvChroma::Planar {
            u: next(),
            v: next(),
        }
    };
    let alpha = kind.alpha.then(&mut next);
    let frame = YuvFrame {
        format: YuvFormat {
            width,
            height,
            subsampling: kind.subsampling,
            depth: kind.depth,
            msb_aligned: false,
            color,
            rotation,
        },
        layout: YuvLayout {
            luma,
            chroma,
            alpha,
        },
        data: std::sync::Arc::new(data),
    };
    frame.validate()?;
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use lumen_engine::media::{MediaFrame, VideoFrameResolver, resolve_as};

    use super::*;

    const COMPOSITION_JSON: &str = r#"{
        "timeline": { "fps": 30, "duration_frames": 200 },
        "render_settings": { "width": 8, "height": 4 },
        "assets": { "a": "video", "b": "video", "song": "audio" },
        "nodes": [
            { "id": 1, "type": "media_in", "params": { "source": "a" } },
            { "id": 2, "type": "media_in", "params": { "source": "b" } },
            { "id": 3, "type": "merge", "params": {} },
            { "id": 4, "type": "media_output" }
        ],
        "connections": [
            { "from_node": 1, "from_port": "output", "to_node": 3, "to_port": "base" },
            { "from_node": 2, "from_port": "output", "to_node": 3, "to_port": "overlay" },
            { "from_node": 3, "from_port": "output", "to_node": 4, "to_port": "source" }
        ]
    }"#;

    fn upload(media: &WasmMediaStore, frame: u32) {
        for stream_id in ["a", "b"] {
            let image = raw_frame_from_rgba(1, 1, vec![255, 0, 0, 255]).expect("frame");
            media
                .set_video_frame(stream_id.to_string(), frame, image)
                .expect("set frame");
        }
    }

    #[test]
    fn render_scale_sizes_frames_and_is_kept_across_loads() {
        let controller = controller(8);
        controller.set_render_scale(0.5).expect("set scale");
        controller
            .load_composition(&COMPOSITION_JSON.replace("\"width\": 8", "\"width\": 9"))
            .expect("load composition");
        assert_eq!(controller.render_scale().unwrap(), 0.5);
        assert_eq!(
            (controller.width().unwrap(), controller.height().unwrap()),
            (9, 4)
        );
        assert_eq!(
            (
                controller.output_width().unwrap(),
                controller.output_height().unwrap()
            ),
            (5, 2)
        );
    }

    #[test]
    fn fps_below_one_is_kept() {
        let controller = controller(8);
        controller
            .load_composition(&COMPOSITION_JSON.replace("\"fps\": 30", "\"fps\": 0.5"))
            .expect("load composition");
        assert_eq!(controller.fps().expect("fps"), 0.5);
    }

    #[test]
    fn mix_audio_plays_the_loaded_plan_from_the_sources_it_holds() {
        let controller = controller(8);
        assert_eq!(controller.plan_audio().expect("no composition"), None);
        controller
            .load_composition(COMPOSITION_JSON)
            .expect("load composition");
        assert_eq!(controller.plan_audio().expect("no audio"), None);

        let mut composition: serde_json::Value =
            serde_json::from_str(COMPOSITION_JSON).expect("composition json");
        composition["audio"] = serde_json::json!({
            "tracks": [{ "id": "music", "gain": 0.5 }],
            "clips": [{
                "id": "intro",
                "source_id": "song",
                "track_id": "music",
                "start_ms": 1000,
                "duration_ms": 1500,
                "source_start_ms": 250
            }]
        });
        controller
            .load_composition(&composition.to_string())
            .expect("load composition with audio");
        let revision = controller.plan_audio().expect("plan").expect("sound");
        controller
            .load_composition(&composition.to_string())
            .expect("load the same composition");
        assert_eq!(controller.plan_audio().expect("plan"), Some(revision));
        composition["audio"]["clips"][0]["id"] = serde_json::json!("renamed");
        controller
            .load_composition(&composition.to_string())
            .expect("rename");
        assert_eq!(controller.plan_audio().expect("rename"), Some(revision));

        // Source sample n is n / 1e6 on the left and its negative on the right.
        let samples: Vec<f32> = (0..96_000)
            .flat_map(|n| [n as f32 / 1e6, -(n as f32) / 1e6])
            .collect();
        controller
            .set_audio_source("song".to_string(), samples)
            .expect("set source");
        // Sample 1 s + 0.5 s plays source sample 0.25 s + 0.5 s at half gain, after a gap.
        let mixed = controller.mix_audio(&[2.0, 72_000.0, 2.0], 4).expect("mix");
        let expected = 36_000.0 / 1e6 * 0.5;
        assert_eq!(mixed[..4], [0.0; 4]);
        assert!((mixed[4] - expected).abs() < 1e-6, "{mixed:?}");
        assert!((mixed[5] + expected).abs() < 1e-6, "{mixed:?}");

        controller.remove_audio_source("song").expect("remove");
        assert!(
            controller
                .mix_audio(&[0.0, 72_000.0, 4.0], 4)
                .expect("mix")
                .iter()
                .all(|sample| *sample == 0.0)
        );
        controller.clear().expect("clear");
        assert_eq!(controller.plan_audio().expect("cleared"), None);
    }

    #[test]
    fn reloading_with_an_occupied_cache_pins_frame_zero() {
        // Room for two frames: one per stream.
        let controller = controller(8);
        register(&controller, "a", 30.0);
        register(&controller, "b", 30.0);
        controller
            .load_composition(COMPOSITION_JSON)
            .expect("load composition");
        controller.set_frame(100).expect("seek");
        upload(&controller.media, 100);

        controller
            .load_composition(COMPOSITION_JSON)
            .expect("reload composition");
        assert_eq!(controller.current_frame().expect("current frame"), 0);
        upload_one(&controller, "a", 0);
        upload_one(&controller, "b", 0);

        assert!(ready_at_playhead(&controller));
        assert!(!controller.media.has_video_frame("a", 100));
        assert!(!controller.media.has_video_frame("b", 100));
    }

    fn controller(budget_bytes: usize) -> LumenPreviewController {
        let controller = LumenPreviewController {
            state: RefCell::new(PreviewState::default()),
            media: WasmMediaStore::default(),
            audio: RefCell::default(),
        };
        controller
            .media
            .set_video_frame_cache_bytes(budget_bytes)
            .expect("set budget");
        controller
    }

    fn register(controller: &LumenPreviewController, stream_id: &str, fps: f32) {
        controller
            .set_video_metadata(stream_id, 1, 1, 200, f64::from(fps))
            .expect("set metadata");
    }

    fn yuv_input<'a>(format: &'a str, offsets: &'a [u32], strides: &'a [u32]) -> YuvInput<'a> {
        YuvInput {
            width: 4,
            height: 2,
            format,
            offsets,
            strides,
            matrix: None,
            primaries: None,
            transfer: None,
            full_range: false,
            rotation: 0,
        }
    }

    #[test]
    fn webcodecs_formats_map_to_their_planes() {
        let nv12 = yuv_frame(yuv_input("NV12", &[0, 8], &[4, 4]), vec![0; 12]).unwrap();
        assert!(matches!(nv12.layout.chroma, YuvChroma::Interleaved(_)));
        assert_eq!(nv12.format.depth, 8);

        let i422_10a = yuv_frame(
            yuv_input("I422AP10", &[0, 16, 24, 32], &[8, 4, 4, 8]),
            vec![0; 48],
        )
        .unwrap();
        assert!(matches!(i422_10a.layout.chroma, YuvChroma::Planar { .. }));
        assert!(i422_10a.layout.alpha.is_some());
        assert_eq!(i422_10a.format.depth, 10);
        assert_eq!(i422_10a.format.subsampling, ChromaSubsampling::Yuv422);

        for format in [
            "I420", "I420A", "I420P10", "I420P12", "I420AP10", "I420AP12", "I422", "I422A",
            "I422P10", "I422P12", "I422AP12", "I444", "I444A", "I444P10", "I444P12", "I444AP10",
        ] {
            assert!(yuv_kind(format).is_some(), "{format}");
        }
        for format in ["RGBA", "NV21", "I410", "I420P8", "I420AP", ""] {
            assert!(yuv_kind(format).is_none(), "{format}");
        }
    }

    #[test]
    fn untagged_or_unknown_matrix_follows_the_engine_rule() {
        assert_eq!(yuv_matrix(Some("bt709"), 100), YuvMatrix::Bt709);
        assert_eq!(yuv_matrix(Some("smpte170m"), 1080), YuvMatrix::Bt601);
        assert_eq!(yuv_matrix(Some("rgb"), 720), YuvMatrix::Bt709);
        assert_eq!(yuv_matrix(None, 576), YuvMatrix::Bt601);
    }

    #[test]
    fn source_primaries_and_transfer_reach_the_frame_as_a_render_reads_them() {
        let color = |primaries, transfer| {
            yuv_frame(
                YuvInput {
                    primaries,
                    transfer,
                    matrix: Some("bt2020-ncl"),
                    ..yuv_input("NV12", &[0, 8], &[4, 4])
                },
                vec![0; 12],
            )
            .unwrap()
            .format
            .color
        };
        let hdr = color(Some("bt2020"), Some("pq"));
        assert_eq!(hdr.matrix, YuvMatrix::Bt2020);
        assert_eq!(hdr.primaries, ColorPrimaries::Bt2020);
        assert_eq!(hdr.transfer, TransferFunction::Pq);
        let p3 = color(Some("smpte432"), Some("hlg"));
        assert_eq!(p3.primaries, ColorPrimaries::DisplayP3);
        assert_eq!(p3.transfer, TransferFunction::Hlg);
        for (primaries, transfer) in [
            (None, None),
            (Some("bt709"), Some("bt709")),
            (Some("bt470bg"), Some("iec61966-2-1")),
            (Some("film"), Some("linear")),
        ] {
            let sdr = color(primaries, transfer);
            assert_eq!(sdr.primaries, ColorPrimaries::Bt709, "{primaries:?}");
            assert_eq!(sdr.transfer, TransferFunction::Sdr, "{transfer:?}");
        }
    }

    #[test]
    fn tags_read_without_converting_are_warned_of_as_a_render_words_them() {
        let warning = |primaries, transfer| {
            unsupported_color(&YuvInput {
                primaries,
                transfer,
                ..yuv_input("NV12", &[0, 8], &[4, 4])
            })
        };
        for (primaries, transfer) in [
            (None, None),
            (Some("bt709"), Some("bt709")),
            (Some("bt470bg"), Some("iec61966-2-1")),
            (Some("smpte170m"), Some("smpte170m")),
            (Some("bt2020"), Some("pq")),
            (Some("smpte432"), Some("hlg")),
        ] {
            assert_eq!(
                warning(primaries, transfer),
                None,
                "{primaries:?} {transfer:?}"
            );
        }
        assert_eq!(
            warning(None, Some("linear")).as_deref(),
            Some("its `linear` transfer is read as SDR, which the renderer doesn't convert")
        );
        assert_eq!(
            warning(Some("film"), Some("linear")).as_deref(),
            Some(
                "its `linear` transfer is read as SDR and its `film` primaries are read as \
                 BT.709, which the renderer doesn't convert"
            )
        );
    }

    #[test]
    fn malformed_yuv_frames_are_errors() {
        let bad = |input: YuvInput<'_>, bytes: usize| yuv_frame(input, vec![0; bytes]).is_err();
        assert!(bad(yuv_input("YV12", &[0, 8], &[4, 4]), 12));
        assert!(bad(yuv_input("NV12", &[0], &[4]), 12), "missing plane");
        assert!(bad(yuv_input("NV12", &[0, 8], &[4, 4]), 11), "short data");
        assert!(bad(yuv_input("NV12", &[0, 8], &[3, 4]), 12), "short stride");
        assert!(bad(yuv_input("NV12", &[0, u32::MAX], &[4, 4]), 12));
        assert!(bad(
            YuvInput {
                rotation: 45,
                ..yuv_input("NV12", &[0, 8], &[4, 4])
            },
            12
        ));
        assert!(bad(
            YuvInput {
                width: 0,
                ..yuv_input("NV12", &[0, 8], &[4, 4])
            },
            12
        ));
    }

    #[test]
    fn metadata_is_read_only_as_the_kind_the_composition_declares() {
        let document = |kind: &str| {
            format!(
                r#"{{
                "timeline": {{ "fps": 30, "duration_frames": "=ceil(media_duration('film') * fps)" }},
                "render_settings": {{ "width": 8, "height": 4 }},
                "assets": {{ "film": "{kind}" }},
                "nodes": [{{ "id": 1, "type": "background" }}, {{ "id": 2, "type": "media_output" }}],
                "connections": [{{ "from_node": 1, "to_node": 2, "to_port": "source" }}]
            }}"#
            )
        };
        let parse = |controller: &LumenPreviewController, kind: &str| {
            controller
                .parse_composition(&document(kind), &controller.audio.borrow().mixer)
                .map(|composition| composition.timeline().duration_frames)
                .map_err(|error| {
                    let diagnostic = &error.diagnostics()[0];
                    (diagnostic.code, diagnostic.path.clone(), error.to_string())
                })
        };
        let missing = |kind: &str| {
            Err((
                "media.not_found",
                "/timeline/duration_frames".to_string(),
                format!(
                    "{kind} `film` (`timeline.duration_frames`) not found: its metadata is not \
                     available: no {kind} has been given by this name"
                ),
            ))
        };

        let sound = controller(0);
        sound
            .set_audio_source("film".to_string(), vec![0.0; 2 * 48_000 * 2])
            .unwrap();
        assert_eq!(parse(&sound, "audio"), Ok(60));
        assert_eq!(parse(&sound, "video"), missing("video"));

        let picture = controller(0);
        picture.set_video_metadata("film", 8, 4, 45, 30.0).unwrap();
        assert_eq!(parse(&picture, "video"), Ok(45));
        assert_eq!(parse(&picture, "audio"), missing("audio"));
    }

    fn upload_one(controller: &LumenPreviewController, stream_id: &str, frame: u32) {
        controller
            .set_video_frame(stream_id, frame, 1, 1, vec![255, 0, 0, 255])
            .expect("set frame");
    }

    #[test]
    fn rgba_video_frames_reach_the_engine_as_decoded() {
        let controller = controller(1 << 20);
        let source = vec![100, 50, 24, 128];
        controller
            .set_video_frame("a", 0, 1, 1, source.clone())
            .expect("set frame");

        let (_, resolver) =
            resolve_as::<dyn VideoFrameResolver>(&controller.media, "a").expect("resolver");
        let Ok(MediaFrame::RawRgba(frame)) = resolver.frame(0) else {
            panic!("an RGBA video frame should stay unpremultiplied");
        };
        assert_eq!(*frame.rgba, source);
    }

    fn ready_at_playhead(controller: &LumenPreviewController) -> bool {
        let state = controller.state.borrow();
        let composition = state.composition.as_ref().expect("composition");
        let requirements =
            collect_frame_requirements(composition, &controller.media, state.current_frame)
                .expect("frame requirements");
        requirements.videos.iter().all(|video| {
            video
                .frames
                .iter()
                .all(|frame| controller.media.has_video_frame(&video.stream_id, *frame))
        })
    }

    #[test]
    fn registering_streams_after_load_pins_the_playhead() {
        let controller = controller(4);
        controller
            .load_composition(COMPOSITION_JSON)
            .expect("load composition");
        register(&controller, "a", 30.0);
        register(&controller, "b", 30.0);
        upload_one(&controller, "a", 0);
        upload_one(&controller, "b", 0);

        assert!(ready_at_playhead(&controller));
    }

    #[test]
    fn re_adding_a_removed_stream_pins_its_frames() {
        let controller = controller(4);
        register(&controller, "a", 30.0);
        register(&controller, "b", 30.0);
        controller
            .load_composition(COMPOSITION_JSON)
            .expect("load composition");
        upload_one(&controller, "a", 0);

        controller.remove_video_source("b").expect("remove stream");
        register(&controller, "b", 30.0);
        upload_one(&controller, "b", 0);
        upload_one(&controller, "a", 0);

        assert!(ready_at_playhead(&controller));
    }

    #[test]
    fn changing_stream_fps_pins_the_remapped_frames() {
        let controller = controller(4);
        register(&controller, "a", 30.0);
        register(&controller, "b", 30.0);
        controller
            .load_composition(COMPOSITION_JSON)
            .expect("load composition");
        controller.set_frame(30).expect("seek");

        register(&controller, "a", 15.0);
        register(&controller, "b", 15.0);
        upload_one(&controller, "a", 15);
        upload_one(&controller, "b", 15);

        assert!(ready_at_playhead(&controller));
    }

    fn window(controller: &LumenPreviewController, frame: u32) -> Vec<u32> {
        controller.set_frame(frame).expect("seek");
        controller
            .state()
            .expect("state")
            .decode_ahead_frames()
            .collect()
    }

    #[test]
    fn decode_ahead_wraps_round_a_loop_and_stops_at_the_end_of_a_range_that_does_not() {
        let controller = controller(8);
        controller
            .load_composition(&COMPOSITION_JSON.replace("200", "10"))
            .expect("load composition");
        controller.set_lookahead(4.0).expect("lookahead");
        assert_eq!(window(&controller, 7), [8, 9, 0, 1], "the timeline wraps");

        controller.set_lookahead(6.0).expect("lookahead");
        controller.set_playback_range(2, 6, false).expect("range");
        assert_eq!(window(&controller, 3), [4, 5]);
        controller.set_playback_range(2, 6, true).expect("range");
        assert_eq!(window(&controller, 3), [4, 5, 2]);
        controller
            .set_lookahead(f64::from(u32::MAX))
            .expect("lookahead");
        assert_eq!(window(&controller, 5), [2, 3, 4]);

        controller.set_lookahead(-1.0).expect("lookahead");
        assert_eq!(window(&controller, 3), [] as [u32; 0]);
    }

    fn plan(controller: &LumenPreviewController) -> serde_json::Value {
        serde_json::from_str(&controller.plan_frames().expect("plan")).expect("plan json")
    }

    #[test]
    fn a_plan_names_each_missing_frame_once_in_the_order_it_plays() {
        let controller = controller(1 << 20);
        register(&controller, "a", 15.0);
        register(&controller, "b", 30.0);
        controller
            .load_composition(COMPOSITION_JSON)
            .expect("load composition");
        controller.set_lookahead(3.0).expect("lookahead");
        upload_one(&controller, "a", 0);
        upload_one(&controller, "b", 2);

        // At half the rate, `a` shows each of its frames for two composition frames.
        assert_eq!(
            plan(&controller),
            serde_json::json!({
                "now": { "images": [], "videos": [{ "streamId": "b", "frames": [0] }] },
                "ahead": [
                    { "images": [], "videos": [{ "streamId": "b", "frames": [1] }] },
                    { "images": [], "videos": [{ "streamId": "a", "frames": [1] }] },
                    { "images": [], "videos": [{ "streamId": "b", "frames": [3] }] },
                ],
            })
        );
    }

    #[test]
    fn eviction_keeps_the_planned_window_over_frames_behind_the_playhead() {
        // Room for four frames.
        let controller = controller(16);
        register(&controller, "a", 30.0);
        register(&controller, "b", 30.0);
        controller
            .load_composition(COMPOSITION_JSON)
            .expect("load composition");
        controller.set_lookahead(1.0).expect("lookahead");
        upload(&controller.media, 0);
        controller.set_frame(1).expect("seek");
        upload(&controller.media, 1);
        plan(&controller);

        upload(&controller.media, 2);
        assert!(controller.media.has_video_frame("a", 2));
        assert!(controller.media.has_video_frame("b", 2));
        assert!(!controller.media.has_video_frame("a", 0));
        assert!(!controller.media.has_video_frame("b", 0));
    }
}
