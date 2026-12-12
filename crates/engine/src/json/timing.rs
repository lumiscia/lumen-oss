//! Load expressions: the root's `timeline.duration_frames` and its audio clips' `duration_ms`
//! written as an `=expression`, such as `=ceil(media_duration('intro') * fps)`. Each is evaluated
//! once, when the composition loads, with the metadata of the assets it reads.

use crate::{
    error::{At, DocumentError, LumenError},
    expr::{BuiltinFn, ExprNode, Expression, ExpressionContext, GlobalVar, UnaryOp, quoted_source},
};

use super::dotted;

/// The value a load expression sets.
#[derive(Clone, Copy)]
pub(crate) enum Target {
    /// The root's `timeline.duration_frames`.
    Duration,
    /// The `duration_ms` of the root's audio clip at this index.
    ClipDuration(usize),
}

impl Target {
    pub fn pointer(self) -> String {
        match self {
            Self::Duration => "/timeline/duration_frames".to_string(),
            Self::ClipDuration(index) => format!("/audio/clips/{index}/duration_ms"),
        }
    }
}

/// A load expression, and the value it sets.
pub(crate) struct LoadExpression {
    pub target: Target,
    /// The expression as written, which says what it reads.
    pub written: Expression,
    /// The expression evaluated: `ceil` and `floor` take a number within 1e-9 of a whole one as
    /// that number, so a video's frames at its own rate come out whole.
    evaluated: Expression,
}

impl LoadExpression {
    /// `source`, which sets `target`, parsed with the document's functions in scope, or what is
    /// wrong with it.
    pub fn parse(target: Target, source: &str) -> Result<Self, LumenError> {
        let pointer = target.pointer();
        let written = Expression::parse(source).map_err(|error| {
            let error = error.to_string();
            invalid(&pointer, source, &error, format!(": {error}"))
        })?;
        if let Some(problem) = problem(&written) {
            return Err(invalid(&pointer, source, "", format!(" {problem}")));
        }
        let evaluated = written
            .rewrite(&mut |node| {
                Ok::<_, std::convert::Infallible>(match node {
                    ExprNode::Builtin(builtin @ (BuiltinFn::Ceil | BuiltinFn::Floor), args) => {
                        let args = (args.into_iter())
                            .map(|arg| ExprNode::Unary(UnaryOp::Frames, Box::new(arg)))
                            .collect();
                        ExprNode::Builtin(builtin, args)
                    }
                    node => node,
                })
            })
            .unwrap_or_else(|never| match never {});
        Ok(Self {
            target,
            written,
            evaluated,
        })
    }

    /// The whole number it gives at `ctx`, or why it gives none.
    pub fn value(&self, ctx: &ExpressionContext<'_>) -> Result<u64, LumenError> {
        let value = (self.evaluated.evaluate(ctx))
            .map_err(|error| self.error(format!("fails: {error}")))?;
        let number = value.as_f64().ok_or_else(|| {
            self.error(format!(
                "gives a {}, where a number is needed",
                value.type_name()
            ))
        })?;
        let (unit, max) = match self.target {
            Target::Duration => ("frames", f64::from(u32::MAX)),
            // The most a JSON number holds exactly.
            Target::ClipDuration(_) => ("milliseconds", 9_007_199_254_740_991.0),
        };
        let whole = number.round();
        if !number.is_finite() || (number - whole).abs() > 1e-9 {
            return Err(self.error(format!(
                "gives {number}, which isn't a whole number of {unit}; round it with `ceil`, \
                 `floor` or `round`"
            )));
        }
        if !(1.0..=max).contains(&whole) {
            return Err(self.error(format!("gives {whole}; it must be from 1 to {max} {unit}")));
        }
        Ok(whole as u64)
    }

    /// Whether it reads the metadata of any asset.
    pub fn reads_metadata(&self) -> bool {
        reads_metadata(&self.written)
    }

    fn error(&self, details: impl std::fmt::Display) -> LumenError {
        invalid(
            &self.target.pointer(),
            &self.written.source,
            "",
            format!(" {details}"),
        )
    }
}

/// Whether `expression` calls a `media_*` builtin.
pub(crate) fn reads_metadata(expression: &Expression) -> bool {
    let mut reads = false;
    crate::expr::functions::visit(expression.ast(), &mut |node| {
        reads |= matches!(node, ExprNode::Builtin(builtin, _) if builtin.reads_media());
    });
    reads
}

/// An error at the load expression `source` held at `pointer`, quoted with `highlight` marked.
fn invalid(pointer: &str, source: &str, highlight: &str, details: String) -> LumenError {
    let quoted = quoted_source(source, highlight);
    DocumentError::Invalid {
        at: At::default(),
        details: format!("`{}`: `={quoted}`{details}", dotted(pointer)),
        pointer: pointer.to_string(),
    }
    .into()
}

/// What `expression` reads that a load expression, evaluated once when the composition loads,
/// has no value for.
fn problem(expression: &Expression) -> Option<String> {
    const READS: &str = "a timing expression is evaluated once, when the composition loads, and \
                         reads only `fps`, `width`, `height` and the `media_*` functions";
    let mut problem = None;
    crate::expr::functions::visit(expression.ast(), &mut |node| {
        if problem.is_none() {
            problem = match node {
                ExprNode::Builtin(BuiltinFn::Prop, _) => {
                    Some(format!("calls `{}`; {READS}", BuiltinFn::Prop.name()))
                }
                node => frame_dependent_read(node).map(|read| format!("{read}; {READS}")),
            };
        }
    });
    problem
}

/// What `part` of an expression reads that has no value until a frame is evaluated: the frame,
/// the time, a node, a glyph or copy, or measured text, said as "reads `frame`". `None` for what
/// is known once the composition is bound: literals, `fps`, `width`, `height`, props, media
/// metadata and arithmetic.
pub(crate) fn frame_dependent_read(part: &ExprNode) -> Option<String> {
    match part {
        ExprNode::Global(GlobalVar::Fps | GlobalVar::Width | GlobalVar::Height) => None,
        ExprNode::Global(global) => Some(format!("reads `{}`", global.name())),
        ExprNode::Node(id) | ExprNode::PropertyValue(id, _) => Some(format!("reads node {id}")),
        ExprNode::Builtin(
            builtin @ (BuiltinFn::InstanceData
            | BuiltinFn::TextWidth
            | BuiltinFn::TextHeight
            | BuiltinFn::Progress
            | BuiltinFn::Tween),
            _,
        ) => Some(format!("calls `{}`", builtin.name())),
        _ => None,
    }
}
