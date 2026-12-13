//! GPU-native graph renderer.
//!
//! Each frame walks the graph from the media output and records what its nodes draw, against
//! pooled textures, bump buffers and cached programs. Rasters are linear, premultiplied
//! [`WORKING_COLOR_FORMAT`] textures; `media_output` encodes them to sRGB for the output.

mod caches;
pub(crate) mod color;
pub(crate) mod frame_graph;
pub(crate) mod image_size;
#[cfg(feature = "ffmpeg")]
mod media;
pub(crate) mod mips;
pub(crate) mod render_scale;
mod renderer;
#[cfg(test)]
pub(crate) mod shader_layouts;
#[cfg(any(
    all(target_os = "macos", feature = "ffmpeg", feature = "metal"),
    all(target_os = "linux", feature = "ffmpeg", feature = "vulkan")
))]
mod target;
#[cfg(test)]
pub(crate) mod test_device;
mod types;
mod yuv;

pub(crate) use caches::evictions;
pub use caches::{CacheBudgets, CacheStats};
pub use color::WORKING_COLOR_FORMAT;
pub use render_scale::output_size;
pub use renderer::{
    DEFAULT_MAX_TEXT_GLYPHS, FrameGraphStats, GpuCompositionRenderer, MAX_TEXT_GLYPHS_CEILING,
    OutputAlpha,
};
#[cfg(all(target_os = "linux", feature = "ffmpeg", feature = "vulkan"))]
pub use target::VulkanVideoTarget;
#[cfg(all(
    target_os = "linux",
    feature = "ffmpeg",
    feature = "cuda",
    feature = "vulkan"
))]
pub use target::{CudaNvencTarget, CudaNvencTargetPool};
#[cfg(all(target_os = "macos", feature = "ffmpeg", feature = "metal"))]
pub use target::{MetalVideoToolboxTarget, MetalVideoToolboxTargetPool};
pub use types::{
    BoundFrame, CameraLens, CameraProjection, CapturedCamera, CapturedObject, NodeTiming,
    RasterHandle, RenderTarget, RenderedFrame, SceneBounds, SceneCamera, SceneCapture,
    UploadedFrame,
};
pub(crate) use types::{MediaTextureKey, TextUploads};
pub use yuv::{BitDepth, EncodeYuvFormat, EncodeYuvLayout, YuvConverter};
