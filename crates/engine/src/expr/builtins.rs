use std::sync::Arc;

use crate::{
    error::LumenError,
    expr::{
        ExpressionContext,
        ast::{BuiltinFn, Easing, ExprNode, Expression, ExpressionValue, Key},
        easing::{SPRING_DAMPING, SPRING_STIFFNESS, spring},
        format::{MAX_DECIMALS, MAX_WIDTH, fixed, pad},
        noise::{noise, random},
        path::{MorphError, morph, sample_path},
        spec::{BuiltinArg, BuiltinSpec, NamedEasing, ValueKind, easing_builtins},
    },
    media::AssetKind,
    node::{
        DelegateEvalContext, DelegateEvaluable, NodeId, NodeKind, ParamValue,
        source::{
            text::{TextFontStyle, TextLayoutParams},
            text_content::TextContent,
        },
    },
    scope::snap_frame,
};

pub fn evaluate_builtin(
    builtin: BuiltinFn,
    args: &[ExpressionValue],
    ctx: &ExpressionContext<'_>,
) -> crate::Result<ExpressionValue> {
    let spec = builtin.spec();
    let error = |details: String| LumenError::evaluate(details);
    let number = |index: usize| {
        args[index]
            .as_f64()
            .ok_or_else(|| error(format!("{} expects numeric arguments", spec.name)))
    };
    let checked = |index: usize, value: f64| match range_error(builtin, index, value) {
        Some(details) => Err(error(format!("`{}`: {details}", spec.name))),
        None => Ok(value),
    };
    let mismatch = |name: &str| {
        error(format!(
            "`{name}` expects `from` and `to` of the same type: numbers, vec2 or vec3 values, colours or path data, got {} and {}",
            args[0].type_name(),
            args[1].type_name()
        ))
    };
    let named = |details: String| error(format!("`{}`: {details}", spec.name));
    let second_is_key = matches!(args.get(1), Some(ExpressionValue::Key(_)));
    for (index, arg) in args.iter().enumerate() {
        if let Some(details) = kind_error(spec, index, arg.kind(), second_is_key) {
            return Err(named(details));
        }
    }
    let unary = |f: fn(f64) -> f64| Ok(ExpressionValue::Number(f(number(0)?)));
    let optional = |index: usize, default: f64| {
        if index < args.len() {
            number(index)
        } else {
            Ok(default)
        }
    };

    match builtin {
        BuiltinFn::Min | BuiltinFn::Max => {
            let mut value = number(0)?;
            for index in 1..args.len() {
                value = if builtin == BuiltinFn::Min {
                    value.min(number(index)?)
                } else {
                    value.max(number(index)?)
                };
            }
            Ok(ExpressionValue::Number(value))
        }
        BuiltinFn::Abs
        | BuiltinFn::Floor
        | BuiltinFn::Ceil
        | BuiltinFn::Round
        | BuiltinFn::Sin
        | BuiltinFn::Cos
        | BuiltinFn::Fract
        | BuiltinFn::Sign => unary(number_function(builtin).expect("it takes a number")),
        BuiltinFn::Atan2 => Ok(ExpressionValue::Number(number(0)?.atan2(number(1)?))),
        BuiltinFn::Hypot => Ok(ExpressionValue::Number(number(0)?.hypot(number(1)?))),
        BuiltinFn::Remap => {
            let (value, from_min, from_max) = (number(0)?, number(1)?, number(2)?);
            let (to_min, to_max) = (number(3)?, number(4)?);
            if from_min == from_max {
                return Err(error("remap requires from_min != from_max".to_string()));
            }
            let t = (value - from_min) / (from_max - from_min);
            Ok(ExpressionValue::Number(to_min + (to_max - to_min) * t))
        }
        BuiltinFn::Clamp => {
            let (value, min, max) = (number(0)?, number(1)?, number(2)?);
            Ok(ExpressionValue::Number(value.max(min).min(max)))
        }
        BuiltinFn::Lerp => interpolate(&args[0], &args[1], number(2)?)
            .map_err(|error| named(error.describe(FROM_TO)))?
            .ok_or_else(|| mismatch(spec.name)),
        BuiltinFn::Pow => Ok(ExpressionValue::Number(number(0)?.powf(number(1)?))),
        BuiltinFn::Mod => {
            let (lhs, rhs) = (number(0)?, number(1)?);
            if rhs == 0.0 {
                return Err(error("mod divisor must be non-zero".to_string()));
            }
            Ok(ExpressionValue::Number(lhs % rhs))
        }
        BuiltinFn::Smoothstep => {
            let (edge0, edge1, x) = (number(0)?, number(1)?, number(2)?);
            if (edge1 - edge0).abs() <= f64::EPSILON {
                return Ok(ExpressionValue::Number(0.0));
            }
            let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
            Ok(ExpressionValue::Number(t * t * (3.0 - 2.0 * t)))
        }
        BuiltinFn::Step => {
            let (start, end, t) = (number(0)?, number(1)?, number(2)?);
            Ok(ExpressionValue::Number(if t >= 1.0 { end } else { start }))
        }
        BuiltinFn::TextHeight | BuiltinFn::TextWidth => {
            let defaults = TextLayoutParams::default();
            let font_style = match args.get(5) {
                Some(style) => font_style(style).ok_or_else(|| named(FONT_STYLES.to_string()))?,
                None => defaults.font_style,
            };
            let layout = TextLayoutParams {
                content: TextContent::plain(args[0].as_string()),
                font_size: optional(1, defaults.font_size)?,
                max_width: optional(2, defaults.max_width)?,
                font_family: args
                    .get(3)
                    .map_or_else(|| defaults.font_family.clone(), ExpressionValue::as_string),
                font_weight: optional(4, defaults.font_weight as f64)? as i64,
                font_style,
                letter_spacing: optional(6, defaults.letter_spacing)?,
                line_height: optional(7, defaults.line_height)?,
                ..defaults
            };
            let measurement = measure_text_value(ctx, layout.request(&[]))?;
            Ok(measured(builtin, measurement))
        }
        BuiltinFn::Uppercase => Ok(ExpressionValue::String(
            args[0].as_string().to_uppercase().into(),
        )),
        BuiltinFn::Lowercase => Ok(ExpressionValue::String(
            args[0].as_string().to_lowercase().into(),
        )),
        BuiltinFn::Format => {
            let value = checked(0, number(0)?)?;
            let decimals = checked(1, optional(1, 0.0)?)? as usize;
            let width = checked(2, optional(2, 0.0)?)? as usize;
            let fill = match args.get(3) {
                None => ' ',
                Some(ExpressionValue::String(fill)) if fill.chars().count() == 1 => {
                    fill.chars().next().expect("one character")
                }
                Some(other) => {
                    return Err(named(format!(
                        "`fill` must be a string of exactly one character, got {} `{}`",
                        other.type_name(),
                        other.as_string()
                    )));
                }
            };
            Ok(ExpressionValue::String(
                pad(fixed(value, decimals), width, fill).into(),
            ))
        }
        BuiltinFn::Concat => {
            let mut text = String::new();
            for part in args {
                let part = part.as_string();
                if text.len() + part.len() > MAX_CONCAT_BYTES {
                    return Err(named(format!(
                        "the result is longer than {MAX_CONCAT_BYTES} bytes"
                    )));
                }
                text.push_str(&part);
            }
            Ok(ExpressionValue::String(text.into()))
        }
        BuiltinFn::Vec2 => Ok(ExpressionValue::Vec2((number(0)?, number(1)?))),
        BuiltinFn::Vec3 => Ok(ExpressionValue::Vec3([number(0)?, number(1)?, number(2)?])),
        BuiltinFn::Rgb | BuiltinFn::Rgba => {
            let mut color = [1.0; 4];
            for (index, component) in color.iter_mut().take(args.len()).enumerate() {
                *component = checked(index, number(index)?)? / 255.0;
            }
            Ok(ExpressionValue::Color(color))
        }
        BuiltinFn::Progress => Ok(ExpressionValue::Number(progress(
            ctx,
            number(0)?,
            number(1)?,
        ))),
        BuiltinFn::Tween => {
            let ease = args
                .get(4)
                .map(pointwise_easing)
                .transpose()
                .map_err(named)?;
            let start = number(2)?;
            let t = ease
                .unwrap_or(Easing::LINEAR)
                .apply(progress(ctx, start, start + number(3)?));
            interpolate(&args[0], &args[1], t)
                .map_err(|error| named(error.describe(FROM_TO)))?
                .ok_or_else(|| mismatch(spec.name))
        }
        easing_builtins!() => {
            let easing = NamedEasing::for_builtin(builtin).expect("easing builtin");
            Ok(ExpressionValue::Number(easing.apply(number(0)?)))
        }
        BuiltinFn::Ease => {
            let easing = pointwise_easing(&args[0]).map_err(named)?;
            Ok(ExpressionValue::Number(easing.apply(number(1)?)))
        }
        BuiltinFn::CubicBezier => {
            let handle = |index: usize| {
                let (x, y) = args[index].as_vec2().ok_or_else(|| {
                    named(format!(
                        "`{}` must be a vec2, got {}",
                        spec.args[index].name,
                        args[index].type_name()
                    ))
                })?;
                match handle_x_error(x) {
                    Some(details) => Err(named(details.to_string())),
                    None => Ok([x, y]),
                }
            };
            let ([x1, y1], [x2, y2]) = (handle(0)?, handle(1)?);
            Ok(ExpressionValue::Easing(Easing::CubicBezier([
                x1, y1, x2, y2,
            ])))
        }
        BuiltinFn::Key => {
            let at = number(0)?;
            if !at.is_finite() {
                return Err(named(format!("`at` must be finite, got {at}")));
            }
            // Booleans become numbers so a track has one kind before, between and after its keys.
            let value = match args[1].as_f64() {
                Some(number) => ExpressionValue::Number(number),
                None => args[1].clone(),
            };
            if !is_key_value(value.kind()) {
                return Err(named(key_value_error(value.kind())));
            }
            let ease = args.get(2).map(easing).transpose().map_err(named)?;
            Ok(ExpressionValue::Key(Arc::new(Key { at, value, ease })))
        }
        BuiltinFn::Keyframes => keyframes(number(0)?, &args[1..]).map_err(named),
        BuiltinFn::Prop => {
            let name = args[0].as_string();
            let props = ctx.props.ok_or_else(|| {
                error(format!(
                    "`prop('{name}')` is only available inside a composition template"
                ))
            })?;
            props.get(&name).cloned().ok_or_else(|| {
                let declared = props
                    .keys()
                    .map(|name| format!("`{name}`"))
                    .collect::<Vec<_>>();
                error(format!(
                    "unknown prop `{name}`; the template declares {}",
                    if declared.is_empty() {
                        "no props".to_string()
                    } else {
                        declared.join(", ")
                    }
                ))
            })
        }
        BuiltinFn::InstanceData => {
            let name = args[0].as_string();
            Err(error(format!(
                "`instance_data('{name}')` reads `data.{name}`, which only an `instance_2d` that lists `{name}` in its `data` holds, in its per-copy params"
            )))
        }
        BuiltinFn::MediaDuration
        | BuiltinFn::MediaWidth
        | BuiltinFn::MediaHeight
        | BuiltinFn::MediaFps
        | BuiltinFn::MediaFrames => {
            // A name written as a literal is resolved before loading; one a template prop gives
            // is read here, from the media bound to it.
            let name = args[0].as_string();
            let media = ctx.media.ok_or_else(|| {
                named(format!(
                    "reads the media `{name}`, whose metadata is known once media is bound"
                ))
            })?;
            let kind = (ctx.assets)
                .and_then(|assets| assets.get(&*name).copied())
                .ok_or_else(|| {
                    named(format!(
                        "reads the media `{name}`, which isn't a declared asset"
                    ))
                })?;
            let metadata = crate::json::probe_media_timing(media, &name, kind)?;
            crate::json::timing::metadata_value(builtin, &name, &metadata)
                .map(ExpressionValue::Number)
                .map_err(|why| named(format!("reads the media `{name}`, but {why}")))
        }
        BuiltinFn::Noise => Ok(ExpressionValue::Number(noise(
            checked(0, number(0)?)?,
            checked(1, number(1)?)?,
        ))),
        BuiltinFn::Random => {
            let (seed, x) = if args.len() == 1 {
                (0.0, checked(0, number(0)?)?)
            } else {
                (checked(0, number(0)?)?, checked(1, number(1)?)?)
            };
            Ok(ExpressionValue::Number(random(seed, x)))
        }
        BuiltinFn::Spring => {
            let stiffness = checked(1, optional(1, SPRING_STIFFNESS)?)?;
            let damping = checked(2, optional(2, SPRING_DAMPING)?)?;
            Ok(ExpressionValue::Number(spring(
                number(0)?,
                stiffness,
                damping,
            )))
        }
        BuiltinFn::PathPoint | BuiltinFn::PathAngle => {
            let ExpressionValue::String(data) = &args[0] else {
                return Err(named(format!(
                    "`path_data` must be a string, got {}",
                    args[0].type_name()
                )));
            };
            let sample = sample_path(data, checked(1, number(1)?)?)
                .map_err(|details| named(format!("`path_data` {details}")))?;
            Ok(if builtin == BuiltinFn::PathPoint {
                ExpressionValue::Vec2(sample.point)
            } else {
                ExpressionValue::Number(sample.angle)
            })
        }
    }
}

/// Why a `media_*` read can't be where it is.
pub(crate) fn media_read_outside_timing(builtin: BuiltinFn) -> String {
    format!(
        "`{}` is only read in timing expressions, which `resolve_timing` resolves before the \
         composition loads: the root `timeline.duration_frames`, the `duration_ms` of the root's \
         audio clips and node params; a template param may also read the media a prop names",
        builtin.name()
    )
}

/// The argument `index` of a call to `spec` binds to. The second argument of `keyframes` is its
/// first key when `second_is_key`, and its default easing otherwise.
pub(crate) fn param(spec: &BuiltinSpec, index: usize, second_is_key: bool) -> Option<&BuiltinArg> {
    let index = if spec.builtin == BuiltinFn::Keyframes && second_is_key && index == 1 {
        2
    } else {
        index
    };
    let repeats = spec.max_args.is_none();
    spec.args
        .get(index)
        .or_else(|| spec.args.last().filter(|_| repeats))
}

/// Why a `given` value can't be argument `index` of a call to `spec`, if it can't. Easings and
/// keys go to the params that take them and nowhere else, and text params take strings and
/// numbers only.
pub(crate) fn kind_error(
    spec: &BuiltinSpec,
    index: usize,
    given: ValueKind,
    second_is_key: bool,
) -> Option<String> {
    let param = param(spec, index, second_is_key)?;
    let name = param.name;
    match (param.kind, given) {
        (ValueKind::Easing, ValueKind::Easing | ValueKind::String)
        | (ValueKind::Key, ValueKind::Key) => None,
        (ValueKind::Easing, _) => Some(format!(
            "`{name}` must be an easing such as 'out_expo' or cubic_bezier(out, in), got {}",
            given.name()
        )),
        (ValueKind::Key, _) => Some(format!(
            "`{name}` must be a key made with key(at, value), got {}",
            given.name()
        )),
        (ValueKind::Text, ValueKind::Vec2 | ValueKind::Vec3 | ValueKind::Color) => Some(format!(
            "`{name}` must be a string or number, got {}",
            given.name()
        )),
        (_, ValueKind::Easing) => Some(format!("`{name}` does not take an easing")),
        (_, ValueKind::Key) => Some(format!("`{name}` does not take a key")),
        _ => None,
    }
}

pub(crate) fn unknown_easing(name: &str) -> String {
    let names = NamedEasing::ALL.map(NamedEasing::name).join(", ");
    format!("unknown easing `{name}`; expected one of {names}, or cubic_bezier(out, in)")
}

/// An easing argument, which is an easing or an easing's name.
fn easing(value: &ExpressionValue) -> Result<Easing, String> {
    match value {
        ExpressionValue::Easing(easing) => Ok(*easing),
        ExpressionValue::String(name) => NamedEasing::from_name(name)
            .map(Easing::Named)
            .ok_or_else(|| unknown_easing(name)),
        other => Err(format!("expected an easing, got {}", other.type_name())),
    }
}

/// The easing of a call that applies it to one progress value, which `'smooth'` can't be.
fn pointwise_easing(value: &ExpressionValue) -> Result<Easing, String> {
    let easing = easing(value)?;
    if easing == Easing::Named(NamedEasing::Smooth) {
        return Err(SMOOTH_NEEDS_KEYS.to_string());
    }
    Ok(easing)
}

/// Why `'smooth'` is an error outside `key` and `keyframes`.
pub(crate) const SMOOTH_NEEDS_KEYS: &str = "the 'smooth' easing only applies between keyframes, since it needs the neighbouring keys; \
     for an eased `t` use `smoothstep` or another easing";

/// Why `x` can't be the x component of a `cubic_bezier` handle, if it can't.
pub(crate) fn handle_x_error(x: f64) -> Option<&'static str> {
    (!(0.0..=1.0).contains(&x)).then_some("the x components of `out` and `in` must be in 0..=1")
}

pub(crate) fn is_key_value(kind: ValueKind) -> bool {
    matches!(
        kind,
        ValueKind::Number
            | ValueKind::Vec2
            | ValueKind::Vec3
            | ValueKind::Color
            | ValueKind::String
    )
}

pub(crate) fn key_value_error(kind: ValueKind) -> String {
    format!(
        "`value` must be a number, vec2, vec3, colour, path data or text, got {}",
        kind.name()
    )
}

/// Why a key at `at` can't follow one at `previous`, if it can't.
/// `unit` is the suffix the times were written with, such as `s` for time literals.
pub(crate) fn key_order_error(previous: f64, at: f64, unit: &str) -> Option<String> {
    (previous > at).then(|| {
        format!(
            "keys must be in order of `at`, but a key at {at}{unit} follows one at {previous}{unit}"
        )
    })
}

/// Why an expression whose result is `kind` can't be a param value, if it can't.
pub(crate) fn unusable_result(kind: ValueKind) -> Option<String> {
    match kind {
        ValueKind::Easing => Some(
            "the expression is an easing, which no param takes; pass it to `ease`, `tween`, \
             `key` or `keyframes`"
                .to_string(),
        ),
        ValueKind::Key => Some(
            "the expression is a key, which no param takes; pass it to `keyframes`".to_string(),
        ),
        _ => None,
    }
}

pub(crate) fn mixed_keys_error(first: ValueKind, other: ValueKind) -> String {
    format!(
        "every key must hold the same kind of value, got {} and {}",
        first.name(),
        other.name()
    )
}

/// The value at `t` of a track of keys, which may be preceded by the default easing.
fn keyframes(t: f64, args: &[ExpressionValue]) -> Result<ExpressionValue, String> {
    let (default, keys) = track(args)?;
    let Some(index) = last_key_at(t, &keys) else {
        return Ok(keys[0].value.clone());
    };
    let key = keys[index];
    let Some(next) = keys.get(index + 1) else {
        return Ok(key.value.clone());
    };
    let ease = key.ease.unwrap_or(default);
    // A hold doesn't interpolate, so it can switch between strings of any kind.
    if ease == Easing::Named(NamedEasing::Hold) {
        return Ok(key.value.clone());
    }
    if ease == Easing::Named(NamedEasing::Smooth) {
        return smooth(t, &keys, index, default);
    }
    let eased = ease.apply((t - key.at) / (next.at - key.at));
    interpolate(&key.value, &next.value, eased)
        .map_err(|error| key_morph_error(&error, [&key_name(key.at), &key_name(next.at)]))?
        .ok_or_else(|| mixed_keys_error(key.value.kind(), next.value.kind()))
}

/// The value at `t`, in the segment after `keys[index]`, of the cubic Hermite spline through the
/// keys whose segments ease with `'smooth'`.
///
/// A key's slope is the difference of the keys either side over their times, or the slope of the
/// segment when the other side is an end, a jump or a segment with another easing. Each
/// component's slopes are limited so the curve stays between the two keys' values.
fn smooth(t: f64, keys: &[&Key], index: usize, default: Easing) -> Result<ExpressionValue, String> {
    let (key, next) = (keys[index], keys[index + 1]);
    let (Some((from, count)), Some((to, _))) = (components(&key.value), components(&next.value))
    else {
        return Err(format!(
            "{}: smooth applies to numbers, vectors and colours",
            key_name(key.at)
        ));
    };
    if t == key.at {
        return Ok(key.value.clone());
    }
    let smooth_from = |at: usize| {
        keys[at].ease.unwrap_or(default) == Easing::Named(NamedEasing::Smooth)
            && keys[at].at < keys[at + 1].at
    };
    // Each neighbour as the components and time of the key beyond this segment's end.
    let before = (index > 0 && smooth_from(index - 1))
        .then(|| components(&keys[index - 1].value).map(|(value, _)| (value, keys[index - 1].at)))
        .flatten();
    let after = (index + 2 < keys.len() && smooth_from(index + 1))
        .then(|| components(&keys[index + 2].value).map(|(value, _)| (value, keys[index + 2].at)))
        .flatten();
    let span = next.at - key.at;
    let s = (t - key.at) / span;
    let (s2, s3) = (s * s, s * s * s);
    let mut value = [0.0; 4];
    for (c, out) in value.iter_mut().enumerate().take(count) {
        let secant = (to[c] - from[c]) / span;
        let start = before.map_or(secant, |(v, at)| {
            let earlier = (from[c] - v[c]) / (key.at - at);
            key_slope(earlier, secant, (to[c] - v[c]) / (next.at - at))
        });
        let end = after.map_or(secant, |(v, at)| {
            let later = (v[c] - to[c]) / (at - next.at);
            key_slope(secant, later, (v[c] - from[c]) / (at - key.at))
        });
        *out = (2.0 * s3 - 3.0 * s2 + 1.0) * from[c]
            + (s3 - 2.0 * s2 + s) * span * start
            + (-2.0 * s3 + 3.0 * s2) * to[c]
            + (s3 - s2) * span * end;
    }
    Ok(match key.value {
        ExpressionValue::Vec2(_) => ExpressionValue::Vec2((value[0], value[1])),
        ExpressionValue::Vec3(_) => ExpressionValue::Vec3([value[0], value[1], value[2]]),
        ExpressionValue::Color(_) => {
            // Alpha and premultiplied colour are limited separately, so clamp to a valid colour.
            let a = value[3].clamp(0.0, 1.0);
            let [r, g, b] = [value[0], value[1], value[2]].map(|channel| channel.clamp(0.0, a));
            ExpressionValue::Color(if a.abs() > f64::EPSILON {
                [r / a, g / a, b / a, a]
            } else {
                [0.0; 4]
            })
        }
        _ => ExpressionValue::Number(value[0]),
    })
}

/// A key's value as the components `smooth` interpolates, and how many there are. Colours are
/// premultiplied, as `interpolate` mixes them. `None` for values that don't interpolate smoothly.
fn components(value: &ExpressionValue) -> Option<([f64; 4], usize)> {
    match value {
        ExpressionValue::Vec2((x, y)) => Some(([*x, *y, 0.0, 0.0], 2)),
        ExpressionValue::Vec3([x, y, z]) => Some(([*x, *y, *z, 0.0], 3)),
        ExpressionValue::Color([r, g, b, a]) => Some(([r * a, g * a, b * a, *a], 4)),
        other => other.as_f64().map(|number| ([number, 0.0, 0.0, 0.0], 1)),
    }
}

/// The slope at a key between segments of slopes `before` and `after`, where `central` is the
/// difference of its neighbours over their times. A key that is a turning point or a flat
/// stretch has none, and no slope is more than three times either segment's, as Fritsch and
/// Carlson limit them, so the curve stays between the values of the keys of each segment.
fn key_slope(before: f64, after: f64, central: f64) -> f64 {
    if before * after <= 0.0 {
        return 0.0;
    }
    let limit = 3.0 * before.abs().min(after.abs());
    central.clamp(-limit, limit)
}

/// What the builtins that take one number and give one give for it.
pub(super) fn number_function(builtin: BuiltinFn) -> Option<fn(f64) -> f64> {
    Some(match builtin {
        BuiltinFn::Abs => f64::abs,
        BuiltinFn::Floor => f64::floor,
        BuiltinFn::Ceil => f64::ceil,
        BuiltinFn::Round => f64::round,
        BuiltinFn::Sin => f64::sin,
        BuiltinFn::Cos => f64::cos,
        BuiltinFn::Fract => f64::fract,
        BuiltinFn::Sign => |value| {
            if value == 0.0 || value.is_nan() {
                value
            } else {
                value.signum()
            }
        },
        _ => return None,
    })
}

/// The default easing and the keys of `keyframes`' arguments after `t`, checked to be at least
/// one, of one kind and in order.
pub(super) fn track(args: &[ExpressionValue]) -> Result<(Easing, Vec<&Key>), String> {
    let (default, keys) = match args.split_first() {
        Some((ease, keys)) if !matches!(ease, ExpressionValue::Key(_)) => (easing(ease)?, keys),
        _ => (Easing::LINEAR, args),
    };
    let keys = keys
        .iter()
        .map(|key| match key {
            ExpressionValue::Key(key) => Ok(&**key),
            other => Err(format!("expected a key, got {}", other.type_name())),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let Some(first) = keys.first() else {
        return Err("expects at least one key".to_string());
    };
    for (index, key) in keys.iter().enumerate().skip(1) {
        let previous = keys[index - 1];
        if key.value.kind() != first.value.kind() {
            return Err(mixed_keys_error(first.value.kind(), key.value.kind()));
        }
        if let Some(details) = key_order_error(previous.at, key.at, "") {
            return Err(details);
        }
    }
    Ok((default, keys))
}

/// The last of `keys`, in order of `at`, at or before `t`, so of keys at the same `at` the later
/// one, or `None` before the first or when `t` is NaN.
pub(super) fn last_key_at(t: f64, keys: &[&Key]) -> Option<usize> {
    if t.is_nan() || t < keys[0].at {
        return None;
    }
    Some(keys.partition_point(|key| key.at <= t) - 1)
}

/// Why the strings of two neighbouring keys don't interpolate. A string that isn't path data keys
/// only where it holds.
pub(crate) fn key_morph_error(error: &MorphError, names: [&str; 2]) -> String {
    let details = error.describe(names);
    match error {
        MorphError::Malformed { .. } => {
            format!("{details}; text keys need the 'hold' easing, since they can't interpolate")
        }
        _ => details,
    }
}

/// How errors name the key at `at`.
pub(crate) fn key_name(at: impl std::fmt::Display) -> String {
    format!("the key at {at}")
}

/// The longest string `concat` builds, which keeps nested calls from doubling without end.
pub(crate) const MAX_CONCAT_BYTES: usize = 1 << 20;

/// How errors name the sides of `lerp` and `tween`.
pub(crate) const FROM_TO: [&str; 2] = ["`from`", "`to`"];

/// Why `value` is out of range as argument `index` of `builtin`, if it is.
pub(crate) fn range_error(builtin: BuiltinFn, index: usize, value: f64) -> Option<&'static str> {
    match (builtin, index) {
        (BuiltinFn::Spring, 1) if value <= 0.0 || !value.is_finite() => {
            Some("stiffness must be greater than 0")
        }
        (BuiltinFn::Spring, 2) if value < 0.0 || !value.is_finite() => {
            Some("damping must not be negative")
        }
        (BuiltinFn::Noise | BuiltinFn::Random, _) if !value.is_finite() => {
            Some("arguments must be finite numbers")
        }
        (BuiltinFn::Format, 0) if !value.is_finite() => Some("`value` must be finite"),
        (BuiltinFn::Format, 1) if !is_count(value, MAX_DECIMALS) => {
            Some("`decimals` must be a whole number from 0 to 20")
        }
        (BuiltinFn::Format, 2) if !is_count(value, MAX_WIDTH) => {
            Some("`width` must be a whole number from 0 to 64")
        }
        (BuiltinFn::PathPoint | BuiltinFn::PathAngle, 1) if value.is_nan() => {
            Some("`t` must not be NaN")
        }
        (BuiltinFn::Rgb | BuiltinFn::Rgba, _) if !(0.0..=255.0).contains(&value) => {
            Some("colour components must be between 0 and 255")
        }
        _ => None,
    }
}

/// Whether `value` is a whole number in `0..=max`.
fn is_count(value: f64, max: f64) -> bool {
    value.fract() == 0.0 && (0.0..=max).contains(&value)
}

/// Clamped progress through frames `start..end`; a step at `start` when `end <= start`.
fn progress(ctx: &ExpressionContext<'_>, start: f64, end: f64) -> f64 {
    let frame = ctx.frame;
    let (start, end) = (snap_frame(start), snap_frame(end));
    if end <= start {
        return if frame >= start { 1.0 } else { 0.0 };
    }
    progress_ratio(frame, start, end).clamp(0.0, 1.0)
}

/// Progress through frames `start..end` at `frame` before it is clamped, for `end > start`.
pub(super) fn progress_ratio(frame: f64, start: f64, end: f64) -> f64 {
    (frame - start) / (end - start)
}

/// `from` and `to` mixed by `t`, or `None` if they are values of kinds that don't mix.
fn interpolate(
    from: &ExpressionValue,
    to: &ExpressionValue,
    t: f64,
) -> Result<Option<ExpressionValue>, MorphError> {
    let mix = |from: f64, to: f64| from + (to - from) * t;
    Ok(match (from, to) {
        (ExpressionValue::String(from), ExpressionValue::String(to)) => {
            Some(ExpressionValue::String(morph(from, to, t)?.into()))
        }
        (ExpressionValue::Vec2(from), ExpressionValue::Vec2(to)) => Some(ExpressionValue::Vec2((
            mix(from.0, to.0),
            mix(from.1, to.1),
        ))),
        (ExpressionValue::Vec3(from), ExpressionValue::Vec3(to)) => {
            Some(ExpressionValue::Vec3(std::array::from_fn(|index| {
                mix(from[index], to[index])
            })))
        }
        // Premultiplied, like CSS, so a fade to transparent doesn't darken.
        (ExpressionValue::Color(from), ExpressionValue::Color(to)) => {
            let premultiply = |[r, g, b, a]: [f64; 4]| [r * a, g * a, b * a, a];
            let (from, to) = (premultiply(*from), premultiply(*to));
            let [r, g, b, a] = std::array::from_fn(|index| mix(from[index], to[index]));
            Some(ExpressionValue::Color(if a.abs() > f64::EPSILON {
                [r / a, g / a, b / a, a]
            } else {
                [0.0; 4]
            }))
        }
        _ => from
            .as_f64()
            .zip(to.as_f64())
            .map(|(from, to)| ExpressionValue::Number(mix(from, to))),
    })
}

/// `builtin`'s dimension of `measurement`.
fn measured(builtin: BuiltinFn, measurement: lumen_text::TextMeasurement) -> ExpressionValue {
    ExpressionValue::Number(f64::from(if builtin == BuiltinFn::TextHeight {
        measurement.height
    } else {
        measurement.width
    }))
}

pub(crate) const FONT_STYLES: &str = "`font_style` must be 'normal', 'italic' or 'oblique'";

/// The font style a measuring builtin's `font_style` names, as a `text` node's would read it.
pub(crate) fn font_style(value: &ExpressionValue) -> Option<TextFontStyle> {
    TextFontStyle::from_expression(value.clone()).ok()
}

/// `text_width(node(id))` or `text_height(node(id))`.
pub fn measure_node(
    builtin: BuiltinFn,
    node_id: NodeId,
    ctx: &ExpressionContext<'_>,
) -> crate::Result<ExpressionValue> {
    Ok(measured(builtin, measure_text_node(node_id, ctx)?))
}

fn measure_text_node(
    node_id: NodeId,
    ctx: &ExpressionContext<'_>,
) -> crate::Result<lumen_text::TextMeasurement> {
    let ctx = &ctx.without_scopes();
    let graph = ctx.graph.ok_or_else(|| {
        LumenError::evaluate(format!(
            "no graph available to resolve text node `{}`",
            node_id.0
        ))
    })?;
    let node = graph
        .nodes
        .get(&node_id)
        .ok_or_else(|| LumenError::evaluate(format!("text node `{}` not found", node_id.0)))?;
    let layout = match node {
        NodeKind::Text(text) => text
            .params
            .layout
            .eval(&DelegateEvalContext::new(node_id, ctx))?,
        // The transform only places the text, and leaving it out lets it measure its own text.
        NodeKind::Text2d(text) => crate::node::vector::drawing::Text2dParamsDelegate {
            transform: Default::default(),
            ..text.params.clone()
        }
        .eval(&DelegateEvalContext::new(node_id, ctx))?
        .layout(),
        _ => {
            return Err(LumenError::evaluate(format!(
                "node `{}` is not a text or text_2d node",
                node_id.0
            )));
        }
    };
    measure_text_value(ctx, layout.request(&[]))
}

fn measure_text_value(
    ctx: &ExpressionContext<'_>,
    request: lumen_text::TextLayoutRequest,
) -> crate::Result<lumen_text::TextMeasurement> {
    let mut text_system = crate::node::source::text_fonts::text_system(ctx.media)?;
    for span in &request.spans {
        let family = &span.font_family;
        crate::node::source::text_fonts::load_font_family(
            &mut text_system,
            ctx.media,
            family,
            ctx.assets
                .is_some_and(|assets| assets.get(family) == Some(&AssetKind::Font)),
        )?;
    }
    Ok(text_system.measure(&request))
}

/// The families `text_width` and `text_height` calls in `expression` name as literals.
pub(crate) fn measured_families(expression: &Expression) -> Vec<&str> {
    let mut families = Vec::new();
    crate::expr::functions::visit(expression.ast(), &mut |node| {
        if let ExprNode::Builtin(BuiltinFn::TextWidth | BuiltinFn::TextHeight, args) = node
            && let Some(ExprNode::Literal(ExpressionValue::String(family))) = args.get(3)
        {
            families.push(&**family);
        }
    });
    families
}
