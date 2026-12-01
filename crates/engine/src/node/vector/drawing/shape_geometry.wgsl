// Rounded box outlines measured from a pixel, which `drawing.wgsl` grows into shapes' fills and
// strokes.

// Signed canvas distances to the fill and to the stroke, negative inside.
struct ShapeDistance {
    fill: f32,
    stroke: f32,
}

// A box centred on the origin with corners rounded by `radius`. Sides are measured per
// axis in canvas space, so the nearest side in canvas space wins under non-uniform scale.
// Outside a sharp corner the canvas distance to the corner point is exact.
fn rounded_box_distance(transform: DrawableTransform, p: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
    let q = abs(p) - half_size + vec2<f32>(radius);
    if (q.x > 0.0 && q.y > 0.0) {
        let corner = q * sign(p);
        if (radius <= 0.0) {
            return length(drawable_vector_to_canvas(transform, corner));
        }
        return (length(q) - radius) * drawable_distance_scale(transform, corner);
    }
    let scale = vec2<f32>(
        drawable_distance_scale(transform, vec2<f32>(1.0, 0.0)),
        drawable_distance_scale(transform, vec2<f32>(0.0, 1.0)),
    );
    let distance = (q - vec2<f32>(radius)) * scale;
    return max(distance.x, distance.y);
}
