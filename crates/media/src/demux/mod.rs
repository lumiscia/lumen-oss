//! Container indexes for browser playback: MP4 with H.264 and AAC-LC, WebM with VP9 and Opus.
//!
//! Readers never copy sample data. A [`Packet`] holds byte ranges into the original file, so a
//! host keeps the file in its own memory and passes in only what an index needs: the `moov` box
//! for MP4, or WebM elements as they stream past. [`Indexer`] asks for those ranges one at a time
//! for either container. [`Track::write_batch`] flattens packet metadata into one `f64` array per
//! call for a WASM boundary.
//!
//! Every reader rejects input outside its documented subset with [`Error::Unsupported`] instead
//! of guessing, except a sound track, which is left out as [`AudioTrack::Unsupported`] so the
//! picture still plays. Track timelines start at zero. Keep preroll packets for decoding. Clip
//! decoded PCM to `[start, duration)` in track ticks, including the audible part of a packet that
//! straddles either end of an edit.
//!
//! The `mp4-index` feature alone builds only [`mp4::find_moov`] and [`mp4::TrackSamples`], which
//! read MP4 sample tables for any codec.

#[cfg(feature = "demux")]
mod codec;
#[cfg(feature = "demux")]
mod movie;
pub mod mp4;
#[cfg(feature = "demux")]
mod playback;
#[cfg(feature = "demux")]
mod track;
#[cfg(feature = "demux")]
pub mod webm;

#[cfg(feature = "demux")]
pub use movie::{AudioTrack, Indexer, Indexing, Movie};
#[cfg(feature = "demux")]
pub use track::{BATCH_STRIDE, Codec, ColorTags, Packet, Seek, Track};

use crate::{Rounding, TimeBase};
use std::fmt;

/// The most packets one track may hold.
pub const MAX_PACKETS: usize = 1 << 20;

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

/// `value` ticks of a `from` Hz clock as ticks of a `to` Hz clock, to the nearest tick. A result
/// that saturates is out of range.
fn rescale(value: i64, from: u64, to: u64) -> Result<i64> {
    let tick = |rate: u64| {
        u32::try_from(rate)
            .ok()
            .and_then(|rate| TimeBase::new(1, rate))
            .ok_or(Error::Invalid("zero timescale"))
    };
    match crate::rescale(value, tick(from)?, tick(to)?, Rounding::Nearest) {
        i64::MIN | i64::MAX => Err(Error::Invalid("timestamp out of range")),
        ticks => Ok(ticks),
    }
}
