//! What the playhead and the decode-ahead window need: the frames the media store keeps, the
//! frames played after the playhead, and the media to load for them.

use std::collections::{HashMap, HashSet};

use lumen_engine::media::{FrameRequirements, VideoFrameRequirement, collect_frame_requirements};
use serde::Serialize;
use wasm_bindgen::prelude::*;

use super::PreviewState;
use crate::{media::WasmMediaStore, utils::js_error};

/// The frames `start..end` a playback covers. One that loops wraps round to `start`.
#[derive(Debug, Clone, Copy)]
pub(super) struct PlaybackRange {
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) looping: bool,
}

/// The media missing for the playhead's frame, then for each frame of the decode-ahead window in
/// the order it plays, leaving out what an earlier entry already names. Frames played backwards
/// load in blocks, as `group_reverse_runs` describes.
#[derive(Debug, Default, Serialize)]
pub(super) struct FramePlan {
    now: FrameRequirements,
    ahead: Vec<FrameRequirements>,
}

impl PreviewState {
    /// Replaces the media store's protected frames with what the playhead needs. Requirements that
    /// cannot be resolved yet (e.g. unregistered streams) protect nothing.
    pub(super) fn refresh_pins(&self, media: &WasmMediaStore) -> Result<(), JsValue> {
        let protected = self
            .composition
            .as_ref()
            .filter(|_| self.reads_frames)
            .and_then(|composition| {
                collect_frame_requirements(composition, media, self.current_frame).ok()
            })
            .map_or_else(Vec::new, |requirements| requirements.videos);
        media
            .protect_video_frames(&protected)
            .map_err(JsValue::from_str)
    }

    /// The frames played after the playhead, as far as the lookahead reaches: wrapped round a
    /// looping range or the whole timeline, and stopping at the end of a range that doesn't loop.
    pub(super) fn decode_ahead_frames(&self) -> impl Iterator<Item = u32> + '_ {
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
        let lookahead = if self.reads_frames { self.lookahead } else { 0 };
        (0..remaining.min(i64::from(lookahead))).map(move |offset| {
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
    pub(super) fn plan(&self, media: &WasmMediaStore) -> Result<FramePlan, JsValue> {
        let composition = self
            .composition
            .as_ref()
            .ok_or_else(|| JsValue::from_str("composition not loaded"))?;
        let now = collect_frame_requirements(composition, media, self.current_frame)
            .map_err(|error| js_error(&error))?;
        let mut window: HashMap<String, HashMap<u32, u32>> = HashMap::new();
        let mut steps = Vec::new();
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
            steps.push(requirements);
        }
        // Regroup only an uninterrupted reverse run. The eviction order still follows playback.
        if !steps.is_empty()
            && plays_backwards(&now, &steps)
            && media.can_group_reverse(&now.videos, steps.len() + 1)
        {
            let cut_off = steps.len() == self.lookahead as usize;
            group_reverse_runs(&mut steps, cut_off);
        }
        media.set_decode_ahead(window).map_err(JsValue::from_str)?;

        let mut planned = Planned::default();
        let now = planned.missing(media, now);
        let ahead = steps
            .into_iter()
            .map(|requirements| planned.missing(media, requirements))
            .filter(|missing| !missing.images.is_empty() || !missing.videos.is_empty())
            .collect();
        Ok(FramePlan { now, ahead })
    }
}

fn plays_backwards(now: &FrameRequirements, steps: &[FrameRequirements]) -> bool {
    let mut previous = &now.videos;
    for step in steps {
        if step.videos.len() != previous.len() {
            return false;
        }
        for (a, b) in previous.iter().zip(&step.videos) {
            let ([from], [to]) = (&a.frames[..], &b.frames[..]) else {
                return false;
            };
            if a.stream_id != b.stream_id || from.checked_sub(1) != Some(*to) {
                return false;
            }
        }
        previous = &step.videos;
    }
    !previous.is_empty()
}

/// Keep block boundaries fixed as the playhead advances, so overlapping plans can join
/// the same decode. The bridge decodes a block in ascending order from one keyframe.
fn group_reverse_runs(steps: &mut [FrameRequirements], cut_off: bool) {
    const BLOCK: usize = 4;
    for stream in 0..steps[0].videos.len() {
        let mut start = 0;
        while start < steps.len() {
            let first = steps[start].videos[stream].frames[0];
            let count = first as usize % BLOCK + 1;
            let end = (start + count).min(steps.len());
            // Wait for the rest of a distant block instead of starting one seek per tick.
            let defer = cut_off && start >= BLOCK && end - start < count;
            let (head, rest) = steps[start..end].split_first_mut().expect("nonempty block");
            let frames = &mut head.videos[stream].frames;
            for step in rest {
                frames.append(&mut step.videos[stream].frames);
            }
            if defer {
                frames.clear();
            } else {
                frames.reverse();
            }
            start = end;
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
