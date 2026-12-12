//! Plays an [`AudioPlan`] from its sources.
//!
//! `packages/lumen-preview/src/audio-worker.js` plays plans the same way in the browser; the
//! fixtures below keep the two in step.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    f64::consts::FRAC_PI_2,
    sync::Arc,
};

use super::{AUDIO_CHANNELS, AudioBuffer, AudioResolver, AudioSegment, AudioVoice, plan};
use crate::{
    composition::Composition,
    media::{AssetKind, MediaIdentity, MediaStore, resolve_as},
};

/// Samples each clip ramps over at its start and end, and where a window cuts it, so it never
/// starts or stops on a click.
const CLIP_EDGE_FADE_SAMPLES: f64 = 384.0;
/// Sources are read in aligned blocks of this many samples, so consecutive reads continue each
/// other and a source position read twice comes from the same decode.
const BLOCK_FRAMES: u64 = 4_096;
/// Blocks kept between reads, a few seconds of audio.
const MAX_BLOCKS: usize = 64;

pub struct AudioMixer<'a, P: MediaStore> {
    composition: &'a Composition,
    provider: &'a P,
    /// Each source's resolver and the identity it was resolved with.
    resolvers: HashMap<String, (MediaIdentity, Box<dyn AudioResolver>)>,
    blocks: HashMap<(String, u64), Arc<AudioBuffer>>,
    /// The cached blocks, oldest first.
    order: VecDeque<(String, u64)>,
}

impl<'a, P: MediaStore> AudioMixer<'a, P> {
    pub fn new(composition: &'a Composition, provider: &'a P) -> Self {
        Self {
            composition,
            provider,
            resolvers: HashMap::new(),
            blocks: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// The mix of root samples `[start_sample, start_sample + frames)`, clamped to `[-1, 1]`.
    pub fn mix_range(&mut self, start_sample: u64, frames: usize) -> crate::Result<AudioBuffer> {
        let media: &dyn MediaStore = self.provider;
        let plan = plan(self.composition, Some(media), start_sample, frames as u64)?;
        let mut resolved = HashSet::new();
        for segment in &plan.segments {
            let voice = &plan.voices[segment.voice];
            if resolved.insert(voice.source_id.as_str()) {
                self.resolve(&voice.source_id).map_err(|error| {
                    error.media_used_as(&[AssetKind::Audio], || voice.at.clone())
                })?;
            }
        }
        let mut output = vec![vec![0.0_f32; frames]; AUDIO_CHANNELS];
        let end = start_sample.saturating_add(frames as u64);
        for segment in &plan.segments {
            let first = start_sample.saturating_sub(segment.start);
            let last = end
                .min(segment.start.saturating_add(segment.frames))
                .saturating_sub(segment.start);
            let voice = &plan.voices[segment.voice];
            let pan = Pan::new(voice.pan);
            let mut cursor = None;
            for i in first..last {
                let Some((position, gain)) = voice_sample(voice, segment, i) else {
                    continue;
                };
                let (whole, next, fraction) = source_taps(voice, position);
                let mut frame = |at| {
                    self.frame(&voice.source_id, &mut cursor, at)
                        .map_err(|error| {
                            error.media_used_as(&[AssetKind::Audio], || voice.at.clone())
                        })
                };
                let at = frame(whole)?;
                let value = if fraction == 0.0 {
                    at
                } else {
                    let after = frame(next)?;
                    [0, 1].map(|channel| at[channel] * (1.0 - fraction) + after[channel] * fraction)
                };
                let index = (segment.start + i - start_sample) as usize;
                for (channel, value) in pan.apply(value).into_iter().enumerate() {
                    output[channel][index] += (value * gain) as f32;
                }
            }
        }
        for sample in output.iter_mut().flatten() {
            *sample = if sample.is_nan() {
                0.0
            } else {
                sample.clamp(-1.0, 1.0)
            };
        }
        Ok(AudioBuffer::from_channels(output))
    }

    /// Source sample `at` of `source` on each channel, silent before its start and past its end.
    /// `cursor` keeps the block last read, so reading on through it looks nothing up.
    fn frame(
        &mut self,
        source: &str,
        cursor: &mut Option<(u64, Arc<AudioBuffer>)>,
        at: i64,
    ) -> crate::Result<[f64; AUDIO_CHANNELS]> {
        let Ok(at) = u64::try_from(at) else {
            return Ok([0.0; AUDIO_CHANNELS]);
        };
        let block = at / BLOCK_FRAMES;
        if cursor.as_ref().is_none_or(|(read, _)| *read != block) {
            *cursor = Some((block, self.block(source, block)?));
        }
        let (_, buffer) = cursor.as_ref().expect("the block was read above");
        let offset = (at - block * BLOCK_FRAMES) as usize;
        if buffer.channel_count() == 0 || offset >= buffer.frames() {
            return Ok([0.0; AUDIO_CHANNELS]);
        }
        let channels = buffer.channels();
        Ok(std::array::from_fn(|channel| {
            f64::from(channels[channel.min(channels.len() - 1)][offset])
        }))
    }

    /// Resolves `source` again, and forgets what was read of it if its identity changed.
    fn resolve(&mut self, source: &str) -> crate::Result<()> {
        let (identity, resolver) = resolve_as::<dyn AudioResolver>(self.provider, source)?;
        if self
            .resolvers
            .get(source)
            .is_some_and(|(kept, _)| *kept == identity)
        {
            return Ok(());
        }
        self.blocks.retain(|(read, _), _| read != source);
        self.order.retain(|(read, _)| read != source);
        self.resolvers
            .insert(source.to_string(), (identity, resolver));
        Ok(())
    }

    fn block(&mut self, source: &str, block: u64) -> crate::Result<Arc<AudioBuffer>> {
        let key = (source.to_string(), block);
        if let Some(buffer) = self.blocks.get(&key) {
            return Ok(Arc::clone(buffer));
        }
        let (_, resolver) = self
            .resolvers
            .get(source)
            .expect("mix_range resolves each source it reads");
        let buffer = resolver.resolve_range(block * BLOCK_FRAMES, BLOCK_FRAMES as usize)?;
        if self.order.len() >= MAX_BLOCKS
            && let Some(oldest) = self.order.pop_front()
        {
            self.blocks.remove(&oldest);
        }
        self.order.push_back(key.clone());
        self.blocks.insert(key, Arc::clone(&buffer));
        Ok(buffer)
    }
}

/// The clip position sample `i` of `segment` plays and its gain, or `None` where it is silent.
fn voice_sample(voice: &AudioVoice, segment: &AudioSegment, i: u64) -> Option<(f64, f64)> {
    let position = segment.position + segment.step * i as f64;
    if !(position >= segment.from && position < segment.to) {
        return None;
    }
    let along = i as f64 / segment.frames as f64;
    let gain = segment.gain[0] + (segment.gain[1] - segment.gain[0]) * along;
    let envelope = edge_fade(position - segment.from, segment.to - segment.from)
        * fade(position, voice.fade_in)
        * fade(voice.duration - position, voice.fade_out);
    Some((position, gain * envelope))
}

/// The two source samples clip position `position` reads between, and how far it is from the
/// first to the second. A loop wraps both into its range, so its end reads on into its start.
/// Played backwards, source sample `n` of the range plays where `length - 1 - n` would.
fn source_taps(voice: &AudioVoice, position: f64) -> (i64, i64, f64) {
    let along = position * voice.speed;
    let Some(length) = voice.loop_length else {
        let offset = if voice.reverse {
            voice.duration * voice.speed - 1.0 - along
        } else {
            along
        };
        let position = voice.source_start + offset;
        let whole = position.floor();
        return (whole as i64, whole as i64 + 1, position - whole);
    };
    let along = along % length;
    let offset = if voice.reverse {
        length - 1.0 - along
    } else {
        along
    };
    let whole = offset.floor();
    let tap = |at: f64| (voice.source_start + at.rem_euclid(length)) as i64;
    (tap(whole), tap(whole + 1.0), offset - whole)
}

/// Equal-power stereo panning as the Web Audio stereo panner pans a stereo source: panned by
/// `p` towards one side, the far channel keeps `cos(p · π/2)` of itself and the near channel takes
/// in the rest, `sin(p · π/2)` of it.
#[derive(Clone, Copy)]
struct Pan {
    pan: f64,
    keep: f64,
    give: f64,
}

impl Pan {
    fn new(pan: f64) -> Self {
        let angle = pan.abs() * FRAC_PI_2;
        Self {
            pan,
            keep: angle.cos(),
            give: angle.sin(),
        }
    }

    fn apply(&self, [left, right]: [f64; 2]) -> [f64; 2] {
        if self.pan < 0.0 {
            [left + right * self.give, right * self.keep]
        } else if self.pan > 0.0 {
            [left * self.keep, right + left * self.give]
        } else {
            [left, right]
        }
    }
}

/// A linear ramp over the first and last [`CLIP_EDGE_FADE_SAMPLES`] of `length`, or half of it.
fn edge_fade(offset: f64, length: f64) -> f64 {
    let fade = CLIP_EDGE_FADE_SAMPLES.min((length / 2.0).floor());
    if fade <= 0.0 {
        return 1.0;
    }
    if offset < fade {
        return offset / fade;
    }
    let remaining = length - offset;
    if remaining < fade {
        remaining / fade
    } else {
        1.0
    }
}

/// An equal-power fade, `sin(π/2 · distance / length)`, at `distance` samples from the silent end.
fn fade(distance: f64, length: f64) -> f64 {
    if length > 0.0 && distance < length {
        (distance.max(0.0) / length * FRAC_PI_2).sin()
    } else {
        1.0
    }
}
