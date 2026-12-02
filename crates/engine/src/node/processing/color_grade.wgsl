struct ColorGradeParams {
    strength: f32,
    interpolation: u32,
    // How many entries of the inline LUT's table are stops.
    lut_count: u32,
    domain_min: vec4<f32>,
    domain_max: vec4<f32>,
}

struct ColorGradeLut {
    stops: array<vec4<f32>, 256>,
}

@group(0) @binding(0) var input_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: ColorGradeParams;
@group(0) @binding(2) var<storage, read> lut: ColorGradeLut;
@group(0) @binding(3) var output_tex: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var lut_3d: texture_3d<f32>;
@group(0) @binding(5) var lut_sampler: sampler;

fn sample_lut(value: f32, channel: u32) -> f32 {
    let last = params.lut_count - 1u;
    let scaled = clamp(value, 0.0, 1.0) * f32(last);
    if (params.interpolation == 0u) {
        let index = u32(round(scaled));
        return lut.stops[index][channel];
    }
    let low = u32(floor(scaled));
    let high = min(low + 1u, last);
    let t = scaled - f32(low);
    return mix(lut.stops[low][channel], lut.stops[high][channel], t);
}

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(output_tex);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }

    // The LUT maps sRGB-encoded colour, as graded images are.
    let color = unpremultiply(textureLoad(input_tex, vec2<i32>(id.xy), 0));
    let encoded = clamp(lumen_working_to_srgb(color.rgb), vec3<f32>(0.0), vec3<f32>(1.0));
    let graded = vec3<f32>(
        sample_lut(encoded.r, 0u),
        sample_lut(encoded.g, 1u),
        sample_lut(encoded.b, 2u)
    );
    let rgb = clamp(mix(encoded, graded, clamp(params.strength, 0.0, 1.0)), vec3<f32>(0.0), vec3<f32>(1.0));
    textureStore(output_tex, vec2<i32>(id.xy), lumen_finite(premultiply(vec4<f32>(lumen_srgb_to_working(rgb), color.a))));
}

// Looks up a 3D table. The half-texel scale and offset put the end points on the first and last
// lattice points, and values above the table's range are kept as light.
@compute @workgroup_size(8, 8, 1)
fn cs_cube(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(output_tex);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }

    let color = unpremultiply(textureLoad(input_tex, vec2<i32>(id.xy), 0));
    let unclamped = lumen_working_to_srgb(color.rgb);
    let encoded = clamp(unclamped, vec3<f32>(0.0), vec3<f32>(1.0));
    let t = clamp(
        (unclamped - params.domain_min.xyz) / (params.domain_max.xyz - params.domain_min.xyz),
        vec3<f32>(0.0),
        vec3<f32>(1.0)
    );
    let n = f32(textureDimensions(lut_3d).x);
    let graded = textureSampleLevel(lut_3d, lut_sampler, t * ((n - 1.0) / n) + 0.5 / n, 0.0).rgb;
    let rgb = max(mix(encoded, graded, clamp(params.strength, 0.0, 1.0)), vec3<f32>(0.0));
    textureStore(output_tex, vec2<i32>(id.xy), lumen_finite(premultiply(vec4<f32>(lumen_srgb_to_working(rgb), color.a))));
}
