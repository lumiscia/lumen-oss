//! `channels`: each pick on flat colour, with expected values worked out from the straight colour.

use serde_json::{Value, json};

use crate::color::{linear, opaque, premultiplied, rgba8};
use crate::support::{Case, Expect, Scene, check, scene};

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
