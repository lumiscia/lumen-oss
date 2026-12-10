pub mod blur;
pub mod channels;
pub mod chroma_key;
pub mod color_correct;
pub mod color_curves;
pub mod color_grade;
pub mod corner_pin;
pub mod crop;
pub(crate) mod cube_lut;
pub mod directional_blur;
pub mod displacement_map;
pub mod erode_dilate;
pub mod exposure;
pub mod film_grain;
pub(crate) mod gaussian;
pub mod glow;
pub mod halftone;
pub mod hue_saturation;
mod inline_lut;
pub mod lens_blur;
pub mod lens_distortion;
pub mod levels;
pub(crate) mod minify;
pub mod motion_blur;
pub mod opacity;
pub mod ordered_dither;
pub mod palette;
pub mod pixel_sort;
pub mod posterize;
pub mod resize;
pub mod shadow;
pub mod sharpen;
pub mod time_remap;
pub mod transform;
#[cfg(not(target_arch = "wasm32"))]
mod wgsl_compile;
pub mod wgsl_shader;

/// How a raster is read between its texels.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::NodeEnum, lumen_macros::Delegate,
)]
#[repr(i64)]
#[delegate(kind = "enum", expressions)]
pub enum RasterSampling {
    /// Takes the nearest texel.
    Nearest = 0,
    /// Blends the four nearest texels, or averages the texels a pixel covers when it shows a
    /// source smaller than its size.
    #[default]
    Linear = 1,
}
