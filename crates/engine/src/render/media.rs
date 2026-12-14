use std::{
    borrow::Cow,
    collections::HashMap,
    path::{Component, Path, PathBuf},
    sync::{Arc, OnceLock, PoisonError, RwLock},
};

use crate::{
    audio::AudioResolver,
    error::{MediaError, MediaFailure},
    media::{
        Asset, AssetKind, AssetResolver, FfmpegAudioResolver, FfmpegResolverOptions,
        FfmpegVideoResolver, FileKind, FileResolver, FontResolver, ImageFileResolver,
        ImageResolver, MediaBindings, MediaIdentity, MediaStore, NoAssets, ResolvedMedia,
        SourceChecker, TextSession, VideoFrameResolver, image::ImageMemory,
    },
};
use anyhow::{Context, anyhow};

use super::{
    Error, ErrorCode, GpuSettings, RenderConfig,
    fonts::{FontCatalog, ResolvedFont},
    job::DecodeDevice,
};

/// The variable the binaries read [`RenderConfig::hardware_decode`] from, with
/// [`is_enabled_flag`].
pub const HARDWARE_DECODE_ENV: &str = "LUMEN_HARDWARE_DECODE";

/// Serves one render's media from under `root`, with its fonts, and the files and stored media its
/// bindings point names to.
pub struct LocalMediaStore {
    root: PathBuf,
    assets: Arc<dyn AssetResolver>,
    bindings: MediaBindings,
    explain_missing_sources: bool,
    pub(super) video_options: FfmpegResolverOptions,
    pub(super) gpu: GpuSettings,
    pub(super) render_scale: f32,
    audios: Resolvers<FfmpegAudioResolver>,
    images: Resolvers<ImageFileResolver>,
    videos: Resolvers<FfmpegVideoResolver>,
    /// The file each image source under the root resolved to, found once per store, so a store
    /// reads each image file as it was when it first opened it.
    image_paths: RwLock<HashMap<String, String>>,
    image_memory: ImageMemory,
    fonts: FontCatalog,
    text: TextSession,
}

impl LocalMediaStore {
    pub fn new(root: PathBuf, config: &RenderConfig) -> Self {
        tracing::info!(
            media_root = %root.display(),
            prefer_hardware_decode = config.hardware_decode,
            "created local media store"
        );
        let fonts = FontCatalog::new(config.font_dir(), &root, config.system_fonts);
        Self::with_fonts(root, fonts, config)
    }

    /// Decodes video on `device`, a renderer's, where hardware decode runs on it.
    pub(super) fn decode_on(&mut self, device: &DecodeDevice) {
        #[cfg(all(target_os = "linux", feature = "vulkan"))]
        {
            self.video_options.vulkan_device = device.clone();
        }
        #[cfg(not(all(target_os = "linux", feature = "vulkan")))]
        let () = *device;
    }

    pub(super) fn with_fonts(root: PathBuf, fonts: FontCatalog, config: &RenderConfig) -> Self {
        let video_options = FfmpegResolverOptions::with_hardware_decode(config.hardware_decode);
        Self {
            root,
            assets: Arc::new(NoAssets),
            bindings: MediaBindings::default(),
            explain_missing_sources: false,
            video_options,
            gpu: config.gpu.clone(),
            render_scale: config.render_scale,
            audios: Resolvers::default(),
            images: Resolvers::default(),
            videos: Resolvers::default(),
            image_paths: RwLock::new(HashMap::new()),
            image_memory: ImageMemory::new(u64::MAX),
            fonts,
            text: TextSession::default(),
        }
    }

    /// Makes a source that won't resolve say why. Only for a composition its own user runs, as
    /// telling a missing file from one outside the root lets a composition probe the disk.
    pub fn explaining_missing_sources(mut self) -> Self {
        self.explain_missing_sources = true;
        self
    }

    /// Resolves names bound to stored media from `assets`. Without one, they don't resolve.
    pub fn with_assets(mut self, assets: Arc<dyn AssetResolver>) -> Self {
        self.assets = assets;
        self
    }

    pub fn assets(&self) -> &dyn AssetResolver {
        &*self.assets
    }

    /// Sets an optional byte budget for cached image samples and the estimated buffers
    /// needed by concurrent image opens. Decoder scratch space and GPU textures are excluded.
    /// New opens that exceed the budget fail with `media.too_large`. Lowering it below the
    /// current usage leaves existing images available and prevents further opens.
    pub fn with_image_memory_limit(mut self, bytes: u64) -> Self {
        self.image_memory.limit = bytes;
        self
    }

    /// Looks up each name `bindings` binds, as a source or a font family, at its file under the
    /// root instead, with the root's rules for paths, or at its asset in the asset store.
    pub fn with_bindings(mut self, bindings: MediaBindings) -> Self {
        self.bindings = bindings;
        self
    }

    /// The file under the root `source` names: the one bound to it, or the path it is.
    fn local_path(&self, source: &str, kinds: &[AssetKind]) -> Result<PathBuf, MediaError> {
        let path = self.bindings.path(source);
        resolve_local_path_with_root(path, &self.root).map_err(|error| {
            let error = match self.bindings.file(source) {
                Some(file) => error.context(format!("`{source}` is bound to `{file}`")),
                None => error,
            };
            local_path_failure(source, kinds, &error, self.explain_missing_sources).into()
        })
    }

    // Two stores can use the same id for different content.
    fn asset_identity(id: &str, files: &[PathBuf]) -> MediaIdentity {
        let mut key = format!("asset:{id}");
        for file in files {
            key.push_str(&format!(":{file:?}"));
        }
        MediaIdentity::of_key(&key)
    }

    /// The file `source` names: the stored media it is bound to, which must be of kind `kind` and
    /// is named by its id, or a file under the root, which is named by the file's metadata when it
    /// is opened. An image's path is found the first time only.
    fn stored_source(
        &self,
        source: &str,
        kind: AssetKind,
    ) -> Result<(String, Option<MediaIdentity>), MediaError> {
        let bound = self.bindings.bound_asset(&*self.assets, source, &[kind])?;
        if let Some((id, asset)) = bound {
            let identity = Self::asset_identity(id, asset.files());
            // Only a font has more than one file, and fonts resolve as fonts only.
            let path = asset.files()[0].to_string_lossy().to_string();
            return Ok((path, Some(identity)));
        }
        if kind == AssetKind::Image
            && let Some(path) = (self.image_paths.read())
                .unwrap_or_else(PoisonError::into_inner)
                .get(source)
        {
            return Ok((path.clone(), None));
        }
        let path = self
            .local_path(source, &[kind])?
            .to_string_lossy()
            .to_string();
        if kind == AssetKind::Image {
            (self.image_paths.write())
                .unwrap_or_else(PoisonError::into_inner)
                .insert(source.to_string(), path.clone());
        }
        Ok((path, None))
    }

    /// The fonts `font_family` names: the stored font or file bound to it, or the family's files.
    fn resolved_font(&self, font_family: &str) -> Result<Option<ResolvedFont>, MediaError> {
        let font = [AssetKind::Font];
        let bound = self
            .bindings
            .bound_asset(&*self.assets, font_family, &font)?;
        if let Some((id, Asset::Font(files))) = bound {
            let identity = Self::asset_identity(id, &files);
            return Ok(Some(ResolvedFont::new(font_family, identity, files)));
        }
        if self.bindings.file(font_family).is_some() {
            let file = self.local_path(font_family, &font)?;
            return Ok(self.fonts.resolve(font_family, || Some(file)));
        }
        Ok(self
            .fonts
            .resolve(font_family, || self.local_path(font_family, &font).ok()))
    }

    /// `source` opened through `cache` by `open`, which is given the file it names, as a resolver
    /// whose failures name `source`.
    fn opened<T>(
        &self,
        source: &str,
        kind: AssetKind,
        cache: &Resolvers<T>,
        open: impl FnOnce(&str) -> Result<T, MediaError>,
    ) -> Result<ResolvedMedia<Written<T>>, MediaError> {
        let (resolved, identity) = self.stored_source(source, kind)?;
        let (identity, inner) = cached_resolver(cache, &resolved, identity, || open(&resolved))
            .map_err(|error| error.written_as(&resolved, source))?;
        Ok((identity, Written::new(source, &resolved, inner)))
    }
}

/// A file opened once per store, and its identity when it was opened.
type Opened<T> = (MediaIdentity, Arc<T>);

type ResolverSlot<T> = OnceLock<Result<Opened<T>, MediaError>>;
type Resolvers<T> = RwLock<HashMap<String, Arc<ResolverSlot<T>>>>;

/// A resolver of the file `resolved`, whose failures name `written`, the source as the composition
/// wrote it, instead: a path in the media root or the asset store means nothing to a client, and
/// is not theirs to learn.
struct Written<T> {
    written: String,
    resolved: String,
    inner: Arc<T>,
}

impl<T> Written<T> {
    fn new(written: &str, resolved: &str, inner: Arc<T>) -> Box<Self> {
        Box::new(Self {
            written: written.to_string(),
            resolved: resolved.to_string(),
            inner,
        })
    }

    fn named(&self, error: MediaError) -> MediaError {
        error.written_as(&self.resolved, &self.written)
    }
}

impl<T: ImageResolver> ImageResolver for Written<T> {
    fn metadata(&self) -> crate::media::ImageMetadata {
        self.inner.metadata()
    }

    fn frame(&self) -> Result<crate::media::MediaFrame, MediaError> {
        self.inner.frame().map_err(|error| self.named(error))
    }

    fn color_warning(&self) -> Option<&str> {
        self.inner.color_warning()
    }
}

impl<T: VideoFrameResolver> VideoFrameResolver for Written<T> {
    fn metadata(&self) -> crate::media::VideoMetadata {
        self.inner.metadata()
    }

    fn exact_fps(&self) -> f64 {
        self.inner.exact_fps()
    }

    fn enqueue_frame(&self, frame: u32) -> Result<(), MediaError> {
        self.inner
            .enqueue_frame(frame)
            .map_err(|error| self.named(error))
    }

    fn frame(&self, frame: u32) -> Result<crate::media::MediaFrame, MediaError> {
        self.inner.frame(frame).map_err(|error| self.named(error))
    }

    fn retain_frames(&self, frames: &[u32]) {
        self.inner.retain_frames(frames);
    }

    fn color_warning(&self) -> Option<&str> {
        self.inner.color_warning()
    }
}

impl<T: AudioResolver> AudioResolver for Written<T> {
    fn duration_seconds(&self) -> Option<f64> {
        self.inner.duration_seconds()
    }

    fn resolve_range(
        &self,
        start_sample: u64,
        frames: usize,
    ) -> Result<Arc<crate::audio::AudioBuffer>, MediaError> {
        self.inner
            .resolve_range(start_sample, frames)
            .map_err(|error| self.named(error))
    }
}

/// The resolver cached for the file `source`, opened with `open` if there is none, and named by
/// `identity`, or else by what the file was just before. Concurrent first requests wait for one
/// open, and a failed open leaves the next request to try again.
fn cached_resolver<T>(
    cache: &Resolvers<T>,
    source: &str,
    identity: Option<MediaIdentity>,
    open: impl FnOnce() -> Result<T, MediaError>,
) -> Result<Opened<T>, MediaError> {
    let slot = cache
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(source)
        .cloned();
    let slot = slot.unwrap_or_else(|| {
        let mut cache = cache.write().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(cache.entry(source.to_string()).or_default())
    });
    slot.get_or_init(|| {
        let identity = identity.unwrap_or_else(|| MediaIdentity::of_file(source));
        open()
            .map(|resolver| (identity, Arc::new(resolver)))
            .inspect_err(|_| {
                // Only this initializer can remove its slot. Current waiters share the error.
                cache
                    .write()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(source);
            })
    })
    .clone()
}

impl std::fmt::Debug for LocalMediaStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalMediaStore")
            .field("root", &self.root)
            .field("video_options", &self.video_options)
            .finish_non_exhaustive()
    }
}

/// Whether a variable's `value` turns its setting on: `1`, `true`, `yes` or `on`, in any case.
pub fn is_enabled_flag(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

/// A name bound to stored media must be in the asset store, and a name bound to a file or a path
/// must name a file under the root as a render finds it, which is not opened.
impl SourceChecker for LocalMediaStore {
    fn check_source(&self, source: &str, kinds: &[AssetKind]) -> Result<(), MediaError> {
        match self.bindings.bound_asset(&*self.assets, source, kinds)? {
            Some(_) => Ok(()),
            None => self.local_path(source, kinds).map(drop),
        }
    }

    fn checks_font(&self, family: &str) -> bool {
        self.bindings.binds(family)
    }
}

impl MediaStore for LocalMediaStore {
    fn image(&self, source: &str) -> Result<ResolvedMedia<dyn ImageResolver>, MediaError> {
        let (identity, image) = self.opened(source, AssetKind::Image, &self.images, |file| {
            ImageFileResolver::open_within(file, &self.image_memory)
        })?;
        Ok((identity, image))
    }

    fn video(&self, source: &str) -> Result<ResolvedMedia<dyn VideoFrameResolver>, MediaError> {
        let (identity, video) = self.opened(source, AssetKind::Video, &self.videos, |file| {
            let start = std::time::Instant::now();
            let resolver = FfmpegVideoResolver::open_with_options(
                file.to_string(),
                self.video_options.clone(),
            )
            .and_then(|resolver| {
                if resolver.is_image() {
                    return Err(MediaFailure::wrong_kind(
                        file,
                        &[AssetKind::Video],
                        Some(AssetKind::Image),
                        "the file is an image",
                    )
                    .into());
                }
                Ok(resolver)
            })
            .inspect_err(|error| {
                tracing::warn!(
                    source,
                    error = %error.clone().written_as(file, source),
                    open_ms = start.elapsed().as_secs_f64() * 1000.0,
                    "failed opening video media resolver"
                );
            })?;
            tracing::info!(
                source,
                open_ms = start.elapsed().as_secs_f64() * 1000.0,
                width = resolver.metadata().width,
                height = resolver.metadata().height,
                frames = resolver.metadata().frame_count,
                fps = resolver.metadata().fps,
                decode_mode = resolver.decode_mode_label(),
                decode_unavailable_reason = resolver.decode_unavailable_reason(),
                "opened video media resolver"
            );
            Ok(resolver)
        })?;
        Ok((identity, video))
    }

    fn audio(&self, source: &str) -> Result<ResolvedMedia<dyn AudioResolver>, MediaError> {
        let (identity, audio) = self.opened(source, AssetKind::Audio, &self.audios, |file| {
            FfmpegAudioResolver::open(file.to_string())
        })?;
        Ok((identity, audio))
    }

    fn font(&self, family: &str) -> Result<ResolvedMedia<dyn FontResolver>, MediaError> {
        let font = self.resolved_font(family)?.ok_or_else(|| {
            MediaFailure::not_found(family, "no font has this family name")
                .wanting(&[AssetKind::Font])
        })?;
        Ok((font.identity().clone(), Box::new(font)))
    }

    fn file(
        &self,
        source: &str,
        kind: FileKind,
    ) -> Result<ResolvedMedia<dyn FileResolver>, MediaError> {
        let (label, limit) = match kind {
            FileKind::Model => ("model", lumen_3d::model::MAX_MODEL_BYTES),
            FileKind::Environment => (
                "environment map",
                lumen_3d::environment::MAX_ENVIRONMENT_BYTES,
            ),
            FileKind::Lut => ("LUT", crate::media::MAX_LUT_BYTES),
        };
        let (path, identity) = self.stored_source(source, kind.into())?;
        let file = SceneFile::open(source, path, identity, label, limit)?;
        Ok((file.identity.clone(), Box::new(file)))
    }

    fn text_session(&self) -> Option<&TextSession> {
        Some(&self.text)
    }

    fn requires_font(&self, family: &str) -> bool {
        self.bindings.binds(family)
    }
}

/// A model or environment map file, read only when a render hasn't loaded its identity.
struct SceneFile {
    /// The source the composition wrote, which failures name.
    source: String,
    path: String,
    identity: MediaIdentity,
    /// What the file holds, such as "model".
    kind: &'static str,
    limit: usize,
}

impl SceneFile {
    fn open(
        source: &str,
        path: String,
        identity: Option<MediaIdentity>,
        kind: &'static str,
        limit: usize,
    ) -> Result<Self, MediaError> {
        let metadata = std::fs::metadata(&path)
            .map_err(|error| MediaFailure::from_io(source, kind, &error))?;
        if metadata.len() > limit as u64 {
            return Err(too_large(source, kind, limit, Some(metadata.len())).into());
        }
        Ok(Self {
            source: source.to_string(),
            identity: identity.unwrap_or_else(|| MediaIdentity::of_file(&path)),
            path,
            kind,
            limit,
        })
    }
}

/// `kind` is larger than the `limit` bytes a file of it may be.
fn too_large(source: &str, kind: &str, limit: usize, actual: Option<u64>) -> MediaFailure {
    MediaFailure::too_large(
        source,
        format!(
            "the {kind} is larger than the {} MiB it may be",
            limit >> 20
        ),
        limit as u64,
        actual,
    )
}

impl FileResolver for SceneFile {
    /// The file's bytes, checked against the limit again, since it can grow after it is opened.
    fn data(&self) -> Result<Cow<'_, [u8]>, MediaError> {
        use std::io::Read;

        let file = std::fs::File::open(&self.path)
            .map_err(|error| MediaFailure::from_io(&self.source, self.kind, &error))?;
        let mut bytes = Vec::new();
        file.take(self.limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| MediaFailure::from_io(&self.source, self.kind, &error))?;
        if bytes.len() > self.limit {
            return Err(too_large(&self.source, self.kind, self.limit, None).into());
        }
        Ok(Cow::Owned(bytes))
    }
}

/// Why `source`, a path under the media root, doesn't resolve: `media.not_found`, unless the system
/// ran short of descriptors or memory while looking, which can pass and says so.
fn local_path_failure(
    source: &str,
    kinds: &[AssetKind],
    error: &anyhow::Error,
    explain: bool,
) -> MediaFailure {
    let shortage = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<std::io::Error>())
        .map(|io| MediaFailure::from_io(source, "the file", io))
        .filter(|failure| failure.transient);
    shortage
        .unwrap_or_else(|| {
            let reason = if explain {
                format!("{error:#}")
            } else {
                "no such file in the media root".to_string()
            };
            MediaFailure::not_found(source, reason)
        })
        .wanting(kinds)
}

/// `root`, or the current directory, made absolute.
pub(super) fn media_root(root: Option<&Path>) -> Result<PathBuf, Error> {
    let root = root.unwrap_or(Path::new("."));
    root.canonicalize().map_err(|error| {
        Error::new(
            ErrorCode::InvalidConfig,
            format!("failed to resolve media root `{}`", root.display()),
            false,
        )
        .caused_by(error)
    })
}

fn resolve_local_path_with_root(source: &str, root: &Path) -> anyhow::Result<PathBuf> {
    let root = root
        .canonicalize()
        .with_context(|| format!("failed to canonicalize media root `{}`", root.display()))?;

    if source.starts_with("http://") || source.starts_with("https://") {
        return Err(anyhow!("remote media source `{source}` is not supported"));
    }

    if source.contains("://") && !source.starts_with("file://") {
        return Err(anyhow!("unsupported asset URI scheme for `{source}`"));
    }

    let raw_path = source.strip_prefix("file://").unwrap_or(source);
    let path = Path::new(raw_path);
    if path.as_os_str().is_empty() {
        return Err(anyhow!("asset path must not be empty"));
    }

    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(anyhow!(
            "parent traversal is not allowed in asset paths: `{source}`"
        ));
    }

    let candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    };

    let candidate = candidate.canonicalize().with_context(|| {
        format!(
            "failed to canonicalize asset path `{}`",
            candidate.display()
        )
    })?;

    if !candidate.starts_with(&root) {
        return Err(anyhow!(
            "asset path escapes allowed media root: `{}`",
            candidate.display()
        ));
    }

    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use crate::{
        error::MediaReason,
        expr::{Expression, ExpressionContext},
        media::{Asset, MediaBinding, MediaMetadata, test_ffmpeg::ffmpeg},
    };

    use super::*;

    const ROBOTO: &[u8] = include_bytes!("../../../text/assets/roboto/Roboto-Regular.ttf");

    fn identity(store: &LocalMediaStore, source: &str, kind: AssetKind) -> MediaIdentity {
        match (store as &dyn MediaStore).identity(source, kind) {
            Ok(identity) => identity,
            Err(error) => panic!("{source}: {error}"),
        }
    }

    /// Which sources resolve under the media root.
    #[test]
    fn sources_resolve_only_inside_the_media_root() {
        #[derive(serde::Deserialize)]
        struct Case {
            source: String,
            provided: bool,
            code: Option<String>,
        }
        #[derive(serde::Deserialize)]
        struct Rules {
            cases: Vec<Case>,
        }
        let rules: Rules =
            serde_json::from_str(include_str!("../../tests/fixtures/source-rules.json")).unwrap();
        for case in rules.cases {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("root");
            std::fs::create_dir_all(root.join("clips")).unwrap();
            let store = LocalMediaStore::new(root.clone(), &RenderConfig::default());
            if case.provided && (!case.source.contains("://") || case.source.starts_with("file://"))
            {
                let path = case.source.trim_start_matches("file://");
                std::fs::write(root.join(path), b"glTF").unwrap();
            }
            let code = store
                .file(&case.source, FileKind::Model)
                .err()
                .map(|error| error.failure().expect("a media failure").code().to_string());
            assert_eq!(code, case.code, "{}", case.source);
        }
    }

    #[cfg(unix)]
    #[test]
    fn running_out_of_descriptors_while_resolving_a_path_is_not_a_missing_file() {
        let shortage = anyhow::Error::new(std::io::Error::from_raw_os_error(libc::EMFILE))
            .context("failed to canonicalize asset path `/media/a.png`");
        let failure = local_path_failure("a.png", &[AssetKind::Image], &shortage, false);
        assert_eq!(failure.code(), "media.decode");
        assert!(failure.transient);
        let missing = anyhow::Error::new(std::io::Error::from_raw_os_error(libc::ENOENT))
            .context("failed to canonicalize asset path");
        let failure = local_path_failure("a.png", &[AssetKind::Image], &missing, false);
        assert_eq!(failure.code(), "media.not_found");
        assert!(!failure.transient);
    }

    #[test]
    fn a_source_outside_the_root_fails_like_a_missing_one() {
        let outside = tempfile::NamedTempFile::new().unwrap();
        let root = tempfile::tempdir().unwrap();
        let store = LocalMediaStore::new(
            root.path().canonicalize().unwrap(),
            &RenderConfig::default(),
        );
        let outside = outside.path().display().to_string();
        let failure = |source: &str| match store.image(source) {
            Ok(_) => panic!("{source} should not open"),
            Err(error) => error.to_string(),
        };

        assert_eq!(
            failure("missing.png"),
            "image `missing.png` not found: no such file in the media root"
        );
        assert_eq!(
            failure(&outside),
            format!("image `{outside}` not found: no such file in the media root")
        );
    }

    #[test]
    fn a_store_for_its_own_user_says_why_a_source_failed() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        std::fs::write(root.join("corrupt.png"), b"not a png").unwrap();
        let store = LocalMediaStore::new(root.clone(), &RenderConfig::default())
            .explaining_missing_sources();
        let failure = |source: &str| match store.image(source) {
            Ok(_) => panic!("{source} should not open"),
            Err(error) => error.to_string(),
        };

        assert_eq!(
            failure("missing.png"),
            format!(
                "image `missing.png` not found: failed to canonicalize asset path `{}`: No such file or directory (os error 2)",
                root.join("missing.png").display()
            )
        );
        assert_eq!(
            failure("corrupt.png"),
            "image `corrupt.png` failed to decode: the file is not in a recognised image format"
        );
        assert!(failure("../secret.png").contains("parent traversal"));
        assert!(failure("https://example.com/image.png").contains("remote media source"));
    }

    #[cfg(unix)]
    #[test]
    fn a_store_reads_an_image_source_from_the_file_it_first_found() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        for (name, side) in [("a.png", 1), ("b.png", 2)] {
            image::RgbaImage::new(side, side)
                .save(root.join(name))
                .unwrap();
        }
        std::os::unix::fs::symlink(root.join("a.png"), root.join("link.png")).unwrap();
        let store = LocalMediaStore::new(root.clone(), &RenderConfig::default());
        let first = identity(&store, "link.png", AssetKind::Image);

        std::fs::remove_file(root.join("link.png")).unwrap();
        std::os::unix::fs::symlink(root.join("b.png"), root.join("link.png")).unwrap();
        assert_eq!(identity(&store, "link.png", AssetKind::Image), first);
        let size = |store: &LocalMediaStore| {
            let image = store.image("link.png").unwrap().1;
            image.metadata().width
        };
        assert_eq!(size(&store), 1);
        let next_job = LocalMediaStore::new(root, &RenderConfig::default());
        assert_eq!(size(&next_job), 2);
    }

    /// A media root holding `font` as the job's `Roboto`.
    fn job_with_roboto(font: &[u8]) -> (tempfile::TempDir, LocalMediaStore) {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("assets/fonts")).unwrap();
        std::fs::write(root.path().join("assets/fonts/Roboto.ttf"), font).unwrap();
        let store = LocalMediaStore::new(
            root.path().canonicalize().unwrap(),
            &RenderConfig::default(),
        );
        (root, store)
    }

    fn roboto_width(store: &LocalMediaStore) -> f64 {
        Expression::parse("text_width(\"WWW\", 32, 0, \"Roboto\")")
            .unwrap()
            .evaluate(&ExpressionContext {
                media: Some(store),
                ..Default::default()
            })
            .unwrap()
            .as_f64()
            .unwrap()
    }

    #[test]
    fn jobs_measure_one_family_with_their_own_font_files() {
        // A larger em square draws the same outlines at half the size.
        let mut half_size = ROBOTO.to_vec();
        let tables = u16::from_be_bytes([half_size[4], half_size[5]]) as usize;
        let head = half_size[12..12 + tables * 16]
            .chunks(16)
            .find(|table| &table[..4] == b"head")
            .unwrap();
        let units = u32::from_be_bytes(head[8..12].try_into().unwrap()) as usize + 18;
        let em = u16::from_be_bytes([half_size[units], half_size[units + 1]]);
        half_size[units..units + 2].copy_from_slice(&(em * 2).to_be_bytes());

        let (_full_root, full) = job_with_roboto(ROBOTO);
        let (_half_root, half) = job_with_roboto(&half_size);
        let full_width = roboto_width(&full);
        assert!((roboto_width(&half) * 2.0 - full_width).abs() < 1.0);

        // Jobs running together keep to their own files too.
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..100 {
                    assert_eq!(roboto_width(&full), full_width);
                }
            });
            scope.spawn(|| {
                for _ in 0..100 {
                    assert!((roboto_width(&half) * 2.0 - full_width).abs() < 1.0);
                }
            });
        });
    }

    #[test]
    fn a_store_takes_its_font_directory_and_decode_switch_from_its_config() {
        const INTER: &[u8] = include_bytes!("../../../text/assets/inter/InterVariable-Latin.ttf");
        let fonts = tempfile::tempdir().unwrap();
        std::fs::write(fonts.path().join("inter.ttf"), INTER).unwrap();
        let root = tempfile::tempdir().unwrap();
        let config = RenderConfig {
            font_dir: Some(fonts.path().to_path_buf()),
            hardware_decode: true,
            gpu: GpuSettings {
                force_fallback_adapter: true,
                ..GpuSettings::default()
            },
            ..RenderConfig::default()
        };

        let store = LocalMediaStore::new(root.path().canonicalize().unwrap(), &config);

        let id = identity(&store, "Inter", AssetKind::Font);
        let id = id.as_str();
        assert!(id.contains(&fonts.path().display().to_string()), "{id}");
        assert!(store.video_options.prefer_hardware_decode);
        assert!(store.gpu.force_fallback_adapter);
        let default = LocalMediaStore::new(root.path().to_path_buf(), &RenderConfig::default());
        assert!(!default.video_options.prefer_hardware_decode);
        assert!(!default.gpu.force_fallback_adapter);
    }

    #[test]
    fn enabled_flags_are_the_usual_yes_words() {
        for value in ["1", "true", "YES", " on "] {
            assert!(is_enabled_flag(value), "{value}");
        }
        for value in ["", "0", "off", "enabled"] {
            assert!(!is_enabled_flag(value), "{value}");
        }
    }

    #[test]
    fn a_changed_font_file_changes_its_identity() {
        let (root, store) = job_with_roboto(ROBOTO);
        let before = identity(&store, "Roboto", AssetKind::Font);
        let changed = [ROBOTO, &[0]].concat();
        std::fs::write(root.path().join("assets/fonts/Roboto.ttf"), changed).unwrap();

        let next_job = LocalMediaStore::new(
            root.path().canonicalize().unwrap(),
            &RenderConfig::default(),
        );
        assert_ne!(identity(&next_job, "Roboto", AssetKind::Font), before);
    }

    #[test]
    fn a_rewritten_file_has_a_new_identity_in_the_next_job_for_every_kind() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        // Each version of a file has other content, of another length.
        let write = |name: &str, version: u32| -> bool {
            let path = root.join(name);
            let (lavfi, output): (String, &[&str]) = match name {
                "plate.png" => (
                    format!("color=c=red:s={}x2", 2 * version),
                    &["-frames:v", "1"],
                ),
                "clip.mp4" => (
                    format!("color=c=red:s={}x16:d=0.2", 16 * version),
                    &["-c:v", "libx264", "-pix_fmt", "yuv420p"],
                ),
                "tone.wav" => (format!("sine=frequency=440:duration=0.{version}"), &[]),
                _ => {
                    std::fs::write(&path, b"glTF#?RADIANCE".repeat(version as usize)).unwrap();
                    return true;
                }
            };
            ffmpeg(&[&["-f", "lavfi", "-i", &lavfi], output].concat(), &path)
        };
        let next_job = || LocalMediaStore::new(root.clone(), &RenderConfig::default());
        for (name, kind) in [
            ("plate.png", AssetKind::Image),
            ("clip.mp4", AssetKind::Video),
            ("tone.wav", AssetKind::Audio),
            ("fox.glb", AssetKind::Model),
            ("sky.hdr", AssetKind::Environment),
        ] {
            if !write(name, 1) {
                continue;
            }
            let before = identity(&next_job(), name, kind);
            assert_eq!(identity(&next_job(), name, kind), before, "{name}");
            assert!(write(name, 2));
            assert_ne!(identity(&next_job(), name, kind), before, "{name}");
        }
    }

    #[test]
    fn an_asset_is_named_by_its_id_and_file_not_the_files_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let stored = dir.path().join("m_1");
        std::fs::write(&stored, b"glTF").unwrap();
        let store = LocalMediaStore::new(dir.path().to_path_buf(), &RenderConfig::default())
            .with_assets(Arc::new(Stored(HashMap::from([
                ("one", Asset::Model(stored.clone())),
                ("two", Asset::Model(stored.clone())),
                ("face", Asset::Font(vec![stored.clone()])),
            ]))))
            .with_bindings(bound(&["one", "two", "face"]));
        let model = |id: &str| identity(&store, id, AssetKind::Model);
        let font = || identity(&store, "face", AssetKind::Font);
        let (one, face) = (model("one"), font());
        assert_ne!(model("two"), one);
        // A file the asset store holds doesn't change under its id, so it isn't looked at.
        std::fs::write(&stored, b"glTF, longer").unwrap();
        assert_eq!(model("one"), one);
        assert_eq!(font(), face);
    }

    #[test]
    fn a_font_staged_under_its_alias_serves_the_family_of_that_name() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("brand"), ROBOTO).unwrap();
        let store = LocalMediaStore::new(
            root.path().canonicalize().unwrap(),
            &RenderConfig::default(),
        );

        let font = store.font("brand").unwrap().1;
        assert_eq!(font.data().unwrap(), vec![ROBOTO.to_vec()]);
        let other = store.font("other").err().unwrap();
        assert_eq!(other.code(), "media.not_found");
    }

    #[test]
    fn a_bound_file_must_hold_the_kind_it_is_opened_as() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        image::RgbaImage::new(4, 4)
            .save(root.join("still.png"))
            .unwrap();
        let video = [
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=32x16:rate=30:duration=0.2",
        ];
        if !ffmpeg(
            &[&video[..], &["-c", "libx264"]].concat(),
            &root.join("clip.mp4"),
        ) {
            return;
        }
        let bindings = MediaBindings::from_json(
            r#"{ "film": { "file": "still.png" }, "photo": { "file": "clip.mp4" } }"#,
        )
        .unwrap();
        let store = LocalMediaStore::new(root, &RenderConfig::default()).with_bindings(bindings);
        for (name, kind) in [("film", AssetKind::Video), ("photo", AssetKind::Image)] {
            let Err(error) = (&store as &dyn MediaStore).identity(name, kind) else {
                panic!("`{name}` resolved as {kind}");
            };
            assert_eq!(error.code(), "media.wrong_kind", "{name}: {error}");
            assert!(error.to_string().contains(name), "{error}");
        }
    }

    #[test]
    fn a_bound_name_resolves_and_checks_as_its_file_under_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir_all(root.join("clips")).unwrap();
        let root = root.canonicalize().unwrap();
        image::RgbaImage::new(3, 3)
            .save(root.join("clips/logo.png"))
            .unwrap();
        std::fs::write(root.join("clips/robot.glb"), b"glTF").unwrap();
        std::fs::write(root.join("brand.ttf"), ROBOTO).unwrap();
        std::fs::write(dir.path().join("outside.png"), b"").unwrap();
        image::RgbaImage::new(5, 5)
            .save_with_format(root.join("hero"), image::ImageFormat::Png)
            .unwrap();
        let bindings = MediaBindings::from_json(
            r#"{
                "hero": { "file": "clips/logo.png" },
                "robot": { "file": "clips/robot.glb" },
                "Brand": { "file": "brand.ttf" },
                "missing": { "file": "clips/missing.png" },
                "outside": { "file": "../outside.png" }
            }"#,
        )
        .unwrap();
        let store = LocalMediaStore::new(root.clone(), &RenderConfig::default())
            .with_bindings(bindings)
            .explaining_missing_sources();

        let image = store.image("hero").unwrap().1;
        assert_eq!(
            image.metadata().width,
            3,
            "the binding wins over a file named `hero`"
        );
        assert_eq!(
            identity(&store, "hero", AssetKind::Image),
            identity(&store, "clips/logo.png", AssetKind::Image)
        );
        let model = store.file("robot", FileKind::Model).unwrap().1;
        assert_eq!(&*model.data().unwrap(), b"glTF");
        let font = store.font("Brand").unwrap().1;
        assert_eq!(font.data().unwrap(), vec![ROBOTO.to_vec()]);
        assert!(store.check_source("hero", &[AssetKind::Image]).is_ok());

        let missing = store
            .check_source("missing", &[AssetKind::Image])
            .unwrap_err();
        assert_eq!(missing.code(), "media.not_found");
        assert!(
            missing.to_string().starts_with(
                "image `missing` not found: `missing` is bound to `clips/missing.png`"
            ),
            "{missing}"
        );
        let outside = store.image("outside").err().unwrap();
        assert!(
            outside.to_string().contains("parent traversal"),
            "{outside}"
        );
        assert!(store.font("missing").is_err());

        let unbound = LocalMediaStore::new(root, &RenderConfig::default());
        let image = unbound.image("hero").unwrap().1;
        assert_eq!(image.metadata().width, 5);
    }

    #[test]
    fn concurrent_first_requests_share_one_open() {
        let cache = Resolvers::default();
        let opens = std::sync::atomic::AtomicUsize::new(0);
        let started = std::sync::Barrier::new(2);
        let request = || {
            started.wait();
            cached_resolver(&cache, "a.png", None, || {
                opens.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(50));
                Ok(())
            })
            .unwrap()
            .1
        };

        let (first, second) = std::thread::scope(|scope| {
            let first = scope.spawn(request);
            let second = scope.spawn(request);
            (first.join().unwrap(), second.join().unwrap())
        });

        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(opens.into_inner(), 1);
    }

    #[test]
    fn an_image_memory_limit_counts_each_file_once_and_frees_a_failed_open() {
        let root = tempfile::tempdir().unwrap();
        let path = |name: &str| root.path().join(name);
        for (name, side) in [("small.png", 64), ("large.png", 1024), ("other.png", 1024)] {
            image::RgbaImage::new(side, side).save(path(name)).unwrap();
        }
        let other = std::fs::read(path("other.png")).unwrap();
        std::fs::write(path("truncated.png"), &other[..other.len() / 2]).unwrap();
        let bindings = MediaBindings::try_from(HashMap::from([(
            "hero".to_string(),
            MediaBinding::File("other.png".to_string()),
        )]))
        .unwrap();
        // Room for one large image and the small one, but not for two large ones.
        let store = LocalMediaStore::new(root.path().to_path_buf(), &RenderConfig::default())
            .with_bindings(bindings)
            .with_image_memory_limit(6 << 20);

        assert_eq!(
            store.image("truncated.png").err().unwrap().code(),
            "media.decode"
        );
        for source in ["large.png", "./large.png", "small.png", "large.png"] {
            store.image(source).unwrap();
        }
        // Changing the budget must preserve the bytes already held.
        let store = store.with_image_memory_limit(7 << 20);
        let error = store.image("hero").err().unwrap();
        assert_eq!(error.code(), "media.too_large");
        assert!(error.to_string().starts_with("image `hero`"), "{error}");
        store
            .with_image_memory_limit(10 << 20)
            .image("hero")
            .unwrap();
    }

    #[test]
    fn a_16_bit_image_needs_room_for_the_linear_conversion_table() {
        let root = tempfile::tempdir().unwrap();
        image::DynamicImage::new_rgba16(256, 256)
            .save(root.path().join("deep.png"))
            .unwrap();
        let store = LocalMediaStore::new(root.path().to_path_buf(), &RenderConfig::default());
        // 512 KiB of samples plus one 256 KiB table shared by all three channels.
        let store = store.with_image_memory_limit(768 * 1024 - 1);
        assert_eq!(
            store.image("deep.png").err().unwrap().code(),
            "media.too_large"
        );
        store
            .with_image_memory_limit(768 * 1024)
            .image("deep.png")
            .unwrap();
    }

    /// Stored media by id, where `talk` is the one video with sound.
    #[derive(Debug, Clone)]
    struct Stored(HashMap<&'static str, Asset>);

    /// Each of `ids` bound, under its own name, to the stored media of that id.
    fn bound(ids: &[&str]) -> MediaBindings {
        MediaBindings::try_from(
            ids.iter()
                .map(|id| (id.to_string(), MediaBinding::Asset(id.to_string())))
                .collect::<HashMap<_, _>>(),
        )
        .unwrap()
    }

    impl AssetResolver for Stored {
        fn resolve(&self, id: &str) -> Option<Asset> {
            self.0.get(id).cloned()
        }

        fn video_has_audio(&self, id: &str) -> bool {
            id == "talk"
        }
    }

    #[test]
    fn a_failure_after_open_names_the_source_as_written_not_the_file() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let assets = tempfile::tempdir().unwrap();
        let assets = assets.path().canonicalize().unwrap();
        let tone = |path: &Path| {
            let args = [
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:a",
                "pcm_s16le",
            ];
            let made = ffmpeg(&args, &path.with_extension("wav"));
            if made {
                std::fs::rename(path.with_extension("wav"), path).unwrap();
            }
            made
        };
        let (plain, stored) = (root.join("tone.wav"), assets.join("voice"));
        if !tone(&plain) || !tone(&stored) {
            return;
        }
        let store = LocalMediaStore::new(root.clone(), &RenderConfig::default())
            .with_assets(Arc::new(Stored(HashMap::from([(
                "voice",
                Asset::Audio(stored.clone()),
            )]))))
            .with_bindings(bound(&["voice"]));
        for (source, file) in [("tone.wav", &plain), ("voice", &stored)] {
            let resolver = store.audio(source).unwrap().1;
            resolver.resolve_range(0, 1024).unwrap();
            // The file goes away, as a truncated or replaced one would fail the next read.
            std::fs::remove_file(file).unwrap();
            let error = resolver.resolve_range(40_000, 1024).unwrap_err();
            let failure = error.failure().expect("a media failure");
            assert_eq!(failure.source, source);
            for dir in [&root, &assets] {
                let shown = dir.display().to_string();
                assert!(!error.to_string().contains(&shown), "{error}");
            }
        }
    }

    #[test]
    fn bound_stored_media_resolves_through_the_asset_store_wherever_it_keeps_it() {
        let assets = tempfile::tempdir().unwrap();
        let image = assets.path().join("logo");
        std::fs::write(&image, b"not a png").unwrap();
        let font = assets.path().join("brand");
        std::fs::write(&font, ROBOTO).unwrap();
        let fox = assets.path().join("fox");
        std::fs::write(&fox, b"glTF").unwrap();
        let sky = assets.path().join("sky");
        std::fs::write(&sky, b"#?RADIANCE").unwrap();
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let store = LocalMediaStore::new(root.clone(), &RenderConfig::default())
            .with_assets(Arc::new(Stored(HashMap::from([
                ("logo", Asset::Image(image.clone())),
                ("brand", Asset::Font(vec![font])),
                ("fox", Asset::Model(fox)),
                ("sky", Asset::Environment(sky)),
            ]))))
            .with_bindings(bound(&["logo", "other", "brand", "fox", "sky"]));
        let image_error = |source: &str| match store.image(source) {
            Ok(_) => panic!("{source} should not open"),
            Err(error) => error,
        };

        let decode = image_error("logo");
        assert_eq!(decode.code(), "media.decode");
        assert!(decode.to_string().contains("`logo`"), "{decode}");
        assert_eq!(image_error("other").code(), "media.not_found");
        assert_eq!(image_error("brand").code(), "media.wrong_kind");
        let model = |source: &str| {
            store
                .file(source, FileKind::Model)
                .map(|(identity, _)| identity)
        };
        assert!(model("fox").is_ok());
        assert_eq!(model("logo").unwrap_err().code(), "media.wrong_kind");
        let sky = store.file("sky", FileKind::Environment).unwrap().1;
        assert_eq!(&*sky.data().unwrap(), b"#?RADIANCE");
        let wrong_sky = store.file("fox", FileKind::Environment).err().unwrap();
        assert_eq!(wrong_sky.code(), "media.wrong_kind");
        let font = store.font("brand").unwrap().1;
        assert_eq!(font.data().unwrap(), vec![ROBOTO.to_vec()]);
        let wrong_font = store.font("logo").err().unwrap();
        assert_eq!(wrong_font.code(), "media.wrong_kind");

        let big = assets.path().join("big");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(lumen_3d::model::MAX_MODEL_BYTES as u64 + 1)
            .unwrap();
        let store = LocalMediaStore::new(root.clone(), &RenderConfig::default())
            .with_assets(Arc::new(Stored(HashMap::from([(
                "big",
                Asset::Model(big),
            )]))))
            .with_bindings(bound(&["big"]));
        let too_large = store.file("big", FileKind::Model).err().unwrap();
        assert_eq!(too_large.code(), "media.too_large");
        let failure = too_large.failure().unwrap();
        assert_eq!(failure.source, "big");
        assert!(matches!(
            failure.reason,
            MediaReason::TooLarge { limit, actual: Some(actual), .. }
                if limit == lumen_3d::model::MAX_MODEL_BYTES as u64 && actual == limit + 1
        ));

        let without_assets =
            LocalMediaStore::new(root, &RenderConfig::default()).with_bindings(bound(&["brand"]));
        let missing = without_assets.font("brand").err().unwrap();
        assert_eq!(missing.code(), "media.not_found");
    }
    #[test]
    fn a_name_bound_to_an_asset_reads_as_it_and_a_video_with_sound_as_audio() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let logo = root.join("stored-logo");
        image::RgbaImage::new(3, 3)
            .save_with_format(&logo, image::ImageFormat::Png)
            .unwrap();
        let brand = root.join("stored-brand");
        std::fs::write(&brand, ROBOTO).unwrap();
        let assets = Stored(HashMap::from([
            ("logo", Asset::Image(logo.clone())),
            ("brand", Asset::Font(vec![brand])),
            ("talk", Asset::Video(root.join("talk"))),
            ("still", Asset::Video(root.join("still"))),
        ]));
        let bindings = MediaBindings::try_from(HashMap::from(
            [
                ("hero", "logo"),
                ("mark", "logo"),
                ("Brand", "brand"),
                ("interview", "talk"),
                ("broll", "still"),
                ("gone", "missing"),
            ]
            .map(|(name, id)| (name.to_string(), MediaBinding::Asset(id.to_string()))),
        ))
        .unwrap();
        let store = LocalMediaStore::new(root.clone(), &RenderConfig::default())
            .with_assets(Arc::new(assets.clone()))
            .with_bindings(bindings.clone());
        let sources = crate::media::BoundSources {
            assets: &assets,
            bindings: &bindings,
            staged: &|name| name == "clips/a.png",
        };

        assert_eq!(
            identity(&store, "hero", AssetKind::Image),
            identity(&store, "mark", AssetKind::Image)
        );
        let font = store.font("Brand").unwrap().1;
        assert_eq!(font.data().unwrap(), vec![ROBOTO.to_vec()]);
        for checker in [&store as &dyn SourceChecker, &sources] {
            assert!(checker.check_source("hero", &[AssetKind::Image]).is_ok());
            assert!(
                checker
                    .check_source("interview", &[AssetKind::Video])
                    .is_ok()
            );
            assert!(
                checker
                    .check_source("interview", &[AssetKind::Audio])
                    .is_ok()
            );
            assert!(checker.checks_font("Brand") && !checker.checks_font("Inter"));

            let silent = checker
                .check_source("broll", &[AssetKind::Audio])
                .unwrap_err();
            assert_eq!(silent.code(), "media.wrong_kind");
            assert!(
                silent.to_string().contains("a video without sound"),
                "{silent}"
            );
            let wrong = checker
                .check_source("hero", &[AssetKind::Video])
                .unwrap_err();
            assert_eq!(wrong.failure().unwrap().source, "hero");
            assert!(
                wrong
                    .to_string()
                    .starts_with("`hero` is an image, not a video"),
                "{wrong}"
            );
            let gone = checker
                .check_source("gone", &[AssetKind::Image])
                .unwrap_err();
            assert_eq!(gone.code(), "media.not_found");
            assert!(
                gone.to_string()
                    .contains("`gone` is bound to stored media `missing`"),
                "{gone}"
            );
        }
        // A name the host staged is read from its files, and one bound to nothing is missing.
        assert!(
            sources
                .check_source("clips/a.png", &[AssetKind::Image])
                .is_ok()
        );
        let unbound = sources
            .check_source("clips/b.png", &[AssetKind::Image])
            .unwrap_err();
        assert_eq!(unbound.code(), "media.not_found");
    }

    #[test]
    fn metadata_is_read_through_the_store_as_the_declared_kind() {
        let root = tempfile::tempdir().unwrap();
        for (file, input, codec) in [
            (
                "clip.mp4",
                "testsrc=size=32x16:rate=60000/1001:duration=1.001",
                "libx264",
            ),
            ("tone.wav", "sine=frequency=440:duration=0.5", "pcm_s16le"),
        ] {
            let args = ["-f", "lavfi", "-i", input, "-c", codec];
            assert!(
                ffmpeg(&args, &root.path().join(file)),
                "{file} was not made"
            );
        }
        let store = LocalMediaStore::new(root.path().to_path_buf(), &RenderConfig::default());
        let read = |source, kind| MediaMetadata::read(&store, source, kind);
        let video = read("clip.mp4", AssetKind::Video).unwrap();
        assert_eq!(
            (video.width, video.height, video.frames, video.fps),
            (Some(32), Some(16), Some(60), Some(60000.0 / 1001.0))
        );
        let audio = read("tone.wav", AssetKind::Audio).unwrap();
        assert!(
            audio.frames.is_none() && (audio.duration_seconds.unwrap() - 0.5).abs() < 1e-3,
            "{audio:?}"
        );
        let error = read("tone.wav", AssetKind::Video).unwrap_err();
        assert_eq!(error.code(), "media.wrong_kind", "{error}");

        let document = |duration_frames: &str| {
            serde_json::json!({
                "timeline": { "fps": 60000.0 / 1001.0, "duration_frames": duration_frames },
                "render_settings": { "width": 32, "height": 16 },
                "assets": { "clip.mp4": "video", "tone.wav": "audio", "missing.mp4": "video" },
                "audio": {
                    "tracks": [{ "id": "a" }],
                    "clips": [{
                        "id": "tone", "source": "tone.wav", "track_id": "a", "start_seconds": 0,
                        "duration_seconds": "=media_duration('tone.wav')"
                    }]
                },
                "nodes": [
                    { "id": 1, "type": "media_in", "params": { "source": "clip.mp4" } },
                    { "id": 2, "type": "media_output" }
                ],
                "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
            })
        };
        // The video's rate at full precision, so its whole frames come to a whole number.
        let rounded_up = document("=ceil(media_duration('clip.mp4') * fps)");
        let composition = crate::json::parse_value_with_store(&rounded_up, &store).unwrap();
        assert_eq!(composition.timeline().duration_frames, 60);
        let crate::audio::AudioContent::Media(tone) =
            &composition.audio().unwrap().clips[0].content
        else {
            panic!("a clip of media");
        };
        assert_eq!(tone.duration_seconds, 0.5);

        let missing = document("=media_frames('missing.mp4')");
        let error = crate::json::parse_value_with_store(&missing, &store).unwrap_err();
        let found: Vec<_> = (error.diagnostics().iter())
            .map(|d| (d.code, d.path.as_str()))
            .collect();
        assert_eq!(
            found,
            [("media.not_found", "/timeline/duration_frames")],
            "{error}"
        );

        let ntsc = LocalMediaStore::new(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../media/tests/fixtures").into(),
            &RenderConfig::default(),
        );
        let frames = "ceil(media_duration('ntsc.mp4') * fps)";
        let ntsc_document = serde_json::json!({
            "timeline": { "fps": 29.97, "duration_frames": format!("={frames}") },
            "render_settings": { "width": 8, "height": 8 },
            "assets": { "ntsc.mp4": "video" },
            "compositions": { "card": {
                "nodes": [
                    { "id": 1, "type": "background" },
                    { "id": 2, "type": "media_output" }
                ],
                "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
            } },
            "nodes": [
                { "id": 1, "type": "background", "params": {
                    "paint": format!("=rgb({frames}, 0, 0)")
                } },
                { "id": 2, "type": "clip", "params": {
                    "composition": "card", "start_frame": format!("={frames} - 1")
                } },
                { "id": 3, "type": "multimerge" },
                { "id": 4, "type": "media_output" }
            ],
            "connections": [
                { "from_node": 1, "to_node": 3, "to_port": "layers" },
                { "from_node": 2, "to_node": 3, "to_port": "layers" },
                { "from_node": 3, "to_node": 4, "to_port": "source" }
            ]
        });
        let composition = crate::json::parse_value_with_store(&ntsc_document, &ntsc).unwrap();
        assert_eq!(composition.timeline().duration_frames, 60);
        let ctx = ExpressionContext {
            fps: composition.timeline().fps(),
            graph: Some(composition.graph()),
            metadata: composition.metadata(),
            ..ExpressionContext::default()
        };
        let param = |node: u64, param: &str| {
            use crate::node::PropertyEval;
            composition.graph().nodes[&crate::node::NodeId::new(node)]
                .evaluate_property(param, &ctx)
                .unwrap()
                .unwrap()
        };
        assert_eq!(param(1, "paint"), serde_json::json!([60, 0, 0, 255]));
        assert_eq!(param(2, "start_frame"), serde_json::json!(59.0));

        // A server reads only uploaded media before the render starts.
        let staged = |name: &str| name == "tone.wav";
        let error = super::super::checked_composition(
            &document("=media_frames('clip.mp4')"),
            &staged,
            Arc::new(NoAssets),
            &MediaBindings::default(),
            &RenderConfig::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("only uploaded assets")
                && error.contains("fetched when the render starts"),
            "{error}"
        );
    }
}
