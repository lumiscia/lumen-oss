use std::fmt::Debug;
use std::sync::{Mutex, MutexGuard};

use crate::audio::AudioResolver;
use crate::error::{LumenError, MediaError, MediaFailure, RenderError};

use super::{
    AssetKind, FileResolver, FontResolver, ImageResolver, MediaIdentity, VideoFrameResolver,
};

/// The fonts one store has loaded and what was shaped and measured with them. Nothing rendered
/// with another store reads them.
#[derive(Debug)]
pub struct TextSession(Mutex<lumen_text::TextSystem>);

impl TextSession {
    pub(crate) fn lock(&self) -> crate::Result<MutexGuard<'_, lumen_text::TextSystem>> {
        self.0.lock().map_err(|_| {
            LumenError::Render(RenderError::Internal {
                details: "text system lock was poisoned".to_string(),
            })
        })
    }

    /// Drops the fonts loaded under the name `family`. A store calls this when it stops serving a
    /// family, as text that no longer names it can still fall back to its faces.
    pub fn remove_family(&self, family: &str) -> crate::Result<()> {
        self.lock()?.remove_family(family);
        Ok(())
    }

    /// Returns to only the bundled fonts, freeing the rest. Do not call this while holding a lock
    /// that a [`MediaStore`] method takes.
    pub fn reset(&self) -> crate::Result<()> {
        *self.lock()? = lumen_text::TextSystem::new();
        Ok(())
    }
}

impl Default for TextSession {
    fn default() -> Self {
        Self(Mutex::new(lumen_text::TextSystem::new()))
    }
}

/// A resolver of one kind of media, after the identity of the bytes it reads.
pub type ResolvedMedia<R> = (MediaIdentity, Box<R>);

/// Where a render's media and fonts come from, by the names the composition uses for them, which
/// a store may bind to files or to media in an asset store.
///
/// Each resolving method serves a source as the kind its use reads it as, and by default serves
/// none of that kind. Video decode settings are the store's own. The engine asks again each frame
/// a source is used, to learn whether its identity changed, so resolving should be cheap once a
/// source has been opened, and font, model and environment resolvers should read their bytes only
/// when asked.
///
/// A source this store doesn't have fails with `media.not_found`, which for a font family
/// [`requires_font`](Self::requires_font) doesn't name makes its text fall back to other fonts.
/// One it has but can't use as the kind asked for fails with why: `media.wrong_kind`,
/// `media.unsupported`, `media.too_large` or `media.decode`.
pub trait MediaStore: Send + Sync + Debug {
    /// `source` as an image.
    fn image(&self, source: &str) -> Result<ResolvedMedia<dyn ImageResolver>, MediaError> {
        Err(MediaError::not_served(source, AssetKind::Image))
    }

    /// `source` as a video.
    fn video(&self, source: &str) -> Result<ResolvedMedia<dyn VideoFrameResolver>, MediaError> {
        Err(MediaError::not_served(source, AssetKind::Video))
    }

    /// `source` as audio, which may be a video's sound.
    fn audio(&self, source: &str) -> Result<ResolvedMedia<dyn AudioResolver>, MediaError> {
        Err(MediaError::not_served(source, AssetKind::Audio))
    }

    /// One family: the files of its faces, among which weight and style choose.
    fn font(&self, family: &str) -> Result<ResolvedMedia<dyn FontResolver>, MediaError> {
        Err(MediaError::not_served(family, AssetKind::Font))
    }

    /// `source` as a file of `kind`, which the engine reads as bytes.
    fn file(
        &self,
        source: &str,
        kind: FileKind,
    ) -> Result<ResolvedMedia<dyn FileResolver>, MediaError> {
        Err(MediaError::not_served(source, kind.into()))
    }

    /// Where this store's fonts load. A store whose fonts can differ from another's under one
    /// family name returns its own; the default is a session shared across the process.
    fn text_session(&self) -> Option<&TextSession> {
        None
    }

    /// Whether text naming `family` must load it from this store rather than fall back to other
    /// fonts, as a family the store binds must.
    fn requires_font(&self, _family: &str) -> bool {
        false
    }
}

impl dyn MediaStore + '_ {
    /// The identity of what this store serves for `source` as `kind`.
    pub fn identity(&self, source: &str, kind: AssetKind) -> Result<MediaIdentity, MediaError> {
        Ok(match kind {
            AssetKind::Image => self.image(source)?.0,
            AssetKind::Video => self.video(source)?.0,
            AssetKind::Audio => self.audio(source)?.0,
            AssetKind::Font => self.font(source)?.0,
            AssetKind::Model => self.file(source, FileKind::Model)?.0,
            AssetKind::Environment => self.file(source, FileKind::Environment)?.0,
            AssetKind::Lut => self.file(source, FileKind::Lut)?.0,
        })
    }
}

/// A kind of media the engine reads as a file's bytes, through [`MediaStore::file`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    /// A binary glTF (`.glb`) 3D model.
    Model,
    /// An equirectangular Radiance `.hdr` or OpenEXR `.exr` environment map.
    Environment,
    /// An Adobe/Resolve `.cube` colour lookup table.
    Lut,
}

impl From<FileKind> for AssetKind {
    fn from(kind: FileKind) -> Self {
        match kind {
            FileKind::Model => Self::Model,
            FileKind::Environment => Self::Environment,
            FileKind::Lut => Self::Lut,
        }
    }
}

impl MediaError {
    fn not_served(source: &str, kind: AssetKind) -> MediaError {
        let details = format!("this store serves no {}", kind.name());
        MediaFailure::not_found(source, details)
            .wanting(&[kind])
            .into()
    }
}
