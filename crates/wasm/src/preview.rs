mod audio;
mod plan;
mod yuv;

use std::cell::{Ref, RefCell, RefMut};

use lumen_engine::{
    audio::PlanMixer,
    composition::Composition,
    error::MediaError,
    json::{Dependencies, PreparedComposition},
    media::{
        AssetKind, MediaMetadata, VideoMetadata, check_font_files, collect_frame_requirements,
    },
    node::NodeKind,
};
use serde_json::Value;
use wasm_bindgen::prelude::*;

use self::{
    audio::{PreviewAudio, PreviewSource},
    plan::PlaybackRange,
    yuv::{YuvInput, unsupported_color, yuv_frame},
};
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

/// The GPU device is created once per controller and kept across composition and media changes.
enum GpuSlot {
    Empty,
    Pending,
    Ready(Box<SurfaceCompositionRenderer>),
}

struct PreviewState {
    composition: Option<Composition>,
    reads_frames: bool,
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
    /// The composition `prepareComposition` read, for the next `loadPrepared`.
    prepared: Option<PreparedComposition>,
}

impl Default for PreviewState {
    fn default() -> Self {
        Self {
            composition: None,
            reads_frames: false,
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
            prepared: None,
        }
    }
}

impl PreviewState {
    /// Unloads everything and destroys the GPU device; an in-flight device request is discarded.
    fn clear(&mut self) {
        self.composition = None;
        self.reads_frames = false;
        self.gpu = GpuSlot::Empty;
        self.gpu_generation = self.gpu_generation.wrapping_add(1);
        self.render_canvas = None;
        self.width = 0;
        self.height = 0;
        self.duration_frames = 0;
        self.current_frame = 0;
        self.prepared = None;
    }

    /// Replaces the loaded composition and parks the playhead on frame 0.
    fn install_composition(&mut self, composition: Composition) {
        self.width = composition.render_settings().width as usize;
        self.height = composition.render_settings().height as usize;
        self.duration_frames = composition.timeline().duration_frames;
        self.fps = composition.timeline().fps();
        // Only media_in reads image or video frames, including inside templates.
        self.reads_frames = std::iter::once(composition.graph())
            .chain(composition.compositions().values().map(|t| &t.scene.graph))
            .flat_map(|graph| graph.nodes.values())
            .any(|node| matches!(node, NodeKind::MediaIn(_)));
        self.composition = Some(composition);
        self.invalidate_renderer();
        self.current_frame = 0;
    }

    fn ready(&self) -> bool {
        self.composition.is_some()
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

#[wasm_bindgen]
pub struct LumenPreviewController {
    state: RefCell<PreviewState>,
    media: WasmMediaStore,
    audio: RefCell<PreviewAudio>,
}

impl LumenPreviewController {
    /// The metadata of asset `name` the page has given, read as `kind`, the kind the composition
    /// declares it as: audio from `mixer`'s sources, and videos and images from the media store.
    fn metadata(
        &self,
        mixer: &PlanMixer<PreviewSource>,
        name: &str,
        kind: AssetKind,
    ) -> Result<MediaMetadata, MediaError> {
        match kind {
            AssetKind::Audio => (mixer.source_frames(name))
                .map(|frames| MediaMetadata {
                    duration_seconds: Some(frames as f64 / 48_000.0),
                    ..MediaMetadata::default()
                })
                .ok_or_else(|| metadata_unavailable(name, kind)),
            kind => self.media.metadata(name, kind),
        }
    }

    /// Loads `root` with the media given so far. A composition that fails to load leaves the
    /// loaded one in place.
    fn load_root(&self, root: &Value) -> Result<(), JsValue> {
        let composition = {
            let audio = self.audio_mut()?;
            lumen_engine::json::parse_value_with_metadata(root, &mut |name, kind| {
                self.metadata(&audio.mixer, name, kind)
            })
        };
        self.install(composition.map_err(|error| js_parse_error(&error))?)
    }

    fn install(&self, composition: Composition) -> Result<(), JsValue> {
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

    /// Replaces the composition, and drops any prepared one.
    #[wasm_bindgen(js_name = "loadComposition")]
    pub fn load_composition(&self, composition_json: &str) -> Result<(), JsValue> {
        self.state_mut()?.prepared = None;
        let root = lumen_engine::json::read_document(composition_json)
            .map_err(|error| js_parse_error(&error))?;
        self.load_root(&root)
    }

    /// Reads and checks a composition before its media loads, for `loadPrepared`, and gives what
    /// `mediaDependencies` does. Throws as `loadComposition` would on one the engine rejects.
    /// It replaces the composition prepared before it, even when it throws.
    #[wasm_bindgen(js_name = "prepareComposition")]
    pub fn prepare_composition(&self, composition_json: &str) -> Result<JsValue, JsValue> {
        self.state_mut()?.prepared = None;
        let root = lumen_engine::json::read_document(composition_json)
            .map_err(|error| js_parse_error(&error))?;
        let (dependencies, prepared) =
            Dependencies::with_composition(root).map_err(|error| js_parse_error(&error))?;
        let inventory = crate::Inventory::from(dependencies).to_js()?;
        self.state_mut()?.prepared = Some(prepared);
        Ok(inventory)
    }

    /// Loads the composition `prepareComposition` read, once, as `loadComposition` would with the
    /// media given since. Throws if none is prepared, and keeps the loaded composition when the
    /// load fails.
    #[wasm_bindgen(js_name = "loadPrepared")]
    pub fn load_prepared(&self) -> Result<(), JsValue> {
        let prepared = (self.state_mut()?.prepared.take())
            .ok_or_else(|| JsValue::from_str("no composition is prepared"))?;
        let composition = {
            let audio = self.audio_mut()?;
            prepared.load(&mut |name, kind| self.metadata(&audio.mixer, name, kind))
        };
        self.install(composition.map_err(|error| js_parse_error(&error))?)
    }

    /// Drops the prepared composition.
    #[wasm_bindgen(js_name = "discardPrepared")]
    pub fn discard_prepared(&self) -> Result<(), JsValue> {
        self.state_mut()?.prepared = None;
        Ok(())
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
        let data = std::sync::Arc::new(data);
        check_font_files(font_family, std::slice::from_ref(&data))
            .map_err(|error| js_error(&error.into()))?;
        let data = std::sync::Arc::unwrap_or_clone(data);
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
        self.upload(stream_id, |media| {
            media.set_video_frame(stream_id.to_string(), frame, image)
        })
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
        self.upload(stream_id, |media| {
            media.set_video_frame_yuv(
                stream_id.to_string(),
                frame,
                yuv,
                (display_width, display_height),
                color_warning,
            )
        })
    }

    /// Shows frame `from`'s held picture as `frame` of the same stream too, without a copy.
    /// False when `from` isn't held, so `frame` needs an upload of its own.
    #[wasm_bindgen(js_name = "shareVideoFrame")]
    pub fn share_video_frame(
        &self,
        stream_id: &str,
        from: u32,
        frame: u32,
    ) -> Result<bool, JsValue> {
        self.upload(stream_id, |media| {
            media.share_video_frame(stream_id, from, frame)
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
    /// timing changes take effect. Every playback change and every media change but an upload
    /// ends this way, so a change starts from protected frames that match the current playhead.
    fn change_media<T>(
        &self,
        change: impl FnOnce(&WasmMediaStore) -> Result<T, &'static str>,
    ) -> Result<T, JsValue> {
        let state = self.state()?;
        let value = change(&self.media).map_err(JsValue::from_str)?;
        state.refresh_pins(&self.media)?;
        Ok(value)
    }

    /// Stores an upload to stream `stream_id`. Pixels don't change which frames the playhead
    /// needs, so the protected frames are re-derived only when the upload changed the stream's
    /// size or frame count, which frame requirements and expressions read.
    fn upload<T>(
        &self,
        stream_id: &str,
        upload: impl FnOnce(&WasmMediaStore) -> Result<T, &'static str>,
    ) -> Result<T, JsValue> {
        let extent = self.media.video_extent(stream_id);
        let value = upload(&self.media).map_err(JsValue::from_str)?;
        if self.media.video_extent(stream_id) != extent {
            self.state()?.refresh_pins(&self.media)?;
        }
        Ok(value)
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

#[cfg(test)]
mod tests {
    use lumen_engine::media::{MediaFrame, MediaStore};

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
                "source": "song",
                "track_id": "music",
                "start_seconds": 1,
                "duration_seconds": 1.5,
                "range_start_seconds": 0.25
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

        // Of a long source the clip plays only its 1.5 s from 0.25 s, with interpolation taps.
        controller
            .open_audio_source("song".to_string(), 3_600.0 * 48_000.0)
            .expect("open");
        let windows = controller.audio_windows("song").expect("windows");
        assert!(
            matches!(windows[..], [12_000.0, end] if (84_000.0..84_003.0).contains(&end)),
            "{windows:?}"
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
            let root = lumen_engine::json::read_document(&document(kind)).unwrap();
            let (_, prepared) = Dependencies::with_composition(root).unwrap();
            let mixer = &controller.audio.borrow().mixer;
            prepared
                .load(&mut |name, kind| controller.metadata(mixer, name, kind))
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

        let (_, resolver) = controller.media.video("a").expect("resolver");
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
    fn reverse_playback_asks_for_whole_blocks_of_frames_when_the_window_fits() {
        let reversed = r#"{
            "timeline": { "fps": 30, "duration_frames": 200 },
            "render_settings": { "width": 8, "height": 4 },
            "assets": { "a": "video" },
            "nodes": [
                { "id": 1, "type": "media_in", "params": { "source": "a", "reverse": true } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [
                { "from_node": 1, "from_port": "output", "to_node": 2, "to_port": "source" }
            ]
        }"#;
        let ahead = |controller: &LumenPreviewController| -> Vec<serde_json::Value> {
            let plan = plan(controller);
            plan["ahead"]
                .as_array()
                .expect("ahead")
                .iter()
                .map(|step| step["videos"][0]["frames"].clone())
                .collect()
        };
        // Room for nine frames plus the same amount of headroom.
        let controller = controller(72);
        register(&controller, "a", 30.0);
        controller.load_composition(reversed).expect("load");
        upload_one(&controller, "a", 199);
        assert_eq!(ahead(&controller).len(), 8);
        controller.set_frame(1).expect("advance");
        upload_one(&controller, "a", 198);

        // 191 waits until the window reaches the rest of its block.
        assert_eq!(
            ahead(&controller),
            [
                serde_json::json!([196, 197]),
                serde_json::json!([192, 193, 194, 195])
            ]
        );
        assert_eq!(ahead(&controller).len(), 8, "repeated frame");
        controller.set_frame(2).expect("advance");
        upload_one(&controller, "a", 197);
        assert_eq!(
            ahead(&controller),
            [
                serde_json::json!([196]),
                serde_json::json!([192, 193, 194, 195])
            ]
        );

        controller.set_frame(3).expect("advance");
        upload_one(&controller, "a", 196);
        controller
            .media
            .set_video_frame_cache_bytes(32)
            .expect("budget");
        // Room for the playhead and seven steps, one frame at a time.
        assert_eq!(
            ahead(&controller),
            (189..196)
                .rev()
                .map(|frame| serde_json::json!([frame]))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_stale_upload_does_not_evict_near_frames_when_the_window_is_not_requested() {
        // Room for three frames: the playhead's two and one more.
        let controller = controller(12);
        register(&controller, "a", 30.0);
        register(&controller, "b", 30.0);
        controller
            .load_composition(COMPOSITION_JSON)
            .expect("load composition");
        controller.set_lookahead(2.0).expect("lookahead");
        upload(&controller.media, 0);
        upload_one(&controller, "a", 1);
        // Nothing else fits.
        assert_eq!(plan(&controller)["ahead"], serde_json::json!([]));

        // Even a next-step upload can be left over from a plan with a larger budget.
        controller
            .set_video_frame("b", 1, 2, 1, vec![0; 8])
            .unwrap();
        assert!(!controller.media.has_video_frame("b", 1));
        assert!(controller.media.has_video_frame("a", 1));
        upload_one(&controller, "b", 150);
        assert!(!controller.media.has_video_frame("b", 150));
        assert!(controller.media.has_video_frame("a", 1));
    }

    #[test]
    fn uploads_leave_the_protected_frames_alone() {
        // Room for one frame.
        let controller = controller(4);
        register(&controller, "a", 30.0);
        register(&controller, "b", 30.0);
        controller
            .load_composition(COMPOSITION_JSON)
            .expect("load composition");
        controller.media.protect_video_frames(&[]).expect("unpin");

        // Re-pinning the playhead after an upload would keep both of its frames.
        upload_one(&controller, "a", 0);
        upload_one(&controller, "b", 0);
        assert!(controller.share_video_frame("b", 0, 1).expect("share"));
        assert!(!controller.media.has_video_frame("a", 0));
        assert!(controller.media.has_video_frame("b", 1));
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
