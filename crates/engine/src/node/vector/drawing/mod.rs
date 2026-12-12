//! 2D vector nodes built like geometry nodes. Geometry nodes output an outline without paint,
//! style nodes turn an outline into a drawing, and `render_2d` rasterizes a drawing in one pass.
//! Every node between a source and `render_2d` only adds to a description of what to draw, which
//! `render_2d` evaluates per pixel.

mod build;
mod collect;
mod instance;
#[cfg(feature = "3d")]
mod outline;
mod path;
mod path_bands;
mod record;
mod sweep;
mod text;
mod tiles;

use serde_json::Value;

use super::dash::DashPattern;
use super::drawable::DrawableTransform;
use super::paint::Paint;
use crate::expr::Expression;
use crate::node::motion;
use crate::node::source::text::{
    TextAlignmentHorizontal, TextAlignmentVertical, TextFontStyle, TextTransform,
};
use crate::node::source::text_content::FontFeatures;
use crate::node::{
    DelegateEvalContext, DelegateEvaluable, Delegated, NodeId, NodeParams, OutputRef, ParamTypeDef,
    PropertyRead,
};

pub(crate) use build::DrawingCache;
#[cfg(feature = "3d")]
pub(crate) use collect::{Outline, Source, resolve_outline};
pub use instance::{
    Instance2d, Instance2dCopies, Instance2dCopy, Instance2dData, Instance2dParams,
    Instance2dParamsDelegate, MAX_INSTANCES_2D,
};
#[cfg(feature = "3d")]
pub(crate) use outline::{Contour, flatten};
pub(crate) use path::{MAX_PATH_POINTS, build_lyon_path};
#[cfg(feature = "3d")]
pub(crate) use text::{TextGlyphs, check_length, outline_path, shape_text};
pub(crate) use text::{clamp_length, clamp_weight, literal_text_errors};

/// Where an outline or a merged drawing sits. Scale and rotation pivot about
/// `position + anchor`.
#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct Transform2d {
    /// Origin in pixels.
    #[meta()]
    pub position: (f64, f64),
    /// Scale multiplier per axis, about the anchor.
    #[meta()]
    pub scale: (f64, f64),
    /// Clockwise rotation in degrees, about the anchor.
    #[meta(step = 1)]
    pub rotation: f64,
    /// Pivot for scale and rotation, in pixels relative to `position`.
    #[meta()]
    pub anchor: (f64, f64),
}

impl Default for Transform2d {
    fn default() -> Self {
        Self {
            position: (0.0, 0.0),
            scale: (1.0, 1.0),
            rotation: 0.0,
            anchor: (0.0, 0.0),
        }
    }
}

impl Transform2d {
    fn drawable(&self) -> DrawableTransform {
        DrawableTransform {
            position: self.position,
            scale: self.scale,
            rotation: self.rotation,
            anchor: self.anchor,
            opacity: 1.0,
        }
    }
}

/// One shadow a `shadow_2d` casts: a soft copy of each outline in its drawing, faded from the
/// outline's distance field. On blobs larger than `radius` it looks close to a `shadow` node of
/// the same radius; at sharp corners and on features thinner than `radius` it keeps more of its
/// strength than a Gaussian would.
#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct CastShadow {
    /// Shadow color.
    #[meta(role = "color")]
    pub color: [u8; 4],
    /// Offset of the shadow in the drawing's pixels. With no offset the shadow is a glow.
    #[meta(step = 1)]
    pub offset: (f64, f64),
    /// Softness in the drawing's pixels, matching the edge of a `shadow` node of the same
    /// radius.
    #[meta(min = 0, step = 0.5)]
    pub radius: f64,
    /// Shadow opacity.
    #[meta(min = 0, max = 1, step = 0.05)]
    pub opacity: f64,
    /// Pixels of the drawing the outline grows by before it softens, or shrinks by when
    /// negative.
    #[meta(step = 0.5)]
    pub spread: f64,
}

impl Default for CastShadow {
    fn default() -> Self {
        Self {
            color: [0, 0, 0, 255],
            offset: (8.0, 8.0),
            radius: 8.0,
            opacity: 0.5,
            spread: 0.0,
        }
    }
}

/// Most shadows a `shadow_2d` may cast.
pub const MAX_SHADOWS: usize = 8;

/// Shadows a `shadow_2d` casts, the first lowest. Each field takes a literal or an expression;
/// the whole list cannot be an expression.
#[derive(Debug, Clone, Default, lumen_macros::StructuralHash)]
pub struct Shadows(pub Vec<CastShadow>);

pub(crate) static SHADOWS: ParamTypeDef = ParamTypeDef {
    name: "shadows",
    #[cfg(feature = "metadata")]
    schema: || serde_json::json!({ "$ref": "#/$defs/shadows" }),
};

/// [`Shadows`] whose fields take literals or expressions.
#[derive(Debug, Clone, Default, lumen_macros::StructuralHash)]
pub struct ShadowsDelegate(pub Vec<CastShadowDelegate>);

impl Delegated for Shadows {
    type Delegate = ShadowsDelegate;

    fn into_delegate(self) -> Self::Delegate {
        ShadowsDelegate(self.0.into_iter().map(Delegated::into_delegate).collect())
    }
}

impl DelegateEvaluable for ShadowsDelegate {
    type Evaluated = Shadows;

    const ACCEPTS_EXPRESSIONS: bool = false;

    fn eval(&self, ctx: &DelegateEvalContext<'_>) -> crate::Result<Self::Evaluated> {
        self.0.eval(ctx).map(Shadows)
    }

    fn for_each_expression(&self, f: &mut dyn FnMut(&Expression)) {
        self.0.for_each_expression(f);
    }

    fn from_json_value(value: &Value, path: &str) -> Result<Self, String> {
        crate::json::reject_expression(value, path)?;
        let shadows = Vec::<CastShadowDelegate>::from_json_value(value, path)?;
        if shadows.len() > MAX_SHADOWS {
            return Err(format!(
                "`{path}` has {} shadows, more than {MAX_SHADOWS}",
                shadows.len()
            ));
        }
        Ok(Self(shadows))
    }

    fn to_json_value(&self) -> Option<Value> {
        self.0.to_json_value()
    }

    fn read(&self) -> Option<PropertyRead<'_>> {
        Some(PropertyRead::Value(None))
    }
}

#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct Path2dParams {
    /// SVG-style path data, laid out in untransformed pixels from `position`.
    #[meta(
        name = "Path data",
        format = "path_data",
        multiline,
        recommended_rows = 5
    )]
    pub data: String,
    #[meta(flatten, doc(position = "Path origin in pixels."))]
    pub transform: Transform2d,
}

impl Default for Path2dParams {
    fn default() -> Self {
        Self {
            data: "M 0 0 L 100 0 L 100 100 L 0 100 Z".to_string(),
            transform: Transform2d::default(),
        }
    }
}

/// The outline of SVG path data, without paint. The fill covers it under the even-odd rule, and
/// a stroke follows its contours, leaving the closing segment of an open contour unstroked.
/// Curves are flattened for the largest scale `render_2d` draws them at.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(
    kind = "path_2d",
    name = "Path 2D",
    category = "vector",
    output = "geometry"
)]
pub struct Path2d {
    pub id: NodeId,
    #[params]
    pub params: Path2dParamsDelegate,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::NodeEnum, lumen_macros::Delegate,
)]
#[repr(i64)]
#[delegate(kind = "enum")]
pub enum ShapeGeometryKind {
    #[default]
    Rectangle = 0,
    Ellipse = 1,
}

#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct Shape2dParams {
    /// Geometry primitive the outline follows.
    #[meta()]
    pub geometry_kind: ShapeGeometryKind,
    /// Shape width in pixels; 0 draws nothing, anything thinner than a pixel draws a pixel
    /// wide and anything over 10000000 draws 10000000 wide.
    #[meta(min = 0, step = 1)]
    pub width: f64,
    /// Shape height in pixels; 0 draws nothing, anything thinner than a pixel draws a pixel
    /// tall and anything over 10000000 draws 10000000 tall.
    #[meta(min = 0, step = 1)]
    pub height: f64,
    /// Corner radius for rectangle geometry.
    #[meta(min = 0, step = 1)]
    pub border_radius: f64,
    #[meta(
        flatten,
        doc(position = "Shape origin in pixels: its top left corner.")
    )]
    pub transform: Transform2d,
}

impl Default for Shape2dParams {
    fn default() -> Self {
        Self {
            geometry_kind: ShapeGeometryKind::Rectangle,
            width: 1.0,
            height: 1.0,
            border_radius: 0.0,
            transform: Transform2d::default(),
        }
    }
}

/// The outline of a rectangle or ellipse, without paint, measured analytically. A stroke of a
/// shape is always whole: `stroke_2d`'s trim and dash apply to paths only.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(
    kind = "shape_2d",
    name = "Shape 2D",
    category = "vector",
    output = "geometry"
)]
pub struct Shape2d {
    pub id: NodeId,
    #[params]
    pub params: Shape2dParamsDelegate,
}

#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct Text2dParams {
    /// Text to outline, in one style. Line breaks start new lines. Whitespace has no outline, and
    /// glyphs that their font draws from colour or bitmap tables, such as emoji, have none either
    /// and are left out with a `font.no_outlines` warning. A node outlines at most as many glyphs
    /// as the host's text glyph limit lets a `text` node draw, 16384 unless the host sets
    /// another, and one glyph's outline has at most 4096 commands; more is a render error.
    #[meta(role = "text", multiline, recommended_rows = 4)]
    pub content: String,
    /// Font family name, or `asset:<id>` for a font asset of the host's. A family no font answers
    /// to falls back as a `text` node's does.
    #[meta(format = "font_family")]
    pub font_family: String,
    /// Font size in pixels: the height of the font's em square. 0 draws nothing, and so does
    /// anything under 0.000001. At most 1000000, as are `max_width`, `letter_spacing` and
    /// `line_height`. A literal outside these ranges fails the check, and a value from an
    /// expression is clamped into them.
    #[meta(min = 0, enforced_min, max = 1000000, enforced_max, step = 1)]
    pub font_size: f64,
    /// Font weight. Variable fonts render any value in their weight range. A literal outside 1
    /// to 1000 fails the check, and a value from an expression is clamped into that range.
    #[meta(min = 1, enforced_min, max = 1000, enforced_max)]
    pub font_weight: i64,
    /// Font style.
    #[meta()]
    pub font_style: TextFontStyle,
    /// Maximum line width in pixels, at which lines wrap. Use 0 for automatic width.
    #[meta(min = 0, enforced_min, max = 1000000, enforced_max, step = 1)]
    pub max_width: f64,
    /// Extra space after every glyph in pixels. Negative values tighten the text.
    #[meta(min = -1000000, enforced_min, max = 1000000, enforced_max, step = 0.1)]
    pub letter_spacing: f64,
    /// OpenType features by four-character tag, such as `{ "tnum": 1, "liga": 0 }`. 0 turns a
    /// feature off, 1 turns it on and larger values select an alternate. Values take literals
    /// or expressions, but the whole map cannot be an expression.
    #[meta()]
    pub font_features: FontFeatures,
    /// Distance between lines in pixels. Use 0 for 1.2 × the font size.
    #[meta(min = 0, enforced_min, max = 1000000, enforced_max, step = 1)]
    pub line_height: f64,
    /// How lines align with each other, and which point of the text's box sits at `position`:
    /// its left edge, centre or right edge. Justified lines anchor at the left edge.
    #[meta()]
    pub alignment_horizontal: TextAlignmentHorizontal,
    /// Which point of the text sits at `position` vertically: the top of its first line, its
    /// middle, or the bottom of its last line. `baseline`: the position is on the first line's
    /// baseline, so texts in different fonts line up.
    #[meta()]
    pub alignment_vertical: TextAlignmentVertical,
    /// Case applied to the text.
    #[meta()]
    pub text_transform: TextTransform,
    #[meta(
        flatten,
        doc(
            position = "Where the point of the text's box that the alignments pick sits, in pixels."
        )
    )]
    pub transform: Transform2d,
}

impl Default for Text2dParams {
    fn default() -> Self {
        Self {
            content: "Text".to_string(),
            font_family: lumen_text::DEFAULT_FONT_FAMILY.to_string(),
            font_size: 64.0,
            font_weight: 400,
            font_style: TextFontStyle::Normal,
            max_width: 0.0,
            letter_spacing: 0.0,
            font_features: FontFeatures::default(),
            line_height: 0.0,
            alignment_horizontal: TextAlignmentHorizontal::Left,
            alignment_vertical: TextAlignmentVertical::Top,
            text_transform: TextTransform::None,
            transform: Transform2d::default(),
        }
    }
}

/// The outlines of text's glyphs, without paint, so fills, strokes, offsets and shadows style
/// type as they do any other geometry, and one `text_2d` can feed several of them:
///
/// ```json
/// { "id": 1, "type": "text_2d", "params": { "content": "Lumen", "font_size": 240, "position": [960, 540], "alignment_horizontal": "center", "alignment_vertical": "middle" } },
/// { "id": 2, "type": "offset_2d", "params": { "offset": 12 } },
/// { "id": 3, "type": "fill_2d", "params": { "paint": "#ee5b24" } },
/// { "id": 4, "type": "fill_2d", "params": { "paint": "#ffffff" } },
/// { "id": 5, "type": "stroke_2d", "params": { "paint": "#111111", "width": 4 } },
/// { "id": 6, "type": "merge_2d" },
/// { "id": 7, "type": "render_2d" },
/// { "from_node": 1, "to_node": 2, "to_port": "geometry" },
/// { "from_node": 2, "to_node": 3, "to_port": "geometry" },
/// { "from_node": 1, "to_node": 4, "to_port": "geometry" },
/// { "from_node": 1, "to_node": 5, "to_port": "geometry" },
/// { "from_node": 3, "to_node": 6, "to_port": "drawings" },
/// { "from_node": 4, "to_node": 6, "to_port": "drawings" },
/// { "from_node": 5, "to_node": 6, "to_port": "drawings" },
/// { "from_node": 6, "to_node": 7, "to_port": "drawing" }
/// ```
///
/// The text is shaped as a `text` node with the same font, size and layout shapes it, with its
/// kerning, ligatures, font fallback and wrapping, so with left and top alignment a white fill
/// lines up with a white `text` node at the same `position`. The outline covers what the glyphs
/// cover by the nonzero rule, as fonts expect, so contours that overlap, as in variable fonts,
/// and glyphs that overlap each other fill as one, and a stroke follows only the outline's
/// edge, measuring trim and dash along each of its contours. Glyphs are shaped and outlined
/// again only when the text, font or layout change, not when the transform or the styles
/// animate. Text of more than 8192 outline points is drawn as several outlines one after
/// another, glyph by glyph, which shadows and translucent paints treat as separate drawables
/// where they overlap. Curves are flattened for the largest scale `render_2d` draws them at,
/// coarser where a text would pass 1048576 points.
///
/// It suits titles and short lines. A moving paragraph costs far more than a `text` node, whose
/// glyphs are drawn from cached images, since its outline is placed again every frame. One
/// style covers the whole text: rich text spans, decorations and the `glyph_*` params of a
/// `text` node have no counterpart.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(
    kind = "text_2d",
    name = "Text 2D",
    category = "vector",
    output = "geometry"
)]
pub struct Text2d {
    pub id: NodeId,
    #[params]
    pub params: Text2dParamsDelegate,
}

#[derive(Debug, Clone, Default, lumen_macros::Delegate)]
pub struct Offset2dParams {
    /// Distance in the geometry's untransformed pixels that the outline grows outward by, or
    /// shrinks inward by when negative.
    #[meta(step = 0.5)]
    pub offset: f64,
}

/// Grows its geometry's outline by `offset`, or shrinks it when negative, rounding the corners
/// it grows around; chained offsets add up. Fills and strokes of the result follow the offset
/// outline: a stroke is centred on it, so it lies where the signed distance from the original
/// outline equals the offset. The offset is taken from the outline the fill covers, so a path's
/// open contours count as closed by their closing segment, and a stroke of an offset path
/// strokes that closed outline. Trim and dash on such a stroke are measured along the original
/// outline and carried across to the offset one, so around a corner the offset rounds, the
/// stroke keeps the place the corner has.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(
    kind = "offset_2d",
    name = "Offset 2D",
    category = "vector",
    output = "geometry"
)]
pub struct Offset2d {
    pub id: NodeId,
    #[params]
    pub params: Offset2dParamsDelegate,

    #[input(geometry)]
    pub geometry: Option<OutputRef>,
}

#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct Fill2dParams {
    /// Fill paint. Accepts a solid color or gradient, laid out in the geometry's untransformed
    /// pixels.
    #[meta()]
    pub paint: Paint,
    /// Opacity multiplier.
    #[meta(min = 0, max = 1, step = 0.01)]
    pub opacity: f64,
    /// Width in the geometry's untransformed pixels over which the fill's edge fades out,
    /// centred on the edge.
    #[meta(min = 0, step = 0.5)]
    pub feather: f64,
    /// Antialiases the fill's edge from its distance. Off, every pixel is covered or not.
    #[meta()]
    pub edge_antialias: bool,
}

impl Default for Fill2dParams {
    fn default() -> Self {
        Self {
            paint: Paint::solid([255, 255, 255, 255]),
            opacity: 1.0,
            feather: 0.0,
            edge_antialias: true,
        }
    }
}

/// Fills its geometry's outline with a paint, as a drawing of one drawable.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(
    kind = "fill_2d",
    name = "Fill 2D",
    category = "vector",
    output = "drawing"
)]
pub struct Fill2d {
    pub id: NodeId,
    #[params]
    pub params: Fill2dParamsDelegate,

    #[input(geometry)]
    pub geometry: Option<OutputRef>,
}

/// How a path's stroke ends where a contour, the trim or a dash ends.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::NodeEnum, lumen_macros::Delegate,
)]
#[repr(i64)]
#[delegate(kind = "enum")]
pub enum StrokeCap {
    /// A half disc as wide as the stroke past the end, so a dash of length 0 draws a dot.
    #[default]
    Round = 0,
    /// Flat at the end, so a dash of length 0 draws nothing.
    Butt = 1,
    /// Flat, half the stroke's width past the end, so a dash of length 0 draws a square.
    Square = 2,
}

/// How a path's stroke turns the corners between its segments.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::NodeEnum, lumen_macros::Delegate,
)]
#[repr(i64)]
#[delegate(kind = "enum")]
pub enum StrokeJoin {
    /// Rounded by a disc as wide as the stroke.
    #[default]
    Round = 0,
    /// Sharp: the outer edges run on until they meet, unless that is past `miter_limit`, where
    /// the corner bevels.
    Miter = 1,
    /// Cut straight across between the outer edges' ends.
    Bevel = 2,
}

#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct Stroke2dParams {
    /// Stroke paint. Accepts a solid color or gradient, laid out in the geometry's untransformed
    /// pixels.
    #[meta()]
    pub paint: Paint,
    /// Stroke width in the geometry's untransformed pixels. Under non-uniform scale the stroke
    /// stretches with the geometry, so it is wider across the more scaled axis.
    #[meta(min = 0, step = 0.5)]
    pub width: f64,
    /// Opacity multiplier.
    #[meta(min = 0, max = 1, step = 0.01)]
    pub opacity: f64,
    /// Normalized start of the visible stroke range for each contour of a path.
    #[meta(name = "Trim start", min = 0, max = 1, step = 0.01)]
    pub trim_start: f64,
    /// Normalized end of the visible stroke range for each contour of a path.
    #[meta(name = "Trim end", min = 0, max = 1, step = 0.01)]
    pub trim_end: f64,
    /// Lengths in the geometry's untransformed pixels that the stroke alternately draws and
    /// skips along each contour of a path, starting with a dash.
    #[meta()]
    pub dash: DashPattern,
    /// Distance in the geometry's untransformed pixels into the dash pattern at which each
    /// contour starts.
    #[meta(name = "Dash offset", step = 0.5)]
    pub dash_offset: f64,
    /// How the stroke ends: at an open contour's ends, where the trim cuts it, and at both ends
    /// of every dash, including where a dash ends exactly at a corner.
    #[meta()]
    pub cap: StrokeCap,
    /// How the stroke turns corners, including those within a dash. Curves are smooth, so their
    /// joins don't show.
    #[meta()]
    pub join: StrokeJoin,
    /// Longest a miter join reaches, as a multiple of the stroke's width, measured from the inner
    /// corner to the tip as in SVG. A corner sharper than that bevels; a right angle needs
    /// about 1.414.
    #[meta(name = "Miter limit", min = 1, step = 0.1)]
    pub miter_limit: f64,
}

impl Default for Stroke2dParams {
    fn default() -> Self {
        Self {
            paint: Paint::solid([0, 0, 0, 255]),
            width: 1.0,
            opacity: 1.0,
            trim_start: 0.0,
            trim_end: 1.0,
            dash: DashPattern::default(),
            dash_offset: 0.0,
            cap: StrokeCap::Round,
            join: StrokeJoin::Round,
            miter_limit: 4.0,
        }
    }
}

/// Strokes its geometry's outline with a paint, as a drawing of one drawable. Trim, dash, caps
/// and joins apply to paths. A shape's stroke is always whole, with round corners, and a stroke
/// of an `offset_2d` outline keeps round joins, with flat ends where trim and dash cut it.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(
    kind = "stroke_2d",
    name = "Stroke 2D",
    category = "vector",
    output = "drawing"
)]
pub struct Stroke2d {
    pub id: NodeId,
    #[params]
    pub params: Stroke2dParamsDelegate,

    #[input(geometry)]
    pub geometry: Option<OutputRef>,
}

#[derive(Debug, Clone, Default, lumen_macros::Delegate)]
pub struct Shadow2dParams {
    /// Shadows cast beneath the whole drawing, the first lowest.
    #[meta()]
    pub shadows: Shadows,
}

/// Casts shadows of every drawable in its drawing, all beneath the drawing's own drawables rather
/// than between them. Each shadow's copies of the drawables are drawn in the drawing's order,
/// and the shadows in list order. Shadows of drawables that overlap composite over each other,
/// so where they overlap they are darker than one Gaussian shadow of their union would be. A
/// shadow of a fill follows the filled outline, a shadow of a stroke the stroked band, and a
/// shadow of a shadow combines both: offsets and spreads add up and radii add as Gaussians do.
/// Lengths are in the drawing's pixels, so a `merge_2d` around this node scales them.
/// A shadow is as opaque as the paint it falls from, so a transparent fill casts none.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(
    kind = "shadow_2d",
    name = "Shadow 2D",
    category = "vector",
    output = "drawing"
)]
pub struct Shadow2d {
    pub id: NodeId,
    #[params]
    pub params: Shadow2dParamsDelegate,

    #[input(drawing)]
    pub drawing: Option<OutputRef>,
}

#[derive(Debug, Clone, Default, lumen_macros::Delegate)]
pub struct Merge2dParams {
    #[meta(flatten)]
    pub transform: Transform2d,
    /// Shows the drawings only where a fill of the `clip` geometry would not cover, cutting
    /// its shape out of them.
    #[meta()]
    pub clip_invert: bool,
}

/// Draws drawings one over another in input order, the first lowest, placing them together by
/// its transform. The transform applies to everything inside, strokes and shadows included.
///
/// With a `clip` geometry, everything inside shows only where a fill of that geometry would
/// cover, measured in the same pass. The clip is laid out in the merge's own pixels, so the
/// transform moves it with the drawings, and clips of nested merges multiply. A wipe that
/// reveals a circle from the bottom up:
///
/// ```json
/// { "id": 1, "type": "shape_2d", "params": { "geometry_kind": "ellipse", "width": 300, "height": 300, "position": [50, 50] } },
/// { "id": 2, "type": "fill_2d", "params": { "paint": "#ffd23f" } },
/// { "id": 3, "type": "shape_2d", "params": { "width": 400, "height": 400, "position": "=vec2(0, 400 - frame * 6)" } },
/// { "id": 4, "type": "merge_2d" },
/// { "id": 5, "type": "render_2d" },
/// { "from_node": 1, "to_node": 2, "to_port": "geometry" },
/// { "from_node": 2, "to_node": 4, "to_port": "drawings" },
/// { "from_node": 3, "to_node": 4, "to_port": "clip" },
/// { "from_node": 4, "to_node": 5, "to_port": "drawing" }
/// ```
///
/// With `clip_invert` the clip cuts its shape out instead, as a hole through the drawings. A
/// `shadow_2d` around a clipped merge casts the clipped drawing, its clip moved and softened
/// with each shadow. A `text_2d` clip of more than 8192 outline points is a render error.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(
    kind = "merge_2d",
    name = "Merge 2D",
    category = "vector",
    output = "drawing"
)]
pub struct Merge2d {
    pub id: NodeId,
    #[params]
    pub params: Merge2dParamsDelegate,

    #[input(drawing, optional, variadic)]
    pub drawings: Vec<OutputRef>,
    #[input(geometry, optional)]
    pub clip: Option<OutputRef>,
}

/// Draws only the input drawing at index `selected_layer`, and nothing when the index is out of
/// range. A `selected_layer` that reads `frame` cycles between variants of a drawing inside one
/// `render_2d`, and the inputs that aren't selected cost nothing. It takes drawings, so to
/// switch geometry, switch the `fill_2d` or `stroke_2d` nodes that style each variant. Three
/// outlines cycling every 4 frames:
///
/// ```json
/// { "id": 1, "type": "path_2d", "params": { "data": "M 100 100 L 500 140 L 900 100" } },
/// { "id": 2, "type": "path_2d", "params": { "data": "M 100 108 L 500 128 L 900 112" } },
/// { "id": 3, "type": "path_2d", "params": { "data": "M 100 94 L 500 148 L 900 98" } },
/// { "id": 4, "type": "stroke_2d", "params": { "paint": "#ffffff", "width": 4 } },
/// { "id": 5, "type": "stroke_2d", "params": { "paint": "#ffffff", "width": 4 } },
/// { "id": 6, "type": "stroke_2d", "params": { "paint": "#ffffff", "width": 4 } },
/// { "id": 7, "type": "switch_2d", "params": { "selected_layer": "=mod(floor(frame / 4), 3)" } },
/// { "id": 8, "type": "merge_2d" },
/// { "id": 9, "type": "render_2d" },
/// { "from_node": 1, "to_node": 4, "to_port": "geometry" },
/// { "from_node": 2, "to_node": 5, "to_port": "geometry" },
/// { "from_node": 3, "to_node": 6, "to_port": "geometry" },
/// { "from_node": 4, "to_node": 7, "to_port": "drawings" },
/// { "from_node": 5, "to_node": 7, "to_port": "drawings" },
/// { "from_node": 6, "to_node": 7, "to_port": "drawings" },
/// { "from_node": 7, "to_node": 8, "to_port": "drawings" },
/// { "from_node": 8, "to_node": 9, "to_port": "drawing" }
/// ```
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(
    kind = "switch_2d",
    name = "Switch 2D",
    category = "vector",
    output = "drawing"
)]
pub struct Switch2d {
    pub id: NodeId,
    #[params]
    pub params: crate::node::compositing::switch::SwitchParamsDelegate,

    #[input(drawing, optional, variadic)]
    pub drawings: Vec<OutputRef>,
}

#[derive(Debug, Clone, Default, lumen_macros::Delegate)]
pub struct Render2dParams {
    /// Motion blur shutter angle in degrees, centred on the frame. 0 is off, 180 is the usual
    /// film look and 360 smears over the whole frame. Only where each drawable is placed blurs:
    /// the `position`, `scale`, `rotation` and `anchor` of its geometry node and of the
    /// `merge_2d` and `instance_2d` nodes around it. Its outline, paint and opacity are taken at
    /// the frame, so an animated path, trim, dash, offset or text content, or a fade, doesn't
    /// blur; a `motion_blur` node around this one blurs those. A `merge_2d`'s `clip` is placed
    /// where it is at the frame too, so it cuts sharply while it moves. Off inside a
    /// `motion_blur`, whose samples blur the motion instead.
    #[meta(name = "Motion blur", min = 0, max = 360, step = 1)]
    pub motion_blur: f64,
}

/// Rasterizes a drawing in one pass over the canvas: each 16 by 16 pixel tile composites the
/// drawables that reach it, in order, with normal blending. Outlines are measured per pixel, so
/// they stay sharp under any transform.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "render_2d", name = "Render 2D", category = "vector")]
pub struct Render2d {
    pub id: NodeId,
    #[params]
    pub params: Render2dParamsDelegate,

    #[input(drawing)]
    pub drawing: Option<OutputRef>,
}

impl Render2d {
    /// Whether its shutter may open.
    pub(crate) fn blurs_motion(&self) -> bool {
        match self.params.motion_blur {
            crate::node::Deferred::Value(angle) => motion::shutter_offset(angle).is_some(),
            crate::node::Deferred::Expr(_) => true,
        }
    }
}
