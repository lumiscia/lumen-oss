//! What the `media_*` expression builtins read: the metadata of a declared asset, read as its
//! declared kind.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{AssetKind, ImageResolver, MediaStore, VideoFrameResolver, resolve_as};
use crate::{audio::AudioResolver, error::MediaError, expr::BuiltinFn};

/// The metadata of one asset. A value the asset doesn't have is `None`, and a read of it fails.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, lumen_macros::StructuralHash,
)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct MediaMetadata {
    /// Seconds it plays: a video's presented frames divided by its frame rate, or an audio
    /// file's duration.
    pub duration_seconds: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    /// A video's presented frames.
    pub frames: Option<u64>,
}

/// The metadata of the assets a composition's expressions read, by name.
pub type AssetMetadata = BTreeMap<String, MediaMetadata>;

impl MediaMetadata {
    /// The metadata of `name`, an asset declared as `kind`, as `store` resolves it as that kind.
    pub fn read(store: &dyn MediaStore, name: &str, kind: AssetKind) -> Result<Self, MediaError> {
        match kind {
            AssetKind::Video => {
                resolve_as::<dyn VideoFrameResolver>(store, name).map(|(_, video)| {
                    let metadata = video.metadata();
                    Self::video(
                        metadata.width,
                        metadata.height,
                        metadata.frame_count,
                        video.exact_fps(),
                    )
                })
            }
            AssetKind::Audio => {
                resolve_as::<dyn AudioResolver>(store, name).map(|(_, audio)| Self {
                    duration_seconds: audio.duration_seconds(),
                    ..Self::default()
                })
            }
            AssetKind::Image => resolve_as::<dyn ImageResolver>(store, name).map(|(_, image)| {
                let metadata = image.metadata();
                Self::image(metadata.width, metadata.height)
            }),
            // Validation refuses a metadata read of any other kind.
            _ => Ok(Self::default()),
        }
    }

    /// A video's metadata: `frames` presented frames of `width` by `height` at `fps`.
    pub fn video(width: u32, height: u32, frames: u32, fps: f64) -> Self {
        Self {
            duration_seconds: (fps > 0.0).then(|| f64::from(frames) / fps),
            width: Some(width),
            height: Some(height),
            fps: Some(fps),
            frames: Some(u64::from(frames)),
        }
    }

    /// An image's metadata.
    pub fn image(width: u32, height: u32) -> Self {
        Self {
            width: Some(width),
            height: Some(height),
            ..Self::default()
        }
    }

    /// What `builtin` reads of this, the metadata of `name`, or why it has no such value.
    pub(crate) fn value(&self, builtin: BuiltinFn, name: &str) -> Result<f64, String> {
        let (what, value) = match builtin {
            BuiltinFn::MediaDuration => ("duration", self.duration_seconds),
            BuiltinFn::MediaWidth => ("width", self.width.map(f64::from)),
            BuiltinFn::MediaHeight => ("height", self.height.map(f64::from)),
            BuiltinFn::MediaFps => ("frame rate", self.fps),
            BuiltinFn::MediaFrames => ("frame count", self.frames.map(|frames| frames as f64)),
            _ => unreachable!("only metadata reads have a name"),
        };
        value.ok_or_else(|| format!("`{name}` has no {what}"))
    }
}

/// Whether an asset of `kind` has the value `builtin` reads: a width or height of a video or an
/// image, a duration of a video or audio, and a frame rate or frame count of a video.
pub(crate) fn has_value(builtin: BuiltinFn, kind: AssetKind) -> bool {
    match builtin {
        BuiltinFn::MediaWidth | BuiltinFn::MediaHeight => {
            matches!(kind, AssetKind::Image | AssetKind::Video)
        }
        BuiltinFn::MediaDuration => matches!(kind, AssetKind::Audio | AssetKind::Video),
        _ => kind == AssetKind::Video,
    }
}
