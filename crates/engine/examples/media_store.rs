//! A minimal `MediaStore`: images a host hands over in memory, each with the identity it was set
//! with. Run with `cargo run -p lumen-engine --example media_store`.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use lumen_engine::error::{MediaError, MediaFailure};
use lumen_engine::media::{
    AssetKind, CpuMediaFrame, FontResolver, ImageMetadata, ImageResolver, MediaFrame,
    MediaIdentity, MediaStore, ResolvedMedia, VideoFrameResolver,
};

#[derive(Debug, Default)]
struct MemoryStore {
    images: RwLock<HashMap<String, (MediaIdentity, Arc<CpuMediaFrame>)>>,
}

impl MemoryStore {
    fn unavailable(&self, name: &str, wanted: AssetKind) -> MediaError {
        if self.images.read().unwrap().contains_key(name) {
            MediaFailure::wrong_kind(name, &[wanted], Some(AssetKind::Image), "").into()
        } else {
            MediaError::source_not_found(name, "no asset was set")
        }
    }

    fn set_image(&self, source: &str, frame: CpuMediaFrame) {
        // New pixels get a new identity, so the engine stops drawing what it kept of the old ones.
        let image = (MediaIdentity::unique(), Arc::new(frame));
        self.images
            .write()
            .unwrap()
            .insert(source.to_string(), image);
    }
}

struct MemoryImage(Arc<CpuMediaFrame>);

impl ImageResolver for MemoryImage {
    fn metadata(&self) -> ImageMetadata {
        ImageMetadata {
            width: self.0.width,
            height: self.0.height,
        }
    }

    fn frame(&self) -> Result<MediaFrame, MediaError> {
        Ok(MediaFrame::CpuRgba(Arc::clone(&self.0)))
    }
}

impl MediaStore for MemoryStore {
    fn image(&self, source: &str) -> Result<ResolvedMedia<dyn ImageResolver>, MediaError> {
        let images = self.images.read().unwrap();
        let (identity, frame) = images
            .get(source)
            .ok_or_else(|| MediaError::source_not_found(source, "no image was set"))?;
        Ok((identity.clone(), Box::new(MemoryImage(Arc::clone(frame)))))
    }

    fn video(&self, source: &str) -> Result<ResolvedMedia<dyn VideoFrameResolver>, MediaError> {
        Err(self.unavailable(source, AssetKind::Video))
    }

    // Only an unknown family may fall back to another font.
    fn font(&self, family: &str) -> Result<ResolvedMedia<dyn FontResolver>, MediaError> {
        Err(self.unavailable(family, AssetKind::Font))
    }
}

fn pixel(rgba: [u8; 4]) -> CpuMediaFrame {
    CpuMediaFrame {
        rgba: Arc::new(rgba.to_vec()),
        width: 1,
        height: 1,
        row_bytes: 4,
    }
}

fn main() {
    let store = MemoryStore::default();
    store.set_image("logo", pixel([255, 0, 0, 255]));
    let (red, image) = store.image("logo").unwrap();
    assert_eq!(image.metadata().width, 1);

    store.set_image("logo", pixel([0, 0, 255, 255]));
    let (blue, _) = store.image("logo").unwrap();
    assert_ne!(red, blue);

    let Err(error) = store.video("logo") else {
        panic!("an image is not a video");
    };
    assert_eq!(error.to_string(), "`logo` is an image, not a video");
    println!("{error}");

    for (family, code) in [("logo", "media.wrong_kind"), ("missing", "media.not_found")] {
        let Err(error) = store.font(family) else {
            panic!("this store serves no fonts");
        };
        assert_eq!(error.code(), code);
    }
}
