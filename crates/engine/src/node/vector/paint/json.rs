use serde_json::Value;

use crate::{
    expr::ExpressionContext,
    node::{Deferred, DelegateEvalContext, DelegateEvaluable, NodeId, field_path},
};

use super::types::{GradientPaintDelegate, GradientStopDelegate, MAX_GRADIENT_STOPS, Paint};

/// Parses a literal paint: a color, or a gradient none of whose fields is an expression.
pub fn from_json_value(value: &Value, path: &str) -> Result<Paint, String> {
    if !value.is_object() {
        return crate::json::try_parse_color(value)
            .map(Paint::solid)
            .map_err(|error| format!("`{path}` expected paint: {error}"));
    }
    let gradient = gradient_from_json(value, path)?;
    if gradient.has_expressions() {
        return Err(crate::json::expression_unsupported(path));
    }
    let expr = ExpressionContext::default();
    gradient
        .eval(&DelegateEvalContext::new(NodeId::new(0), &expr))
        .map(Paint::Gradient)
        .map_err(|error| format!("`{path}`: {error}"))
}

/// Parses a gradient object, whose stops may be written `[offset, color]`. Stops with literal
/// offsets are sorted by offset here.
pub(super) fn gradient_from_json(
    value: &Value,
    path: &str,
) -> Result<GradientPaintDelegate, String> {
    let stops_path = field_path(path, "stops");
    let mut object = value.clone();
    if let Some(stops) = object.get_mut("stops") {
        *stops = stop_objects(stops, &stops_path)?;
    }
    // `focal: null` means no focal point, as leaving it out does.
    if let Some(fields) = object.as_object_mut()
        && fields.get("focal").is_some_and(Value::is_null)
    {
        fields.remove("focal");
    }
    let mut gradient = GradientPaintDelegate::from_json_value(&object, path)?;
    if gradient.stops.is_empty() {
        return Err(format!("`{stops_path}` must contain at least one stop"));
    }
    let literal = |stop: &GradientStopDelegate| match stop.offset {
        Deferred::Value(offset) => Some(offset),
        Deferred::Expr(_) => None,
    };
    if gradient.stops.iter().all(|stop| literal(stop).is_some()) {
        gradient.stops.sort_by(|a, b| {
            let offset = |stop| literal(stop).unwrap_or_default();
            offset(a).total_cmp(&offset(b))
        });
    }
    Ok(gradient)
}

/// `stops` with each stop as `{ offset, color }`, rejecting a list longer than the paint shader
/// holds.
fn stop_objects(stops: &Value, path: &str) -> Result<Value, String> {
    crate::json::reject_expression(stops, path)?;
    let stops = stops
        .as_array()
        .ok_or_else(|| format!("`{path}` expected an array, got {stops}"))?;
    if stops.len() > MAX_GRADIENT_STOPS {
        return Err(format!(
            "`{path}`: {} stops, but a gradient takes at most {MAX_GRADIENT_STOPS}",
            stops.len()
        ));
    }
    stops
        .iter()
        .enumerate()
        .map(|(index, stop)| match stop {
            Value::Array(pair) => match pair.as_slice() {
                [offset, color] => Ok(serde_json::json!({ "offset": offset, "color": color })),
                _ => Err(format!(
                    "`{path}[{index}]` expected [offset, color], got an array of length {}",
                    pair.len()
                )),
            },
            Value::Object(_) => Ok(stop.clone()),
            _ => Err(format!(
                "`{path}[{index}]` expected [offset, color] or {{ offset, color }}"
            )),
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_array_and_object_stops() {
        let paint = from_json_value(
            &serde_json::json!({
                "type": "linear",
                "stops": [[1.0, [0, 0, 255]], { "offset": 0.0, "color": "#ff0000" }]
            }),
            "paint",
        )
        .unwrap();
        let Paint::Gradient(gradient) = paint else {
            panic!("expected gradient");
        };
        assert_eq!(gradient.stops[0].color, [255, 0, 0, 255]);
        assert_eq!(gradient.stops[1].color, [0, 0, 255, 255]);
    }

    #[test]
    fn a_null_focal_is_no_focal() {
        let paint = from_json_value(
            &serde_json::json!({ "type": "radial", "stops": [[0, "#ffffff"]], "focal": null }),
            "paint",
        )
        .unwrap();
        let Paint::Gradient(gradient) = paint else {
            panic!("expected gradient");
        };
        assert_eq!(gradient.focal, None);
    }

    #[test]
    fn rejects_malformed_stops() {
        for stop in [
            serde_json::json!([0.0, [255, 0, 0], "extra"]),
            serde_json::json!([0.0]),
            serde_json::json!([0.0, [256, 0, 0]]),
            serde_json::json!({ "offset": 0.0, "color": [255, 0, 0], "extra": 1 }),
            serde_json::json!({ "color": [255, 0, 0] }),
            serde_json::json!(0.5),
        ] {
            let error = from_json_value(
                &serde_json::json!({ "type": "linear", "stops": [stop] }),
                "paint",
            )
            .unwrap_err();
            assert!(error.contains("paint.stops[0]"), "{stop}: {error}");
        }
    }

    #[test]
    fn rejects_empty_stop_list() {
        let error = from_json_value(
            &serde_json::json!({ "type": "linear", "stops": [] }),
            "paint",
        )
        .unwrap_err();
        assert!(error.contains("at least one stop"), "{error}");
    }

    #[test]
    fn rejects_more_stops_than_the_shader_holds() {
        let stops = |count: usize| {
            (0..count)
                .map(|index| serde_json::json!([index as f32 / 10.0, [0, 0, 0]]))
                .collect::<Vec<_>>()
        };
        let parse = |count| {
            from_json_value(
                &serde_json::json!({ "type": "linear", "stops": stops(count) }),
                "paint",
            )
        };
        parse(8).unwrap();
        let error = parse(9).unwrap_err();
        assert!(
            error.contains("9 stops") && error.contains("at most 8"),
            "{error}"
        );
    }

    #[test]
    fn rejects_unknown_gradient_fields_and_missing_type_or_stops() {
        let stops = serde_json::json!([[0.0, [0, 0, 0]]]);
        for (paint, expected) in [
            (
                serde_json::json!({ "type": "linear", "stops": stops, "colour": 1 }),
                "colour",
            ),
            (serde_json::json!({ "stops": stops }), "type"),
            (serde_json::json!({ "type": "linear" }), "stops"),
        ] {
            let error = from_json_value(&paint, "paint").unwrap_err();
            assert!(error.contains(expected), "{paint}: {error}");
        }
    }
}
