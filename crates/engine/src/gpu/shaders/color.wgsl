// The sRGB transfer function and the working space, shared by engine shaders and the `wgsl_shader`
// prelude. JSON colours, images, video and the output are sRGB-encoded. Rasters hold the working
// space: linear light, or sRGB-encoded colour when the composition's `blend_space` is `srgb`.
// Values outside 0..1 follow the curve mirrored about zero, so headroom above 1 survives a round
// trip.

// Whether rasters hold sRGB-encoded colour rather than linear light. Programs are built with the
// composition's value.
override LUMEN_SRGB_WORKING: bool = false;

// Rec. 709 weights of red, green and blue in luminance, or in luma for encoded colour.
const LUMEN_REC709_LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

fn lumen_srgb_to_linear(encoded: vec3<f32>) -> vec3<f32> {
    let c = abs(encoded);
    let linear = select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
    return sign(encoded) * linear;
}

// `color` with every channel finite, for nodes whose arithmetic can overflow a half float or make
// NaN: NaN, tested by its bits since an optimised comparison may not see it, becomes 0, and the
// rest is clamped to the largest half float.
fn lumen_finite(color: vec4<f32>) -> vec4<f32> {
    let magnitude = bitcast<vec4<u32>>(color) & vec4<u32>(0x7fffffffu);
    let clamped = clamp(color, vec4<f32>(-65504.0), vec4<f32>(65504.0));
    return select(clamped, vec4<f32>(0.0), magnitude > vec4<u32>(0x7f800000u));
}

// `1.055 * p - 0.055`, written so that white encodes to exactly 1.
fn lumen_linear_to_srgb(linear: vec3<f32>) -> vec3<f32> {
    let c = abs(linear);
    let p = pow(c, vec3<f32>(1.0 / 2.4));
    let encoded = select(p + 0.055 * (p - 1.0), c * 12.92, c <= vec3<f32>(0.0031308));
    return sign(linear) * encoded;
}

// Straight sRGB-encoded colour as the working space holds it.
fn lumen_srgb_to_working(encoded: vec3<f32>) -> vec3<f32> {
    if (LUMEN_SRGB_WORKING) {
        return encoded;
    }
    return lumen_srgb_to_linear(encoded);
}

// Straight working-space colour, sRGB-encoded.
fn lumen_working_to_srgb(working: vec3<f32>) -> vec3<f32> {
    if (LUMEN_SRGB_WORKING) {
        return working;
    }
    return lumen_linear_to_srgb(working);
}

// Straight linear light as the working space holds it.
fn lumen_linear_to_working(linear: vec3<f32>) -> vec3<f32> {
    if (LUMEN_SRGB_WORKING) {
        return lumen_linear_to_srgb(linear);
    }
    return linear;
}

// Straight working-space colour as linear light.
fn lumen_working_to_linear(working: vec3<f32>) -> vec3<f32> {
    if (LUMEN_SRGB_WORKING) {
        return lumen_srgb_to_linear(working);
    }
    return working;
}

// Premultiplied linear `light` at coverage `alpha` as premultiplied working-space colour.
fn lumen_premultiplied_linear_to_working(light: vec3<f32>, alpha: f32) -> vec3<f32> {
    if (LUMEN_SRGB_WORKING) {
        return lumen_linear_to_srgb(light / max(alpha, 1e-6)) * alpha;
    }
    return light;
}

// Premultiplied working-space colour at coverage `alpha` as premultiplied linear light.
fn lumen_premultiplied_working_to_linear(working: vec3<f32>, alpha: f32) -> vec3<f32> {
    if (LUMEN_SRGB_WORKING) {
        return lumen_srgb_to_linear(working / max(alpha, 1e-6)) * alpha;
    }
    return working;
}

// The straight colour of premultiplied working-space `light` at coverage `alpha`, 0 to 1,
// sRGB-encoded and clamped to 0..1.
fn lumen_straight_srgb(light: vec3<f32>, alpha: f32) -> vec3<f32> {
    return clamp(lumen_working_to_srgb(light / max(alpha, 1e-6)), vec3<f32>(0.0), vec3<f32>(1.0));
}
