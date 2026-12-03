//! Fractions behind the decimals that times are converted with, so a conversion multiplies whole
//! numbers and is divided once.

/// How far a decimal worked out by an expression may be from the one it stands for.
const SPEED_TOLERANCE: f64 = 4.0 * f64::EPSILON;

/// How far a rate may be from an NTSC one, as a part of it: 29.97 is a millionth below
/// 30000/1001, and an `f32` rounds by less than a tenth of that.
const NTSC_TOLERANCE: f64 = 1.5e-6;

/// Frames of content at `content_fps` per frame at `fps` when it plays at `speed`, as a numerator
/// and denominator with no common factor.
pub(crate) fn rate(content_fps: f64, fps: f64, speed: f64) -> (f64, f64) {
    let (num, den) = fraction(speed, SPEED_TOLERANCE);
    if content_fps == fps {
        return (num, den);
    }
    let (content_num, content_den) = fps_fraction(content_fps);
    let (fps_num, fps_den) = fps_fraction(fps);
    cancel(num * content_num * fps_den, den * content_den * fps_num)
}

/// The nearest `f32` to the frame rate `fps` stands for, which is 30000/1001 for 29.97.
pub(crate) fn canonical_fps(fps: f32) -> f32 {
    let (num, den) = fps_fraction(f64::from(fps));
    (num / den) as f32
}

/// The exact frame rate `fps` stands for. The nearest `f32` to an NTSC rate like 30000/1001, and
/// the short spelling of one like 29.97, stand for that rate.
fn fps_fraction(fps: f64) -> (f64, f64) {
    if fps.fract() == 0.0 {
        return (fps, 1.0);
    }
    let num = (fps * 1.001).round() * 1000.0;
    let ntsc = num / 1001.0;
    if (fps - ntsc).abs() <= ntsc * NTSC_TOLERANCE {
        (num, 1001.0)
    } else {
        (fps, 1.0)
    }
}

/// The simplest fraction within `tolerance` of `value`, as a part of it, or `value` over 1 when
/// that has a denominator over a million. A `tolerance` of 0 takes only a fraction whose nearest
/// `f64` is `value`.
pub(crate) fn fraction(value: f64, tolerance: f64) -> (f64, f64) {
    const MAX_DEN: f64 = 1_000_000.0;
    let mut whole = value.floor();
    let mut rest = value - whole;
    if rest == 0.0 {
        return (value, 1.0);
    }
    // The continued fraction of `value`.
    let (mut last_num, mut last_den) = (1.0, 0.0);
    let (mut num, mut den) = (whole, 1.0);
    loop {
        let inverse = 1.0 / rest;
        whole = inverse.floor();
        rest = inverse - whole;
        (last_num, num) = (num, whole * num + last_num);
        (last_den, den) = (den, whole * den + last_den);
        // `den` is infinite once `rest` is 0, and NaN for a `value` that isn't finite.
        if den > MAX_DEN || den.is_nan() {
            return (value, 1.0);
        }
        if (num / den - value).abs() <= value.abs() * tolerance {
            return (num, den);
        }
    }
}

/// `num` and `den` without their common factors.
pub(crate) fn cancel(num: f64, den: f64) -> (f64, f64) {
    // `%` is exact on floats.
    let (mut factor, mut rest) = (num.abs(), den.abs());
    while rest > 0.0 {
        (factor, rest) = (rest, factor % rest);
    }
    if factor > 0.0 && factor.is_finite() {
        (num / factor, den / factor)
    } else {
        (num, den)
    }
}
