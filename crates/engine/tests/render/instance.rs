//! `instance_3d`: copies of a scene placed by per-instance expressions, drawn as the same objects
//! placed by hand would be.

use lumen_engine::{composition::Composition, gpu::RenderTarget};
use serde_json::{Value, json};

use crate::support::{CLEAR, Case, Expect, TestMedia, check, gpu, render, scene};

const SIZE: (u32, u32) = (96, 96);

fn shape(id: u32, params: Value) -> Value {
    json!({ "id": id, "type": "shape_3d", "params": params })
}

fn with_material(mut object: Value, material: u32) -> Value {
    object["in"]["material"] = json!(material);
    object
}

fn instance(id: u32, scene: u32, params: Value) -> Value {
    json!({ "id": id, "type": "instance_3d", "params": params, "in": { "scene": scene } })
}

fn merge(id: u32, objects: &[u32]) -> Value {
    json!({ "id": id, "type": "merge_3d", "in": { "objects": objects } })
}

/// `scene_nodes`, the last of which is the scene, drawn by a `render_3d` filling the canvas.
fn render_3d(scene_nodes: Vec<Value>) -> crate::support::Scene {
    let last = scene_nodes.last().expect("a scene node")["id"].clone();
    let mut nodes = scene_nodes;
    nodes.push(
        json!({ "id": 100, "type": "render_3d", "params": { "environment": 0 },
        "in": { "scene": last } }),
    );
    scene(SIZE, json!(nodes))
}

/// A ground, a camera looking down at it from the front and a shadow-casting sun, with `objects`
/// on it, of which the nodes `shown` are in the scene.
fn on_ground(objects: Vec<Value>, shown: &[u32]) -> crate::support::Scene {
    let mut nodes = vec![
        json!({ "id": 53, "type": "material_3d", "params": { "roughness": 1 } }),
        with_material(
            shape(50, json!({ "shape": "plane", "size": [8, 1, 8] })),
            53,
        ),
        json!({ "id": 51, "type": "camera_3d", "params": {
            "position": [0, 5, 5], "look_at": true, "fov": 35 } }),
        json!({ "id": 52, "type": "light_3d", "params": {
            "light": "directional", "intensity": 2, "rotation": [-32, 40, 0],
            "cast_shadows": true, "shadow_softness": 0.02 } }),
    ];
    let ids: Vec<u32> = [50, 51, 52]
        .into_iter()
        .chain(shown.iter().copied())
        .collect();
    nodes.extend(objects);
    nodes.push(merge(90, &ids));
    render_3d(nodes)
}

/// The 3 × 3 grid of cubes the tests draw, each turned a little more than the one before.
fn grid_by_expression() -> crate::support::Scene {
    on_ground(
        vec![
            shape(
                1,
                json!({ "size": [0.6, 0.6, 0.6], "position": [0, 0.3, 0] }),
            ),
            instance(
                2,
                1,
                json!({
                    "count": 9,
                    "position": "=vec3(instance % 3 - 1, 0, floor(instance / 3) - 1)",
                    "rotation": "=vec3(0, instance * 15, 0)",
                }),
            ),
        ],
        &[2],
    )
}

fn grid_by_hand() -> crate::support::Scene {
    let cubes: Vec<Value> = (0..9_i32)
        .map(|i| {
            shape(
                (10 + i) as u32,
                json!({
                    "size": [0.6, 0.6, 0.6],
                    "position": [i % 3 - 1, 0.3, i / 3 - 1],
                    "rotation": [0, i * 15, 0],
                }),
            )
        })
        .collect();
    let ids: Vec<u32> = (10..19).collect();
    on_ground(cubes, &ids)
}

#[test]
fn a_grid_of_instances_draws_as_the_same_cubes_placed_by_hand() {
    check(vec![
        Case::new(
            "nine lit, shadowed cubes",
            grid_by_expression(),
            Expect::Matches(grid_by_hand().into()),
        ),
        Case::new(
            "which show ground, lit cubes and their shadows",
            grid_by_expression(),
            Expect::Custom(Box::new(|frames| {
                let shades: Vec<u8> = frames[0]
                    .rgba
                    .chunks(4)
                    .filter(|pixel| pixel[3] == 255)
                    .map(|pixel| pixel[0])
                    .collect();
                let count = |range: std::ops::Range<u8>| {
                    shades.iter().filter(|shade| range.contains(shade)).count()
                };
                assert!(count(0..20) > 300, "shadows cover {} pixels", count(0..20));
                assert!(
                    count(140..180) > 3000,
                    "the ground covers {} pixels",
                    count(140..180)
                );
                assert!(
                    count(180..255) > 300,
                    "lit cube tops cover {} pixels",
                    count(180..255)
                );
            })),
        ),
    ]);
}

/// Scales of the copies `facing_every_way` places: upright, mirrored, flattened and upright.
const SCALES: [[i32; 3]; 4] = [[1, 1, 1], [-1, 1, 1], [1, 1, 0], [1, 1, 1]];

/// An opaque box and a blended ball, of which four copies face every way, on the ground with
/// shadows, drawn as `output`: the copies by an `instance_3d`, or by hand.
fn facing_every_way(instanced: bool, output: &str) -> crate::support::Scene {
    let mut nodes = vec![
        json!({ "id": 3, "type": "material_3d", "params": { "opacity": 0.5, "color": "#3c8aff" } }),
        shape(
            1,
            json!({ "size": [0.4, 0.5, 0.3], "position": [0.1, 0.3, 0], "rotation": [0, 0, 10] }),
        ),
        with_material(
            shape(
                2,
                json!({ "shape": "sphere", "size": [0.3, 0.3, 0.3], "position": [0, 0.7, 0.2] }),
            ),
            3,
        ),
    ];
    let place = |i: usize| (i as f64 * 0.9 - 1.35, i as f64 * 25.0);
    let shown = if instanced {
        nodes.push(merge(4, &[1, 2]));
        nodes.push(instance(
            5,
            4,
            json!({
                "count": 4,
                "position": "=vec3(instance * 0.9 - 1.35, 0, 0)",
                "rotation": "=vec3(0, instance * 25, 0)",
                "scale": "=if(instance == 1, vec3(-1, 1, 1), if(instance == 2, vec3(1, 1, 0), vec3(1, 1, 1)))",
            }),
        ));
        vec![5]
    } else {
        for (i, scale) in SCALES.iter().enumerate() {
            let (x, turn) = place(i);
            nodes.push(
                json!({ "id": 10 + i, "type": "merge_3d", "in": { "objects": [1, 2] },
                "params": { "position": [x, 0, 0], "rotation": [0, turn, 0], "scale": scale } }),
            );
        }
        vec![10, 11, 12, 13]
    };
    let mut scene = on_ground(nodes, &shown);
    let nodes = scene.0["nodes"].as_array_mut().expect("nodes");
    let render = nodes
        .iter_mut()
        .find(|node| node["id"] == 100)
        .expect("render_3d");
    render["params"]["output"] = json!(output);
    scene
}

#[test]
fn copies_facing_every_way_draw_as_the_same_objects_placed_by_hand() {
    check(
        ["color", "normal", "depth"]
            .into_iter()
            .map(|output| {
                Case::new(
                    format!("mirrored, flattened and blended copies, drawn as {output}"),
                    facing_every_way(true, output),
                    Expect::Matches(facing_every_way(false, output).into()),
                )
            })
            .collect(),
    );
}

#[test]
fn instances_of_a_merged_scene_keep_its_lights_once_and_place_its_objects() {
    // The input holds a cube and a sun; each copy of the cube is lit by the one sun.
    let with_light = |instanced: bool| {
        let mut nodes = vec![
            shape(1, json!({ "position": [0, 0.5, 0], "size": [0.5, 1, 0.5] })),
            json!({ "id": 2, "type": "light_3d", "params": {
                "light": "directional", "rotation": [-50, 40, 0] } }),
            merge(3, &[1, 2]),
        ];
        let objects: Vec<u32> = if instanced {
            nodes.push(instance(
                4,
                3,
                json!({ "count": 3, "position": "=vec3(instance - 1, 0, 0)" }),
            ));
            vec![4]
        } else {
            for i in 0..3_i32 {
                nodes.push(shape(
                    (10 + i) as u32,
                    json!({ "position": [i - 1, 0.5, 0], "size": [0.5, 1, 0.5] }),
                ));
            }
            nodes.push(json!({ "id": 20, "type": "light_3d", "params": {
                "light": "directional", "rotation": [-50, 40, 0] } }));
            vec![10, 11, 12, 20]
        };
        nodes.push(json!({ "id": 5, "type": "camera_3d", "params": {
            "position": [0, 2, 6], "look_at": true } }));
        let mut ids = objects;
        ids.push(5);
        nodes.push(merge(6, &ids));
        render_3d(nodes)
    };
    check(vec![Case::new(
        "three tall boxes",
        with_light(true),
        Expect::Matches(with_light(false).into()),
    )]);
}

#[test]
fn nested_instances_multiply_and_each_reads_its_own_index() {
    let nested = render_3d(vec![
        shape(1, json!({ "size": [0.3, 0.3, 0.3] })),
        instance(
            2,
            1,
            json!({ "count": 3, "position": "=vec3(instance * 0.5, 0, 0)" }),
        ),
        instance(
            3,
            2,
            json!({ "count": 2, "position": "=vec3(0, instance * 0.5 - 0.25, 0)" }),
        ),
    ]);
    let by_hand = render_3d({
        let mut nodes: Vec<Value> = (0..6)
            .map(|i| {
                shape(
                    10 + i,
                    json!({ "size": [0.3, 0.3, 0.3],
                            "position": [(i % 3) as f64 * 0.5, (i / 3) as f64 * 0.5 - 0.25, 0] }),
                )
            })
            .collect();
        nodes.push(merge(20, &[10, 11, 12, 13, 14, 15]));
        nodes
    });
    check(vec![Case::new(
        "3 by 2 boxes",
        nested,
        Expect::Matches(by_hand.into()),
    )]);
}

fn hex([r, g, b]: [i32; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Four unlit boxes of `opacity` in a row: copies tinted by their index by an `instance_3d`, or
/// each with its tint as the colour of its material by hand.
fn tinted_row(instanced: bool, opacity: f64) -> crate::support::Scene {
    let tint = |i: i32| [i * 85, 255 - i * 85, 128];
    let x = |i: i32| (f64::from(i) - 1.5) * 0.4;
    if instanced {
        return render_3d(vec![
            json!({ "id": 9, "type": "material_3d",
                    "params": { "unlit": true, "opacity": opacity } }),
            with_material(shape(1, json!({ "size": [0.3, 0.3, 0.3] })), 9),
            instance(
                2,
                1,
                json!({
                    "count": 4,
                    "position": "=vec3((instance - 1.5) * 0.4, 0, 0)",
                    "tint": "=rgb(instance * 85, 255 - instance * 85, 128)",
                }),
            ),
        ]);
    }
    let mut nodes = Vec::new();
    for i in 0..4 {
        nodes.push(json!({ "id": 20 + i, "type": "material_3d",
                    "params": { "unlit": true, "opacity": opacity, "color": hex(tint(i)) } }));
        nodes.push(with_material(
            shape(
                10 + i as u32,
                json!({ "size": [0.3, 0.3, 0.3], "position": [x(i), 0, 0] }),
            ),
            (20 + i) as u32,
        ));
    }
    nodes.push(merge(30, &[10, 11, 12, 13]));
    render_3d(nodes)
}

#[test]
fn tinted_copies_draw_as_the_same_boxes_coloured_by_hand() {
    check(vec![
        Case::new(
            "opaque copies, drawn from the instance buffer",
            tinted_row(true, 1.0),
            Expect::Matches(tinted_row(false, 1.0).into()),
        ),
        Case::new(
            "blended copies, drawn one by one",
            tinted_row(true, 0.5),
            Expect::Matches(tinted_row(false, 0.5).into()),
        ),
    ]);
}

#[test]
fn nested_tints_multiply() {
    // Channels are 0 or 255, so each product is a colour of its own.
    let nested = |outer_count: u32| {
        render_3d(vec![
            json!({ "id": 9, "type": "material_3d", "params": { "unlit": true } }),
            with_material(shape(1, json!({ "size": [0.3, 0.3, 0.3] })), 9),
            instance(
                2,
                1,
                json!({
                    "count": 2,
                    "position": "=vec3(instance * 0.4 - 0.2, 0, 0)",
                    "tint": "=rgb(255, 255, instance * 255)",
                }),
            ),
            instance(
                3,
                2,
                json!({
                    "count": outer_count,
                    "position": "=vec3(0, instance * 0.4 - 0.2, 0)",
                    "tint": "=rgb(255 - instance * 255, 255, 255)",
                }),
            ),
        ])
    };
    let by_hand = |outer: &[[i32; 3]]| {
        let mut nodes = Vec::new();
        let mut ids = Vec::new();
        for (o, outer) in outer.iter().enumerate() {
            for i in 0..2_i32 {
                let inner = [255, 255, i * 255];
                let id = 10 + (o as u32 * 2 + i as u32) * 2;
                let color = [0, 1, 2].map(|c| outer[c] * inner[c] / 255);
                nodes.push(json!({ "id": id, "type": "material_3d",
                    "params": { "unlit": true, "color": hex(color) } }));
                nodes.push(with_material(
                    shape(
                        id + 1,
                        json!({ "size": [0.3, 0.3, 0.3],
                            "position": [f64::from(i) * 0.4 - 0.2, o as f64 * 0.4 - 0.2, 0] }),
                    ),
                    id,
                ));
                ids.push(id + 1);
            }
        }
        nodes.push(merge(90, &ids));
        render_3d(nodes)
    };
    check(vec![
        Case::new(
            "two by two copies, tinted by both nodes",
            nested(2),
            Expect::Matches(by_hand(&[[255, 255, 255], [0, 255, 255]]).into()),
        ),
        Case::new(
            "one outer copy, tinted, of two inner ones",
            nested(1),
            Expect::Matches(by_hand(&[[255, 255, 255]]).into()),
        ),
    ]);
}

#[test]
fn a_tint_that_reads_the_frame_renders_every_frame() {
    let gpu = gpu();
    let media = TestMedia::default();
    let skipped = |tint: &str| {
        let composition: Composition = render_3d(vec![
            shape(1, json!({})),
            instance(2, 1, json!({ "count": 4, "tint": tint })),
        ])
        .frames(4)
        .fps(4.0)
        .into();
        let mut renderer = gpu.renderer();
        let frames: Vec<Vec<u8>> = (0..4)
            .map(|frame| render(&mut renderer, &composition, f64::from(frame), &media).rgba)
            .collect();
        (frames, renderer.skipped_pass_count())
    };

    let (still, skipped_still) = skipped("=rgb(instance * 60, 100, 255)");
    assert!(still.iter().all(|frame| *frame == still[0]));
    assert!(
        skipped_still >= 3 * 2,
        "frames after the first are kept, skipping {skipped_still} passes"
    );
    let (changing, skipped_changing) = skipped("=rgb(frame * 60, 100, 255)");
    assert_eq!(
        skipped_changing, 0,
        "a tint that reads the frame renders every frame"
    );
    assert!(changing[0] != changing[1]);
}

#[test]
fn no_instances_make_an_empty_scene() {
    check(vec![Case::new(
        "count 0",
        render_3d(vec![
            shape(1, json!({})),
            instance(2, 1, json!({ "count": 0 })),
        ]),
        Expect::Uniform(CLEAR),
    )]);
}

fn fox_media() -> TestMedia {
    TestMedia::default().model("fox.glb", include_bytes!("../fixtures/Fox.glb").to_vec())
}

fn fox_params() -> Value {
    json!({
        "source": "fox.glb",
        "position": [0, -0.8, 0],
        "rotation": [0, 90, 0],
        "scale": [0.012, 0.012, 0.012],
        "animation": "Walk",
    })
}

fn by_expression() -> crate::support::Scene {
    render_3d(vec![
        json!({ "id": 1, "type": "model_3d", "params": fox_params() }),
        instance(
            2,
            1,
            json!({ "count": 2, "position": "=vec3(instance * 1.2 - 0.6, 0, 0)" }),
        ),
    ])
    .frames(30)
    .fps(30.0)
}

#[test]
fn instances_of_a_skinned_model_share_its_pose_and_animate() {
    let by_hand = render_3d({
        let fox = |id: u32, x: f64| {
            let mut params = fox_params();
            params["position"] = json!([x, -0.8, 0]);
            json!({ "id": id, "type": "model_3d", "params": params })
        };
        vec![fox(10, -0.6), fox(11, 0.6), merge(12, &[10, 11])]
    })
    .frames(30)
    .fps(30.0);
    check(vec![
        Case::new(
            "two walking foxes at several frames",
            by_expression(),
            Expect::Matches(by_hand.into()),
        )
        .media(fox_media())
        .frames([0.0, 7.0, 15.0]),
        Case::new(
            "which pose differently at each of them",
            by_expression(),
            Expect::Custom(Box::new(|frames| {
                assert!(frames[0].rgba != frames[1].rgba);
                assert!(frames[1].rgba != frames[2].rgba);
                assert!(frames[0].rgba.iter().any(|&byte| byte > 0));
            })),
        )
        .media(fox_media())
        .frames([0.0, 7.0, 15.0]),
    ]);
}

#[test]
fn an_instance_node_stays_static_unless_its_params_read_the_frame() {
    let gpu = gpu();
    let media = TestMedia::default();
    let skipped = |position: &str| {
        let composition: Composition = render_3d(vec![
            shape(1, json!({})),
            instance(2, 1, json!({ "count": 4, "position": position })),
        ])
        .frames(4)
        .fps(4.0)
        .into();
        let mut renderer = gpu.renderer();
        let frames: Vec<Vec<u8>> = (0..4)
            .map(|frame| render(&mut renderer, &composition, f64::from(frame), &media).rgba)
            .collect();
        (frames, renderer.skipped_pass_count())
    };

    let (still, skipped_still) = skipped("=vec3(instance - 1.5, 0, instance_count * -0.1)");
    assert!(still.iter().all(|frame| *frame == still[0]));
    assert!(
        skipped_still >= 3 * 2,
        "frames after the first are kept, skipping {skipped_still} passes"
    );
    let (moving, skipped_moving) = skipped("=vec3(instance - 1.5, sin(time * 3), 0)");
    assert_eq!(
        skipped_moving, 0,
        "a placement that reads time renders every frame"
    );
    assert!(moving[0] != moving[1]);
}

fn parse_error(nodes: Vec<Value>) -> String {
    match lumen_engine::json::parse_value(&render_3d(nodes).0) {
        Ok(_) => panic!("the composition parses"),
        Err(error) => format!("{error:#}"),
    }
}

fn render_error(nodes: Vec<Value>) -> String {
    let composition: Composition = render_3d(nodes).into();
    gpu()
        .renderer()
        .render(
            &composition,
            0.0,
            &TestMedia::default(),
            RenderTarget::Owned,
        )
        .expect_err("the render fails")
        .to_string()
}

#[test]
fn a_count_outside_the_limit_is_rejected_where_it_is_written() {
    for count in [json!(100_001), json!(-1)] {
        let error = parse_error(vec![
            shape(1, json!({})),
            instance(2, 1, json!({ "count": count })),
        ]);
        assert!(
            error.contains("must be an integer from 0 to 100000"),
            "{error}"
        );
    }
}

#[test]
fn nested_copies_past_the_object_limit_fail_before_the_inner_ones_are_placed() {
    // The inner placement fails if it is ever evaluated.
    let error = render_error(vec![
        shape(1, json!({})),
        instance(
            2,
            1,
            json!({ "count": 1000, "position": "=vec3(if(instance >= 0, glyph, 0), 0, 0)" }),
        ),
        instance(3, 2, json!({ "count": 1000 })),
    ]);
    assert!(error.contains("node 2"), "{error}");
    assert!(
        error.contains("more than 100000 objects, copied by the instance_3d nodes holding them"),
        "{error}"
    );
}

#[test]
fn an_empty_scene_is_not_placed() {
    // The placement fails if it is ever evaluated.
    let composition: Composition = render_3d(vec![
        shape(1, json!({})),
        instance(2, 1, json!({ "count": 0 })),
        instance(
            3,
            2,
            json!({ "count": 1000, "position": "=vec3(if(instance >= 0, glyph, 0), 0, 0)" }),
        ),
    ])
    .into();
    gpu()
        .renderer()
        .render(
            &composition,
            0.0,
            &TestMedia::default(),
            RenderTarget::Owned,
        )
        .expect("the render succeeds");
}

#[test]
fn copies_of_a_scene_past_the_object_limit_fail_before_they_are_made() {
    let error = render_error(vec![
        shape(1, json!({})),
        shape(2, json!({})),
        merge(3, &[1, 2]),
        instance(4, 3, json!({ "count": 60_000 })),
    ]);
    assert!(error.contains("node 4"), "{error}");
    assert!(
        error.contains(
            "60000 instances of a scene of 2 objects make a scene of more than 100000 objects"
        ),
        "{error}"
    );
}

#[test]
fn instance_nodes_nested_too_deep_fail_naming_the_node() {
    let mut nodes = vec![shape(1, json!({}))];
    for id in 2..=11 {
        nodes.push(instance(id, id - 1, json!({ "count": 1 })));
    }
    let error = render_error(nodes);
    assert!(error.contains("nested more than 8 deep"), "{error}");
}

#[test]
fn an_expression_failing_for_one_instance_names_the_node_param_and_instance() {
    let error = render_error(vec![
        shape(1, json!({})),
        instance(
            2,
            1,
            json!({ "count": 5, "position": "=vec3(if(instance == 3, glyph, 0), 0, 0)" }),
        ),
    ]);
    assert!(error.contains("node 2"), "{error}");
    assert!(error.contains("position"), "{error}");
    assert!(error.contains("instance 3"), "{error}");
}

#[test]
fn the_instance_index_is_only_readable_in_an_instance_nodes_placement() {
    let error = render_error(vec![shape(
        1,
        json!({ "position": "=vec3(instance, 0, 0)" }),
    )]);
    assert!(error.contains("`instance` is only available"), "{error}");
}

#[test]
fn copies_placed_once_draw_as_copies_placed_again_under_a_moving_parent() {
    let gpu = gpu();
    let media = TestMedia::default();
    let composition: Composition = scene(
        SIZE,
        json!([
            json!({ "id": 51, "type": "camera_3d", "params": {
                "position": [0, 2, 4], "look_at": true, "fov": 40 } }),
            shape(1, json!({ "size": [0.3, 0.3, 0.3] })),
            instance(
                2,
                1,
                json!({ "count": 3, "position": "=vec3(instance * 0.5 - 0.5, 0, 0)",
                        "rotation": "=vec3(0, instance * 20, 0)" }),
            ),
            instance(
                3,
                2,
                json!({ "count": 2, "position": "=vec3(0, instance * 0.5 - 0.25, 0)" }),
            ),
            json!({ "id": 4, "type": "merge_3d", "in": { "objects": [3] },
                    "params": { "rotation": "=vec3(0, frame * 25, frame * 10)" } }),
            merge(5, &[51, 4]),
            json!({ "id": 100, "type": "render_3d", "params": { "environment": 0 },
                    "in": { "scene": 5 } }),
            json!({ "id": 101, "type": "motion_blur", "params": { "samples": 4, "shutter": 180 },
                    "in": { "source": 100 } }),
        ]),
    )
    .frames(4)
    .fps(4.0)
    .into();
    let mut kept = gpu.renderer();
    let frames: Vec<Vec<u8>> = (0..4)
        .map(|frame| {
            let at = f64::from(frame);
            let placed_again = render(&mut gpu.renderer(), &composition, at, &media).rgba;
            let frame = render(&mut kept, &composition, at, &media).rgba;
            assert!(
                frame == placed_again,
                "frame {at} draws as a first frame would"
            );
            frame
        })
        .collect();
    assert!(frames[0] != frames[1], "the parent moves the copies");
}

#[test]
fn placements_kept_across_frames_draw_as_placements_evaluated_every_frame() {
    // Adding `frame * 0` makes an expression frame-dependent, so its placements are never kept.
    let make = |evaluated_every_frame: bool| -> Composition {
        let frame = if evaluated_every_frame {
            " + frame * 0"
        } else {
            ""
        };
        let mut template = render_3d(vec![
            json!({ "id": 9, "type": "material_3d", "params": { "unlit": true } }),
            with_material(shape(1, json!({ "size": [0.2, 0.3, 0.2] })), 9),
            instance(
                2,
                1,
                json!({
                    "count": 3,
                    "position": format!("=vec3((instance - 1) * width / 150 + random(instance) * 0.1{frame}, 0, fps / 100)"),
                    "rotation": format!("=vec3(0, instance * 17{frame}, 0)"),
                    "tint": format!("=rgb(random(instance + 5) * 255{frame}, 160, 255 - instance * 60)"),
                }),
            ),
            instance(
                3,
                2,
                json!({
                    "count": format!("=2{frame}"),
                    "position": format!("=vec3(instance * 0.4{frame}, 0, 0)"),
                    "tint": format!("=rgb(255, instance * 200{frame}, 255)"),
                }),
            ),
            json!({ "id": 4, "type": "merge_3d", "in": { "objects": [3] },
                    "params": { "position": "=vec3(prop('x'), 0, 0)",
                                "rotation": "=vec3(0, frame * 20, 0)" } }),
        ])
        .frames(20)
        .0;
        template["props"] = json!({ "x": { "type": "number", "default": 0 } });
        let mut wide = template.clone();
        wide["render_settings"]["width"] = json!(192);
        wide["timeline"]["fps"] = json!(15);
        let mut root = scene(
            SIZE,
            json!([
                { "id": 1, "type": "clip", "params": { "composition": "tile", "props": { "x": -0.5 } } },
                { "id": 2, "type": "clip", "params": { "composition": "tile", "props": { "x": 0.5 } } },
                { "id": 3, "type": "clip", "params": { "composition": "wide" } },
                { "id": 4, "type": "merge", "in": { "base": 1, "overlay": 2 } },
                { "id": 5, "type": "merge", "in": { "base": 4, "overlay": 3 } },
            ]),
        )
        .frames(20);
        root.0["compositions"] = json!({ "tile": template, "wide": wide });
        root.into()
    };
    let (kept, reference) = (make(false), make(true));
    let gpu = gpu();
    let (mut renderer, mut other) = (gpu.renderer(), gpu.renderer());
    let media = TestMedia::default();
    let frames: Vec<Vec<u8>> = [0.0, 1.0, 2.0, 3.0, 8.0, 1.0, 0.0]
        .into_iter()
        .map(|at| {
            let frame = render(&mut renderer, &kept, at, &media).rgba;
            assert!(
                frame == render(&mut other, &reference, at, &media).rgba,
                "frame {at} draws as it does with its placements evaluated every frame"
            );
            frame
        })
        .collect();
    assert!(frames[0] != frames[1], "the parent moves the copies");
}

#[test]
fn templates_whose_instance_nodes_share_an_id_keep_a_buffer_each() {
    let template = |x: f64| {
        scene(
            SIZE,
            json!([
                shape(1, json!({ "size": [0.2, 0.2, 0.2] })),
                instance(
                    7,
                    1,
                    json!({ "count": 3, "position": format!("=vec3({x} + instance * 0.3, 0, 0)") }),
                ),
            ]),
        )
        .0
    };
    let mut root = scene(
        SIZE,
        json!([
            { "id": 1, "type": "clip", "params": { "composition": "left" } },
            { "id": 2, "type": "clip", "params": { "composition": "right" } },
            merge(3, &[1, 2]),
            { "id": 100, "type": "render_3d", "params": { "environment": 0 }, "in": { "scene": 3 } },
        ]),
    );
    root.0["compositions"] = json!({ "left": template(-1.0), "right": template(0.4) });
    let composition: Composition = root.into();
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    render(&mut renderer, &composition, 0.0, &TestMedia::default());
    assert_eq!(renderer.kept_instance_buffer_count(), 2);
}

/// Three unlit boxes of `opacity`, placed and tinted per copy by `if` chains of the copy's index,
/// or listed in a `copies` list.
fn listed_row(listed: bool, opacity: f64) -> crate::support::Scene {
    let positions = [[-0.5, 0.0, 0.0], [0.0, 0.1, 0.0], [0.5, 0.0, 0.2]];
    let rotations = [[0.0, 0.0, 0.0], [0.0, 30.0, 0.0], [0.0, 60.0, 15.0]];
    let tints = ["#ff8040", "#40ff80", "#ffffff"];
    let by_index = |value: &dyn Fn(usize) -> String| {
        format!(
            "=if(instance == 0, {}, if(instance == 1, {}, {}))",
            value(0),
            value(1),
            value(2)
        )
    };
    let vec3 = |[x, y, z]: [f64; 3]| format!("vec3({x}, {y}, {z})");
    let params = if listed {
        let copies: Vec<Value> = (0..3)
            .map(
                |i| json!({ "position": positions[i], "rotation": rotations[i], "tint": tints[i] }),
            )
            .collect();
        json!({ "copies": copies })
    } else {
        json!({
            "count": 3,
            "position": by_index(&|i| vec3(positions[i])),
            "rotation": by_index(&|i| vec3(rotations[i])),
            "tint": by_index(&|i| tints[i].to_string()),
        })
    };
    render_3d(vec![
        json!({ "id": 9, "type": "material_3d", "params": { "unlit": true, "opacity": opacity } }),
        with_material(shape(1, json!({ "size": [0.3, 0.3, 0.3] })), 9),
        instance(2, 1, params),
    ])
}

#[test]
fn a_copies_list_draws_as_the_same_copies_placed_by_expressions() {
    check(vec![
        Case::new(
            "opaque copies, drawn from the instance buffer",
            listed_row(true, 1.0),
            Expect::Matches(listed_row(false, 1.0).into()),
        ),
        Case::new(
            "blended copies, drawn one by one",
            listed_row(true, 0.5),
            Expect::Matches(listed_row(false, 0.5).into()),
        ),
    ]);
}

#[test]
fn copies_beside_the_params_they_replace_fail_check_naming_them() {
    let error = parse_error(vec![
        shape(1, json!({})),
        instance(
            2,
            1,
            json!({ "copies": [{}], "count": 1, "position": [1, 0, 0] }),
        ),
    ]);
    assert!(
        error.contains("can't be set together with `count`, `position`"),
        "{error}"
    );
    // An empty list leaves the per-copy params in use.
    assert!(
        lumen_engine::json::parse_value(
            &render_3d(vec![
                shape(1, json!({})),
                instance(2, 1, json!({ "copies": [], "count": 2 })),
            ])
            .0
        )
        .is_ok()
    );
}

#[test]
fn an_expression_in_a_copy_fails_check_naming_its_place() {
    let error = parse_error(vec![
        shape(1, json!({})),
        instance(
            2,
            1,
            json!({ "copies": [{}, { "position": [0, "=instance", 0] }] }),
        ),
    ]);
    assert!(error.contains("copies[1].position[1]"), "{error}");
    assert!(error.contains("expression can't go here"), "{error}");
}
