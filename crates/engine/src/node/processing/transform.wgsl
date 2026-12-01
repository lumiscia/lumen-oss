struct TransformTap {
    scale: vec2<f32>,
    translate: vec2<f32>,
    pivot: vec2<f32>,
    rotate_radians: f32,
    // The mip level that `minify` reads, and the texels of the source an output pixel covers along
    // its axes when the source is minified, else zero.
    lod: f32,
    footprint: vec2<f32>,
    _pad: vec2<u32>,
}

// With taps, the transform moves during the shutter and the output averages the source
// sampled under each. The array length is `MAX_MOTION_TAPS`.
struct TransformParams {
    scale: vec2<f32>,
    translate: vec2<f32>,
    pivot: vec2<f32>,
    rotate_radians: f32,
    sampling: u32,
    tap_count: u32,
    // The mip level that `minify` reads.
    lod: f32,
    // Canvas pixel of the output's first texel, and source pixel of the source's.
    output_origin: vec2<i32>,
    source_origin: vec2<i32>,
    // Texels of the source an output pixel covers along its axes when the source is minified,
    // else zero.
    footprint: vec2<f32>,
    // Texels of the source per source pixel along its axes.
    density: vec2<f32>,
    _pad: vec2<u32>,
    taps: array<TransformTap, 32>,
}

@group(0) @binding(0) var input_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: TransformParams;
@group(0) @binding(2) var output_tex: texture_storage_2d<rgba16float, write>;

// The source texel coordinate shown at output `pixel`.
fn source_coord(
    pixel: vec2<f32>,
    scale_param: vec2<f32>,
    translate: vec2<f32>,
    pivot: vec2<f32>,
    rotate_radians: f32,
) -> vec2<f32> {
    let scale = select(scale_param, vec2<f32>(0.000001), abs(scale_param) <= vec2<f32>(0.000001));
    let centered = pixel - pivot - translate;
    let c = cos(-rotate_radians);
    let s = sin(-rotate_radians);
    let unrotated = vec2<f32>(
        centered.x * c - centered.y * s,
        centered.x * s + centered.y * c,
    );
    return ((unrotated / scale) + pivot) * params.density;
}

// Samples the source, filtering it over `footprint` texels at mip level `lod` where that is not
// zero.
fn sample_source(coord: vec2<f32>, footprint: vec2<f32>, lod: f32) -> vec4<f32> {
    if (params.sampling == 0u) {
        return sample_nearest(coord);
    }
    if (footprint.x > 0.0) {
        return minify(coord - vec2<f32>(params.source_origin), footprint, lod);
    }
    return sample_linear(coord);
}

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(output_tex);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }

    let pixel = vec2<f32>(vec2<i32>(id.xy) + params.output_origin) + vec2<f32>(0.5);
    var color = vec4<f32>(0.0);
    if (params.tap_count == 0u) {
        color = sample_source(
            source_coord(pixel, params.scale, params.translate, params.pivot, params.rotate_radians),
            params.footprint,
            params.lod,
        );
    } else {
        for (var index = 0u; index < params.tap_count; index = index + 1u) {
            let tap = params.taps[index];
            color += sample_source(
                source_coord(pixel, tap.scale, tap.translate, tap.pivot, tap.rotate_radians),
                tap.footprint,
                tap.lod,
            );
        }
        color /= f32(params.tap_count);
    }
    textureStore(output_tex, vec2<i32>(id.xy), color);
}
