struct MergeParams {
    opacity: f32,
    blend_mode: u32,
    // 0: no mask, 1: the feathered mask, 2: the mask as is.
    mask_source: u32,
    mask_mode: u32,
    invert: u32,
    _pad: u32,
    // Canvas pixels of the first texels of the output, base, overlay and raw mask. The
    // feathered mask starts at the canvas origin.
    origin: vec2<i32>,
    base_origin: vec2<i32>,
    overlay_origin: vec2<i32>,
    mask_origin: vec2<i32>,
}

@group(0) @binding(0) var base_tex: texture_2d<f32>;
@group(0) @binding(1) var overlay_tex: texture_2d<f32>;
@group(0) @binding(2) var mask_tex: texture_2d<f32>;
@group(0) @binding(3) var<uniform> params: MergeParams;
@group(0) @binding(4) var output_tex: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var raw_mask_tex: texture_2d<f32>;

const MASK_MODE_LUMA: u32 = 1u;
const MASK_MODE_RED: u32 = 2u;
const MASK_MODE_GREEN: u32 = 3u;
const MASK_MODE_BLUE: u32 = 4u;
const REC709_LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

// Matte value of one texel of the (possibly blurred) mask. Luma is taken over black: the
// Rec. 709 luminance of the premultiplied working-space colour, so antialiased edges keep their
// coverage. A single channel is read as stored. Each is linear in the premultiplied channels, so
// the blur can run on the colour and be reduced to a matte afterwards.
fn matte_of(texel: vec4<f32>) -> f32 {
    switch (params.mask_mode) {
        case MASK_MODE_LUMA: {
            return dot(texel.rgb, REC709_LUMA);
        }
        case MASK_MODE_RED: {
            return texel.r;
        }
        case MASK_MODE_GREEN: {
            return texel.g;
        }
        case MASK_MODE_BLUE: {
            return texel.b;
        }
        default: {
            return texel.a;
        }
    }
}

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(output_tex);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }

    let pixel = vec2<i32>(id.xy) + params.origin;
    let base = sample_or_transparent(base_tex, pixel, params.base_origin);
    let overlay = sample_or_transparent(overlay_tex, pixel, params.overlay_origin);
    var mask = 1.0;
    if (params.mask_source != 0u) {
        var texel = sample_or_transparent(mask_tex, pixel, vec2<i32>(0));
        if (params.mask_source == 2u) {
            texel = sample_or_transparent(raw_mask_tex, pixel, params.mask_origin);
        }
        mask = clamp(matte_of(texel), 0.0, 1.0);
        if (params.invert != 0u) {
            mask = 1.0 - mask;
        }
    }
    let opacity = clamp(params.opacity, 0.0, 1.0) * mask;
    textureStore(output_tex, vec2<i32>(id.xy), composite(base, overlay * opacity, params.blend_mode));
}
