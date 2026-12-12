//! Media resolver traits, stores, and media planning helpers.

#[cfg(feature = "ffmpeg")]
pub(crate) mod ffmpeg;

#[cfg(feature = "image")]
pub(crate) mod image;

mod asset;
mod bindings;
#[cfg(all(test, feature = "image", feature = "ffmpeg"))]
mod failures;
#[cfg(feature = "image")]
mod icc;
mod identity;
mod inventory;
mod metadata;
mod names;
mod prediction;
mod resolver;
mod sniff;
mod store;
#[cfg(all(test, feature = "ffmpeg"))]
pub(crate) mod test_ffmpeg;
mod yuv;

#[cfg(feature = "ffmpeg")]
pub use ffmpeg::{FfmpegAudioResolver, FfmpegResolverOptions, FfmpegVideoResolver};

pub use crate::node::source::text_fonts::check_font_files;
pub use asset::{Asset, AssetKind, AssetResolver, NoAssets, SourceChecker};
#[cfg(feature = "render")]
pub(crate) use bindings::resolve_bound_asset;
pub use bindings::{BoundSources, InvalidBindings, MediaBinding, MediaBindings};
pub use identity::MediaIdentity;
#[cfg(feature = "image")]
pub use image::ImageFileResolver;
pub use inventory::{
    FontDependency, MediaDependency, MediaInventory, MediaLocation, MediaUse, NodeParamAt,
};
pub(crate) use inventory::{Found, InventoryBuilder, RecordUse, walk as walk_media};
pub(crate) use metadata::has_value;
pub use metadata::{AssetMetadata, MediaMetadata};
pub use names::{binding_name_problem, source_name_problem};
pub use prediction::{FrameRequirements, VideoFrameRequirement, collect_frame_requirements};
#[cfg(feature = "ffmpeg")]
pub use resolver::GpuVideoMediaFrame;
pub use resolver::{
    CpuMediaFrame, FileResolver, FontResolver, GamutMatrix, ImageMetadata, ImageResolver,
    LinearMediaFrame, MAX_LUT_BYTES, MediaFrame, VideoFrameResolver, VideoMetadata,
};
pub use sniff::{Sniff, sniff, sniff_kind};
pub use store::{
    EnvironmentFile, LutFile, MediaResolver, MediaStore, ModelFile, ResolvedMedia, ResolverKind,
    TextSession, resolve_as,
};
pub use yuv::{
    ChromaSubsampling, ColorPrimaries, Rotation, TransferFunction, YuvChroma, YuvColor, YuvFormat,
    YuvFrame, YuvLayout, YuvMatrix, YuvPlane, YuvPlanes,
};
pub(crate) use yuv::{PlaneShape, YuvUniform};
