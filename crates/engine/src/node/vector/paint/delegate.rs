use serde_json::Value;

use crate::{
    expr::Expression,
    node::{Deferred, DelegateEvalContext, DelegateEvaluable, Delegated, PropertyRead},
};

use super::{
    json,
    types::{GradientPaintDelegate, Paint},
};

/// A [`Paint`] as a param holds it. A gradient's points, radius, angle and stops may be
/// expressions, and a whole paint may be one, which gives a solid color.
#[derive(Debug, Clone, lumen_macros::StructuralHash)]
#[allow(clippy::large_enum_variant)]
pub enum PaintDelegate {
    SolidColor([u8; 4]),
    Gradient(GradientPaintDelegate),
    Expr(Deferred<Paint>),
}

impl From<Paint> for PaintDelegate {
    fn from(paint: Paint) -> Self {
        match paint {
            Paint::SolidColor(r, g, b, a) => Self::SolidColor([r, g, b, a]),
            Paint::Gradient(gradient) => Self::Gradient(gradient.into_delegate()),
        }
    }
}

impl Default for PaintDelegate {
    fn default() -> Self {
        Paint::default().into()
    }
}

impl Delegated for Paint {
    type Delegate = PaintDelegate;

    fn into_delegate(self) -> Self::Delegate {
        self.into()
    }
}

impl DelegateEvaluable for PaintDelegate {
    type Evaluated = Paint;

    const ACCEPTS_EXPRESSIONS: bool = true;

    /// Stops whose offsets are expressions are sorted by offset once evaluated, as literal stops
    /// are when parsed.
    fn eval(&self, ctx: &DelegateEvalContext<'_>) -> crate::Result<Paint> {
        match self {
            Self::SolidColor(color) => Ok(Paint::solid(*color)),
            Self::Gradient(gradient) => {
                let mut evaluated = gradient.eval(ctx)?;
                if gradient.stops.iter().any(|stop| stop.offset.is_expr()) {
                    evaluated
                        .stops
                        .sort_by(|a, b| a.offset.total_cmp(&b.offset));
                }
                Ok(Paint::Gradient(evaluated))
            }
            Self::Expr(paint) => DelegateEvaluable::eval(paint, ctx),
        }
    }

    fn for_each_expression(&self, f: &mut dyn FnMut(&Expression)) {
        match self {
            Self::SolidColor(_) => {}
            Self::Gradient(gradient) => gradient.for_each_expression(f),
            Self::Expr(paint) => paint.for_each_expression(f),
        }
    }

    fn from_json_value(value: &Value, path: &str) -> Result<Self, String> {
        if value.is_object() {
            return json::gradient_from_json(value, path).map(Self::Gradient);
        }
        Ok(match Deferred::<Paint>::from_json_value(value, path)? {
            Deferred::Value(paint) => paint.into(),
            expression => Self::Expr(expression),
        })
    }

    fn to_json_value(&self) -> Option<Value> {
        match self {
            Self::SolidColor(color) => Some(Value::from(color.to_vec())),
            Self::Gradient(gradient) => gradient.to_json_value(),
            Self::Expr(paint) => paint.to_json_value(),
        }
    }

    fn read(&self) -> Option<PropertyRead<'_>> {
        match self {
            Self::Expr(paint) => paint.read(),
            Self::SolidColor(_) | Self::Gradient(_) => Some(PropertyRead::Value(None)),
        }
    }
}
