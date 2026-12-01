//! `render_3d`'s depth, normal, light and albedo output: the values it holds, what draws into it,
//! and that it shares what the colour render of the same scene loads.

use lumen_3d::glam::Vec3;
use lumen_engine::{
    composition::Composition,
    gpu::RenderTarget,
    node::{Node, NodeId, NodeKind, OutputRef},
};
use serde_json::{Value, json};

use crate::support::scene::{
    GroundView, Quad, SIZE, fox, fox_media, light, material, merge, model, model_glb, ortho,
    texel_png, with_material,
};
use crate::support::{Frame, Scene, TestMedia, gpu, render, render_working_space, scene};

const BACKGROUND: [u8; 4] = [255, 255, 255, 255];

/// `scene_nodes`, the last of which is the scene, drawn by a `render_3d` with `params`.
fn output(params: Value, scene_nodes: Vec<Value>) -> Scene {
    let last = scene_nodes.last().expect("a scene node")["id"].clone();
    let mut nodes = scene_nodes;
    nodes
        .push(json!({ "id": 100, "type": "render_3d", "params": params, "in": { "scene": last } }));
    scene(SIZE, json!(nodes))
}

fn frame(scene: Scene, media: &TestMedia) -> Frame {
    render(&mut gpu().renderer(), &scene.into(), 0.0, media)
}

/// A plane facing the default camera, `size` wide and tall, at `position`.
fn facing(id: u32, position: [f64; 3], size: [f64; 2], params: Value) -> Value {
    let mut node = json!({
        "shape": "plane",
        "size": [size[0], 1, size[1]],
        "rotation": [90, 0, 0],
        "position": position,
    });
    for (name, value) in params.as_object().expect("params") {
        node[name] = value.clone();
    }
    json!({ "id": id, "type": "shape_3d", "params": node })
}

/// A plane 5 units from the default camera on the left, and one 8 units away on the right.
fn two_planes(camera: Option<Value>) -> Vec<Value> {
    let mut nodes = vec![
        facing(1, [-0.8, 0.0, 0.0], [1.4, 3.0], json!({})),
        facing(2, [0.8, 0.0, -3.0], [1.4, 3.0], json!({})),
    ];
    let mut objects = vec![1, 2];
    if let Some(camera) = camera {
        nodes.push(camera);
        objects.push(3);
    }
    nodes.push(merge(4, &objects, json!({})));
    nodes
}

/// The 8-bit code an output encodes the working-space `value` in 0..1 as.
fn code(value: f32) -> u8 {
    let encoded = if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as u8
}

/// Asserts `pixel` is opaque grey within a level of the code `depth` in 0..1 is output as.
fn grey(pixel: [u8; 4], depth: f32, what: &str) {
    let [r, g, b, a] = pixel;
    let expected = code(depth);
    assert!(
        r == g && g == b && a == 255 && r.abs_diff(expected) <= 1,
        "{what}: expected opaque grey {expected}, got {pixel:?}"
    );
}

#[test]
fn depth_is_the_distance_along_the_view_between_depth_near_and_depth_far() {
    let media = TestMedia::default();
    let ranged = json!({ "output": "depth", "depth_near": 3, "depth_far": 11 });
    let perspective = frame(output(ranged.clone(), two_planes(None)), &media);
    // The near plane, at its centre and towards its corner, where a distance from the eye would
    // be 6% greater: depth is along the view, so a plane facing the camera is one value.
    grey(perspective.pixel(18, 32), 2.0 / 8.0, "5 units away");
    grey(
        perspective.pixel(14, 10),
        2.0 / 8.0,
        "5 units away, off centre",
    );
    grey(perspective.pixel(41, 32), 5.0 / 8.0, "8 units away");
    assert_eq!(
        perspective.pixel(2, 2),
        BACKGROUND,
        "nothing drawn is as far as can be"
    );

    let ortho = json!({ "id": 3, "type": "camera_3d", "params": {
        "projection": "orthographic", "ortho_height": 4, "position": [0, 0, 5],
    } });
    let orthographic = frame(output(ranged, two_planes(Some(ortho))), &media);
    grey(
        orthographic.pixel(12, 32),
        2.0 / 8.0,
        "5 units away, orthographic",
    );
    grey(
        orthographic.pixel(48, 32),
        5.0 / 8.0,
        "8 units away, orthographic",
    );

    let clamped = frame(
        output(
            json!({ "output": "depth", "depth_near": 6, "depth_far": 7 }),
            two_planes(None),
        ),
        &media,
    );
    grey(clamped.pixel(18, 32), 0.0, "nearer than depth_near");
    grey(clamped.pixel(41, 32), 1.0, "farther than depth_far");

    // The default camera draws from 0.05 to 1000 units.
    let camera_range = frame(
        output(json!({ "output": "depth" }), two_planes(None)),
        &media,
    );
    grey(
        camera_range.pixel(18, 32),
        4.95 / 999.95,
        "the camera's range",
    );
    grey(
        camera_range.pixel(41, 32),
        7.95 / 999.95,
        "the camera's range",
    );

    let backwards = output(
        json!({ "output": "depth", "depth_near": 5, "depth_far": 2 }),
        two_planes(None),
    );
    let error = gpu()
        .renderer()
        .render(&backwards.into(), 0.0, &media, RenderTarget::Owned)
        .expect_err("a depth range that runs backwards fails");
    assert!(
        error
            .to_string()
            .contains("depth_far (2) must be farther than depth_near (5)"),
        "{error}"
    );

    // A distance that is negative, not a number or past what a float holds names its param,
    // on the frame it becomes one.
    for (params, frame, named) in [
        (
            json!({ "depth_near": -3, "depth_far": 11 }),
            0.0,
            "depth_near (-3)",
        ),
        (
            json!({ "depth_near": "=pow(-1, 0.5)", "depth_far": 11 }),
            0.0,
            "depth_near (NaN)",
        ),
        (
            json!({ "depth_near": 3, "depth_far": 1e40 }),
            0.0,
            "depth_far (1000000",
        ),
        (
            json!({ "depth_near": 3, "depth_far": "=11 - frame * 20" }),
            1.0,
            "depth_far (-9)",
        ),
    ] {
        let mut params = params;
        params["output"] = json!("depth");
        let composition = output(params, two_planes(None));
        let mut renderer = gpu().renderer();
        if frame > 0.0 {
            renderer
                .render(
                    &Scene(composition.0.clone()).into(),
                    0.0,
                    &media,
                    RenderTarget::Owned,
                )
                .expect("the range is good on the first frame");
        }
        let error = renderer
            .render(&composition.into(), frame, &media, RenderTarget::Owned)
            .expect_err("a distance that can't be one fails");
        assert!(error.to_string().contains(named), "{named}: {error}");
    }
}

#[test]
fn blended_surfaces_write_depth_only_where_their_alpha_reaches_half() {
    // A plane 4 units away over the left half of the frame, in front of a wall 8 units away.
    let wall = facing(2, [0.0, 0.0, -3.0], [8.0, 8.0], json!({}));
    let range = json!({ "output": "depth", "depth_near": 3, "depth_far": 11 });
    let left = (12, 32);
    let in_front = |material_params: Value| {
        let front = with_material(facing(1, [-1.0, 0.0, 1.0], [2.0, 4.0], json!({})), 4);
        frame(
            output(
                range.clone(),
                vec![
                    material(4, material_params),
                    front,
                    wall.clone(),
                    merge(3, &[1, 2], json!({})),
                ],
            ),
            &TestMedia::default(),
        )
        .pixel(left.0, left.1)
    };
    grey(in_front(json!({})), 1.0 / 8.0, "an opaque plane");
    grey(
        in_front(json!({ "opacity": 0.6 })),
        1.0 / 8.0,
        "a plane at 0.6 opacity",
    );
    grey(
        in_front(json!({ "opacity": 0.4 })),
        5.0 / 8.0,
        "the wall behind a plane at 0.4",
    );

    // An image plane filling the frame 5 units away, whose source is opaque on its left half.
    let pixels = (0..SIZE.1)
        .flat_map(|_| (0..SIZE.0).map(|x| [0, 0, 255, if x < 32 { 255 } else { 0 }]))
        .flatten()
        .collect();
    let media = TestMedia::default().image("half", SIZE.0, SIZE.1, pixels);
    let nodes = vec![
        json!({ "id": 5, "type": "media_in", "params": { "kind": "image", "source": "half" } }),
        json!({ "id": 1, "type": "image_plane_3d", "params": { "width": 4 }, "in": { "source": 5 } }),
        wall,
        merge(3, &[1, 2], json!({})),
    ];
    let depth = frame(output(range, nodes), &media);
    grey(
        depth.pixel(20, 32),
        2.0 / 8.0,
        "the image plane's opaque half",
    );
    grey(
        depth.pixel(44, 32),
        5.0 / 8.0,
        "the wall through its transparent half",
    );
}

/// The unit normal of the sphere of radius 1 at the origin where the ray through the centre of
/// `pixel` from 5 units along the view's +Z, with the default 40° field of view, first meets it, in
/// the view's space.
fn sphere_normal((x, y): (u32, u32)) -> Option<Vec3> {
    let tan = 20f32.to_radians().tan();
    let ndc = |at: u32| (at as f32 + 0.5) / (SIZE.0 as f32 / 2.0) - 1.0;
    let direction = Vec3::new(ndc(x) * tan, -ndc(y) * tan, -1.0).normalize();
    let eye = Vec3::new(0.0, 0.0, 5.0);
    let b = eye.dot(direction);
    let disc = b * b - (eye.length_squared() - 1.0);
    (disc > 0.0).then(|| eye + direction * (-b - disc.sqrt()))
}

fn encoded(normal: Vec3) -> [u8; 3] {
    (normal * 0.5 + 0.5).to_array().map(code)
}

#[test]
fn a_spheres_normals_match_its_analytic_normals_in_the_cameras_space() {
    let sphere =
        json!({ "id": 1, "type": "shape_3d", "params": { "shape": "sphere", "size": [2, 2, 2] } });
    // From the front, and from the side, which turns the world but not the view's normals.
    let cameras = [
        json!({ "id": 2, "type": "camera_3d", "params": {} }),
        json!({ "id": 2, "type": "camera_3d", "params": { "position": [5, 0, 0], "look_at": true } }),
    ];
    for camera in cameras {
        let normals = frame(
            output(
                json!({ "output": "normal" }),
                vec![sphere.clone(), camera.clone(), merge(3, &[1, 2], json!({}))],
            ),
            &TestMedia::default(),
        );
        let mut checked = 0;
        for (x, y) in (0..SIZE.1).flat_map(|y| (0..SIZE.0).map(move |x| (x, y))) {
            let pixel = normals.pixel(x, y);
            let Some(normal) = sphere_normal((x, y)) else {
                if sphere_normal((x + 1, y)).is_none()
                    && sphere_normal((x.saturating_sub(1), y)).is_none()
                {
                    assert_eq!(
                        pixel,
                        [0, 0, 0, 0],
                        "({x}, {y}) is off the sphere: {camera}"
                    );
                }
                continue;
            };
            // Off the silhouette, where the facets of the mesh stray little from the sphere.
            if normal.z < 0.5 {
                continue;
            }
            let expected = encoded(normal);
            assert_eq!(pixel[3], 255, "({x}, {y}) is on the sphere");
            assert!(
                (0..3).all(|c| pixel[c].abs_diff(expected[c]) <= 4),
                "({x}, {y}): expected {expected:?}, got {pixel:?} from {camera}"
            );
            checked += 1;
        }
        assert!(checked > 300, "{checked} pixels checked");
    }
}

#[test]
fn the_back_of_a_double_sided_surface_has_the_normal_it_is_lit_by() {
    let normal_of = |params: Value, material_params: Value| {
        let plane = with_material(facing(1, [0.0, 0.0, 0.0], [3.0, 3.0], params), 2);
        let frame = frame(
            output(
                json!({ "output": "normal" }),
                vec![material(2, material_params), plane],
            ),
            &TestMedia::default(),
        );
        frame.pixel(32, 32)
    };
    // +Z, towards the camera, which is 0.5 in red and green.
    let half = code(0.5);
    let towards = |pixel: [u8; 4]| {
        pixel[0].abs_diff(half) <= 1 && pixel[1].abs_diff(half) <= 1 && pixel[2..] == [255, 255]
    };
    let front = normal_of(json!({}), json!({}));
    assert!(towards(front), "the front faces the camera: {front:?}");
    let back = normal_of(
        json!({ "rotation": [-90, 0, 0] }),
        json!({ "double_sided": true }),
    );
    assert!(towards(back), "the back, reversed, faces it too: {back:?}");
}

#[test]
fn normal_output_is_the_normal_a_normal_map_tilts_the_surface_to() {
    let lean = std::f32::consts::FRAC_1_SQRT_2;
    // A card whose normal map leans it towards +X on the left, and one whose vertex normals lean
    // it the same way on the right.
    let quad = |left: f32, material: usize, normal: [f32; 3]| Quad {
        edges: [left, -0.6, left + 1.2, 0.6],
        material,
        normal,
        mirrored_u: false,
    };
    let glb = model_glb(
        json!([
            { "normalTexture": { "index": 0 } },
            {},
        ]),
        Some(&texel_png([218, 128, 218, 255])),
        &[
            quad(-1.5, 0, [0.0, 0.0, 1.0]),
            quad(0.3, 1, [lean, 0.0, lean]),
        ],
    );
    let nodes = vec![
        model(1, json!({ "source": "card.glb" })),
        ortho(2, json!({})),
        merge(3, &[1, 2], json!({})),
    ];
    let normals = frame(
        output(json!({ "output": "normal" }), nodes),
        &TestMedia::default().model("card.glb", glb),
    );
    let expected = encoded(Vec3::new(lean, 0.0, lean));
    for x in [14, 46] {
        let pixel = normals.pixel(x, 32);
        assert!(
            pixel[3] == 255 && (0..3).all(|c| pixel[c].abs_diff(expected[c]) <= 3),
            "({x}, 32): expected {expected:?}, got {pixel:?}"
        );
    }
}

/// A fox, a box and an image plane lit by a light casting shadows, coloured, and with its depth.
fn fog_nodes(masked: bool, render_depth: bool) -> Vec<Value> {
    let mut nodes = vec![
        fox(1, json!({ "animation": "Walk" })),
        json!({ "id": 2, "type": "shape_3d", "params": { "position": [-1, 0.5, -2] } }),
        json!({ "id": 3, "type": "media_in", "params": { "kind": "image", "source": "plate" } }),
        json!({ "id": 4, "type": "image_plane_3d", "params": { "position": [1, 0.5, -1] }, "in": { "source": 3 } }),
        light(5, json!({ "cast_shadows": true })),
        merge(6, &[1, 2, 4, 5], json!({})),
        json!({ "id": 7, "type": "render_3d", "in": { "scene": 6 } }),
        json!({ "id": 8, "type": "render_3d", "params": { "output": "depth", "depth_near": 3, "depth_far": 9 }, "in": { "scene": 6 } }),
        json!({ "id": 9, "type": "background", "params": { "paint": [200, 210, 220, 255] } }),
    ];
    let mut fog = json!({ "id": 10, "type": "merge", "params": { "mask_mode": "luma" }, "in": { "base": 7, "overlay": 9 } });
    if masked {
        fog["in"]["mask"] = json!(8);
    }
    if !render_depth {
        nodes.retain(|node| node["id"] != 8);
    }
    nodes.push(fog);
    nodes
}

#[test]
fn a_depth_render_of_a_scene_shares_its_loads_with_the_colour_render_and_skips_its_lighting() {
    let gpu = gpu();
    let media = || {
        let pixels = vec![[90, 160, 40, 255]; (SIZE.0 * SIZE.1) as usize].concat();
        fox_media().image("plate", SIZE.0, SIZE.1, pixels)
    };
    let passes = |nodes: Vec<Value>, media: &TestMedia| {
        let mut renderer = gpu.renderer();
        let composition: Composition = scene(SIZE, json!(nodes)).into();
        render(&mut renderer, &composition, 0.0, media);
        (
            renderer.submitted_pass_count(),
            renderer.media_texture_upload_count(),
        )
    };
    let fogged_media = media();
    let (fogged, uploads) = passes(fog_nodes(true, true), &fogged_media);
    assert_eq!(
        fogged_media.model_loads(),
        1,
        "both renders draw one load of the fox"
    );
    assert_eq!(
        uploads, 1,
        "both renders show one upload of the plane's source"
    );
    let (unfogged, _) = passes(fog_nodes(false, false), &media());

    // The fox, the box and the plane draw once each, then the depth is stored: no shadow map, no
    // mipmaps and no environment. The plane reads its source's texture as it is. Beside those
    // four, the plane's source is taken into the working space and the frame is output, which a
    // colour render of the scene shares.
    let mut depth_alone = fog_nodes(true, true);
    depth_alone.retain(|node| ![7, 9, 10].contains(&node["id"].as_u64().unwrap()));
    let (depth_passes, _) = passes(depth_alone, &media());
    assert_eq!(
        depth_passes, 6,
        "the depth render records {depth_passes} passes"
    );
    assert_eq!(
        fogged - unfogged,
        depth_passes - 2,
        "beside the colour render, the depth render records only its own passes"
    );
}

#[test]
fn color_output_ignores_the_depth_range() {
    let media = TestMedia::default();
    let color = frame(output(json!({}), two_planes(None)), &media);
    let explicit = frame(
        output(
            json!({ "output": "color", "depth_near": 6, "depth_far": 7 }),
            two_planes(None),
        ),
        &media,
    );
    assert!(
        color.rgba.iter().any(|&value| value != 0),
        "the planes show"
    );
    assert_eq!(color.rgba, explicit.rgba);
}

/// `nodes` with the `merge` node 10 reading its base and mask from outputs `base` and `mask` of
/// node 7.
fn reading(mut nodes: Vec<Value>, base: &str, mask: &str) -> Scene {
    for node in &mut nodes {
        if node["id"] == 10 {
            node["in"] = json!({ "overlay": 9 });
        }
    }
    scene(SIZE, json!(nodes)).connect([
        json!({ "from_node": 7, "from_port": base, "to_node": 10, "to_port": "base" }),
        json!({ "from_node": 7, "from_port": mask, "to_node": 10, "to_port": "mask" }),
    ])
}

/// `nodes` with the `merge` node 10 reading its base and mask from node 7's `color` and `depth`.
fn reading_outputs(nodes: Vec<Value>) -> Scene {
    reading(nodes, "color", "depth")
}

/// `fog_nodes` drawing colour and depth with node 7 alone, which takes node 8's depth range.
fn fog_from_one_render() -> Scene {
    let mut nodes = fog_nodes(true, false);
    nodes[6]["params"] = json!({ "depth_near": 3, "depth_far": 9 });
    reading_outputs(nodes)
}

#[test]
fn one_render_reading_colour_and_depth_draws_what_two_renders_do_from_one_walk_of_the_scene() {
    let gpu = gpu();
    let media = || {
        let pixels = vec![[90, 160, 40, 255]; (SIZE.0 * SIZE.1) as usize].concat();
        fox_media().image("plate", SIZE.0, SIZE.1, pixels)
    };
    let draw = |composition: Scene| {
        let mut renderer = gpu.renderer();
        let frame = render(&mut renderer, &composition.into(), 0.0, &media());
        (
            frame,
            renderer.scene_walk_count(),
            renderer.submitted_pass_count(),
        )
    };
    let (two, two_walks, two_passes) = draw(scene(SIZE, json!(fog_nodes(true, true))));
    let (one, one_walks, one_passes) = draw(fog_from_one_render());
    assert_eq!((two_walks, one_walks), (2, 1));
    assert_eq!(
        one_passes, two_passes,
        "the walk records no pass: colour and depth each draw the scene once either way"
    );
    assert_eq!(one.rgba, two.rgba);
}

#[test]
fn each_output_read_is_kept_across_frames() {
    // The merge fades in, so it records again on every frame, and reads what is kept of the
    // static render's colour and depth.
    let nodes = |shared: bool| {
        let mut nodes = two_planes(None);
        nodes.extend([
            json!({ "id": 7, "type": "render_3d", "params": { "depth_near": 3, "depth_far": 11 }, "in": { "scene": 4 } }),
            json!({ "id": 8, "type": "render_3d", "params": { "output": "depth", "depth_near": 3, "depth_far": 11 }, "in": { "scene": 4 } }),
            json!({ "id": 9, "type": "background", "params": { "paint": [200, 210, 220, 255] } }),
            json!({ "id": 10, "type": "merge", "params": { "mask_mode": "luma", "opacity": "=0.5 + frame * 0.25" }, "in": { "base": 7, "overlay": 9, "mask": 8 } }),
        ]);
        if shared {
            nodes.retain(|node| node["id"] != 8);
            reading_outputs(nodes)
        } else {
            scene(SIZE, json!(nodes))
        }
    };
    let gpu = gpu();
    let media = TestMedia::default();
    let second_frame = |shared: bool| {
        let mut renderer = gpu.renderer();
        let composition: Composition = nodes(shared).frames(2).into();
        render(&mut renderer, &composition, 0.0, &media);
        let walks = renderer.scene_walk_count();
        let frame = render(&mut renderer, &composition, 1.0, &media);
        assert_eq!(
            renderer.scene_walk_count(),
            walks,
            "the second frame walks no scene"
        );
        frame
    };
    assert_eq!(second_frame(true).rgba, second_frame(false).rgba);
}

#[test]
fn an_output_only_an_unselected_switch_layer_reads_is_not_drawn() {
    // A depth range that runs backwards fails the depth output, which the switch doesn't show.
    let mut nodes = two_planes(None);
    nodes.extend([
        json!({ "id": 7, "type": "render_3d", "params": { "depth_near": 2, "depth_far": 1 }, "in": { "scene": 4 } }),
        json!({ "id": 11, "type": "switch", "params": { "selected_layer": 0 } }),
    ]);
    let switched = scene(SIZE, json!(nodes)).connect([
        json!({ "from_node": 7, "from_port": "color", "to_node": 11, "to_port": "layers" }),
        json!({ "from_node": 7, "from_port": "depth", "to_node": 11, "to_port": "layers" }),
    ]);
    let media = TestMedia::default();
    let color = frame(output(json!({}), two_planes(None)), &media);
    assert_eq!(frame(switched, &media).rgba, color.rgba);
}

#[test]
fn an_output_only_a_node_the_output_does_not_reach_reads_is_not_drawn() {
    let gpu = gpu();
    let media = TestMedia::default();
    let passes = |scene: Scene| {
        let mut renderer = gpu.renderer();
        let frame = render(&mut renderer, &scene.into(), 0.0, &media);
        (frame.rgba, renderer.submitted_pass_count())
    };
    let planes = || {
        let mut nodes = two_planes(None);
        nodes[0]["params"]["matte"] = json!("left");
        nodes
    };
    let params = json!({ "mattes": ["left"] });
    let mut nodes = planes();
    nodes.extend([
        json!({ "id": 12, "type": "blur" }),
        json!({ "id": 7, "type": "render_3d", "params": params, "in": { "scene": 4 } }),
    ]);
    let unread = scene(SIZE, json!(nodes)).connect([
        json!({ "from_node": 7, "from_port": "matte", "to_node": 12, "to_port": "source" }),
    ]);
    let (unread, unread_passes) = passes(unread);
    let (color, color_passes) = passes(output(params, planes()));
    assert_eq!(unread_passes, color_passes);
    assert!(unread == color, "the colour is drawn as alone");
}

#[test]
fn outputs_read_through_inputs_the_builder_edits_share_one_walk_and_draw_nothing_else() {
    // The colour render fails on the missing environment map, so the edited merge, which reads
    // only normals and depth, renders only if nothing draws colour.
    let mut nodes = two_planes(None);
    nodes.extend([
        json!({ "id": 7, "type": "render_3d", "params": { "depth_near": 3, "depth_far": 11, "environment_map": "missing.hdr" }, "in": { "scene": 4 } }),
        json!({ "id": 9, "type": "background", "params": { "paint": [200, 210, 220, 255] } }),
        json!({ "id": 10, "type": "merge", "params": { "mask_mode": "luma" }, "in": { "base": 7, "overlay": 9, "mask": 7 } }),
    ]);
    let gpu = gpu();
    let media = TestMedia::default();
    let unedited: Composition = scene(SIZE, json!(nodes.clone())).into();
    gpu.renderer()
        .render(&unedited, 0.0, &media, RenderTarget::Owned)
        .expect_err("the colour render fails on the missing environment map");

    let mut builder = unedited.into_builder();
    let nodes_of = &mut builder.scene.graph.nodes;
    let read = |name| {
        let port = nodes_of[&NodeId::new(7)].output_port(name);
        OutputRef::new(NodeId::new(7), port.expect("render_3d names it"))
    };
    let (normal, depth) = (read("normal"), read("depth"));
    let Some(NodeKind::Merge(merge)) = nodes_of.get_mut(&NodeId::new(10)) else {
        panic!("node 10 is a merge");
    };
    merge.base = Some(normal);
    merge.mask = Some(depth);
    let edited = builder
        .build()
        .unwrap_or_else(|errors| panic!("{errors:?}"));
    let mut renderer = gpu.renderer();
    let drawn = render(&mut renderer, &edited, 0.0, &media);
    assert_eq!(renderer.scene_walk_count(), 1);
    let json = reading(nodes, "normal", "depth").into();
    assert_eq!(
        drawn.rgba,
        render(&mut gpu.renderer(), &json, 0.0, &media).rgba
    );
}

#[test]
fn light_is_shadowed_under_an_unlit_occluder_on_an_unlit_ground() {
    let view = GroundView::WHOLE;
    let objects = vec![
        material(61, json!({ "unlit": true })),
        with_material(
            json!({ "id": 1, "type": "shape_3d", "params": {
                "shape": "sphere", "position": [0, 0.5, 0] } }),
            61,
        ),
        light(
            60,
            json!({ "intensity": 3, "rotation": [-45, -90, 0], "cast_shadows": true }),
        ),
    ];
    let mut nodes = view.nodes(objects, json!({ "output": "light" }));
    nodes[0]["params"]["unlit"] = json!(true);
    nodes[2]["params"]["near"] = json!(1);
    let texels = render_working_space(
        &mut gpu().renderer(),
        &scene(SIZE, json!(nodes)).into(),
        0.0,
        &TestMedia::default(),
    );
    let (x, y) = view.pixel(0.9, 0.0);
    let shadowed = texels[(y * SIZE.0 + x) as usize];
    assert!(
        shadowed[..3].iter().all(|&channel| channel < 0.01),
        "in the unlit sphere's shadow on the unlit ground: {shadowed:?}"
    );
}

#[test]
fn light_is_the_direct_light_after_shadows_and_albedo_the_base_colour() {
    let view = GroundView::WHOLE;
    // A sphere resting on the ground, lit from 45° above -X, so its shadow falls towards +X.
    let objects = vec![
        material(61, json!({ "color": [255, 128, 0, 255] })),
        with_material(
            json!({ "id": 1, "type": "shape_3d", "params": {
                "shape": "sphere", "position": [0, 0.5, 0] } }),
            61,
        ),
        light(
            60,
            json!({ "intensity": 3, "rotation": [-45, -90, 0], "cast_shadows": true }),
        ),
    ];
    let texels = |output: &str| {
        let mut nodes = view.nodes(objects.clone(), json!({ "output": output }));
        // Near enough to see the sphere.
        nodes[2]["params"]["near"] = json!(1);
        let scene = scene(SIZE, json!(nodes));
        render_working_space(
            &mut gpu().renderer(),
            &scene.into(),
            0.0,
            &TestMedia::default(),
        )
    };
    let at = |texels: &[[f32; 4]], (x, y): (u32, u32)| texels[(y * SIZE.0 + x) as usize];
    let light = texels("light");
    let shadowed = at(&light, view.pixel(0.9, 0.0));
    assert!(
        shadowed[..3].iter().all(|&channel| channel < 0.01) && shadowed[3] == 1.0,
        "in the sphere's shadow: {shadowed:?}"
    );
    // The light's intensity times the cosine of its 45° to the ground, not tone mapped.
    let lit = at(&light, view.pixel(0.9, 1.5));
    let expected = 3.0 * std::f32::consts::FRAC_1_SQRT_2;
    assert!(
        lit[..3]
            .iter()
            .all(|&channel| (channel - expected).abs() < 0.01)
            && lit[3] == 1.0,
        "beside the sphere's shadow: {lit:?}, expected {expected}"
    );

    let albedo = texels("albedo");
    let sphere = at(&albedo, view.pixel(0.0, 0.0));
    let orange = [1.0, lumen_3d::srgb_to_linear(128), 0.0, 1.0];
    assert!(
        sphere
            .iter()
            .zip(orange)
            .all(|(a, b)| (a - b).abs() < 0.002),
        "the sphere's albedo is its material's colour: {sphere:?}, expected {orange:?}"
    );
    let ground = at(&albedo, view.pixel(0.9, 0.0));
    assert!(
        ground.iter().all(|&channel| (channel - 1.0).abs() < 0.002),
        "the shadowed ground's albedo is its white: {ground:?}"
    );
}
