// Angles, prepended to shaders that need them.

// `atan2(y, x)`, set directly where `x` is 0: Metal's fast-math `atan2` takes a `-0.0` there
// as the opposite side, so straight up or down would come out turned half a turn.
fn full_atan2(y: f32, x: f32) -> f32 {
    if (x == 0.0) {
        return sign(y) * 1.5707963267948966;
    }
    return atan2(y, x);
}
