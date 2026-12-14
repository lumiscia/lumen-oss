//! Media in a host's asset store, which a host binds to the names a composition uses.

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::MediaError;

/// What an asset holds, which its store knows from checking it, and what a composition's
/// `assets` declares each name to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "metadata", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AssetKind {
    Image,
    Video,
    Audio,
    Font,
    /// A binary glTF (`.glb`) 3D model.
    Model,
    /// An equirectangular Radiance `.hdr` or OpenEXR `.exr` environment map.
    Environment,
    /// An Adobe/Resolve `.cube` colour lookup table.
    Lut,
}

impl AssetKind {
    /// The kind's name in JSON and in `#[media(...)]`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Font => "font",
            Self::Model => "model",
            Self::Environment => "environment",
            Self::Lut => "lut",
        }
    }

    /// The kind [`name`](Self::name) gives `name` for.
    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::Image,
            Self::Video,
            Self::Audio,
            Self::Font,
            Self::Model,
            Self::Environment,
            Self::Lut,
        ]
        .into_iter()
        .find(|kind| kind.name() == name)
    }
}

impl fmt::Display for AssetKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Image => "an image",
            Self::Video => "a video",
            Self::Audio => "audio",
            Self::Font => "a font",
            Self::Model => "a model",
            Self::Environment => "an environment map",
            Self::Lut => "a LUT",
        })
    }
}

/// An asset and where its content is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asset {
    Image(PathBuf),
    Video(PathBuf),
    Audio(PathBuf),
    /// One family: the files of its faces, among which weight and style choose.
    Font(Vec<PathBuf>),
    Model(PathBuf),
    Environment(PathBuf),
    Lut(PathBuf),
}

impl Asset {
    pub fn kind(&self) -> AssetKind {
        match self {
            Self::Image(_) => AssetKind::Image,
            Self::Video(_) => AssetKind::Video,
            Self::Audio(_) => AssetKind::Audio,
            Self::Font(_) => AssetKind::Font,
            Self::Model(_) => AssetKind::Model,
            Self::Environment(_) => AssetKind::Environment,
            Self::Lut(_) => AssetKind::Lut,
        }
    }

    /// Where the content is: a font's faces, or the one file of any other kind.
    #[cfg(feature = "render")]
    pub(crate) fn files(&self) -> &[PathBuf] {
        match self {
            Self::Font(files) => files,
            Self::Image(file)
            | Self::Video(file)
            | Self::Audio(file)
            | Self::Model(file)
            | Self::Environment(file)
            | Self::Lut(file) => std::slice::from_ref(file),
        }
    }
}

/// A host's asset store, as rendering and checking see it. An asset's content never changes
/// under its id, so stores name assets by their id instead of looking at their files; a host
/// that replaces an asset's content gives it a new id.
pub trait AssetResolver: Send + Sync + fmt::Debug {
    /// The asset `id` names, or `None` if this host doesn't have it.
    fn resolve(&self, id: &str) -> Option<Asset>;

    /// Whether the video `id` names has sound to read as audio. A host that doesn't know says no.
    fn video_has_audio(&self, _id: &str) -> bool {
        false
    }
}

/// A host without an asset store, where no name binds to stored media.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoAssets;

impl AssetResolver for NoAssets {
    fn resolve(&self, _id: &str) -> Option<Asset> {
        None
    }
}

/// What checking a composition asks a host about each media source it holds as a literal, without
/// opening the media.
pub trait SourceChecker {
    /// Whether the host has `source` as media of one of `kinds`: `Ok`, or the failure rendering
    /// it would raise. `Ok` too for a source the host doesn't check.
    fn check_source(&self, source: &str, kinds: &[AssetKind]) -> Result<(), MediaError>;

    /// Whether `family` names a font this checker checks as a source, as a family the host binds
    /// to stored media is. Other families fall back to other fonts.
    fn checks_font(&self, _family: &str) -> bool {
        false
    }
}
