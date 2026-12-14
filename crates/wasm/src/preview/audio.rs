//! The loaded composition's audio plan, the decoded sources it plays, and the mixing the page
//! asks for.

#[cfg(target_arch = "wasm32")]
mod source;

use std::cell::RefMut;

use lumen_engine::audio::{AudioPlan, PlanMixer};
use wasm_bindgen::prelude::*;

use super::LumenPreviewController;
use crate::utils::js_error;

#[cfg(not(target_arch = "wasm32"))]
pub(super) type PreviewSource = Vec<f32>;
#[cfg(target_arch = "wasm32")]
pub(super) use self::source::PreviewSource;

/// The loaded composition's audio plan and the sources it plays, which the page decodes and sends.
/// Kept apart from [`PreviewState`](super::PreviewState), so mixing never waits on a render that holds it.
#[derive(Default)]
pub(super) struct PreviewAudio {
    pub(super) mixer: PlanMixer<PreviewSource>,
    /// Counts the plans the mixer has been given that differ from the one before.
    revision: u32,
}

impl LumenPreviewController {
    /// `value` if it is a whole number from 0 up to `Number.MAX_SAFE_INTEGER`, so the sum of two fits.
    fn whole(value: f64) -> Option<u64> {
        (value >= 0.0 && value.fract() == 0.0 && value <= 9_007_199_254_740_991.0)
            .then_some(value as u64)
    }

    pub(super) fn audio_mut(&self) -> Result<RefMut<'_, PreviewAudio>, JsValue> {
        self.audio
            .try_borrow_mut()
            .map_err(|_| JsValue::from_str("preview audio is busy"))
    }
}

#[wasm_bindgen]
impl LumenPreviewController {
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

    /// Holds nothing yet of the audio source `id`, which is `frames` frames long at 48 kHz,
    /// replacing what it held. `audioWindows` names the parts to decode for `addAudioWindow`.
    #[wasm_bindgen(js_name = "openAudioSource")]
    pub fn open_audio_source(&self, id: String, frames: f64) -> Result<(), JsValue> {
        let frames =
            Self::whole(frames).ok_or_else(|| JsValue::from_str("frames must be whole"))?;
        self.audio_mut()?.mixer.open_source(id, frames);
        Ok(())
    }

    /// Holds `samples`, decoded interleaved stereo at 48 kHz, as frames `[start, end)` of the
    /// audio source `id`, silent past their end, and returns whether it was held: only a window
    /// `audioWindows` names is.
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = "addAudioWindow")]
    pub fn add_audio_window(
        &self,
        id: &str,
        start: f64,
        end: f64,
        samples: js_sys::Float32Array,
    ) -> Result<bool, JsValue> {
        let (Some(start), Some(end)) = (Self::whole(start), Self::whole(end)) else {
            return Err(JsValue::from_str("a window's start and end must be whole"));
        };
        Ok(self
            .audio_mut()?
            .mixer
            .add_window(id, start, end, PreviewSource::new(samples)))
    }

    /// The frames of the audio source `id` the plan plays that it doesn't hold yet, as `[start,
    /// end)` pairs in order. None for a source held whole.
    #[wasm_bindgen(js_name = "audioWindows")]
    pub fn audio_windows(&self, id: &str) -> Result<Vec<f64>, JsValue> {
        let audio = self
            .audio
            .try_borrow()
            .map_err(|_| JsValue::from_str("preview audio is busy"))?;
        let windows = audio.mixer.missing_windows(id);
        Ok(windows.into_iter().flatten().map(|at| at as f64).collect())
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
        let (runs, []) = pieces.as_chunks::<3>() else {
            return Err(JsValue::from_str("mixAudio pieces come in threes"));
        };
        let runs = runs
            .iter()
            .map(|run| {
                let [at, start, count] = run.map(Self::whole);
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
}
