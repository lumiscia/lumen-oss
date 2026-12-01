// The canvas pixel `pixel` of a texture whose first texel is at `origin`, or transparent where
// the texture has no texel.
fn sample_or_transparent(tex: texture_2d<f32>, pixel: vec2<i32>, origin: vec2<i32>) -> vec4<f32> {
    let coord = pixel - origin;
    let size = vec2<i32>(textureDimensions(tex));
    if (any(coord < vec2<i32>(0)) || any(coord >= size)) {
        return vec4<f32>(0.0);
    }
    return textureLoad(tex, coord, 0);
}

// The bilinear mix of the four texels around the canvas position `coord`, whose pixel centres are
// at integer + 0.5, of a texture whose first texel is at `origin`, each read as
// `sample_or_transparent` reads it.
fn bilinear_or_transparent(tex: texture_2d<f32>, coord: vec2<f32>, origin: vec2<i32>) -> vec4<f32> {
    let base = floor(coord - vec2<f32>(0.5));
    let frac = coord - vec2<f32>(0.5) - base;
    let p0 = vec2<i32>(base);
    let c00 = sample_or_transparent(tex, p0, origin);
    let c10 = sample_or_transparent(tex, p0 + vec2<i32>(1, 0), origin);
    let c01 = sample_or_transparent(tex, p0 + vec2<i32>(0, 1), origin);
    let c11 = sample_or_transparent(tex, p0 + vec2<i32>(1, 1), origin);
    return mix(mix(c00, c10, frac.x), mix(c01, c11, frac.x), frac.y);
}
