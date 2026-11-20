//! What `render_3d` reports of the scenes it places, and rendering through another camera.

use lumen_engine::{
    composition::Composition,
    gpu::{CameraProjection, SceneCamera},
};
use serde_json::json;

use crate::support::scene::{CENTER, merge, render_3d};
use crate::support::{CLEAR, TestMedia, gpu, render};

fn boxed() -> Composition {
    render_3d(vec![
        json!({ "id": 1, "type": "shape_3d", "params": { "position": [2, 0, 0] } }),
        json!({ "id": 2, "type": "camera_3d", "params": { "position": [2, 0, 5] } }),
        merge(3, &[1, 2], json!({})),
    ])
    .into()
}

#[test]
fn a_capture_lists_each_object_and_camera_by_node() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    let composition = boxed();
    let media = TestMedia::default();
    render(&mut renderer, &composition, 0.0, &media);
    assert!(renderer.take_scene_captures().is_empty(), "off by default");

    renderer.set_scene_capture(true);
    render(&mut renderer, &composition, 0.0, &media);
    let captures = renderer.take_scene_captures();
    assert_eq!(captures.len(), 1);
    let capture = &captures[0];
    assert_eq!((capture.render.0, capture.template.as_deref()), (100, None));
    let [object] = capture.objects.as_slice() else {
        panic!("one object, got {:?}", capture.objects);
    };
    assert_eq!(object.node.0, 1);
    assert_eq!(object.world[12..15], [2.0, 0.0, 0.0]);
    let [min, max] = object.bounds;
    assert!(min[0] < 2.0 && max[0] > 2.0, "{min:?} to {max:?}");
    let [camera] = capture.cameras.as_slice() else {
        panic!("one camera, got {:?}", capture.cameras);
    };
    assert_eq!(camera.node.0, 2);
    assert_eq!(camera.camera.world[12..15], [2.0, 0.0, 5.0]);

    // A static scene is placed again on every frame captured.
    render(&mut renderer, &composition, 1.0, &media);
    assert_eq!(renderer.take_scene_captures().len(), 1);
}

#[test]
fn an_override_renders_through_its_camera_until_cleared() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    let composition = boxed();
    let media = TestMedia::default();
    let covered = |frame: &crate::support::Frame| frame.pixel(CENTER, CENTER) != CLEAR;
    assert!(covered(&render(&mut renderer, &composition, 0.0, &media)));

    // Looking down -Z from the origin, so the box sits off to the right.
    let away = SceneCamera {
        world: lumen_3d::glam::Mat4::from_translation(lumen_3d::glam::Vec3::new(0.0, 0.0, 5.0))
            .to_cols_array(),
        projection: CameraProjection::Perspective { fov_y: 0.3 },
        near: 0.1,
        far: 100.0,
    };
    renderer.set_camera_override(Some(away));
    assert!(!covered(&render(&mut renderer, &composition, 0.0, &media)));
    renderer.set_camera_override(None);
    assert!(covered(&render(&mut renderer, &composition, 0.0, &media)));
}

#[test]
fn the_copies_an_instance_makes_are_captured_under_the_node_copied() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    renderer.set_scene_capture(true);
    let composition: Composition = render_3d(vec![
        json!({ "id": 1, "type": "shape_3d", "params": { "size": [0.2, 0.2, 0.2] } }),
        json!({ "id": 2, "type": "instance_3d", "params": { "count": 3 }, "in": { "scene": 1 } }),
    ])
    .into();
    render(&mut renderer, &composition, 0.0, &TestMedia::default());
    let captures = renderer.take_scene_captures();
    let nodes: Vec<u64> = captures[0].objects.iter().map(|o| o.node.0).collect();
    assert!(
        !nodes.is_empty() && nodes.iter().all(|&node| node == 1),
        "{nodes:?}"
    );
}
