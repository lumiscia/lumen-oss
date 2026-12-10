//! What `instance_2d` and `instance_3d` share: how many copies they place, their `copies`
//! conflict check and their per-copy errors.

use serde_json::{Map, Value};

use crate::error::{ExpressionError, LumenError};
use crate::expr::{ExprNode, ExpressionValue, GlobalVar};
use crate::node::{Deferred, Delegated, NodeParamType, ParamValue, PropertyKind, truncated_int};

/// Most copies an `instance_2d` or `instance_3d` may place. It is also the most objects a frame's
/// scene may draw, so a single copy of each of that many objects fills it.
pub const MAX_INSTANCES: u32 = 100_000;

/// How many copies an instance node places, from 0 to `MAX`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::StructuralHash)]
pub struct InstanceCount<const MAX: u32 = MAX_INSTANCES>(pub u32);

impl<const MAX: u32> InstanceCount<MAX> {
    fn new(count: i64) -> Option<Self> {
        u32::try_from(count)
            .ok()
            .filter(|count| *count <= MAX)
            .map(Self)
    }
}

impl<const MAX: u32> ParamValue for InstanceCount<MAX> {
    const ACCEPTS_EXPRESSIONS: bool = true;

    fn from_json_value(value: &Value, path: &str) -> Result<Self, String> {
        let count = i64::from_json_value(value, path)?;
        Self::new(count)
            .ok_or_else(|| format!("`{path}` must be an integer from 0 to {MAX}, got {count}"))
    }

    fn to_json_value(&self) -> Value {
        Value::from(self.0)
    }

    /// Rounds down and clamps to 0..=`MAX`, infinities included.
    fn from_expression(value: ExpressionValue) -> crate::Result<Self> {
        let count = match value.as_f64() {
            Some(count) if count.is_infinite() => count.clamp(0.0, f64::from(MAX)) as u32,
            _ => truncated_int(value)?.clamp(0, i64::from(MAX)) as u32,
        };
        Ok(Self(count))
    }

    fn to_expression(&self) -> Option<ExpressionValue> {
        Some(ExpressionValue::Number(f64::from(self.0)))
    }
}

impl<const MAX: u32> Delegated for InstanceCount<MAX> {
    type Delegate = Deferred<InstanceCount<MAX>>;

    fn into_delegate(self) -> Self::Delegate {
        Deferred::value(self)
    }
}

impl<const MAX: u32> NodeParamType for InstanceCount<MAX> {
    fn property_kind() -> PropertyKind {
        PropertyKind::Int
    }
    fn integer_range() -> Option<(i64, i64)> {
        Some((0, i64::from(MAX)))
    }
}

/// What is wrong with an instance node whose JSON `params` set a non-empty `copies` list beside
/// any of `per_copy`, the params it replaces, if anything is.
pub(crate) fn copies_conflict(params: &Map<String, Value>, per_copy: &[&str]) -> Option<String> {
    let has_copies = params
        .get("copies")
        .and_then(Value::as_array)
        .is_some_and(|copies| !copies.is_empty());
    if !has_copies {
        return None;
    }
    let set: Vec<String> = per_copy
        .iter()
        .filter(|name| params.contains_key(**name))
        .map(|name| format!("`{name}`"))
        .collect();
    (!set.is_empty()).then(|| {
        format!(
            "`copies` places the copies itself, so it can't be set together with {}",
            set.join(", ")
        )
    })
}

/// What is wrong with an instance node's `count` if it reads `instance` or `instance_count`,
/// which are the copy being placed and exist only once `count` has been evaluated.
pub(crate) fn count_read_problem<const MAX: u32>(
    count: &Deferred<InstanceCount<MAX>>,
) -> Option<String> {
    let Deferred::Expr(expression) = count else {
        return None;
    };
    let mut read = None;
    crate::expr::functions::visit(expression.ast(), &mut |node| {
        if let ExprNode::Global(global @ (GlobalVar::Instance | GlobalVar::InstanceCount)) = node {
            read.get_or_insert(global.name());
        }
    });
    read.map(|name| format!("`count` is evaluated once for all copies, so it can't read `{name}`"))
}

/// `error`, if it locates an expression failure, saying which instance it happened in.
pub(crate) fn at_instance(error: LumenError, index: u32) -> LumenError {
    match error {
        LumenError::Expression(ExpressionError::Located { at, failure }) => {
            LumenError::Expression(ExpressionError::Located {
                at,
                failure: Box::new(ExpressionError::Evaluate {
                    details: format!("instance {index}: {failure}"),
                }),
            })
        }
        error => error,
    }
}

#[cfg(test)]
mod tests {
    use super::InstanceCount;
    use crate::{expr::ExpressionValue, node::ParamValue};

    #[test]
    fn an_expression_count_is_rounded_down_and_clamped() {
        let count = |value| InstanceCount::<5>::from_expression(ExpressionValue::Number(value));
        for (value, expected) in [
            (2.9, 2),
            (-3.0, 0),
            (1e12, 5),
            (f64::INFINITY, 5),
            (f64::NEG_INFINITY, 0),
        ] {
            assert_eq!(count(value).unwrap().0, expected, "{value}");
        }
        assert!(count(f64::NAN).is_err());
    }
}
