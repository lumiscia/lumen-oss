use std::{
    borrow::Cow,
    collections::{BinaryHeap, HashMap, HashSet},
    sync::{Arc, RwLock},
};

use lumen_engine::{
    audio::AudioResolver,
    error::{MediaError, MediaFailure},
    media::{
        AssetKind, CpuMediaFrame, FileKind, FileResolver, FontResolver, FrameRequirements,
        ImageMetadata, ImageResolver, MediaFrame, MediaIdentity, MediaMetadata, MediaStore,
        ResolvedMedia, TextSession, VideoFrameRequirement, VideoFrameResolver, VideoMetadata,
        YuvFrame,
    },
};
/// Total bytes of decoded video frames kept across all streams of one media store.
pub(crate) const DEFAULT_VIDEO_FRAME_CACHE_BYTES: usize = 512 * 1024 * 1024;
/// The most frames of one stream that show a picture another of its frames already shows.
const MAX_SHARED_FRAMES: usize = 256;

// ── VideoFrameCache ───────────────────────────────────────────────────────────

/// A decoded video frame, as RGBA pixels or as YUV planes the renderer converts.
#[derive(Debug, Clone)]
pub(crate) enum VideoFrameData {
    /// Pixels as decoded, which the renderer premultiplies unless the node says they are.
    RawRgba(Arc<CpuMediaFrame>),
    /// Planes, and the size the frame shows at, which carries the source's pixel aspect ratio.
    Yuv(Arc<YuvFrame>, (u32, u32)),
}

impl VideoFrameData {
    fn bytes(&self) -> usize {
        match self {
            Self::RawRgba(frame) => frame.rgba.len(),
            Self::Yuv(frame, _) => frame.data.len(),
        }
    }

    /// The picture's address, which no other picture has while a frame holds this one.
    fn picture_key(&self) -> usize {
        match self {
            Self::RawRgba(frame) => Arc::as_ptr(frame) as usize,
            Self::Yuv(frame, _) => Arc::as_ptr(frame) as usize,
        }
    }

    /// The size the frame shows at.
    fn display_size(&self) -> (u32, u32) {
        match self {
            Self::RawRgba(frame) => (frame.width, frame.height),
            Self::Yuv(_, size) => *size,
        }
    }

    fn into_media_frame(self) -> MediaFrame {
        match self {
            Self::RawRgba(frame) => MediaFrame::RawRgba(frame),
            Self::Yuv(frame, _) => MediaFrame::Yuv(frame),
        }
    }
}

#[derive(Debug, Clone)]
struct CachedFrame {
    image: VideoFrameData,
    inserted: u64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct VideoFrameCache {
    entries: HashMap<u32, CachedFrame>,
    /// How many frames show each picture, by `picture_key`.
    pictures: HashMap<usize, usize>,
    /// Each picture's bytes once, however many frames show it.
    bytes: usize,
}

impl VideoFrameCache {
    pub fn contains(&self, frame: u32) -> bool {
        self.entries.contains_key(&frame)
    }

    pub fn get(&self, frame: u32) -> Option<VideoFrameData> {
        self.entries.get(&frame).map(|entry| entry.image.clone())
    }

    fn insert(&mut self, frame: u32, image: VideoFrameData, inserted: u64) {
        self.remove(frame);
        let frames = self.pictures.entry(image.picture_key()).or_default();
        if *frames == 0 {
            self.bytes += image.bytes();
        }
        *frames += 1;
        self.entries.insert(frame, CachedFrame { image, inserted });
    }

    fn remove(&mut self, frame: u32) {
        let Some(previous) = self.entries.remove(&frame) else {
            return;
        };
        let key = previous.image.picture_key();
        if let Some(frames) = self.pictures.get_mut(&key) {
            *frames -= 1;
            if *frames == 0 {
                self.pictures.remove(&key);
                self.bytes -= previous.image.bytes();
            }
        }
    }

    /// Frames showing a picture another frame shows too.
    fn shared_frames(&self) -> usize {
        self.entries.len() - self.pictures.len()
    }

    /// Whether another frame shows `frame`'s picture too.
    fn is_shared(&self, frame: u32) -> bool {
        (self.entries.get(&frame))
            .and_then(|entry| self.pictures.get(&entry.image.picture_key()))
            .is_some_and(|frames| *frames > 1)
    }

    /// The unprotected frames, highest eviction rank first when ordered. Frames the decode-ahead
    /// window doesn't name go before frames it does: those behind the playhead (the earliest
    /// protected frame), then those ahead of it, farthest first, and in a stream with no playhead
    /// the oldest insert first. Of the window's frames, the one needed last goes first.
    fn eviction_candidates<'a>(
        &'a self,
        protected: &'a HashSet<u32>,
        ahead: Option<&'a HashMap<u32, u32>>,
        keep: Option<u32>,
    ) -> impl Iterator<Item = (EvictionRank, u32)> + 'a {
        let playhead = protected.iter().min().copied();
        self.entries
            .iter()
            .filter(move |(frame, _)| Some(**frame) != keep && !protected.contains(frame))
            .map(move |(frame, entry)| {
                let rank = match (ahead.and_then(|ahead| ahead.get(frame)), playhead) {
                    (Some(step), _) => (0, u64::from(*step)),
                    (None, None) => (3, u64::MAX - entry.inserted),
                    (None, Some(playhead)) if *frame < playhead => (2, u64::from(playhead - frame)),
                    (None, Some(playhead)) => (1, u64::from(frame - playhead)),
                };
                (rank, *frame)
            })
    }
}

/// A tier, of which 0 is the decode-ahead window's frames, then the order within it.
type EvictionRank = (u8, u64);

#[derive(Debug)]
struct VideoStore {
    streams: HashMap<String, StoredVideo>,
    /// Frames eviction must keep, by stream id. Replaced wholesale by whoever owns the playhead
    /// and independent of stream registration, so it cannot go stale when streams change.
    protected: HashMap<String, HashSet<u32>>,
    /// The frames the decode-ahead window needs, by stream id, with the window step that first
    /// needs each. Eviction keeps them over other unprotected frames.
    ahead: HashMap<String, HashMap<u32, u32>>,
    /// Only uploads requested this tick. Reverse grouping can defer part of the window.
    pending: HashMap<(String, u32), u64>,
    budget_bytes: usize,
    insert_clock: u64,
}

impl Default for VideoStore {
    fn default() -> Self {
        Self {
            streams: HashMap::new(),
            protected: HashMap::new(),
            ahead: HashMap::new(),
            pending: HashMap::new(),
            budget_bytes: DEFAULT_VIDEO_FRAME_CACHE_BYTES,
            insert_clock: 0,
        }
    }
}

impl VideoStore {
    fn insert_frame(&mut self, stream_id: String, frame: u32, image: VideoFrameData) {
        let entry = self.streams.entry(stream_id.clone()).or_default();
        (entry.metadata.width, entry.metadata.height) = image.display_size();
        entry.recent_uploads = [Some((frame, image.bytes())), entry.recent_uploads[0]];
        self.place_frame(stream_id, frame, image);
    }

    /// Shows frame `from`'s picture as `frame` of the same stream too. False when `from` isn't
    /// held, or the stream has as many shared frames as it keeps and none it can drop.
    fn share_frame(&mut self, stream_id: &str, from: u32, frame: u32) -> bool {
        let Some(video) = self.streams.get_mut(stream_id) else {
            return false;
        };
        let Some(image) = video.frames.get(from) else {
            return false;
        };
        if video.frames.shared_frames() >= MAX_SHARED_FRAMES
            && from != frame
            && !video.frames.is_shared(frame)
        {
            let unprotected = HashSet::new();
            let protected = self.protected.get(stream_id).unwrap_or(&unprotected);
            let victim = (video.frames)
                .eviction_candidates(protected, self.ahead.get(stream_id), Some(from))
                .filter(|&((tier, _), frame)| tier > 0 && video.frames.is_shared(frame))
                .max();
            let Some((_, victim)) = victim else {
                return false;
            };
            video.frames.remove(victim);
        }
        self.place_frame(stream_id.to_string(), frame, image);
        true
    }

    fn place_frame(&mut self, stream_id: String, frame: u32, image: VideoFrameData) {
        self.insert_clock += 1;
        let entry = self.streams.entry(stream_id.clone()).or_default();
        entry.metadata.frame_count = entry.metadata.frame_count.max(frame.saturating_add(1));
        entry.frames.insert(frame, image, self.insert_clock);
        // Only the next step gets priority over the window. A larger picture or a
        // late upload from before a seek can evict itself. The playhead is pinned.
        let next = self
            .ahead
            .get(&stream_id)
            .and_then(|frames| frames.get(&frame))
            == Some(&1);
        self.evict_to_budget((self.ahead.is_empty() || next).then_some((&stream_id, frame)));
        if self.pending.remove(&(stream_id, frame)).is_none() {
            self.make_room();
        }
    }

    /// Evicts unprotected frames until the cache fits its byte budget. Protected frames and the
    /// `keep` frame are never evicted, so the budget can be exceeded by frames in use.
    fn evict_to_budget(&mut self, keep: Option<(&str, u32)>) {
        self.evict_to(self.budget_bytes, keep, false);
    }

    /// Reserve estimated upload bytes by evicting only frames outside the playback window.
    fn make_room(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let missing = self
            .pending
            .values()
            .copied()
            .fold(0u64, u64::saturating_add);
        let limit =
            usize::try_from(missing).map_or(0, |missing| self.budget_bytes.saturating_sub(missing));
        self.evict_to(limit, None, true);
    }

    /// Evicts unprotected frames until the cache holds at most `limit` bytes. Protected frames,
    /// the `keep` frame and, with `spare_window`, the decode-ahead window's frames are never
    /// evicted, so the limit can be exceeded by frames in use.
    fn evict_to(&mut self, limit: usize, keep: Option<(&str, u32)>, spare_window: bool) {
        let mut total: usize = self.streams.values().map(|video| video.frames.bytes).sum();
        if total <= limit {
            return;
        }
        // Ranks don't change while frames go, so one heap orders every victim. Streams are
        // sorted, so a tie goes to the later id.
        let mut ids: Vec<String> = self.streams.keys().cloned().collect();
        ids.sort_unstable();
        let unprotected = HashSet::new();
        let mut victims: BinaryHeap<_> = (ids.iter().enumerate())
            .flat_map(|(index, stream_id)| {
                let keep = keep
                    .filter(|(keep_id, _)| keep_id == stream_id)
                    .map(|(_, frame)| frame);
                let protected = self.protected.get(stream_id).unwrap_or(&unprotected);
                self.streams[stream_id]
                    .frames
                    .eviction_candidates(protected, self.ahead.get(stream_id), keep)
                    .filter(|((tier, _), _)| !spare_window || *tier > 0)
                    .map(move |(rank, frame)| (rank, index, frame))
            })
            .collect();
        let mut aliases = HashMap::new();
        while total > limit {
            let Some((_, index, frame)) = victims.pop() else {
                break;
            };
            let Some(video) = self.streams.get_mut(&ids[index]) else {
                continue;
            };
            // Evict a picture only at its last (most useful) reference. A pinned
            // reference never enters the heap, so the entire picture stays.
            let frames = &mut video.frames;
            let key = frames.entries[&frame].image.picture_key();
            let count = frames.pictures[&key];
            if count > 1 {
                let group = aliases.entry((index, key)).or_insert_with(Vec::new);
                if group.len() + 1 < count {
                    group.push(frame);
                    continue;
                }
                for alias in group.drain(..) {
                    frames.remove(alias);
                }
            }
            total -= frames.entries[&frame].image.bytes();
            frames.remove(frame);
        }
    }
}

// ── Stored entry types ────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
struct StoredImage {
    metadata: ImageMetadata,
    frame: Arc<CpuMediaFrame>,
    identity: MediaIdentity,
}

/// A stream, which keeps its identity until it is removed.
#[derive(Debug, Clone)]
struct StoredVideo {
    exact_fps: f64,
    metadata: VideoMetadata,
    frames: VideoFrameCache,
    /// The two most recent upload sizes, even after eviction.
    recent_uploads: [Option<(u32, usize)>; 2],
    identity: MediaIdentity,
    /// What the source's colour tags ask for that its latest YUV frame is read without.
    color_warning: Option<String>,
}

impl Default for StoredVideo {
    fn default() -> Self {
        Self {
            exact_fps: 0.0,
            metadata: VideoMetadata::default(),
            frames: VideoFrameCache::default(),
            recent_uploads: [None; 2],
            identity: MediaIdentity::unique(),
            color_warning: None,
        }
    }
}

impl StoredVideo {
    fn frame_bytes(&self, frame: u32) -> u64 {
        if let Some(entry) = self.frames.entries.get(&frame) {
            return entry.image.bytes() as u64;
        }
        // Reuse the measured size even after eviction. For unseen pictures allow for
        // alternating plane sizes, or estimate RGBA until the first upload.
        let mut estimate = u64::MAX;
        for &(number, bytes) in self.recent_uploads.iter().flatten() {
            if frame == number {
                return bytes as u64;
            }
            estimate = estimate.min(bytes as u64);
        }
        if estimate == u64::MAX {
            (u64::from(self.metadata.width) * u64::from(self.metadata.height)).saturating_mul(4)
        } else {
            estimate
        }
    }
}

/// The bytes of a model, environment map or `.cube` LUT file, which the engine reads when it draws it.
#[derive(Debug, Clone)]
struct StoredFile {
    data: Arc<[u8]>,
    identity: MediaIdentity,
}

#[derive(Debug, Clone)]
struct StoredFont {
    data: Arc<Vec<u8>>,
    identity: MediaIdentity,
}

// ── WasmMediaStore ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub(crate) struct WasmMediaStore {
    inner: Arc<WasmMediaStoreInner>,
}

#[derive(Debug, Default)]
struct WasmMediaStoreInner {
    fonts: RwLock<HashMap<String, StoredFont>>,
    files: RwLock<HashMap<(AssetKind, String), StoredFile>>,
    images: RwLock<HashMap<String, StoredImage>>,
    videos: RwLock<VideoStore>,
    text: TextSession,
}

impl WasmMediaStore {
    pub fn clear(&self) -> Result<(), &'static str> {
        self.inner
            .images
            .write()
            .map_err(|_| "media store lock poisoned")?
            .clear();
        self.inner
            .files
            .write()
            .map_err(|_| "media store lock poisoned")?
            .clear();
        self.inner
            .fonts
            .write()
            .map_err(|_| "media store lock poisoned")?
            .clear();
        let mut videos = self
            .inner
            .videos
            .write()
            .map_err(|_| "media store lock poisoned")?;
        videos.streams.clear();
        videos.ahead.clear();
        videos.pending.clear();
        drop(videos);
        self.inner
            .text
            .reset()
            .map_err(|_| "media store lock poisoned")
    }

    pub fn remove_image(&self, image_id: &str) -> Result<(), &'static str> {
        self.inner
            .images
            .write()
            .map_err(|_| "media store lock poisoned")?
            .remove(image_id);
        Ok(())
    }

    pub fn remove_file(&self, kind: AssetKind, source: &str) -> Result<(), &'static str> {
        self.inner
            .files
            .write()
            .map_err(|_| "media store lock poisoned")?
            .remove(&(kind, source.to_string()));
        Ok(())
    }

    pub fn remove_video(&self, stream_id: &str) -> Result<(), &'static str> {
        let mut videos = self
            .inner
            .videos
            .write()
            .map_err(|_| "media store lock poisoned")?;
        videos.streams.remove(stream_id);
        videos.ahead.remove(stream_id);
        videos.pending.retain(|(id, _), _| id != stream_id);
        Ok(())
    }

    pub fn remove_font(&self, font_family: &str) -> Result<(), &'static str> {
        self.inner
            .fonts
            .write()
            .map_err(|_| "media store lock poisoned")?
            .remove(font_family);
        self.inner
            .text
            .remove_family(font_family)
            .map_err(|_| "media store lock poisoned")
    }

    pub fn has_image(&self, image_id: &str) -> bool {
        self.inner
            .images
            .read()
            .ok()
            .is_some_and(|images| images.contains_key(image_id))
    }

    pub fn has_file(&self, kind: AssetKind, source: &str) -> bool {
        self.inner
            .files
            .read()
            .ok()
            .is_some_and(|files| files.contains_key(&(kind, source.to_string())))
    }

    pub fn has_video_frame(&self, stream_id: &str, frame: u32) -> bool {
        let Ok(videos) = self.inner.videos.read() else {
            return false;
        };
        videos
            .streams
            .get(stream_id)
            .is_some_and(|video| video.frames.contains(frame))
    }

    pub fn set_video_frame_cache_bytes(&self, bytes: usize) -> Result<(), &'static str> {
        let mut videos = self
            .inner
            .videos
            .write()
            .map_err(|_| "media store lock poisoned")?;
        videos.budget_bytes = bytes;
        videos.evict_to_budget(None);
        Ok(())
    }

    /// Replaces the set of frames eviction must keep with `requirements`.
    pub fn protect_video_frames(
        &self,
        requirements: &[VideoFrameRequirement],
    ) -> Result<(), &'static str> {
        let mut videos = self
            .inner
            .videos
            .write()
            .map_err(|_| "media store lock poisoned")?;
        videos.protected.clear();
        for requirement in requirements {
            videos
                .protected
                .entry(requirement.stream_id.clone())
                .or_default()
                .extend(requirement.frames.iter().copied());
        }
        videos.evict_to_budget(None);
        Ok(())
    }

    /// Replaces the frames the decode-ahead window needs, by stream id, with the window step that
    /// first needs each, and makes room for those of them and the playhead's not yet uploaded.
    pub fn set_decode_ahead(
        &self,
        ahead: HashMap<String, HashMap<u32, u32>>,
        mut pending: HashMap<(String, u32), u64>,
    ) -> Result<(), &'static str> {
        let mut videos = self
            .inner
            .videos
            .write()
            .map_err(|_| "media store lock poisoned")?;
        videos.ahead = ahead;
        // Later uploads can change a stream's size estimate, but not this plan's reservation.
        for ((id, frame), bytes) in &mut pending {
            if let Some(video) = videos.streams.get(id) {
                *bytes = video.frame_bytes(*frame);
            }
        }
        videos.pending = pending;
        videos.make_room();
        Ok(())
    }

    /// Group only when playback advanced as planned. A repeated frame or a seek
    /// shouldn't start a block that could delay the next seek.
    pub fn can_group_reverse(&self, streams: &[VideoFrameRequirement], steps: usize) -> bool {
        let Ok(videos) = self.inner.videos.read() else {
            return false;
        };
        let bytes = streams.iter().try_fold(0usize, |total, stream| {
            let &[current] = stream.frames.as_slice() else {
                return None;
            };
            if videos.ahead.get(&stream.stream_id)?.get(&current) != Some(&1) {
                return None;
            }
            let video = videos.streams.get(&stream.stream_id)?;
            let frame = video.frames.entries.get(&current)?;
            let pixels =
                (video.metadata.width as usize).checked_mul(video.metadata.height as usize)?;
            total.checked_add(frame.image.bytes().max(pixels.checked_mul(4)?))
        });
        // Leave half the budget for format changes and in-flight frames.
        bytes.is_some_and(|bytes| bytes <= videos.budget_bytes / 2 / steps)
    }

    /// Admit missing pictures in playback order. Only admitted or resident pictures get
    /// eviction priority, including when an older request finishes after a budget change.
    pub fn fit_video_frames(
        &self,
        now: &[VideoFrameRequirement],
        steps: &mut [FrameRequirements],
    ) -> HashMap<String, HashMap<u32, u32>> {
        let mut window = HashMap::new();
        let Ok(videos) = self.inner.videos.read() else {
            return window;
        };
        // A held picture costs its bytes once, however many frames show it.
        let mut counted = HashSet::new();
        let mut cost = |stream: &StoredVideo, frame: u32| match stream.frames.entries.get(&frame) {
            Some(entry) if !counted.insert(entry.image.picture_key()) => 0,
            _ => stream.frame_bytes(frame),
        };
        let mut remaining = videos.budget_bytes as u64;
        for request in now {
            if let Some(stream) = videos.streams.get(&request.stream_id) {
                for &frame in &request.frames {
                    remaining = remaining.saturating_sub(cost(stream, frame));
                }
            }
        }
        for (step, requirements) in (1..).zip(steps) {
            for request in &mut requirements.videos {
                let id = &request.stream_id;
                let Some(stream) = videos.streams.get(id) else {
                    continue;
                };
                // Keep an empty entry when no frame fits. A late upload must still follow the plan.
                let admitted = window.entry(id.clone()).or_default();
                let current = now.iter().find(|video| &video.stream_id == id);
                request.frames.retain(|frame| {
                    if admitted.contains_key(frame) {
                        return true;
                    }
                    if !current.is_some_and(|video| video.frames.contains(frame)) {
                        let bytes = cost(stream, *frame);
                        if bytes > remaining && !stream.frames.contains(*frame) {
                            return false;
                        }
                        remaining = remaining.saturating_sub(bytes);
                    }
                    admitted.insert(*frame, step);
                    true
                });
            }
        }
        window
    }

    pub fn set_image(&self, source: String, frame: CpuMediaFrame) -> Result<(), &'static str> {
        let metadata = ImageMetadata {
            width: frame.width,
            height: frame.height,
        };
        self.inner
            .images
            .write()
            .map_err(|_| "media store lock poisoned")?
            .insert(
                source,
                StoredImage {
                    metadata,
                    frame: Arc::new(frame),
                    identity: MediaIdentity::unique(),
                },
            );
        Ok(())
    }

    /// Stores the bytes of the model, environment map or `.cube` file `source` names, which the
    /// engine reads when it draws it.
    pub fn set_file(
        &self,
        kind: AssetKind,
        source: String,
        data: Vec<u8>,
    ) -> Result<(), &'static str> {
        self.inner
            .files
            .write()
            .map_err(|_| "media store lock poisoned")?
            .insert(
                (kind, source),
                StoredFile {
                    data: Arc::from(data),
                    identity: MediaIdentity::unique(),
                },
            );
        Ok(())
    }

    pub fn set_font(&self, font_family: String, data: Vec<u8>) -> Result<(), &'static str> {
        let font_family = font_family.trim();
        if font_family.is_empty() {
            return Err("font family must not be empty");
        }
        if data.is_empty() {
            return Err("font data must not be empty");
        }

        let mut fonts = self
            .inner
            .fonts
            .write()
            .map_err(|_| "media store lock poisoned")?;
        fonts.insert(
            font_family.to_string(),
            StoredFont {
                data: Arc::new(data),
                identity: MediaIdentity::unique(),
            },
        );
        Ok(())
    }

    pub fn set_video_metadata(
        &self,
        stream_id: String,
        metadata: VideoMetadata,
        fps: f64,
    ) -> Result<(), &'static str> {
        let mut videos = self
            .inner
            .videos
            .write()
            .map_err(|_| "media store lock poisoned")?;
        let entry = videos.streams.entry(stream_id).or_default();
        entry.metadata = metadata;
        entry.exact_fps = fps;
        Ok(())
    }

    pub fn set_video_frame(
        &self,
        stream_id: String,
        frame: u32,
        image: CpuMediaFrame,
    ) -> Result<(), &'static str> {
        self.set_video_frame_data(stream_id, frame, VideoFrameData::RawRgba(Arc::new(image)))
    }

    /// Stores a YUV frame, and `color_warning`, what its source's colour tags ask for that it is
    /// read without, which a render of the stream warns of.
    pub fn set_video_frame_yuv(
        &self,
        stream_id: String,
        frame: u32,
        yuv: YuvFrame,
        display_size: (u32, u32),
        color_warning: Option<String>,
    ) -> Result<(), &'static str> {
        let mut videos = self
            .inner
            .videos
            .write()
            .map_err(|_| "media store lock poisoned")?;
        videos.insert_frame(
            stream_id.clone(),
            frame,
            VideoFrameData::Yuv(Arc::new(yuv), display_size),
        );
        if let Some(video) = videos.streams.get_mut(&stream_id) {
            video.color_warning = color_warning;
        }
        Ok(())
    }

    /// Shows frame `from`'s held picture as `frame` of the same stream too, without a copy. False
    /// when `from` isn't held, so `frame` needs an upload of its own.
    pub fn share_video_frame(
        &self,
        stream_id: &str,
        from: u32,
        frame: u32,
    ) -> Result<bool, &'static str> {
        Ok(self
            .inner
            .videos
            .write()
            .map_err(|_| "media store lock poisoned")?
            .share_frame(stream_id, from, frame))
    }

    fn set_video_frame_data(
        &self,
        stream_id: String,
        frame: u32,
        image: VideoFrameData,
    ) -> Result<(), &'static str> {
        self.inner
            .videos
            .write()
            .map_err(|_| "media store lock poisoned")?
            .insert_frame(stream_id, frame, image);
        Ok(())
    }
}

impl WasmMediaStore {
    /// The metadata of the video or image registered as `name`, read as `kind`, the kind the
    /// composition declares it as. Media registered as another kind isn't read.
    pub fn metadata(&self, name: &str, kind: AssetKind) -> Result<MediaMetadata, MediaError> {
        let found = match kind {
            AssetKind::Video => (self.inner.videos.read().ok()).and_then(|videos| {
                let stream = videos.streams.get(name)?;
                let meta = stream.metadata;
                (stream.exact_fps > 0.0).then(|| {
                    MediaMetadata::video(
                        meta.width,
                        meta.height,
                        meta.frame_count,
                        stream.exact_fps,
                    )
                })
            }),
            AssetKind::Image => (self.inner.images.read().ok())
                .and_then(|images| images.get(name).map(|image| image.metadata))
                .map(|meta| MediaMetadata::image(meta.width, meta.height)),
            _ => None,
        };
        found.ok_or_else(|| metadata_unavailable(name, kind))
    }
}

impl MediaStore for WasmMediaStore {
    /// An image, which resolves before it is set so that a frame can be laid out while it loads.
    fn image(&self, source: &str) -> Result<ResolvedMedia<dyn ImageResolver>, MediaError> {
        let identity = self
            .inner
            .images
            .read()
            .map_err(|_| MediaError::source_not_found(source, "media store lock poisoned"))?
            .get(source)
            .map(|image| image.identity.clone());
        Ok((
            identity.unwrap_or_else(|| unset("image", source)),
            Box::new(WasmImageResolver {
                source: source.to_string(),
                store: Arc::clone(&self.inner),
            }),
        ))
    }

    /// A stream, which resolves before any of it is set, as its frames arrive one by one.
    fn video(&self, stream_id: &str) -> Result<ResolvedMedia<dyn VideoFrameResolver>, MediaError> {
        let (identity, color_warning) = self
            .inner
            .videos
            .read()
            .map_err(|_| MediaError::source_not_found(stream_id, "media store lock poisoned"))?
            .streams
            .get(stream_id)
            .map(|video| (Some(video.identity.clone()), video.color_warning.clone()))
            .unwrap_or_default();
        Ok((
            identity.unwrap_or_else(|| unset("video", stream_id)),
            Box::new(WasmVideoResolver {
                id: stream_id.to_string(),
                store: Arc::clone(&self.inner),
                color_warning,
            }),
        ))
    }

    /// A model, environment map or `.cube` file, whose bytes the engine reads.
    fn file(
        &self,
        source: &str,
        kind: FileKind,
    ) -> Result<ResolvedMedia<dyn FileResolver>, MediaError> {
        let files = self
            .inner
            .files
            .read()
            .map_err(|_| MediaError::source_not_found(source, "media store lock poisoned"))?;
        let wanted = AssetKind::from(kind);
        let file = files.get(&(wanted, source.to_string())).ok_or_else(|| {
            let what = match kind {
                FileKind::Model => "model",
                FileKind::Environment => "environment map",
                FileKind::Lut => ".cube LUT",
            };
            MediaFailure::not_found(
                source,
                format!("the preview has no {what} by this name in `media`"),
            )
            .wanting(&[wanted])
        })?;
        Ok((
            file.identity.clone(),
            Box::new(WasmFileResolver {
                data: Arc::clone(&file.data),
            }),
        ))
    }

    fn font(&self, font_family: &str) -> Result<ResolvedMedia<dyn FontResolver>, MediaError> {
        let fonts =
            self.inner.fonts.read().map_err(|_| {
                MediaError::source_not_found(font_family, "media store lock poisoned")
            })?;
        let font = fonts.get(font_family).ok_or_else(|| {
            MediaError::source_not_found(font_family, "the preview has no font by this name")
        })?;
        Ok((
            font.identity.clone(),
            Box::new(WasmFontResolver {
                data: Arc::clone(&font.data),
            }),
        ))
    }

    fn audio(&self, source: &str) -> Result<ResolvedMedia<dyn AudioResolver>, MediaError> {
        Err(MediaError::source_not_found(
            source,
            "the browser preview plays audio itself",
        ))
    }

    fn text_session(&self) -> Option<&TextSession> {
        Some(&self.inner.text)
    }
}

/// The kind named `name` if it is one of the file kinds, which the engine reads as bytes.
pub(crate) fn file_kind(name: &str) -> Option<AssetKind> {
    AssetKind::from_name(name).filter(|kind| {
        matches!(
            kind,
            AssetKind::Model | AssetKind::Environment | AssetKind::Lut
        )
    })
}

/// The identity of a source of `kind` that has nothing set yet.
/// The failure of reading the metadata of `name`, declared as `kind`, that the page hasn't given.
pub(crate) fn metadata_unavailable(name: &str, kind: AssetKind) -> MediaError {
    MediaError::source_not_found(
        name,
        format!(
            "its metadata is not available: no {} has been given by this name",
            kind.name()
        ),
    )
}

fn unset(kind: &str, source: &str) -> MediaIdentity {
    MediaIdentity::of_key(&format!("wasm-unset-{kind}:{source}"))
}

// ── Resolvers ─────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct WasmImageResolver {
    source: String,
    store: Arc<WasmMediaStoreInner>,
}

impl ImageResolver for WasmImageResolver {
    fn metadata(&self) -> ImageMetadata {
        self.store
            .images
            .read()
            .ok()
            .and_then(|images| images.get(&self.source).map(|entry| entry.metadata))
            .unwrap_or_default()
    }

    fn frame(&self) -> Result<MediaFrame, MediaError> {
        self.store
            .images
            .read()
            .map_err(|_| MediaError::source_not_found(&self.source, "media store lock poisoned"))?
            .get(&self.source)
            .map(|entry| Arc::clone(&entry.frame))
            .ok_or_else(|| MediaError::source_not_found(&self.source, "image is not registered"))
            .map(MediaFrame::RawRgba)
    }
}

#[derive(Clone)]
struct WasmVideoResolver {
    id: String,
    store: Arc<WasmMediaStoreInner>,
    color_warning: Option<String>,
}

impl VideoFrameResolver for WasmVideoResolver {
    fn exact_fps(&self) -> f64 {
        self.store
            .videos
            .read()
            .ok()
            .and_then(|videos| videos.streams.get(&self.id).map(|entry| entry.exact_fps))
            .unwrap_or_default()
    }

    fn metadata(&self) -> VideoMetadata {
        self.store
            .videos
            .read()
            .ok()
            .and_then(|videos| videos.streams.get(&self.id).map(|entry| entry.metadata))
            .unwrap_or_default()
    }

    fn enqueue_frame(&self, _frame: u32) -> Result<(), MediaError> {
        Ok(())
    }

    fn frame(&self, frame: u32) -> Result<MediaFrame, MediaError> {
        let videos = self
            .store
            .videos
            .read()
            .map_err(|_| MediaError::source_not_found(&self.id, "media store lock poisoned"))?;
        let entry = videos
            .streams
            .get(&self.id)
            .ok_or_else(|| MediaError::source_not_found(&self.id, "video is not registered"))?;
        entry
            .frames
            .get(frame)
            .ok_or(MediaError::FrameOutOfRange {
                media_source: self.id.clone(),
                frame,
                frame_count: entry.metadata.frame_count,
            })
            .map(VideoFrameData::into_media_frame)
    }

    fn retain_frames(&self, frames: &[u32]) {
        let Ok(mut videos) = self.store.videos.write() else {
            return;
        };
        videos
            .protected
            .insert(self.id.clone(), frames.iter().copied().collect());
        videos.evict_to_budget(None);
    }

    fn color_warning(&self) -> Option<&str> {
        self.color_warning.as_deref()
    }
}

/// A model, environment map or `.cube` LUT file.
struct WasmFileResolver {
    data: Arc<[u8]>,
}

impl FileResolver for WasmFileResolver {
    fn data(&self) -> Result<Cow<'_, [u8]>, MediaError> {
        Ok(Cow::Borrowed(&self.data))
    }
}

#[derive(Clone)]
struct WasmFontResolver {
    data: Arc<Vec<u8>>,
}

impl FontResolver for WasmFontResolver {
    fn data(&self) -> Result<Vec<Vec<u8>>, MediaError> {
        Ok(vec![self.data.as_ref().clone()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(store: &WasmMediaStore, source: &str, kind: AssetKind) -> MediaIdentity {
        match (store as &dyn MediaStore).identity(source, kind) {
            Ok(identity) => identity,
            Err(error) => panic!("{source}: {error}"),
        }
    }

    #[test]
    fn video_cache_evicts_oldest_frames_across_streams_by_bytes() {
        let store = WasmMediaStore::default();
        store
            .set_video_frame_cache_bytes(3 * FRAME_BYTES)
            .expect("set budget");
        insert_frames(&store, "a", 0..2);
        insert_frames(&store, "b", 0..2);

        assert!(!store.has_video_frame("a", 0), "oldest frame is evicted");
        assert!(store.has_video_frame("a", 1));
        assert!(store.has_video_frame("b", 0));
        assert!(store.has_video_frame("b", 1));
    }

    #[test]
    fn video_cache_evicts_farthest_from_protected_playhead_first() {
        let store = WasmMediaStore::default();
        insert_frames(&store, "a", 0..6);
        store
            .protect_video_frames(&[VideoFrameRequirement {
                stream_id: "a".to_string(),
                frames: vec![2],
            }])
            .expect("protect frames");
        store
            .set_video_frame_cache_bytes(3 * FRAME_BYTES)
            .expect("set budget");

        assert!(
            !store.has_video_frame("a", 0),
            "frames behind the playhead go first"
        );
        assert!(!store.has_video_frame("a", 1));
        assert!(
            !store.has_video_frame("a", 5),
            "then the farthest frame ahead"
        );
        assert!(store.has_video_frame("a", 2), "protected frame is kept");
        assert!(store.has_video_frame("a", 3));
        assert!(store.has_video_frame("a", 4));
    }

    #[test]
    fn video_cache_keeps_the_decode_ahead_window_and_evicts_its_last_step_first() {
        let store = WasmMediaStore::default();
        insert_frames(&store, "a", 0..6);
        store
            .protect_video_frames(&[VideoFrameRequirement {
                stream_id: "a".to_string(),
                frames: vec![0],
            }])
            .expect("protect frames");
        // A reversed clip: the window needs frames 5, 4 and 3, in that order.
        store
            .set_decode_ahead(
                HashMap::from([("a".to_string(), HashMap::from([(5, 1), (4, 2), (3, 3)]))]),
                HashMap::new(),
            )
            .expect("set window");

        store
            .set_video_frame_cache_bytes(4 * FRAME_BYTES)
            .expect("set budget");
        assert!(
            !store.has_video_frame("a", 1),
            "frames outside the window go first"
        );
        assert!(!store.has_video_frame("a", 2));
        assert!(
            store.has_video_frame("a", 5),
            "the window's next frame is kept"
        );

        store
            .set_video_frame_cache_bytes(3 * FRAME_BYTES)
            .expect("set budget");
        assert!(!store.has_video_frame("a", 3), "then the step needed last");
        assert!(store.has_video_frame("a", 0));
        assert!(store.has_video_frame("a", 4));
        assert!(store.has_video_frame("a", 5));

        // A distant frame and a stale upload from outside the current window.
        for frame in [3, 9] {
            let large = crate::utils::raw_frame_from_rgba(3, 1, vec![0; 12]).expect("frame");
            store
                .set_video_frame("a".to_string(), frame, large)
                .expect("upload");
            assert!(!store.has_video_frame("a", frame));
            assert!(store.has_video_frame("a", 4));
            assert!(store.has_video_frame("a", 5));
        }
    }

    #[test]
    fn a_new_window_makes_room_for_its_frames_before_they_are_uploaded() {
        let store = WasmMediaStore::default();
        store
            .set_video_frame_cache_bytes(4 * FRAME_BYTES)
            .expect("set budget");
        insert_frames(&store, "a", 0..4);
        store
            .protect_video_frames(&[VideoFrameRequirement {
                stream_id: "a".to_string(),
                frames: vec![2],
            }])
            .expect("protect frames");
        store
            .set_decode_ahead(
                HashMap::from([("a".to_string(), HashMap::from([(3, 1), (4, 2)]))]),
                HashMap::from([(("a".to_string(), 4), 0)]),
            )
            .expect("set window");
        assert!(
            !store.has_video_frame("a", 0),
            "a frame neither needs goes before frame 4 arrives"
        );
        assert!(
            store.has_video_frame("a", 1),
            "only as much as frame 4 needs"
        );

        insert_frames(&store, "a", 0..1);
        assert!(
            !store.has_video_frame("a", 0),
            "late upload took reserved space"
        );
        insert_frames(&store, "a", 4..5);
        assert!((1..5).all(|frame| store.has_video_frame("a", frame)));
    }

    #[test]
    fn frames_showing_one_picture_count_and_plan_its_bytes_once() {
        let store = WasmMediaStore::default();
        store
            .set_video_frame_cache_bytes(2 * FRAME_BYTES)
            .expect("set budget");
        insert_frames(&store, "a", 0..1);
        assert!(!store.share_video_frame("a", 1, 2).expect("share"));
        assert!(!store.share_video_frame("b", 0, 1).expect("share"));
        for frame in 1..4 {
            assert!(store.share_video_frame("a", 0, frame).expect("share"));
        }
        insert_frames(&store, "a", 4..5);
        assert!((0..5).all(|frame| store.has_video_frame("a", frame)));
        {
            let (_, resolver) = store.video("a").expect("resolver");
            let (Ok(MediaFrame::RawRgba(first)), Ok(MediaFrame::RawRgba(last))) =
                (resolver.frame(0), resolver.frame(3))
            else {
                panic!("shared frames resolve");
            };
            assert!(Arc::ptr_eq(&first, &last));
        }

        // The playhead's two frames show one picture, so a step's new picture still fits.
        let now = [VideoFrameRequirement {
            stream_id: "a".to_string(),
            frames: vec![2, 3],
        }];
        let mut steps = [FrameRequirements {
            images: vec![],
            videos: vec![VideoFrameRequirement {
                stream_id: "a".to_string(),
                frames: vec![9],
            }],
        }];
        store.fit_video_frames(&now, &mut steps);
        assert_eq!(steps[0].videos[0].frames, [9]);

        store.protect_video_frames(&now[..]).expect("protect");
        store
            .set_video_frame_cache_bytes(FRAME_BYTES)
            .expect("set budget");
        assert!((0..4).all(|frame| store.has_video_frame("a", frame)));
        assert!(!store.has_video_frame("a", 4));
        store.protect_video_frames(&[]).expect("unprotect");
        store
            .set_decode_ahead(
                HashMap::from([("a".to_string(), HashMap::from([(3, 1)]))]),
                HashMap::new(),
            )
            .expect("set window");
        insert_frames(&store, "a", 4..5);
        assert!((0..4).all(|frame| store.has_video_frame("a", frame)));
        assert!(!store.has_video_frame("a", 4));
        store
            .set_decode_ahead(HashMap::new(), HashMap::new())
            .expect("clear window");
        insert_frames(&store, "a", 5..6);
        assert!(
            (0..4).all(|frame| !store.has_video_frame("a", frame)),
            "a picture goes with the last frame showing it"
        );
        let videos = store.inner.videos.read().expect("lock");
        assert_eq!(videos.streams["a"].frames.bytes, FRAME_BYTES);
        drop(videos);

        store
            .set_video_frame_cache_bytes(2 * FRAME_BYTES)
            .expect("set budget");
        for frame in 6..(7 + MAX_SHARED_FRAMES as u32) {
            assert!(store.share_video_frame("a", 5, frame).expect("share"));
        }
        assert!(store.share_video_frame("a", 5, 8).expect("replace alias"));
        let videos = store.inner.videos.read().expect("lock");
        let frames = &videos.streams["a"].frames;
        assert_eq!(
            frames.shared_frames(),
            MAX_SHARED_FRAMES,
            "the oldest share goes"
        );
        assert!(frames.contains(5) && !frames.contains(6));
    }

    #[test]
    fn fitting_frames_keeps_the_affordable_ones_in_playback_order() {
        let store = WasmMediaStore::default();
        // Pixels are four bytes each: the playhead's frame takes seven of the budget's eight.
        let upload = |stream_id: &str, frame: u32, pixels: u32| {
            let image = crate::utils::raw_frame_from_rgba(pixels, 1, vec![0; pixels as usize * 4])
                .expect("frame");
            store
                .set_video_frame(stream_id.to_string(), frame, image)
                .expect("upload");
        };
        upload("pinned", 0, 7);
        upload("a", 0, 6);
        upload("b", 0, 1);
        let now = vec![VideoFrameRequirement {
            stream_id: "pinned".to_string(),
            frames: vec![0],
        }];
        store.protect_video_frames(&now).expect("protect");
        // The evicted frames leave their sizes behind.
        store.set_video_frame_cache_bytes(0).expect("budget");
        store.set_video_frame_cache_bytes(32).expect("budget");
        assert!(!store.has_video_frame("a", 0));

        let step = |videos: &[(&str, &[u32])]| FrameRequirements {
            images: vec!["image".to_string()],
            videos: videos
                .iter()
                .map(|(stream_id, frames)| VideoFrameRequirement {
                    stream_id: stream_id.to_string(),
                    frames: frames.to_vec(),
                })
                .collect(),
        };
        let mut steps = vec![
            step(&[("a", &[1])]),
            step(&[("b", &[1]), ("a", &[1])]),
            step(&[("b", &[1, 2])]),
        ];
        store.fit_video_frames(&now, &mut steps);

        fn frames(step: &FrameRequirements) -> Vec<(&str, Vec<u32>)> {
            (step.videos.iter())
                .map(|video| (video.stream_id.as_str(), video.frames.clone()))
                .collect()
        }
        assert_eq!(frames(&steps[0]), [("a", vec![])], "six more don't fit");
        assert_eq!(frames(&steps[1]), [("b", vec![1]), ("a", vec![])]);
        assert_eq!(frames(&steps[2]), [("b", vec![1])], "a repeat counts once");
        assert_eq!(steps[0].images, ["image"], "images have their own budget");

        // After alternating sizes, leave room for the smaller picture following a large one.
        let next = step(&[("pinned", &[2])]);
        store
            .protect_video_frames(&next.videos)
            .expect("move playhead");
        upload("pinned", 1, 1);
        upload("pinned", 2, 7);
        let mut steps = [step(&[("pinned", &[3])])];
        store.fit_video_frames(&next.videos, &mut steps);
        assert_eq!(frames(&steps[0]), [("pinned", vec![3])]);

        upload("pinned", 3, 7);
        upload("pinned", 4, 1);
        assert!(!store.has_video_frame("pinned", 3));
        let mut steps = [step(&[("pinned", &[3, 4])])];
        store.fit_video_frames(&next.videos, &mut steps);
        assert_eq!(
            frames(&steps[0]),
            [("pinned", vec![4])],
            "don't retry the evicted large picture"
        );
    }

    #[test]
    fn fitting_frames_does_not_overflow_on_huge_streams() {
        let store = WasmMediaStore::default();
        for stream_id in ["x", "y"] {
            let metadata = VideoMetadata {
                width: u32::MAX,
                height: u32::MAX,
                ..Default::default()
            };
            store
                .set_video_metadata(stream_id.to_string(), metadata, 30.0)
                .expect("metadata");
        }
        let mut steps = vec![FrameRequirements {
            images: Vec::new(),
            videos: ["x", "y"]
                .map(|stream_id| VideoFrameRequirement {
                    stream_id: stream_id.to_string(),
                    frames: vec![1],
                })
                .to_vec(),
        }];
        store.fit_video_frames(&[], &mut steps);
        assert!(steps[0].videos.iter().all(|video| video.frames.is_empty()));
    }

    #[test]
    fn moving_protection_lets_next_frames_of_every_stream_coexist() {
        let store = WasmMediaStore::default();
        store
            .set_video_frame_cache_bytes(2 * FRAME_BYTES)
            .expect("set budget");
        let protect = |frame: u32| {
            store
                .protect_video_frames(&["a", "b"].map(|stream_id| VideoFrameRequirement {
                    stream_id: stream_id.to_string(),
                    frames: vec![frame],
                }))
                .expect("protect frames");
        };
        protect(0);
        insert_frames(&store, "a", 0..1);
        insert_frames(&store, "b", 0..1);

        protect(1);
        insert_frames(&store, "a", 1..2);
        insert_frames(&store, "b", 1..2);

        assert!(store.has_video_frame("a", 1));
        assert!(store.has_video_frame("b", 1));
        assert!(!store.has_video_frame("a", 0));
        assert!(!store.has_video_frame("b", 0));
    }

    #[test]
    fn yuv_frames_count_their_bytes_and_resolve_as_yuv() {
        use lumen_engine::media::{
            ChromaSubsampling, Rotation, YuvChroma, YuvColor, YuvFormat, YuvLayout, YuvMatrix,
        };
        let format = YuvFormat {
            width: 4,
            height: 2,
            subsampling: ChromaSubsampling::Yuv420,
            depth: 8,
            msb_aligned: false,
            color: YuvColor::sdr(YuvMatrix::Bt709, false),
            rotation: Rotation::Cw90,
        };
        let (layout, bytes) = YuvLayout::packed(&format, true, false);
        let yuv = || YuvFrame {
            format,
            layout,
            data: Arc::new(vec![0; bytes]),
        };
        assert!(matches!(layout.chroma, YuvChroma::Interleaved(_)));

        let store = WasmMediaStore::default();
        store
            .set_video_frame_cache_bytes(2 * bytes)
            .expect("set budget");
        for frame in 0..3 {
            store
                .set_video_frame_yuv("a".to_string(), frame, yuv(), (3, 4), None)
                .expect("set frame");
        }

        assert!(!store.has_video_frame("a", 0), "two frames fit the budget");
        assert!(store.has_video_frame("a", 1));
        assert!(store.has_video_frame("a", 2));
        let resolver = store.video("a").unwrap().1;
        assert!(matches!(resolver.frame(2), Ok(MediaFrame::Yuv(_))));
        assert_eq!(
            (resolver.metadata().width, resolver.metadata().height),
            (3, 4)
        );
        assert_eq!(resolver.color_warning(), None);

        // A stream's warning is its latest frame's, which a render reads from its resolver.
        let warning = "its `linear` transfer is read as SDR, which the renderer doesn't convert";
        store
            .set_video_frame_yuv("b".to_string(), 0, yuv(), (3, 4), Some(warning.to_string()))
            .expect("set frame");
        let tagged = store.video("b").unwrap().1;
        assert_eq!(tagged.color_warning(), Some(warning));
    }

    const INTER: &[u8] = include_bytes!("../../text/assets/inter/InterVariable-Latin.ttf");

    /// Roboto under its own name, drawn at half its size by a larger em square.
    fn half_size_roboto() -> Vec<u8> {
        let mut font = include_bytes!("../../text/assets/roboto/Roboto-Regular.ttf").to_vec();
        let tables = u16::from_be_bytes([font[4], font[5]]) as usize;
        let head = font[12..12 + tables * 16]
            .chunks(16)
            .find(|table| &table[..4] == b"head")
            .unwrap();
        let units = u32::from_be_bytes(head[8..12].try_into().unwrap()) as usize + 18;
        let em = u16::from_be_bytes([font[units], font[units + 1]]);
        font[units..units + 2].copy_from_slice(&(em * 2).to_be_bytes());
        font
    }

    fn measured_width(store: &WasmMediaStore, family: &str) -> f64 {
        lumen_engine::expr::Expression::parse(&format!(
            "text_width(\"Variable weight\", 16, 0, \"{family}\")"
        ))
        .unwrap()
        .evaluate(&lumen_engine::expr::ExpressionContext {
            media: Some(store),
            ..Default::default()
        })
        .unwrap()
        .as_f64()
        .unwrap()
    }

    #[test]
    fn removing_a_font_stops_text_measuring_with_it() {
        let store = WasmMediaStore::default();
        let fallback = measured_width(&store, "Inter");
        store.set_font("Inter".to_string(), INTER.to_vec()).unwrap();
        let loaded = measured_width(&store, "Inter");
        assert_ne!(loaded, fallback);

        store.remove_font("Inter").unwrap();
        assert_eq!(measured_width(&store, "Inter"), fallback);

        store.set_font("Inter".to_string(), INTER.to_vec()).unwrap();
        assert_eq!(measured_width(&store, "Inter"), loaded);
    }

    #[test]
    fn clearing_the_store_returns_text_to_the_bundled_fonts() {
        let store = WasmMediaStore::default();
        let fallback = measured_width(&store, "Inter");
        let roboto = measured_width(&store, "Roboto");
        store.set_font("Inter".to_string(), INTER.to_vec()).unwrap();
        store
            .set_font("Roboto".to_string(), half_size_roboto())
            .unwrap();
        assert_ne!(measured_width(&store, "Inter"), fallback);
        assert_ne!(measured_width(&store, "Roboto"), roboto);

        store.clear().unwrap();
        assert_eq!(measured_width(&store, "Inter"), fallback);
        assert_eq!(measured_width(&store, "Roboto"), roboto);
    }

    #[test]
    fn removing_a_font_named_like_the_bundled_one_restores_it() {
        let store = WasmMediaStore::default();
        let bundled = measured_width(&store, "Roboto");
        store
            .set_font("Roboto".to_string(), half_size_roboto())
            .unwrap();
        assert_ne!(measured_width(&store, "Roboto"), bundled);

        store.remove_font("Roboto").unwrap();
        assert_eq!(measured_width(&store, "Roboto"), bundled);
    }

    #[test]
    fn a_font_serves_its_registered_bytes_with_an_identity_each_set_changes() {
        let store = WasmMediaStore::default();
        store
            .set_font("Inter".to_string(), vec![1, 2, 3])
            .expect("set font");

        let first = identity(&store, "Inter", AssetKind::Font);
        let font = store.font("Inter").unwrap().1;
        assert_eq!(font.data().expect("font data"), vec![vec![1, 2, 3]]);
        assert_eq!(identity(&store, "Inter", AssetKind::Font), first);

        store
            .set_font("Inter".to_string(), vec![4, 5, 6])
            .expect("replace font");
        assert_ne!(identity(&store, "Inter", AssetKind::Font), first);
        let font = store.font("Inter").unwrap().1;
        assert_eq!(font.data().expect("font data"), vec![vec![4, 5, 6]]);
    }

    #[test]
    fn an_image_has_a_new_identity_when_it_is_replaced_or_set_again() {
        let image = || crate::utils::raw_frame_from_rgba(1, 1, vec![255, 0, 0, 255]).unwrap();
        let id = |store: &WasmMediaStore| identity(store, "plate", AssetKind::Image);
        let store = WasmMediaStore::default();
        store.set_image("plate".to_string(), image()).unwrap();
        let first = id(&store);
        assert_eq!(id(&store), first);

        store.set_image("plate".to_string(), image()).unwrap();
        let second = id(&store);
        assert_ne!(second, first);

        store.remove_image("plate").unwrap();
        store.set_image("plate".to_string(), image()).unwrap();
        assert_ne!(id(&store), second);
    }

    #[test]
    fn a_file_serves_the_set_bytes_with_an_identity_each_set_changes_until_it_is_removed() {
        let rows = [
            (FileKind::Model, "fox"),
            (FileKind::Lut, "warm.cube"),
            (FileKind::Environment, "sky.hdr"),
        ];
        for (file_kind, source) in rows {
            let kind = AssetKind::from(file_kind);
            let read = |store: &WasmMediaStore, source: &str| {
                let (_, file) = store.file(source, file_kind).unwrap();
                file.data().unwrap().into_owned()
            };
            let store = WasmMediaStore::default();
            let missing = store
                .file(source, file_kind)
                .err()
                .and_then(|error| error.failure().cloned())
                .expect("a missing file is a media failure");
            assert_eq!(missing.code(), "media.not_found", "{source}");

            store
                .set_file(kind, source.to_string(), vec![1, 2])
                .unwrap();
            let first = identity(&store, source, kind);
            assert_eq!(read(&store, source), [1, 2], "{source}");
            assert!(store.has_file(kind, source));
            assert_eq!(identity(&store, source, kind), first, "{source}");

            store.set_file(kind, source.to_string(), vec![3]).unwrap();
            assert_eq!(read(&store, source), [3], "{source}");
            assert_ne!(identity(&store, source, kind), first, "{source}");

            store.remove_file(kind, source).unwrap();
            assert!(!store.has_file(kind, source));
            assert!(store.file(source, file_kind).is_err());
        }
    }

    #[test]
    fn only_model_environment_and_lut_are_file_kinds() {
        assert_eq!(file_kind("model"), Some(AssetKind::Model));
        assert_eq!(file_kind("environment"), Some(AssetKind::Environment));
        assert_eq!(file_kind("lut"), Some(AssetKind::Lut));
        assert_eq!(file_kind("image"), None);
        assert_eq!(file_kind("glb"), None);
    }

    const FRAME_BYTES: usize = 4;

    fn insert_frames(store: &WasmMediaStore, stream_id: &str, frames: std::ops::Range<u32>) {
        for frame in frames {
            let image =
                crate::utils::raw_frame_from_rgba(1, 1, vec![255, 0, 0, 255]).expect("frame");
            store
                .set_video_frame(stream_id.to_string(), frame, image)
                .expect("set frame");
        }
    }
}
