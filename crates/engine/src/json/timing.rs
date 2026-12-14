//! Load expressions: the root's `timeline.duration_frames` and its media audio clips'
//! `duration_seconds`
//! written as an `=expression`, such as `=ceil(media_duration('intro') * fps)`. Each is evaluated
//! once, when the composition loads, with the metadata of the assets it reads.

use crate::{
    error::{At, DocumentError, LumenError},
    expr::{BuiltinFn, ExprNode, Expression, ExpressionContext, GlobalVar, quoted_source},
};

use super::dotted;

/// The value a load expression sets.
#[derive(Clone, Copy)]
pub(crate) enum Target {
    /// The root's `timeline.duration_frames`.
    Duration,
    /// The `duration_seconds` of the root's audio clip of media at this index.
    ClipDuration(usize),
}

impl Target {
    pub fn pointer(self) -> String {
        match self {
            Self::Duration => "/timeline/duration_frames".to_string(),
            Self::ClipDuration(index) => format!("/audio/clips/{index}/duration_seconds"),
        }
    }

    /// The target at `pointer`, which [`Target::pointer`] gave.
    pub fn at(pointer: &str) -> Self {
        let clip = (pointer.strip_prefix("/audio/clips/"))
            .and_then(|rest| rest.strip_suffix("/duration_seconds"))
            .and_then(|index| index.parse().ok());
        match clip {
            Some(index) => Self::ClipDuration(index),
            None => Self::Duration,
        }
    }
}

/// `source`, which sets `target`, parsed with the document's functions in scope, as
/// [`crate::composition::CompositionBuilder::load_expressions`] holds it: with the target's
/// pointer.
pub(crate) fn parse(target: Target, source: &str) -> Result<(String, Expression), LumenError> {
    let pointer = target.pointer();
    let expression = Expression::parse(source).map_err(|error| {
        let error = error.to_string();
        invalid(&pointer, source, &error, format!(": {error}"))
    })?;
    if let Some(problem) = problem(&expression) {
        return Err(invalid(&pointer, source, "", format!(" {problem}")));
    }
    Ok((pointer, expression))
}

/// The number `expression`, which sets `target`, gives at `ctx`, whole for a duration in frames,
/// or why it gives none.
pub(crate) fn value(
    target: Target,
    expression: &Expression,
    ctx: &ExpressionContext<'_>,
) -> Result<f64, LumenError> {
    let error = |details: String| {
        let source = &expression.source;
        invalid(&target.pointer(), source, "", format!(" {details}"))
    };
    let value = (expression.evaluate(ctx)).map_err(|failure| error(format!("fails: {failure}")))?;
    let number = value.as_f64().ok_or_else(|| {
        error(format!(
            "gives a {}, where a number is needed",
            value.type_name()
        ))
    })?;
    if let Target::ClipDuration(_) = target {
        return if number.is_finite() && number > 0.0 {
            Ok(number)
        } else {
            Err(error(format!(
                "gives {number}; it must be more than 0 seconds"
            )))
        };
    }
    let whole = number.round();
    if !number.is_finite() || (number - whole).abs() > 1e-9 {
        return Err(error(format!(
            "gives {number}, which isn't a whole number of frames; round it with `ceil`, \
             `floor` or `round`"
        )));
    }
    let max = f64::from(u32::MAX);
    if !(1.0..=max).contains(&whole) {
        return Err(error(format!(
            "gives {whole}; it must be from 1 to {max} frames"
        )));
    }
    Ok(whole)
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
