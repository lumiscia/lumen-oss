struct MultimergeParams {
    opacity: f32,
    blend_mode: u32,
    // Canvas pixels of the first texels of the output, base and each overlay.
    origin: vec2<i32>,
    base_origin: vec2<i32>,
    // Overlays the pass composites, in binding order.
    count: u32,
    rect_count: u32,
    // The canvas pixels the base holds the stack in, as x, y, width and height. It is
    // transparent elsewhere.
    base_rect: vec4<i32>,
    overlay_origins: array<vec4<i32>, 8>,
    // The disjoint rects of output texels the pass writes, as x, y, width and height.
    rects: array<vec4<u32>, 32>,
    // The first workgroup of each rect, four to an element.
    firsts: array<vec4<u32>, 8>,
}

@group(0) @binding(0) var base_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: MultimergeParams;
@group(0) @binding(2) var output_tex: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var overlay_0: texture_2d<f32>;
@group(0) @binding(4) var overlay_1: texture_2d<f32>;
@group(0) @binding(5) var overlay_2: texture_2d<f32>;
@group(0) @binding(6) var overlay_3: texture_2d<f32>;
@group(0) @binding(7) var overlay_4: texture_2d<f32>;
@group(0) @binding(8) var overlay_5: texture_2d<f32>;
@group(0) @binding(9) var overlay_6: texture_2d<f32>;
@group(0) @binding(10) var overlay_7: texture_2d<f32>;

// `stack` with overlay `index` over it, or as it is where the overlay has no texel or the pass
// has no such overlay.
fn with_overlay(stack: vec4<f32>, tex: texture_2d<f32>, index: u32, pixel: vec2<i32>) -> vec4<f32> {
    let coord = pixel - params.overlay_origins[index].xy;
    if (index >= params.count || any(coord < vec2<i32>(0))
        || any(coord >= vec2<i32>(textureDimensions(tex)))) {
        return stack;
    }
    let overlay = textureLoad(tex, coord, 0);
    return composite(stack, overlay * clamp(params.opacity, 0.0, 1.0), params.blend_mode);
}

fn first_group(rect: u32) -> u32 {
    return params.firsts[rect / 4u][rect % 4u];
}

// Each workgroup writes an 8 × 8 square of one of the pass's rects, numbered rect by rect and
// row by row within each.
@compute @workgroup_size(8, 8, 1)
fn cs_main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) groups: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let index = group.y * groups.x + group.x;
    var rect = 0u;
    var after = params.rect_count;
    while (rect + 1u < after) {
        let middle = (rect + after) / 2u;
        if (index >= first_group(middle)) {
            rect = middle;
        } else {
            after = middle;
        }
    }
    let bounds = params.rects[rect];
    let square = index - first_group(rect);
    let across = (bounds.z + 7u) / 8u;
    let offset = vec2<u32>(square % across, square / across) * 8u + local.xy;
    if (any(offset >= bounds.zw)) {
        return;
    }

    let texel = vec2<i32>(bounds.xy + offset);
    let pixel = texel + params.origin;
    var stack = vec4<f32>(0.0);
    let base = params.base_rect;
    if (all(pixel >= base.xy) && all(pixel < base.xy + base.zw)) {
        stack = textureLoad(base_tex, pixel - params.base_origin, 0);
    }
    stack = with_overlay(stack, overlay_0, 0u, pixel);
    stack = with_overlay(stack, overlay_1, 1u, pixel);
    stack = with_overlay(stack, overlay_2, 2u, pixel);
    stack = with_overlay(stack, overlay_3, 3u, pixel);
    stack = with_overlay(stack, overlay_4, 4u, pixel);
    stack = with_overlay(stack, overlay_5, 5u, pixel);
    stack = with_overlay(stack, overlay_6, 6u, pixel);
    stack = with_overlay(stack, overlay_7, 7u, pixel);
    textureStore(output_tex, texel, stack);
}
