//! Timing rules shared by Lumen's media readers: where video samples land on a stream's frame
//! grid, how many frames a stream holds, and where audio samples land on the 48 kHz output clock.
//! Readers bring their own container timestamps, so these rules hold whichever demuxer read them.

mod audio;
mod time;
mod video;

#[cfg(feature = "mp4-index")]
pub mod demux;
pub mod frames;

pub use audio::{
    AUDIO_JITTER_SAMPLES, AUDIO_RATE, AUDIO_TIME_BASE, AudioTimeline, ResampleStart,
    audio_adjustment, source_samples,
};
pub use time::{Rounding, TimeBase, checked_rescale, rescale};
pub use video::{StreamLength, VideoGrid, evenly_spaced};
