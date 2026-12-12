//! Images and video frames from a media store: their size, replacement, caching and release.

use lumen_engine::gpu::{GpuCompositionRenderer, RenderTarget};
use lumen_engine::media::{AssetKind, MediaLocation, NodeParamAt};
use lumen_engine::node::NodeId;
use lumen_gpu::wgpu;
use serde_json::{Value, json};

use crate::support::{
    BLUE, CLEAR, Case, Expect, GREEN, RED, Scene, TestMedia, check, gpu, read_rgba8, render, scene,
};

const CANVAS: (u32, u32) = (32, 16);
const YELLOW: [u8; 4] = [255, 255, 0, 255];

/// The last pixel of the canvas, which only a canvas-sized image covers.
const CORNER: (u32, u32) = (CANVAS.0 - 1, CANVAS.1 - 1);

fn solid((width, height): (u32, u32), color: [u8; 4]) -> Vec<u8> {
    color.repeat(width as usize * height as usize)
}

/// A `media_in` of `params`, whose source is declared as an image.
fn media_in(params: Value) -> Scene {
    let source = params["source"].as_str().expect("a source").to_string();
    scene(
        CANVAS,
        json!([{ "id": 1, "type": "media_in", "params": params }]),
    )
    .frames(12)
    .assets(json!({ source: "image" }))
}

/// An image of `source` that the engine tells from another by `id`.
fn plate(id: &str, size: (u32, u32), color: [u8; 4]) -> TestMedia {
    TestMedia::default().image_with_id("plate", id, size.0, size.1, solid(size, color))
}

#[test]
fn a_missing_source_only_fails_the_frames_that_reach_it() {
    let gpu = gpu();
    let composition: lumen_engine::composition::Composition = scene(
        CANVAS,
        json!([
            { "id": 1, "type": "media_in", "params": { "source": "gone" } },
            { "id": 2, "type": "background", "params": { "paint": "#00ff00" } },
            { "id": 3, "type": "switch", "params": { "selected_layer": "=if(frame < 5, 0, 1)" },
              "in": { "layers": [1, 2] } },
        ]),
    )
    .frames(12)
    .assets(json!({ "gone": "image" }))
    .into();
    let media = TestMedia::default();
    let mut renderer = gpu.renderer();
    renderer
        .compile_with_output_format(&composition, wgpu::TextureFormat::Rgba8Unorm)
        .expect("a missing source only fails a frame that reaches it");

    assert_eq!(
        render(&mut renderer, &composition, 10.0, &media).pixel(0, 0),
        GREEN
    );
    let error = renderer
        .render(&composition, 0.0, &media, RenderTarget::Owned)
        .unwrap_err();
    assert!(error.to_string().contains("gone"), "{error}");
}

#[test]
fn a_missing_source_reports_where_it_is_used() {
    let gpu = gpu();
    let composition: lumen_engine::composition::Composition =
        media_in(json!({ "source": "gone.png" })).into();
    let error = gpu
        .renderer()
        .render(
            &composition,
            0.0,
            &TestMedia::default(),
            RenderTarget::Owned,
        )
        .unwrap_err();
    let failure = error.media_failure().expect("a media failure");
    assert_eq!(failure.code(), "media.not_found");
    assert_eq!(failure.source, "gone.png");
    assert_eq!(failure.wanted, [AssetKind::Image]);
    assert_eq!(
        failure.at,
        Some(MediaLocation::Node(NodeParamAt {
            template: None,
            node: NodeId::new(1),
            param: "source".to_string(),
        }))
    );
}

#[test]
fn media_of_another_size_renders_at_its_own_size() {
    // One template node reads the image each clip binds to its asset prop.
    let mut bound = scene(
        CANVAS,
        json!([
            { "id": 1, "type": "clip", "params": { "composition": "plate", "props": { "image": "large" } } },
            { "id": 2, "type": "clip", "params": { "composition": "plate", "props": { "image": "small" } } },
            { "id": 3, "type": "switch", "params": { "selected_layer": "=if(frame < 1, 0, 1)" },
              "in": { "layers": [1, 2] } },
        ]),
    )
    .frames(12)
    .assets(json!({ "large": "image", "small": "image" }));
    bound.0["compositions"] = json!({ "plate": {
        "props": { "image": { "type": "asset", "kind": "image" } },
        "nodes": [
            { "id": 1, "type": "media_in", "params": { "source": "=prop('image')" } },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    } });
    check(vec![
        Case::new(
            "clips bind a template's image prop to images of other sizes",
            bound,
            Expect::PerFrame(vec![
                Expect::Probes(vec![(CORNER.0, CORNER.1, RED)]),
                Expect::Probes(vec![(1, 1, BLUE), (CORNER.0, CORNER.1, CLEAR)]),
            ]),
        )
        .media(
            TestMedia::default()
                .image("large", CANVAS.0, CANVAS.1, solid(CANVAS, RED))
                .image("small", 2, 2, solid((2, 2), BLUE)),
        )
        .frames([0.0, 1.0])
        .tolerance(0),
    ]);
}

#[test]
fn unbound_images_within_the_budget_stay_cached() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    let colors = [RED, GREEN, BLUE];
    // The two images the frame doesn't show fit exactly; the shown one doesn't count.
    renderer.set_cache_budgets(lumen_engine::gpu::CacheBudgets {
        image_textures: 2 * u64::from(CANVAS.0 * CANVAS.1 * 4),
        ..renderer.cache_budgets()
    });
    let composition = media_in(json!({ "source": "plate" })).into();
    for frame in 0..9 {
        let color = colors[frame % 3];
        let media = plate(&format!("{color:?}"), CANVAS, color);
        let shown = render(&mut renderer, &composition, frame as f64, &media);
        assert_eq!(shown.pixel(1, 1), color, "frame {frame}");
    }
    assert_eq!(renderer.media_texture_upload_count(), 3);
    assert_eq!(renderer.cached_media_texture_count(), 3);
}

#[test]
fn images_past_the_budget_are_freed_once_no_frame_shows_them() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    renderer.set_cache_budgets(lumen_engine::gpu::CacheBudgets {
        image_textures: 0,
        ..renderer.cache_budgets()
    });
    let composition = media_in(json!({ "source": "plate" })).into();
    for (frame, color) in [RED, BLUE].into_iter().enumerate() {
        let media = plate(&format!("{color:?}"), CANVAS, color);
        render(&mut renderer, &composition, frame as f64, &media);
    }
    // Only the image the frame shows is kept.
    assert_eq!(renderer.cached_media_texture_count(), 1);
    renderer.set_static_output_reuse(false);
    assert_eq!(renderer.cached_media_texture_count(), 0);
}

#[test]
fn images_a_failed_recording_bound_are_freed() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    renderer.set_cache_budgets(lumen_engine::gpu::CacheBudgets {
        image_textures: 0,
        ..renderer.cache_budgets()
    });
    let composition = scene(
        CANVAS,
        json!([
            { "id": 1, "type": "media_in", "params": { "source": "plate" } },
            { "id": 2, "type": "opacity", "in": { "source": 1 }, "params": { "opacity": "=1 / (frame - frame)" } },
        ]),
    )
    .frames(12)
    .assets(json!({ "plate": "image" }))
    .into();
    for attempt in 0..5 {
        let media = plate(&format!("plate:{attempt}"), CANVAS, RED);
        assert!(
            renderer
                .bind_frame(&composition, attempt, &media, RenderTarget::Owned)
                .is_err()
        );
        assert_eq!(renderer.cached_media_texture_count(), 0, "{attempt}");
        assert_eq!(renderer.frame_graph_stats().adopted_bytes, 0, "{attempt}");
    }
}

#[test]
fn video_frames_do_not_overwrite_cached_images() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    let media = TestMedia::default()
        .image("a", CANVAS.0, CANVAS.1, solid(CANVAS, RED))
        .image("b", CANVAS.0, CANVAS.1, solid(CANVAS, GREEN))
        .image("c", CANVAS.0, CANVAS.1, solid(CANVAS, YELLOW))
        .still_video("clip", CANVAS.0, CANVAS.1, solid(CANVAS, BLUE));
    let composition = scene(
        CANVAS,
        json!([
            { "id": 1, "type": "media_in", "params": { "source": "a" } },
            { "id": 2, "type": "media_in", "params": { "source": "clip" } },
            { "id": 3, "type": "media_in", "params": { "source": "b" } },
            { "id": 4, "type": "media_in", "params": { "source": "c" } },
            { "id": 5, "type": "switch", "params": { "selected_layer": "=if(frame < 4, frame, 0)" },
              "in": { "layers": [1, 2, 3, 4] } },
        ]),
    )
    .frames(12)
    .assets(json!({ "a": "image", "b": "image", "c": "image", "clip": "video" }))
    .into();
    for (frame, expected) in [RED, BLUE, GREEN, YELLOW, RED].into_iter().enumerate() {
        let shown = render(&mut renderer, &composition, frame as f64, &media);
        assert_eq!(shown.pixel(1, 1), expected, "frame {frame}");
    }
}

/// Renders `composition` into a texture of its own and reads it back.
fn render_external(
    renderer: &mut GpuCompositionRenderer,
    composition: &lumen_engine::composition::Composition,
    media: &TestMedia,
) -> Vec<u8> {
    let desc = renderer.output_desc().unwrap();
    let gpu = renderer.gpu_renderer();
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("external output"),
        size: desc.domain.storage_size.as_extent(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: desc.format,
        usage: desc.usage | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let submitted = renderer
        .render(
            composition,
            0,
            media,
            RenderTarget::External(lumen_gpu::ExternalTexture::from_texture(texture)),
        )
        .unwrap();
    submitted.wait(&renderer.gpu_renderer().device).unwrap();
    read_rgba8(
        renderer.gpu_renderer(),
        &submitted.raster.texture,
        desc.domain.storage_size,
    )
}

#[test]
fn canvas_sized_media_passthrough_writes_external_targets() {
    let gpu = gpu();
    let color = [40, 120, 200, 255];
    let media = TestMedia::default()
        .image("plate", CANVAS.0, CANVAS.1, solid(CANVAS, color))
        .still_video("plate", CANVAS.0, CANVAS.1, solid(CANVAS, color));
    for kind in ["image", "video"] {
        let composition = media_in(json!({ "source": "plate" }))
            .assets(json!({ "plate": kind }))
            .into();
        let mut renderer = gpu.renderer();
        render(&mut renderer, &composition, 0.0, &media);
        let pixels = render_external(&mut renderer, &composition, &media);
        assert!(
            pixels == solid(CANVAS, color),
            "media kind {kind} left its external target at {:?}",
            &pixels[..4]
        );
    }
}
