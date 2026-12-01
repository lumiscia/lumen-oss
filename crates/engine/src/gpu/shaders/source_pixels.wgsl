// Reading the source of a resampling pass, appended to a shader that declares the source texture
// `input_tex` and `params.source_origin`, the source pixel of its first texel.

// A pixel of the source, so that filtering weights colour by coverage.
fn read_pixel(pixel: vec2<i32>) -> vec4<f32> {
    let size = textureDimensions(input_tex);
    let coord = pixel - params.source_origin;
    if (coord.x < 0 || coord.y < 0 || coord.x >= i32(size.x) || coord.y >= i32(size.y)) {
        return vec4<f32>(0.0);
    }
    return textureLoad(input_tex, coord, 0);
}

// Sample coordinates are continuous, with pixel centres at integer + 0.5.
fn sample_nearest(coord: vec2<f32>) -> vec4<f32> {
    return read_pixel(vec2<i32>(floor(coord)));
}

fn sample_linear(coord: vec2<f32>) -> vec4<f32> {
    let base = floor(coord - vec2<f32>(0.5));
    let frac = coord - vec2<f32>(0.5) - base;
    let p0 = vec2<i32>(base);
    let c00 = read_pixel(p0);
    let c10 = read_pixel(p0 + vec2<i32>(1, 0));
    let c01 = read_pixel(p0 + vec2<i32>(0, 1));
    let c11 = read_pixel(p0 + vec2<i32>(1, 1));
    return mix(mix(c00, c10, frac.x), mix(c01, c11, frac.x), frac.y);
}

// A texel of a mip level of the source, which holds the source's pixels only; outside it is clear.
fn read_level_pixel(coord: vec2<i32>, level: u32, size: vec2<i32>) -> vec4<f32> {
    if (any(coord < vec2<i32>(0)) || any(coord >= size)) {
        return vec4<f32>(0.0);
    }
    return textureLoad(input_tex, coord, level);
}
