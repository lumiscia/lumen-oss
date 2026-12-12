//! Expression AST, parser, and runtime evaluator for property-driven values.

mod ast;
mod builtins;
mod cache;
mod easing;
mod eval;
mod format;
pub(crate) mod functions;
mod hold;
mod noise;
mod parser;
mod path;
mod spec;

use crate::{error::ExpressionError, graph::Graph};

pub(crate) use ast::parse_hex_color;
pub use ast::{
    BinaryOp, BuiltinFn, Easing, ExprNode, Expression, ExpressionValue, GlobalVar, Key, Reads,
    UnaryOp,
};
pub use cache::HeldValues;
pub(crate) use cache::{HeldCache, same_value};
#[cfg(any(test, feature = "test-hooks"))]
pub use eval::evaluation_count;
pub(crate) use eval::{DataList, InstanceEvaluator, MAX_EVALUATION_LEVELS, scoped_global};
pub use functions::FunctionScope;
pub(crate) use parser::quoted_source;
pub use spec::{
    BUILTINS, BuiltinArg, BuiltinSpec, FORMS, FormSpec, GLOBALS, GlobalSpec, NamedEasing,
    ValueKind, reserved_names,
};

impl Expression {
    pub fn parse(source: &str) -> Result<Self, ExpressionError> {
        parser::parse_expression(source)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ExpressionContext<'a> {
    /// Composition frame being evaluated; fractional values sample between frames.
    pub frame: f64,
    pub fps: f64,
    pub width: u32,
    pub height: u32,
    pub graph: Option<&'a Graph>,
    pub media: Option<&'a dyn crate::media::MediaStore>,
    /// The composition's declared assets, whose `font` families text measurement must load.
    pub assets: Option<&'a std::collections::BTreeMap<String, crate::media::AssetKind>>,
    /// The metadata the `media_*` builtins read. `None` while a composition is checked without
    /// it.
    pub metadata: Option<&'a crate::media::AssetMetadata>,
    /// The glyph being drawn, while a text node evaluates its per-glyph params.
    pub glyph: Option<GlyphScope>,
    /// The copy being placed, while an `instance_2d` or `instance_3d` evaluates its per-copy
    /// params.
    pub instance: Option<InstanceScope>,
    /// The props of the template instance being evaluated, which `prop('name')` reads.
    pub props: Option<&'a crate::scope::PropValues>,
    /// Where values of this scope instance's expressions are kept while they hold; `None`
    /// evaluates every time.
    pub held: Option<HeldValues<'a>>,
}

/// A glyph and the text it is drawn in, read by the `glyph`, `word`, `line` and `span` globals and
/// their counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphScope {
    pub item: lumen_text::TextItem,
    pub counts: lumen_text::TextItem,
}

/// Which of an instance node's copies is being placed, read by the `instance` and
/// `instance_count` globals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceScope {
    pub index: u32,
    pub count: u32,
}

impl ExpressionContext<'_> {
    pub fn time_seconds(&self) -> f64 {
        if self.fps <= 0.0 {
            0.0
        } else {
            self.frame / self.fps
        }
    }

    /// This context outside any glyph or instance scope, for evaluating another node's
    /// properties.
    pub fn without_scopes(&self) -> Self {
        Self {
            glyph: None,
            instance: None,
            ..*self
        }
    }

    /// This context moved by `offset` frames.
    pub fn at_subframe(&self, offset: f64) -> Self {
        Self {
            frame: self.frame + offset,
            ..*self
        }
    }
}
