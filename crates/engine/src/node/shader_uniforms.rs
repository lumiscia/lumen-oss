//! Shader uniform values set by field name.
//!
//! In JSON a value is a number, an array of numbers or `=expression`s, a whole-value
//! `=expression`, a `#rrggbb` / `#rrggbbaa` colour, or an array holding any of these, nested
//! arrays and colours included. Which shapes fit which field is checked against the shader's
//! uniform struct when the node's shader is parsed: an array of numbers and expressions is a
//! vector's components, or an array field's elements; any other array is an array field's
//! elements.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::{
    error::LumenError,
    expr::{Expression, ExpressionContext, ExpressionValue, parse_hex_color},
    json::{StringParam, classify_string},
};

use super::{Deferred, NodeId, ParamTypeDef};

#[derive(Debug, Clone, Default, lumen_macros::StructuralHash)]
pub struct ShaderUniforms(pub BTreeMap<String, ShaderUniformValue>);

pub(crate) static SHADER_UNIFORMS: ParamTypeDef = ParamTypeDef {
    name: "shader_uniforms",
    #[cfg(feature = "metadata")]
    schema: || serde_json::json!({ "$ref": "#/$defs/shaderUniforms" }),
};

#[derive(Debug, Clone, lumen_macros::StructuralHash)]
pub enum ShaderUniformValue {
    Number(f64),
    /// One expression for the whole field; a `vec2` or `vec3` result fills two or three components.
    Expr(Expression),
    /// An array of numbers and numeric expressions: a vector's components, or the elements of an
    /// array field.
    Vector(Vec<Deferred<f64>>),
    /// An array holding anything else: the elements of an array field.
    List(Vec<ShaderUniformValue>),
    Color {
        rgb: [u8; 3],
        alpha: Option<u8>,
    },
}

impl ShaderUniforms {
    /// Parses a JSON object, naming the offending `path.field` in errors.
    pub fn from_json_value(value: &Value, path: &str) -> Result<Self, String> {
        let object = value
            .as_object()
            .ok_or_else(|| format!("`{path}` expected an object of uniform values, got {value}"))?;
        let mut uniforms = BTreeMap::new();
        for (name, value) in object {
            let parsed = ShaderUniformValue::from_json_value(value)
                .map_err(|error| format!("`{path}.{name}`: {error}"))?;
            uniforms.insert(name.clone(), parsed);
        }
        Ok(Self(uniforms))
    }

    pub fn to_json_value(&self) -> Value {
        let mut map = serde_json::Map::new();
        for (name, value) in &self.0 {
            map.insert(name.clone(), value.to_json_value());
        }
        Value::Object(map)
    }

    /// The JSON of these uniforms with each expression replaced by its value at `ctx`: a number,
    /// an array of numbers or a `#rrggbb(aa)` colour. A failure is located at `field.name` of node
    /// `node_id`, as rendering locates it.
    pub(crate) fn evaluate_json(
        &self,
        node_id: NodeId,
        field: &str,
        ctx: &ExpressionContext<'_>,
    ) -> crate::Result<Value> {
        let mut map = serde_json::Map::new();
        for (name, value) in &self.0 {
            let path = format!("{field}.{name}");
            map.insert(name.clone(), value.evaluate_json(node_id, &path, ctx)?);
        }
        Ok(Value::Object(map))
    }
}

fn evaluate_expression(
    expr: &Expression,
    node_id: NodeId,
    path: &str,
    ctx: &ExpressionContext<'_>,
) -> crate::Result<Value> {
    let value = expr
        .evaluate(ctx)
        .map_err(|error| error.located(node_id, path))?;
    match value {
        ExpressionValue::Number(number) => Ok(Value::from(number)),
        ExpressionValue::Vec2((x, y)) => Ok(Value::from(vec![x, y])),
        ExpressionValue::Vec3(vector) => Ok(Value::from(vector.to_vec())),
        ExpressionValue::Color(rgba) => {
            let [r, g, b, a] = rgba.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8);
            Ok(ShaderUniformValue::Color {
                rgb: [r, g, b],
                alpha: (a != u8::MAX).then_some(a),
            }
            .to_json_value())
        }
        other => Err(LumenError::evaluate(format!(
            "expression returned a {}, expected a number",
            other.type_name()
        ))
        .located(node_id, path)),
    }
}

impl ShaderUniformValue {
    fn evaluate_json(
        &self,
        node_id: NodeId,
        path: &str,
        ctx: &ExpressionContext<'_>,
    ) -> crate::Result<Value> {
        match self {
            Self::Expr(expr) => evaluate_expression(expr, node_id, path, ctx),
            Self::Vector(components) => components
                .iter()
                .map(|component| match component {
                    Deferred::Value(number) => Ok(Value::from(*number)),
                    Deferred::Expr(expr) => evaluate_expression(expr, node_id, path, ctx),
                })
                .collect::<crate::Result<Vec<_>>>()
                .map(Value::Array),
            Self::List(items) => items
                .iter()
                .enumerate()
                .map(|(index, item)| item.evaluate_json(node_id, &format!("{path}[{index}]"), ctx))
                .collect::<crate::Result<Vec<_>>>()
                .map(Value::Array),
            Self::Number(_) | Self::Color { .. } => Ok(self.to_json_value()),
        }
    }

    pub fn from_json_value(value: &Value) -> Result<Self, String> {
        const EXPECTED: &str =
            "expected a number, an array, an `=expression` or a `#rrggbb` colour";
        if let Some(number) = value.as_f64() {
            return Ok(Self::Number(number));
        }
        if let Some(text) = value.as_str() {
            if let Some(StringParam::Expression(source)) = classify_string(text) {
                return Expression::parse(source)
                    .map(Self::Expr)
                    .map_err(|error| error.to_string());
            }
            if let Some(hex) = text.strip_prefix('#') {
                let [r, g, b, a] = parse_hex_color(hex)
                    .ok_or_else(|| format!("`{text}` is not a `#rrggbb` or `#rrggbbaa` colour"))?;
                return Ok(Self::Color {
                    rgb: [r, g, b],
                    alpha: (hex.len() == 8).then_some(a),
                });
            }
            return Err(format!("{EXPECTED}, got `{text}`"));
        }
        let Some(items) = value.as_array() else {
            return Err(format!("{EXPECTED}, got {value}"));
        };
        let components = items.iter().all(|item| {
            item.is_number()
                || matches!(
                    item.as_str().and_then(classify_string),
                    Some(StringParam::Expression(_))
                )
        });
        if !components {
            return items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    Self::from_json_value(item).map_err(|error| format!("item {index}: {error}"))
                })
                .collect::<Result<_, _>>()
                .map(Self::List);
        }
        items
            .iter()
            .map(|item| match item.as_str().and_then(classify_string) {
                Some(StringParam::Expression(source)) => Expression::parse(source)
                    .map(|expression| Deferred::Expr(Box::new(expression)))
                    .map_err(|error| error.to_string()),
                _ => Ok(Deferred::Value(item.as_f64().unwrap_or_default())),
            })
            .collect::<Result<_, _>>()
            .map(Self::Vector)
    }

    pub fn to_json_value(&self) -> Value {
        let expression = |expression: &Expression| Value::from(format!("={}", expression.source));
        match self {
            Self::Number(number) => Value::from(*number),
            Self::Expr(expr) => expression(expr),
            Self::Vector(components) => components
                .iter()
                .map(|component| match component {
                    Deferred::Value(number) => Value::from(*number),
                    Deferred::Expr(expr) => expression(expr),
                })
                .collect(),
            Self::List(items) => items.iter().map(Self::to_json_value).collect(),
            Self::Color { rgb, alpha } => {
                let mut hex = String::from("#");
                for byte in rgb.iter().chain(alpha) {
                    hex.push_str(&format!("{byte:02x}"));
                }
                Value::from(hex)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_each_value_form_and_round_trips() {
        let value = json!({
            "amount": 0.5,
            "center": [960.5, "=frame * 2"],
            "offset": "=vec2(1, 2)",
            "tint": "#ff8000",
            "glow": "#ff800080",
            "boxes": [[0.5, 0.25, 0.75, 0.5], "#00ff00", ["=frame", 0.5, 0.5, 0.25]],
        });
        let uniforms = ShaderUniforms::from_json_value(&value, "uniforms").unwrap();
        assert!(matches!(
            uniforms.0["amount"],
            ShaderUniformValue::Number(0.5)
        ));
        assert!(matches!(&uniforms.0["center"], ShaderUniformValue::Vector(v) if v.len() == 2));
        assert!(matches!(uniforms.0["offset"], ShaderUniformValue::Expr(_)));
        assert!(matches!(
            uniforms.0["tint"],
            ShaderUniformValue::Color {
                rgb: [255, 128, 0],
                alpha: None
            }
        ));
        assert!(matches!(
            uniforms.0["glow"],
            ShaderUniformValue::Color {
                alpha: Some(128),
                ..
            }
        ));
        assert!(matches!(&uniforms.0["boxes"], ShaderUniformValue::List(v) if v.len() == 3));
        assert_eq!(uniforms.to_json_value(), value);
    }

    #[test]
    fn rejects_malformed_values_by_name() {
        for (value, expected) in [
            (json!([]), "`uniforms` expected an object"),
            (json!({ "a": true }), "`uniforms.a`: expected a number"),
            (json!({ "a": "red" }), "`uniforms.a`: expected a number"),
            (json!({ "a": "==x" }), "`uniforms.a`: expected a number"),
            (
                json!({ "a": [1, "x"] }),
                "`uniforms.a`: item 1: expected a number",
            ),
            (
                json!({ "a": [[1, 2], [true]] }),
                "`uniforms.a`: item 1: item 0",
            ),
            (
                json!({ "a": "#ff00" }),
                "`uniforms.a`: `#ff00` is not a `#rrggbb`",
            ),
            (json!({ "a": "=1 +" }), "`uniforms.a`: "),
        ] {
            let error = ShaderUniforms::from_json_value(&value, "uniforms").unwrap_err();
            assert!(error.contains(expected), "{value}: {error}");
        }
    }
}
