//! `text_3d`: text shaped as the 2D `text` node shapes it, extruded into a solid.

use super::Placement3d;
use crate::node::source::text::{
    TextAlignmentHorizontal, TextAlignmentVertical, TextFontStyle, TextTransform,
};
use crate::node::source::text_content::FontFeatures;
#[cfg(feature = "3d")]
use crate::node::vector::drawing::{clamp_length, clamp_weight};
use crate::node::{NodeId, NodeParams, OutputRef};

/// Greatest ratio of depth, bevel size, line width, letter spacing and line height to font size,
/// so that the text lays out within the range in which shaping is exact.
const MAX_EMS: f64 = 1e5;
/// Font sizes below this draw nothing.
pub(super) const MIN_FONT_SIZE: f64 = 1e-6;

/// Checks that `value`, the length param `param` in world units, is a finite number small enough
/// to lay out that is not negative unless `signed`.
pub(super) fn check_length(param: &str, value: f64, signed: bool) -> Result<(), String> {
    crate::node::vector::drawing::check_length(param, value, signed, "world units")
}

#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct Text3dParams {
    /// Text to extrude, in one style. Line breaks start new lines. Whitespace is not drawn, and
    /// glyphs that their font draws from colour or bitmap tables, such as emoji, have no outline
    /// and are left out with a `font.no_outlines` warning. A node extrudes at most as many glyphs
    /// as the host's text glyph limit lets a `text` node draw, 16384 unless the host sets
    /// another, and at most 4000000 vertices and 12000000 indices; more is a render error. One
    /// glyph builds from an outline of at most 4096 commands, 64 contours and 8192 flattened
    /// points, and takes at most 262144 vertices and 786432 indices, and 3072 points where it is
    /// bevelled; a font with a glyph past any of these fails the render rather than the glyph
    /// being left out.
    #[meta(role = "text", multiline, recommended_rows = 4)]
    pub content: String,
    /// Font family name, or `asset:<id>` for a font asset of the host's. A family no font answers
    /// to falls back as a `text` node's does.
    #[meta(format = "font_family")]
    pub font_family: String,
    /// Font size in world units: the height of the font's em square, so capitals are about 0.7
    /// of it tall. At 1, the default, a word is about as tall as a default `shape_3d` box is
    /// wide. 0 draws nothing, and so does anything under 0.000001. At most 1000000; `depth`,
    /// `bevel_size`, `max_width`, `letter_spacing` and `line_height` may be at most 100000 times
    /// it, and at most 1000000 themselves. A literal outside these ranges fails the check, and a
    /// value from an expression is clamped into them.
    #[meta(min = 0, enforced_min, max = 1000000, enforced_max, step = 0.05)]
    pub font_size: f64,
    /// Font weight. Variable fonts render any value in their weight range. A literal outside 1
    /// to 1000 fails the check, and a value from an expression is clamped into that range.
    #[meta(min = 1, enforced_min, max = 1000, enforced_max)]
    pub font_weight: i64,
    /// Font style.
    #[meta()]
    pub font_style: TextFontStyle,
    /// Maximum line width in world units, at which lines wrap. Use 0 for automatic width.
    #[meta(min = 0, enforced_min, max = 1000000, enforced_max, step = 0.1)]
    pub max_width: f64,
    /// Extra space after every glyph in world units. Negative values tighten the text.
    #[meta(min = -1000000, enforced_min, max = 1000000, enforced_max, step = 0.01)]
    pub letter_spacing: f64,
    /// OpenType features by four-character tag, such as `{ "tnum": 1, "liga": 0 }`. 0 turns a
    /// feature off, 1 turns it on and larger values select an alternate. Values take literals
    /// or expressions, but the whole map cannot be an expression.
    #[meta()]
    pub font_features: FontFeatures,
    /// Distance between lines in world units. Use 0 for 1.2 × the font size.
    #[meta(min = 0, enforced_min, max = 1000000, enforced_max, step = 0.05)]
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
    /// Thickness along Z in world units, centred on `position`, so the front faces +Z at half of
    /// it. 0 is flat.
    #[meta(min = 0, enforced_min, max = 1000000, enforced_max, step = 0.05)]
    pub depth: f64,
    /// How far the bevel rounds off each glyph's edges in world units, in from the outline and in
    /// from the front and back, up to half of `depth`; 0 is none. The outline keeps its size
    /// where the sides meet the bevel. A glyph whose strokes are too thin for the bevel gets the
    /// widest one that fits it, so at regular weights bevels past about 0.04 of the font size
    /// stop growing on most glyphs.
    #[meta(min = 0, enforced_min, max = 1000000, enforced_max, step = 0.005)]
    pub bevel_size: f64,
    /// Steps of the bevel's quarter-round profile, up to 16: 1 is a flat 45° chamfer, and 0 is no
    /// bevel.
    #[meta(min = 0, max = 16, step = 1)]
    pub bevel_segments: u32,
    /// The matte its visible coverage goes to, by a name `render_3d`'s `mattes` lists, for that
    /// render's `matte` output. Empty takes the matte of the nearest `merge_3d`, `instance_3d` or
    /// `particles_3d` holding it that names one, or none.
    #[meta()]
    pub matte: String,
    #[meta(flatten)]
    pub placement: Placement3d,
}

impl Text3dParams {
    /// What is wrong with a length that is more than [`MAX_EMS`] times a `font_size` large
    /// enough to draw.
    pub(super) fn ems_error(param: &str, value: f64, font_size: f64) -> Option<String> {
        (font_size >= MIN_FONT_SIZE && value.abs() > MAX_EMS * font_size).then(|| {
            format!(
                "`{param}` is {value:e}, more than {MAX_EMS:e} times the `font_size` of {font_size}"
            )
        })
    }

    /// These params with each number clamped into the range a literal must be in: a weight from
    /// 1 to 1000, finite lengths of at most 1000000 that are not negative unless signed, or 0 for
    /// NaN, and lengths of at most [`MAX_EMS`] times a `font_size` large enough to draw.
    #[cfg(feature = "3d")]
    pub(super) fn clamped(&self) -> Self {
        let font_size = clamp_length(self.font_size, false);
        let length = |value: f64, signed: bool| {
            let value = clamp_length(value, signed);
            if font_size >= MIN_FONT_SIZE {
                let max = MAX_EMS * font_size;
                value.clamp(if signed { -max } else { 0.0 }, max)
            } else {
                value
            }
        };
        Self {
            font_size,
            font_weight: clamp_weight(self.font_weight),
            max_width: length(self.max_width, false),
            letter_spacing: length(self.letter_spacing, true),
            line_height: length(self.line_height, false),
            depth: length(self.depth, false),
            bevel_size: length(self.bevel_size, false),
            ..self.clone()
        }
    }
}

impl Default for Text3dParams {
    fn default() -> Self {
        Self {
            content: "Text".to_string(),
            font_family: lumen_text::DEFAULT_FONT_FAMILY.to_string(),
            font_size: 1.0,
            font_weight: 400,
            font_style: TextFontStyle::Normal,
            max_width: 0.0,
            letter_spacing: 0.0,
            font_features: FontFeatures::default(),
            line_height: 0.0,
            alignment_horizontal: TextAlignmentHorizontal::Center,
            alignment_vertical: TextAlignmentVertical::Middle,
            text_transform: TextTransform::None,
            depth: 0.25,
            bevel_size: 0.0,
            bevel_segments: 4,
            matte: String::new(),
            placement: Placement3d::default(),
        }
    }
}

/// Text from its font's outlines, extruded into a solid, lit, single-sided and white unless
/// a `material_3d` is wired into `material`. A `material_3d` wired into `side_material` covers the
/// side walls and the bevel instead, leaving the front and back faces to `material`. The text is
/// shaped as a `text` node with the same font, size and layout shapes it, with its kerning, ligatures, font fallback and wrapping, and lies in the XY plane facing
/// +Z, reading along +X, with `alignment_horizontal` and `alignment_vertical` choosing the
/// point of its box at `position`. Its geometry is built again only when the text, font, layout or
/// bevel change, or its size or depth do with a bevel, so animating its transform or material
/// costs no more than for a `shape_3d`. One style covers the whole text: rich text spans, decorations, strokes and the
/// `glyph_*` params of a `text` node have no counterpart.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(
    kind = "text_3d",
    name = "Text 3D",
    category = "scene",
    output = "scene"
)]
pub struct Text3d {
    pub id: NodeId,
    #[params]
    pub params: Text3dParamsDelegate,

    #[input(material, optional)]
    pub material: Option<OutputRef>,
    #[input(material, optional)]
    pub side_material: Option<OutputRef>,
}

#[cfg(all(test, feature = "3d"))]
mod tests {
    use super::*;

    #[test]
    fn numbers_out_of_range_are_clamped_into_it() {
        let clamped = |change: fn(&mut Text3dParams)| {
            let mut params = Text3dParams::default();
            change(&mut params);
            params.clamped()
        };
        assert_eq!(clamped(|p| p.depth = 1e40).depth, 1e5);
        assert_eq!(clamped(|p| p.depth = f64::INFINITY).depth, 1e5);
        assert_eq!(clamped(|p| p.font_size = f64::NAN).font_size, 0.0);
        assert_eq!(clamped(|p| p.bevel_size = -0.1).bevel_size, 0.0);
        assert_eq!(clamped(|p| p.letter_spacing = -2e6).letter_spacing, -1e5);
        assert_eq!(clamped(|p| p.letter_spacing = -0.2).letter_spacing, -0.2);
        assert_eq!(clamped(|p| p.font_weight = 5000).font_weight, 1000);
        assert_eq!(clamped(|p| p.font_size = 2e6).font_size, 1e6);
        let squeezed = clamped(|p| {
            p.font_size = 1e-3;
            p.depth = 1e3;
        });
        assert_eq!(squeezed.depth, 1e2);
        // A size too small to draw ignores the ratios.
        let tiny = clamped(|p| {
            p.font_size = 1e-9;
            p.depth = 1.0;
        });
        assert_eq!(tiny.depth, 1.0);
    }
}
