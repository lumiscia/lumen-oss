//! Media resolver traits, stores, and media planning helpers.

#[cfg(feature = "ffmpeg")]
pub(crate) mod ffmpeg;

#[cfg(feature = "image")]
pub(crate) mod image;

mod asset;
#[cfg(all(test, feature = "image", feature = "ffmpeg"))]
mod failures;
mod planning;
mod resolver;
mod store;
mod yuv;

#[cfg(feature = "ffmpeg")]
pub use ffmpeg::{FfmpegAudioResolver, FfmpegResolverOptions, FfmpegVideoResolver};

pub use asset::{
    ASSET_SCHEME, Asset, AssetKind, AssetResolver, AssetSources, MediaIdentity, NoAssets, Sniff,
    SourceChecker, asset_id, resolve_asset, resolve_asset_of, sniff, sniff_kind,
};
#[cfg(feature = "image")]
pub use image::ImageFileResolver;
pub use planning::{
    DynamicMediaUse, FontDependency, FrameRequirements, MediaDependency, MediaInventory,
    MediaLocation, MediaUse, NodeParamAt, VideoFrameRequirement, collect_frame_requirements,
};
pub(crate) use planning::{Found, walk as walk_media};
#[cfg(feature = "ffmpeg")]
pub use resolver::GpuVideoMediaFrame;
pub use resolver::{
    CpuMediaFrame, FileResolver, FontResolver, GamutMatrix, ImageMetadata, ImageResolver,
    LinearMediaFrame, MAX_LUT_BYTES, MediaFrame, VideoFrameResolver, VideoMetadata,
};
pub use store::{
    EnvironmentFile, LutFile, MediaResolver, MediaStore, ModelFile, ResolvedMedia, ResolverKind,
    TextSession, resolve_as,
};
pub use yuv::{
    ChromaSubsampling, ColorPrimaries, Rotation, TransferFunction, YuvChroma, YuvColor, YuvFormat,
    YuvFrame, YuvLayout, YuvMatrix, YuvPlane, YuvPlanes,
};
pub(crate) use yuv::{PlaneShape, YuvUniform};
