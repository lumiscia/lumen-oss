//! `channels`: each pick on flat colour, with expected values worked out from the straight colour,
//! and the area it covers on layers smaller than the canvas.

use serde_json::{Value, json};

use crate::color::{linear, opaque, premultiplied, rgba8};
use crate::support::{Case, Expect, Scene, check, filled_shape, scene};

/// `channels` over a flat `paint`, with a flat `other` when it is given.
fn channels(paint: [u8; 4], other: Option<[u8; 4]>, params: Value) -> Scene {
    let mut nodes = vec![json!({ "id": 1, "type": "background", "params": { "paint": paint } })];
    let mut inputs = json!({ "source": 1 });
    if let Some(other) = other {
        nodes.push(json!({ "id": 2, "type": "background", "params": { "paint": other } }));
        inputs["other"] = json!(2);
    }
    nodes.push(json!({ "id": 3, "type": "channels", "in": inputs, "params": params }));
    scene((4, 4), Value::Array(nodes))
}

#[test]
fn defaults_pass_the_source_through() {
    let paint = [200, 80, 40, 128];
    check(vec![Case::new(
        "default params",
        channels(paint, None, json!({})),
        Expect::Uniform(rgba8(premultiplied(paint))),
    )]);
}

#[test]
fn alpha_from_the_luma_of_another_raster() {
    // A grey of code 128 has that linear value as its luma, which is the alpha.
    let alpha = linear(128);
    let red = [linear(255), 0.0, 0.0];
    check(vec![Case::new(
        "other_luma as alpha",
        channels(
            [255, 0, 0, 255],
            Some([128, 128, 128, 255]),
            json!({ "alpha": "other_luma" }),
        ),
        Expect::Uniform(rgba8([
            red[0] * alpha,
            red[1] * alpha,
            red[2] * alpha,
            alpha,
        ])),
    )]);
}

#[test]
fn channels_swap() {
    check(vec![Case::new(
        "red and blue swapped",
        channels(
            [200, 80, 40, 255],
            None,
            json!({ "red": "source_blue", "blue": "source_red" }),
        ),
        Expect::Uniform(opaque([linear(40), linear(80), linear(200)])),
    )]);
}

#[test]
fn alpha_from_a_bright_channel_stays_at_most_one() {
    // One stop of exposure makes red 2. As alpha it covers the grey base fully, rather than
    // subtracting it.
    let green = 2.0 * linear(128);
    check(vec![Case::new(
        "source_red over 1 as alpha",
        scene(
            (4, 4),
            json!([
                { "id": 1, "type": "background", "params": { "paint": [255, 128, 0, 255] } },
                { "id": 2, "type": "exposure", "params": { "exposure": 1 }, "in": { "source": 1 } },
                { "id": 3, "type": "channels", "in": { "source": 2 }, "params": {
                    "red": "source_green", "green": "source_green", "blue": "source_green", "alpha": "source_red" } },
                { "id": 4, "type": "background", "params": { "paint": [200, 200, 200, 255] } },
                { "id": 5, "type": "merge", "in": { "base": 4, "overlay": 3 } },
            ]),
        ),
        Expect::Uniform(opaque([green; 3])),
    )]);
}

#[test]
fn a_packed_matte_is_read_as_stored() {
    // A matte channel holds coverage, so the texel [1, 0, 0, 0] has red 1 and no alpha.
    let scene = |params: Value| {
        scene(
            (2, 2),
            json!([
                { "id": 1, "type": "background", "params": { "paint": [200, 80, 40, 255] } },
                { "id": 2, "type": "wgsl_shader", "params": { "shader": "
@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    textureStore(output, vec2<i32>(id.xy), vec4<f32>(1.0, 0.0, 0.0, 0.0));
}" } },
                { "id": 3, "type": "channels", "in": { "source": 1, "other": 2 }, "params": params },
            ]),
        )
    };
    check(vec![
        Case::new(
            "other_red as alpha from a packed matte",
            scene(json!({ "alpha": "other_red", "other_is_matte": true })),
            Expect::Uniform(opaque([linear(200), linear(80), linear(40)])),
        ),
        Case::new(
            "other_red as alpha from colour",
            scene(json!({ "alpha": "other_red" })),
            Expect::Uniform([0, 0, 0, 0]),
        ),
    ]);
}

/// An opaque `width` × `height` shape of `paint` with its top left corner at `position`, which may
/// be an expression, drawn by a `render_2d` of id `id`.
fn layer(id: u32, position: Value, width: u32, height: u32, paint: [u8; 3]) -> Vec<Value> {
    let [red, green, blue] = paint;
    filled_shape(
        id,
        json!({ "position": position, "width": width, "height": height }),
        json!({ "paint": [red, green, blue, 255] }),
    )
}

/// `channels` of `params` over the `source` and `other` layers, on a 64 × 48 canvas.
fn layered(source: Vec<Value>, other: Option<Vec<Value>>, params: Value) -> Scene {
    let mut nodes = source;
    let mut inputs = json!({ "source": 1 });
    if let Some(other) = other {
        nodes.extend(other);
        inputs["other"] = json!(2);
    }
    nodes.push(json!({ "id": 3, "type": "channels", "in": inputs, "params": params }));
    scene((64, 48), Value::Array(nodes))
}

#[test]
fn alpha_one_on_a_small_layer_fills_the_canvas() {
    // The source is transparent outside its shape, and an alpha of 1 makes it opaque black there,
    // as on a source that fills the canvas.
    check(vec![
        Case::new(
            "alpha one on a layer off centre",
            layered(
                layer(1, json!([37, 9]), 14, 11, [255, 100, 0]),
                None,
                json!({ "alpha": "one" }),
            ),
            Expect::Probes(vec![
                (40, 12, opaque([linear(255), linear(100), 0.0])),
                (36, 9, [0, 0, 0, 255]),
                (51, 20, [0, 0, 0, 255]),
                (2, 45, [0, 0, 0, 255]),
            ]),
        )
        .bounded(false),
    ]);
}

#[test]
fn other_is_read_at_the_same_canvas_pixels_over_its_own_area() {
    // `other` overlaps the source's bottom right corner and reaches past it, so its alpha shows
    // the source's colour where they overlap, black where only `other` is, and nothing elsewhere.
    let source = || layer(1, json!([4, 6]), 24, 16, [255, 0, 0]);
    let other = || layer(2, json!([20, 14]), 30, 20, [0, 0, 255]);
    check(vec![
        Case::new(
            "other_alpha over a larger, offset other",
            layered(source(), Some(other()), json!({ "alpha": "other_alpha" })),
            Expect::Probes(vec![
                (24, 18, opaque([1.0, 0.0, 0.0])),
                (40, 30, [0, 0, 0, 255]),
                (49, 33, [0, 0, 0, 255]),
                (6, 8, [0, 0, 0, 0]),
                (55, 40, [0, 0, 0, 0]),
            ]),
        )
        .bounded(true),
        Case::new(
            "other's colour over the source's alpha",
            layered(
                source(),
                Some(other()),
                json!({ "red": "other_blue", "green": "source_red", "blue": "zero" }),
            ),
            Expect::Probes(vec![
                (24, 18, opaque([1.0, 1.0, 0.0])),
                (6, 8, opaque([0.0, 1.0, 0.0])),
                (40, 30, [0, 0, 0, 0]),
            ]),
        )
        .bounded(true),
    ]);
}

#[test]
fn moving_inputs_are_read_where_they_are_on_each_frame() {
    // Both layers jump between the frames, the source by less than a size class and `other` past
    // the source's storage, and each frame matches the reference drawn at full frame.
    let source = layer(1, json!("=vec2(6 + frame * 5, 5)"), 20, 12, [255, 0, 0]);
    let other = layer(
        2,
        json!("=vec2(18 + frame * 18, 10 + frame * 16)"),
        16,
        14,
        [0, 255, 0],
    );
    check(vec![
        Case::new(
            "both inputs moving",
            layered(
                source,
                Some(other),
                json!({ "green": "other_green", "alpha": "other_alpha" }),
            )
            .frames(2),
            Expect::PerFrame(vec![
                Expect::Probes(vec![
                    (20, 12, opaque([1.0, 1.0, 0.0])),
                    (30, 20, opaque([0.0, 1.0, 0.0])),
                    (8, 8, [0, 0, 0, 0]),
                ]),
                Expect::Probes(vec![
                    (30, 12, [0, 0, 0, 0]),
                    (40, 30, opaque([0.0, 1.0, 0.0])),
                    (50, 38, opaque([0.0, 1.0, 0.0])),
                ]),
            ]),
        )
        .frames([0.0, 1.0])
        .bounded(true),
    ]);
}

#[test]
fn alpha_one_on_a_crop_covers_the_canvas_for_what_reads_it() {
    // A crop fills the canvas with a smaller picture. Once its alpha is 1 the picture is the whole
    // canvas, so a stretch to the canvas leaves it as it is rather than stretching the crop.
    check(vec![
        Case::new(
            "alpha one after a crop, then a stretch to the canvas",
            scene(
                (64, 48),
                json!([
                    { "id": 1, "type": "background", "params": { "paint": [255, 0, 0, 255] } },
                    { "id": 2, "type": "crop", "in": { "source": 1 },
                      "params": { "x": 0, "y": 0, "width": 16, "height": 48 } },
                    { "id": 3, "type": "channels", "in": { "source": 2 },
                      "params": { "alpha": "one" } },
                    { "id": 4, "type": "resize", "in": { "source": 3 }, "params": {
                        "x": 0, "y": 0, "width": 64, "height": 48,
                        "mode": "stretch", "sampling": "nearest"
                    } },
                ]),
            ),
            Expect::Probes(vec![
                (8, 24, opaque([1.0, 0.0, 0.0])),
                (40, 24, [0, 0, 0, 255]),
                (60, 4, [0, 0, 0, 255]),
            ]),
        )
        .bounded(false),
    ]);
}
