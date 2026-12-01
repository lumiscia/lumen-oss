#![allow(clippy::enum_variant_names)]

use crate::node::ParamTypeDef;

/// The most stops a gradient holds, which the paint shader's fixed arrays also size.
pub const MAX_GRADIENT_STOPS: usize = 8;

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    lumen_macros::NodeEnum,
    lumen_macros::Delegate,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
#[delegate(kind = "enum")]
pub enum PaintKind {
    #[default]
    #[serde(alias = "linear")]
    LinearGradient,
    #[serde(alias = "radial")]
    RadialGradient,
    #[serde(alias = "conic")]
    ConicGradient,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    lumen_macros::NodeEnum,
    lumen_macros::Delegate,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
#[delegate(kind = "enum")]
pub enum GradientUnits {
    #[default]
    ObjectBoundingBox,
    #[serde(alias = "userSpaceOnUse")]
    UserSpace,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    lumen_macros::NodeEnum,
    lumen_macros::Delegate,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
#[delegate(kind = "enum")]
pub enum GradientSpread {
    #[default]
    Pad,
    Repeat,
    Reflect,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    lumen_macros::NodeEnum,
    lumen_macros::Delegate,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
#[delegate(kind = "enum")]
pub enum GradientInterpolation {
    #[default]
    #[enum_option(label = "sRGB")]
    Srgb,
    #[serde(alias = "linear")]
    #[enum_option(label = "Linear sRGB")]
    LinearSrgb,
}

/// A color at a point along a gradient. Its offset and color take literals or expressions.
#[derive(Debug, Clone, Default, PartialEq, lumen_macros::Delegate)]
pub struct GradientStop {
    /// Position along the gradient from 0 to 1. Values outside that range are clamped.
    #[meta(step = 0.01, required)]
    pub offset: f32,
    /// Color at the offset.
    #[meta(required)]
    pub color: [u8; 4],
}

/// A radius per axis, `[x, y]`, which a number sets both of.
#[derive(Debug, Clone, Copy, Default, PartialEq, lumen_macros::StructuralHash)]
pub struct GradientRadius(pub [f32; 2]);

/// A linear, radial or conic gradient. Its points, radius, angle and each stop's offset and
/// color take literals or expressions. Its type, units, spread and interpolation, and how many
/// stops it has, take literals only.
#[derive(Debug, Clone, PartialEq, lumen_macros::Delegate)]
#[delegate(pixels)]
pub struct GradientPaint {
    /// Gradient shape. Required.
    #[meta(id = "type", name = "Type", required)]
    pub kind: PaintKind,
    /// Whether points and radii are fractions of the shape's bounding box or pixels.
    #[meta()]
    pub units: GradientUnits,
    /// How the gradient continues past its first and last stops.
    #[meta()]
    pub spread: GradientSpread,
    /// Color space the stops blend in: `srgb` blends the sRGB-encoded stops, `linear_srgb` blends
    /// them in linear light.
    #[meta()]
    pub interpolation: GradientInterpolation,
    /// Start point of a linear gradient.
    #[meta()]
    pub start: [f32; 2],
    /// End point of a linear gradient.
    #[meta()]
    pub end: [f32; 2],
    /// Center of a radial or conic gradient.
    #[meta()]
    pub center: [f32; 2],
    /// Horizontal and vertical radius of a radial gradient. A number, or an expression that
    /// gives one, sets both.
    #[meta()]
    pub radius: GradientRadius,
    /// Focal point of a radial gradient, where the first stop's color sits. The gradient widens
    /// from it to the circle at `center` and `radius`, which gives an off-centre highlight.
    /// Defaults to `center`. A point on or outside that circle is moved to 99% of the way to it
    /// from `center`, along the same direction.
    #[meta(nullable)]
    pub focal: Option<[f32; 2]>,
    /// Start angle of a conic gradient in degrees.
    #[meta(step = 1)]
    pub angle: f32,
    /// Colors along the gradient, sorted by offset. Required, with one to eight stops.
    #[meta(required)]
    pub stops: Vec<GradientStop>,
}

/// A solid color or a gradient. A whole paint may also be an expression, which gives a solid
/// color.
#[derive(Debug, Clone, PartialEq, lumen_macros::StructuralHash)]
pub enum Paint {
    SolidColor(u8, u8, u8, u8),
    Gradient(GradientPaint),
}

pub(crate) static PAINT: ParamTypeDef = ParamTypeDef {
    name: "paint",
    #[cfg(feature = "metadata")]
    schema: || serde_json::json!({ "$ref": "#/$defs/paint" }),
};

impl Default for Paint {
    fn default() -> Self {
        Self::solid([0, 0, 0, 255])
    }
}

/// A gradient in user space is placed in canvas pixels; one in the bounding box is in fractions
/// of it, which scaling leaves alone.
impl crate::node::PixelScale for GradientPaint {
    fn scale_pixels(self, scale: f64) -> Self {
        if self.units != GradientUnits::UserSpace {
            return self;
        }
        Self {
            start: self.start.scale_pixels(scale),
            end: self.end.scale_pixels(scale),
            center: self.center.scale_pixels(scale),
            radius: GradientRadius(self.radius.0.scale_pixels(scale)),
            focal: self.focal.scale_pixels(scale),
            ..self
        }
    }
}

impl Default for GradientPaint {
    fn default() -> Self {
        Self {
            kind: PaintKind::LinearGradient,
            units: GradientUnits::ObjectBoundingBox,
            spread: GradientSpread::Pad,
            interpolation: GradientInterpolation::Srgb,
            start: [0.0, 0.0],
            end: [1.0, 0.0],
            center: [0.5, 0.5],
            radius: GradientRadius([0.5, 0.5]),
            focal: None,
            angle: 0.0,
            stops: Vec::new(),
        }
    }
}
