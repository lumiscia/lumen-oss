//! Output kept between frames: what static layers keep, and how it survives switches between
//! layers, edits, external targets and the shared text atlas.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use lumen_engine::{
    composition::Composition,
    expr::evaluation_count,
    gpu::{GpuCompositionRenderer, RenderTarget},
};
use lumen_gpu::{ExternalTexture, wgpu};
use serde_json::{Value, json};

use crate::support::{
    BLUE, GREEN, RED, Scene, TestMedia, filled_shape, gpu, read_rgba8, render, scene,
};

const CANVAS: (u32, u32) = (32, 16);
const INTER: &[u8] = include_bytes!("../../../text/assets/inter/InterVariable-Latin.ttf");

/// A scene of `nodes`, which may read the images `logo`, `red`, `blue`, `a` and `b`.
fn canvas(nodes: Vec<Value>) -> Scene {
    scene(CANVAS, json!(nodes)).frames(12).assets(json!({
        "logo": "image", "red": "image", "blue": "image", "a": "image", "b": "image"
    }))
}

fn background(id: u32, color: [u8; 4]) -> Value {
    json!({ "id": id, "type": "background", "params": {
        "paint": color, "width": CANVAS.0, "height": CANVAS.1
    } })
}

fn square(id: u32, position: Value, size: u32, color: [u8; 4]) -> Value {
    json!(filled_shape(
        id,
        json!({ "position": position, "width": size, "height": size }),
        json!({ "paint": color }),
    ))
}

fn merge(id: u32, layers: &[u32]) -> Value {
    json!({ "id": id, "type": "multimerge", "in": { "layers": layers } })
}

fn switch(id: u32, selected_layer: &str, layers: &[u32]) -> Value {
    json!({ "id": id, "type": "switch", "params": { "selected_layer": format!("={selected_layer}") },
        "in": { "layers": layers } })
}

/// A static layer (node 3) under a square moving with the frame.
fn static_under_animated() -> Scene {
    canvas(vec![
        background(1, [200, 30, 30, 255]),
        square(2, json!([4, 4]), 8, [20, 40, 220, 255]),
        merge(3, &[1, 2]),
        square(4, json!("=vec2(frame * 2, 6)"), 4, [30, 220, 60, 255]),
        merge(5, &[3, 4]),
    ])
}

fn at(renderer: &mut GpuCompositionRenderer, composition: &Composition, frame: f64) -> Vec<u8> {
    render(renderer, composition, frame, &TestMedia::default()).rgba
}

/// Renders `frame` without any output kept from earlier frames.
fn uncached(
    renderer: &mut GpuCompositionRenderer,
    composition: &Composition,
    frame: f64,
) -> Vec<u8> {
    // Compiling drops what earlier frames recorded and kept, and keeps the programs built.
    renderer
        .compile(composition)
        .unwrap_or_else(|error| panic!("the composition does not compile: {error}"));
    at(renderer, composition, frame)
}

fn read_raster(
    renderer: &GpuCompositionRenderer,
    raster: lumen_engine::gpu::RasterHandle,
) -> Vec<u8> {
    read_rgba8(
        renderer.gpu_renderer(),
        &raster.texture,
        raster.domain.storage_size,
    )
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let at = (y * CANVAS.0 + x) as usize * 4;
    pixels[at..at + 4].try_into().unwrap()
}

fn nonblank(pixels: &[u8]) -> bool {
    pixels.iter().any(|&byte| byte > 0)
}

#[test]
fn a_zero_budget_keeps_what_a_bound_frame_renders_with() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    let media = TestMedia::default();
    let composition: Composition = static_under_animated().into();
    assert!(nonblank(&at(&mut renderer, &composition, 0.0)));
    renderer.set_cache_budgets(lumen_engine::gpu::CacheBudgets {
        pooled_textures: 0,
        ..renderer.cache_budgets()
    });
    let bound = renderer
        .bind_frame(&composition, 1.0, &media, RenderTarget::Owned)
        .unwrap();
    let raster = bound.upload().unwrap().submit().unwrap().raster;
    let pixels = read_raster(&renderer, raster);
    assert!(pixels == uncached(&mut reference, &composition, 1.0));
    assert_eq!(pixel(&pixels, 20, 2), [200, 30, 30, 255]);
    assert_eq!(pixel(&pixels, 8, 11), [20, 40, 220, 255]);
    assert_eq!(pixel(&pixels, 3, 7), [30, 220, 60, 255]);
}

#[test]
fn a_gradient_that_reads_the_frame_is_not_kept_between_frames() {
    let gradient = json!({ "id": 1, "type": "background", "params": {
        "paint": {
            "type": "linear", "units": "user_space", "start": [0, 0],
            "end": "=vec2(frame * 8, 0)", "stops": [[0, [0, 0, 0]], [1, [255, 255, 255]]]
        },
        "width": CANVAS.0, "height": CANVAS.1
    } });
    let composition: Composition = canvas(vec![
        gradient,
        square(2, json!("=vec2(frame * 2, 6)"), 4, [30, 220, 60, 255]),
        merge(3, &[1, 2]),
    ])
    .into();
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    let first = at(&mut renderer, &composition, 1.0);
    let third = at(&mut renderer, &composition, 3.0);
    assert_ne!(pixel(&first, 20, 1), pixel(&third, 20, 1));
    assert!(third == uncached(&mut reference, &composition, 3.0));
}

/// A `tile` template of two canvas-wide halves, whose node ids repeat the root's, and one or two
/// clips of it, the second moved to the right half.
fn tile_clips(clips: Value, template_nodes: Value) -> Composition {
    let mut nodes = clips.as_array().unwrap().clone();
    let mut connections = vec![json!({ "from_node": 1, "to_node": 5, "to_port": "source" })];
    if nodes.len() == 2 {
        nodes.extend([
            json!({ "id": 3, "type": "transform", "params": { "translate_x": 2 } }),
            json!({ "id": 4, "type": "merge" }),
        ]);
        connections = vec![
            json!({ "from_node": 2, "to_node": 3, "to_port": "source" }),
            json!({ "from_node": 1, "to_node": 4, "to_port": "base" }),
            json!({ "from_node": 3, "to_node": 4, "to_port": "overlay" }),
            json!({ "from_node": 4, "to_node": 5, "to_port": "source" }),
        ];
    }
    nodes.push(json!({ "id": 5, "type": "media_output" }));
    lumen_engine::json::parse_value(&json!({
        "timeline": { "fps": 10, "duration_frames": 20 },
        "render_settings": { "width": 4, "height": 1 },
        "compositions": {
            "tile": {
                "render_settings": { "width": 2, "height": 1 },
                "timeline": { "fps": 10, "duration_frames": 20 },
                "props": { "g": { "type": "number", "default": 0 } },
                "nodes": template_nodes,
                "connections": [
                    { "from_node": 1, "to_node": 2, "to_port": "source" },
                    { "from_node": 2, "to_node": 4, "to_port": "base" },
                    { "from_node": 3, "to_node": 4, "to_port": "overlay" },
                    { "from_node": 4, "to_node": 5, "to_port": "source" }
                ]
            }
        },
        "nodes": nodes,
        "connections": connections
    }))
    .unwrap()
}

#[test]
fn static_template_parts_are_kept_per_clip_instance() {
    let template = json!([
        { "id": 1, "type": "background", "params": { "paint": "#2040c0" } },
        { "id": 2, "type": "opacity", "params": { "opacity": 0.5 } },
        { "id": 3, "type": "background", "params": { "paint": "=rgba(frame * 10, prop('g'), 0, 128)" } },
        { "id": 4, "type": "merge" },
        { "id": 5, "type": "media_output" }
    ]);
    let first = json!({ "id": 1, "type": "clip", "params": { "composition": "tile", "props": { "g": 40 } } });
    let second = json!({ "id": 2, "type": "clip", "params": { "composition": "tile", "start_frame": 2, "props": { "g": 200 } } });
    let both = tile_clips(json!([first, second]), template.clone());
    let one = tile_clips(json!([first]), template);
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    let mut kept_per_frame = |composition: &Composition| {
        let mut cached = Vec::new();
        let mut frames = Vec::new();
        for frame in 2..6 {
            let pixels = at(&mut renderer, composition, f64::from(frame));
            assert!(
                pixels == uncached(&mut reference, composition, f64::from(frame)),
                "frame {frame} differs from an uncached render"
            );
            cached.push(renderer.skipped_pass_count());
            frames.push(pixels);
        }
        let per_frame = cached[1] - cached[0];
        let start = cached[0];
        assert_eq!(
            cached,
            [
                start,
                start + per_frame,
                start + 2 * per_frame,
                start + 3 * per_frame
            ],
            "the same passes are kept every frame"
        );
        assert!(frames[0] != frames[3], "the animated layer still moves");
        (per_frame, frames)
    };
    let (one_kept, _) = kept_per_frame(&one);
    let (both_kept, frames) = kept_per_frame(&both);
    assert!(one_kept >= 2, "the background and its opacity are kept");
    assert_eq!(
        both_kept,
        2 * one_kept,
        "each clip keeps its own static part"
    );
    assert!(
        frames[2][..8] != frames[2][8..],
        "the clips show their own props and time"
    );
}

#[test]
fn kept_output_is_reused_by_an_identical_composition_parsed_again() {
    let template = json!([
        { "id": 1, "type": "background", "params": { "paint": "#2040c0" } },
        { "id": 2, "type": "opacity", "params": { "opacity": 0.5 } },
        { "id": 3, "type": "background", "params": { "paint": "=rgba(frame * 10, prop('g'), 0, 128)" } },
        { "id": 4, "type": "merge" },
        { "id": 5, "type": "media_output" }
    ]);
    let clip = json!({ "id": 1, "type": "clip", "params": { "composition": "tile", "props": { "g": 40 } } });
    let parse = || tile_clips(json!([clip]), template.clone());
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    let first = parse();
    at(&mut renderer, &first, 2.0);
    let before = renderer.skipped_pass_count();
    at(&mut renderer, &first, 3.0);
    let kept_per_frame = renderer.skipped_pass_count() - before;
    assert!(kept_per_frame >= 2, "the clip's static part is kept");
    drop(first);

    let second = parse();
    let before = renderer.skipped_pass_count();
    at(&mut renderer, &second, 4.0);
    assert_eq!(
        renderer.skipped_pass_count() - before,
        kept_per_frame,
        "the first frame of the second parse reads what the first kept"
    );
}

/// Static layers 4 and 5 sharing square 3, and 7 with a third colour, selected in turn every two
/// frames, under a moving square.
fn switching_static_layers() -> Composition {
    canvas(vec![
        background(1, [200, 30, 30, 255]),
        background(2, [30, 200, 30, 255]),
        background(8, [30, 30, 200, 255]),
        square(3, json!([4, 4]), 8, [255, 255, 255, 255]),
        merge(4, &[1, 3]),
        merge(5, &[2, 3]),
        merge(9, &[8, 3]),
        switch(6, "floor(frame / 2) % 3", &[4, 5, 9]),
        square(7, json!("=vec2(frame * 2, 6)"), 4, [20, 40, 220, 255]),
        merge(10, &[6, 7]),
    ])
    .into()
}

/// What `switching_static_layers` shows at `frame`, away from its moving square.
fn assert_switched_layer(pixels: &[u8], frame: u32) {
    let color =
        [[200, 30, 30, 255], [30, 200, 30, 255], [30, 30, 200, 255]][frame as usize / 2 % 3];
    assert_eq!(pixel(pixels, 28, 14), color, "frame {frame}");
    assert_eq!(pixel(pixels, 8, 11), [255, 255, 255, 255], "frame {frame}");
}

#[test]
fn kept_output_survives_switches_and_is_dropped_on_release() {
    let gpu = gpu();
    let mut reference = gpu.renderer();
    let composition = switching_static_layers();
    // Frames 6 and 7 select the first layer again.
    for budget in [None, Some(0)] {
        let mut renderer = gpu.renderer();
        if let Some(budget) = budget {
            renderer.set_cache_budgets(lumen_engine::gpu::CacheBudgets {
                pooled_textures: budget,
                ..renderer.cache_budgets()
            });
        }
        for frame in 0..8 {
            let pixels = at(&mut renderer, &composition, f64::from(frame));
            let expected = uncached(&mut reference, &composition, f64::from(frame));
            assert!(pixels == expected, "frame {frame} with budget {budget:?}");
            assert_switched_layer(&pixels, frame);
        }
        assert!(renderer.skipped_pass_count() > 0, "budget {budget:?}");
        assert!(renderer.frame_graph_stats().retained_bytes > 0);
        renderer.release_resources();
        assert_eq!(renderer.frame_graph_stats().retained_bytes, 0);
    }
}

#[test]
fn a_layer_past_the_retained_budget_renders_again_when_revisited() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    let composition = switching_static_layers();
    at(&mut renderer, &composition, 0.0);
    let budget = renderer.frame_graph_stats().retained_bytes;
    assert!(budget > 0);
    renderer.set_cache_budgets(lumen_engine::gpu::CacheBudgets {
        retained_outputs: budget,
        ..renderer.cache_budgets()
    });
    for frame in 1..6 {
        let pixels = at(&mut renderer, &composition, f64::from(frame));
        assert_switched_layer(&pixels, frame);
        assert!(
            renderer.frame_graph_stats().retained_bytes <= budget,
            "frame {frame}"
        );
    }

    // Frames 6 and 7 select the first layer, which frame 6 has to draw again and frame 7 doesn't.
    assert_switched_layer(&at(&mut renderer, &composition, 6.0), 6);
    let redrawn = renderer.recorded_pass_count();
    assert_switched_layer(&at(&mut renderer, &composition, 7.0), 7);
    assert!(redrawn > renderer.recorded_pass_count());
}

#[test]
fn discarded_binds_keep_nothing() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    // `static_under_animated` with text for its static square.
    let composition: Composition = canvas(vec![
        background(1, [200, 30, 30, 255]),
        json!({ "id": 2, "type": "text", "params": {
            "content": "Kept", "font_size": 12, "position": [2, 8]
        } }),
        merge(3, &[1, 2]),
        square(4, json!("=vec2(frame * 2, 6)"), 4, [30, 220, 60, 255]),
        merge(5, &[3, 4]),
    ])
    .into();
    let media = TestMedia::default();
    let submit = |renderer: &mut GpuCompositionRenderer, frame| {
        let bound = renderer
            .bind_frame(&composition, frame, &media, RenderTarget::Owned)
            .unwrap();
        let raster = bound.upload().unwrap().submit().unwrap().raster;
        read_raster(renderer, raster)
    };
    for (discarded, submitted) in [(0, 1), (2, 3), (4, 5)] {
        renderer
            .bind_frame(&composition, discarded, &media, RenderTarget::Owned)
            .unwrap();
        let pixels = submit(&mut renderer, submitted);
        assert!(
            pixels == uncached(&mut reference, &composition, f64::from(submitted)),
            "frame {submitted} after discarding a bind of frame {discarded}"
        );
        assert_eq!(pixel(&pixels, 20, 2), [200, 30, 30, 255]);
    }
    assert!(renderer.skipped_pass_count() > 0);
}

/// A canvas `width` wide with a square moving over a background.
fn wide(width: u32) -> Composition {
    scene(
        (width, 16),
        json!([
            { "id": 1, "type": "background", "params": {
                "paint": [200, 30, 30, 255], "width": width, "height": 16
            } },
            square(2, json!("=vec2(frame * 2, 6)"), 4, [30, 220, 60, 255]),
            merge(3, &[1, 2]),
        ]),
    )
    .frames(12)
    .into()
}

#[test]
fn dropped_binds_of_any_size_leave_nothing_pooled_under_a_zero_budget() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    renderer.set_cache_budgets(lumen_engine::gpu::CacheBudgets {
        pooled_textures: 0,
        ..renderer.cache_budgets()
    });
    let media = TestMedia::default();
    let composition = wide(32);
    let first = renderer
        .render(&composition, 0, &media, RenderTarget::Owned)
        .unwrap()
        .raster;
    assert!(renderer.cache_stats().pooled_textures > 0);
    drop(
        renderer
            .bind_frame(&composition, 1, &media, RenderTarget::Owned)
            .unwrap(),
    );
    assert!(read_raster(&renderer, first) == uncached(&mut reference, &composition, 0.0));
    for width in [40, 48, 56] {
        drop(
            renderer
                .bind_frame(&wide(width), 1, &media, RenderTarget::Owned)
                .unwrap(),
        );
        assert_eq!(renderer.cache_stats().pooled_textures, 0, "width {width}");
    }
    assert!(at(&mut renderer, &composition, 2.0) == uncached(&mut reference, &composition, 2.0));
}

#[test]
fn abandoned_external_frames_release_the_target_and_allow_a_retry() {
    #[derive(Debug)]
    enum Failure {
        Unwind,
        Forgotten,
        Submit,
    }
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    renderer.set_cache_budgets(lumen_engine::gpu::CacheBudgets {
        pooled_textures: 0,
        ..renderer.cache_budgets()
    });
    let media = TestMedia::default();
    let composition = wide(32);
    let expected = uncached(&mut reference, &composition, 3.0);
    let desc = reference.output_desc().unwrap();
    for failure in [Failure::Unwind, Failure::Forgotten, Failure::Submit] {
        let texture = Arc::new(renderer.gpu_renderer().device.create_texture(
            &wgpu::TextureDescriptor {
                label: Some("external target"),
                size: desc.domain.storage_size.as_extent(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: desc.format,
                usage: desc.usage | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
        ));
        let target = RenderTarget::External(ExternalTexture::new(Arc::clone(&texture)));
        let bound = renderer
            .bind_frame(&composition, 1, &media, target)
            .unwrap();
        match failure {
            Failure::Unwind => {
                let unwound = catch_unwind(AssertUnwindSafe(|| {
                    let _bound = bound;
                    panic!("a host fails with a frame bound");
                }));
                assert!(unwound.is_err());
            }
            Failure::Forgotten => std::mem::forget(bound),
            Failure::Submit => {
                let uploaded = bound.upload().unwrap();
                texture.destroy();
                assert!(uploaded.submit().is_err());
                assert_eq!(Arc::strong_count(&texture), 1);
            }
        }
        if !matches!(failure, Failure::Submit) {
            assert!(Arc::strong_count(&texture) > 1, "the target is still held");
        }
        let rendered = at(&mut renderer, &composition, 3.0);
        assert!(rendered == expected, "{failure:?}");
        assert_eq!(
            Arc::strong_count(&texture),
            1,
            "the renderer let the target go, {failure:?}"
        );
    }
}

#[test]
fn kept_text_keeps_its_glyphs_in_the_shared_atlas() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    let text = |id: u32, content: &str, font_size: Value, x: u32| {
        json!({ "id": id, "type": "text", "params": {
            "content": content, "font_size": font_size, "scale": [0.03, 0.03],
            "position": [x, 0], "render_mode": "raster"
        } })
    };
    // Glyphs this large fill most of the atlas, so the static "W" and the "M" that grows on
    // frame 1 cannot both fit. A kept frame holds the "W" it already drew without placing it
    // again, so the "M" fits there too.
    let composition = |m: &str| -> Composition {
        scene(
            (256, 128),
            json!([
                text(1, "W", json!(3800), 0),
                text(2, m, json!("=12 + 3788 * min(frame, 1)"), 120),
                merge(3, &[1, 2]),
            ]),
        )
        .frames(3)
        .into()
    };
    // Uncached, the grown "M" does not fit beside the "W", so the W's reference leaves it out.
    let (composition, w_alone) = (composition("M"), composition(""));
    let split = |pixels: &[u8]| -> (Vec<u8>, Vec<u8>) {
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for row in pixels.as_chunks::<{ 256 * 4 }>().0 {
            let (start, end) = row.split_at(120 * 4);
            left.extend_from_slice(start);
            right.extend_from_slice(end);
        }
        (left, right)
    };
    for frame in 0..3 {
        let pixels = at(&mut renderer, &composition, f64::from(frame));
        assert!(nonblank(&pixels));
        let reference_composition = if frame == 0 { &composition } else { &w_alone };
        let expected = uncached(&mut reference, reference_composition, f64::from(frame));
        if frame == 0 {
            assert!(
                pixels == expected,
                "frame 0 differs from an uncached render"
            );
        } else {
            let (left, right) = split(&pixels);
            assert!(left == split(&expected).0, "frame {frame} lost the W");
            assert!(nonblank(&right), "frame {frame} dropped the M");
        }
    }
    assert!(renderer.skipped_pass_count() > 0, "the static text is kept");
}

/// An 8 × 8 image from `source`, moved right by a transform when `transformed`, under a square
/// moving with the frame.
fn image_under_animated(source: &str, transformed: bool) -> Composition {
    let mut nodes = vec![json!({ "id": 1, "type": "media_in", "params": { "source": source } })];
    if transformed {
        nodes.push(json!({ "id": 2, "type": "transform", "in": { "source": 1 },
            "params": { "translate_x": 8 } }));
    }
    nodes.push(square(
        3,
        json!("=vec2(frame * 2, 10)"),
        4,
        [30, 220, 60, 255],
    ));
    nodes.push(merge(4, &[if transformed { 2 } else { 1 }, 3]));
    canvas(nodes).into()
}

fn image(source: &str, id: &str, color: [u8; 4]) -> TestMedia {
    TestMedia::default().image_with_id(source, id, 8, 8, color.repeat(64))
}

#[test]
fn a_static_image_is_kept_until_its_image_is_replaced() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    let (red, blue) = (image("logo", "logo#1", RED), image("logo", "logo#2", BLUE));
    for transformed in [true, false] {
        let composition = image_under_animated("logo", transformed);
        let x = if transformed { 12 } else { 4 };
        // Frame 3 replaces the image under the same source.
        for (frame, media, color, kept) in [
            (0, &red, RED, false),
            (1, &red, RED, true),
            (2, &red, RED, true),
            (3, &blue, BLUE, false),
            (4, &blue, BLUE, true),
        ] {
            let skipped = renderer.skipped_pass_count();
            let pixels = render(&mut renderer, &composition, f64::from(frame), media).rgba;
            reference.release_resources();
            let expected = render(&mut reference, &composition, f64::from(frame), media).rgba;
            assert!(
                pixels == expected,
                "frame {frame}, transformed {transformed}"
            );
            assert_eq!(pixel(&pixels, x, 4), color, "frame {frame}");
            // An image is brought into the working space by a pass, which is kept with it.
            let skips = renderer.skipped_pass_count() > skipped;
            assert_eq!(skips, kept, "frame {frame}");
        }
    }
}

#[test]
fn a_static_image_is_redrawn_when_replaced_by_one_of_another_size() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    let composition = image_under_animated("logo", true);
    let large = image("logo", "logo#1", RED);
    // A resized image is other bytes, so it has another identity.
    let small = TestMedia::default().image_with_id("logo", "logo#2", 2, 2, BLUE.repeat(4));
    for (frame, media, color) in [(0, &large, RED), (1, &large, RED), (2, &small, BLUE)] {
        let pixels = render(&mut renderer, &composition, f64::from(frame), media).rgba;
        reference.release_resources();
        let expected = render(&mut reference, &composition, f64::from(frame), media).rgba;
        assert!(pixels == expected, "frame {frame}");
        assert_eq!(pixel(&pixels, 9, 1), color, "frame {frame}");
        // Only the 8 × 8 image reaches this far.
        let far = if color == RED { RED } else { [0; 4] };
        assert_eq!(pixel(&pixels, 12, 4), far, "frame {frame}");
    }
}

#[test]
fn an_image_a_switch_picks_by_frame_shows_its_pick() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    let media = TestMedia::default()
        .image("red", 8, 8, [255, 0, 0, 255].repeat(64))
        .image("blue", 8, 8, [0, 0, 255, 255].repeat(64));
    let composition: Composition = canvas(vec![
        json!({ "id": 5, "type": "media_in", "params": { "source": "red" } }),
        json!({ "id": 6, "type": "media_in", "params": { "source": "blue" } }),
        json!({ "id": 1, "type": "switch", "params": { "selected_layer": "=if(frame % 2 < 1, 0, 1)" },
            "in": { "layers": [5, 6] } }),
        json!({ "id": 2, "type": "transform", "in": { "source": 1 },
            "params": { "translate_x": 8 } }),
        square(3, json!("=vec2(frame * 2, 10)"), 4, [30, 220, 60, 255]),
        merge(4, &[2, 3]),
    ])
    .into();
    for frame in 0..4 {
        let pixels = render(&mut renderer, &composition, f64::from(frame), &media).rgba;
        reference.release_resources();
        let expected = render(&mut reference, &composition, f64::from(frame), &media).rgba;
        assert!(pixels == expected, "frame {frame}");
        let color = if frame % 2 == 0 {
            [255, 0, 0, 255]
        } else {
            [0, 0, 255, 255]
        };
        assert_eq!(pixel(&pixels, 12, 4), color, "frame {frame}");
    }
}

#[test]
fn only_sources_a_kept_output_read_drop_what_is_kept_when_they_change() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    // The image is kept while the switch picks the same one, and the text all along.
    let composition: Composition = canvas(vec![
        json!({ "id": 5, "type": "media_in", "params": { "source": "a" } }),
        json!({ "id": 6, "type": "media_in", "params": { "source": "b" } }),
        json!({ "id": 1, "type": "switch", "params": { "selected_layer": "=if(frame < 3, 0, 1)" },
            "in": { "layers": [5, 6] } }),
        json!({ "id": 2, "type": "text", "params": {
            "content": "Kept", "font_family": "Inter", "font_size": 8, "position": [12, 2]
        } }),
        square(3, json!("=vec2(frame * 2, 10)"), 4, [30, 220, 60, 255]),
        merge(4, &[1, 2, 3]),
    ])
    .into();
    // Clones share the text session, so only the identities below differ between them.
    let fonts = TestMedia::default().font("Inter", "kept-inter:1", INTER.to_vec());
    let images = |a: (&str, [u8; 4]), b: (&str, [u8; 4])| {
        let image = |media: TestMedia, source, (id, color): (&str, [u8; 4])| {
            media.image_with_id(source, id, 8, 8, color.repeat(64))
        };
        image(image(fonts.clone(), "a", a), "b", b)
    };
    let first = images(("a#1", RED), ("b#1", BLUE));
    let a_changed = images(("a#2", GREEN), ("b#1", BLUE));
    let b_changed = images(("a#2", GREEN), ("b#2", GREEN));
    let font_changed = b_changed
        .clone()
        .font("Inter", "kept-inter:2", INTER.to_vec());
    for (frame, media, color, dropped) in [
        (0, &first, RED, true),
        (1, &first, RED, false),
        // The image of `b` replaces the one of `a`, but the switch can pick `a` again, so what is
        // kept still depends on it.
        (3, &first, BLUE, false),
        (4, &a_changed, BLUE, true),
        (5, &b_changed, GREEN, true),
        (6, &b_changed, GREEN, false),
        (7, &font_changed, GREEN, true),
    ] {
        let skipped = renderer.skipped_pass_count();
        let pixels = render(&mut renderer, &composition, f64::from(frame), media).rgba;
        reference.release_resources();
        let expected = render(&mut reference, &composition, f64::from(frame), media).rgba;
        assert!(pixels == expected, "frame {frame}");
        assert_eq!(pixel(&pixels, 2, 2), color, "frame {frame}");
        let kept = renderer.skipped_pass_count() > skipped;
        assert_eq!(kept, !dropped, "frame {frame}");
    }
}

#[test]
fn an_image_read_through_doubled_merges_is_noted_once_by_each_output() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    // Each merge reads the one before it twice.
    let mut nodes = vec![json!({ "id": 1, "type": "media_in", "params": { "source": "logo" } })];
    for id in 2..18 {
        nodes.push(
            json!({ "id": id, "type": "merge", "in": { "base": id - 1, "overlay": id - 1 } }),
        );
    }
    nodes.push(square(
        30,
        json!("=vec2(frame * 2, 10)"),
        4,
        [30, 220, 60, 255],
    ));
    nodes.push(merge(31, &[17, 30]));
    let composition: Composition = canvas(nodes).into();
    let (red, blue) = (image("logo", "logo#1", RED), image("logo", "logo#2", BLUE));
    for (frame, media, color, kept) in [
        (0, &red, RED, false),
        (1, &red, RED, true),
        (2, &blue, BLUE, false),
    ] {
        let skipped = renderer.skipped_pass_count();
        let pixels = render(&mut renderer, &composition, f64::from(frame), media).rgba;
        reference.release_resources();
        let expected = render(&mut reference, &composition, f64::from(frame), media).rgba;
        assert!(pixels == expected, "frame {frame}");
        assert_eq!(pixel(&pixels, 2, 2), color, "frame {frame}");
        assert_eq!(
            renderer.skipped_pass_count() > skipped,
            kept,
            "frame {frame}"
        );
        if !kept {
            // The image, the 16 merges, the multimerge and the output each note it once.
            assert_eq!(renderer.recorded_source_reads(), 19, "frame {frame}");
        }
    }
}

/// `static_under_animated` with the static square placed by `position`.
fn static_square_at(position: Value) -> Composition {
    canvas(vec![
        background(1, [200, 30, 30, 255]),
        square(2, position, 8, [20, 40, 220, 255]),
        merge(3, &[1, 2]),
        square(4, json!("=vec2(frame * 2, 6)"), 4, [30, 220, 60, 255]),
        merge(5, &[3, 4]),
    ])
    .into()
}

#[test]
fn a_layer_whose_expressions_do_not_read_the_frame_is_kept() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    let mut literal = gpu.renderer();
    let composition = static_square_at(json!("=vec2(max(4, 2), 4)"));
    let kept = static_square_at(json!([4, 4]));
    for frame in 0..3 {
        let pixels = at(&mut renderer, &composition, f64::from(frame));
        assert!(pixels == uncached(&mut reference, &composition, f64::from(frame)));
        assert_eq!(pixel(&pixels, 8, 11), [20, 40, 220, 255], "frame {frame}");
        at(&mut literal, &kept, f64::from(frame));
        assert_eq!(
            renderer.recorded_pass_count(),
            literal.recorded_pass_count(),
            "frame {frame}"
        );
    }
}

/// The position of a square at [4, 4] that jumps to [12, 4] at frame `at`.
fn held_jump(at: f64) -> Value {
    json!(format!(
        "=keyframes(frame, 'hold', key(0, vec2(4, 4)), key({at}, vec2(12, 4)))"
    ))
}

#[test]
fn a_layer_is_kept_while_the_values_of_its_expressions_hold() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    let mut literal = gpu.renderer();
    let composition = static_square_at(held_jump(3.0));
    let kept = static_square_at(json!([4, 4]));
    for frame in 0..6 {
        let pixels = at(&mut renderer, &composition, f64::from(frame));
        let expected = uncached(&mut reference, &composition, f64::from(frame));
        assert!(pixels == expected, "frame {frame}");
        at(&mut literal, &kept, f64::from(frame));
        let (passes, kept_passes) = (
            renderer.recorded_pass_count(),
            literal.recorded_pass_count(),
        );
        if frame == 3 {
            assert!(passes > kept_passes, "the square jumps at frame 3");
        } else {
            assert_eq!(passes, kept_passes, "frame {frame}");
        }
    }
}

#[test]
fn a_switch_is_kept_while_its_selected_layer_holds_whatever_the_others_do() {
    let moving = || square(7, json!("=vec2(frame * 2, 12)"), 4, [240, 240, 40, 255]);
    let raster = canvas(vec![
        background(1, [200, 30, 30, 255]),
        square(2, json!([4, 4]), 8, [20, 40, 220, 255]),
        moving(),
        json!({ "id": 6, "type": "switch", "in": { "layers": [2, 7] } }),
        merge(3, &[1, 6]),
        square(4, json!("=vec2(frame * 2, 6)"), 4, [30, 220, 60, 255]),
        merge(5, &[3, 4]),
    ]);
    let drawing = canvas(vec![
        background(1, [200, 30, 30, 255]),
        json!({ "id": 20, "type": "shape_2d", "params": { "position": [4, 4], "width": 8, "height": 8 } }),
        json!({ "id": 21, "type": "fill_2d", "params": { "paint": [20, 40, 220, 255] }, "in": { "geometry": 20 } }),
        json!({ "id": 22, "type": "shape_2d", "params": { "position": "=vec2(frame * 2, 12)", "width": 4, "height": 4 } }),
        json!({ "id": 23, "type": "fill_2d", "params": { "paint": [240, 240, 40, 255] }, "in": { "geometry": 22 } }),
        json!({ "id": 24, "type": "switch_2d", "in": { "drawings": [21, 23] } }),
        json!({ "id": 2, "type": "render_2d", "in": { "drawing": 24 } }),
        merge(3, &[1, 2]),
        square(4, json!("=vec2(frame * 2, 6)"), 4, [30, 220, 60, 255]),
        merge(5, &[3, 4]),
    ]);
    let gpu = gpu();
    let media = TestMedia::default();
    for (name, scene) in [("switch", raster), ("switch_2d", drawing)] {
        let composition: Composition = scene.into();
        let (mut renderer, mut literal) = (gpu.renderer(), gpu.renderer());
        let kept = static_square_at(json!([4, 4]));
        for frame in 0..4 {
            for (renderer, composition) in [(&mut renderer, &composition), (&mut literal, &kept)] {
                renderer
                    .render(composition, f64::from(frame), &media, RenderTarget::Owned)
                    .unwrap();
            }
            assert_eq!(
                renderer.recorded_pass_count(),
                literal.recorded_pass_count(),
                "{name} at frame {frame}"
            );
        }
    }
}

#[test]
fn a_held_value_is_kept_only_while_the_shutter_sees_it_hold() {
    // The shutter around frame 2 sees the jump at 2.2, and frame 2 itself doesn't.
    let jump = held_jump(2.2);
    let analytic = canvas(vec![
        background(1, [200, 30, 30, 255]),
        square(7, json!([4, 4]), 8, [20, 40, 220, 255]),
        json!({ "id": 2, "type": "transform", "in": { "source": 7 }, "params": {
            "translate_x": "=keyframes(frame, 'hold', key(0, 0), key(2.2, 8))", "motion_blur": 180
        } }),
        merge(3, &[1, 2]),
        square(4, json!("=vec2(frame * 2, 6)"), 4, [30, 220, 60, 255]),
        merge(5, &[3, 4]),
    ]);
    let sampled = canvas(vec![
        background(1, [200, 30, 30, 255]),
        square(2, jump.clone(), 8, [20, 40, 220, 255]),
        merge(3, &[1, 2]),
        json!({ "id": 6, "type": "motion_blur", "in": { "source": 3 } }),
        square(4, json!("=vec2(frame * 2, 6)"), 4, [30, 220, 60, 255]),
        merge(5, &[6, 4]),
    ]);
    let gpu = gpu();
    for (name, scene) in [("analytic", analytic), ("sampled", sampled)] {
        let composition: Composition = scene.into();
        let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
        for frame in [0.0, 1.0, 2.0, 2.5, 3.0, 4.0] {
            let pixels = at(&mut renderer, &composition, frame);
            let expected = uncached(&mut reference, &composition, frame);
            assert!(pixels == expected, "{name} at frame {frame}");
        }
    }
}

#[test]
fn a_full_frame_copy_is_not_read_after_its_output_is_drawn_again() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    reference.set_static_output_reuse(false);
    let composition: Composition = canvas(vec![
        square(
            1,
            json!("=vec2(2 + max(0, frame - 1) * 4, 2)"),
            4,
            [255, 0, 0, 255],
        ),
        json!({
            "id": 2, "type": "resize", "in": {"source": 1},
            "params": {"width": 32, "height": 16}
        }),
    ])
    .into();
    for frame in [0.0, 1.0, 2.0, 3.0] {
        let actual = at(&mut renderer, &composition, frame);
        let expected = uncached(&mut reference, &composition, frame);
        assert!(actual == expected, "frame {frame}");
    }
}

#[test]
fn text_that_gives_zero_then_negative_zero_is_drawn_again() {
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    reference.set_static_output_reuse(false);
    let composition: Composition = canvas(vec![json!({
        "id": 1, "type": "text", "params": {
            "content": "=if(frame < 2, 0, -0)",
            "font_size": 12, "position": [2, 2]
        }
    })])
    .into();
    for frame in [0.0, 1.0, 2.0, 0.0] {
        let actual = at(&mut renderer, &composition, frame);
        let expected = uncached(&mut reference, &composition, frame);
        assert!(actual == expected, "frame {frame}");
    }
}

#[test]
fn a_held_clip_whose_props_differ_between_blur_samples_is_drawn_for_each() {
    let composition = lumen_engine::json::parse_value(&json!({
        "timeline": {"fps": 10, "duration_frames": 10},
        "render_settings": {"width": 4, "height": 4},
        "compositions": {"tile": {
            "timeline": {"fps": 10, "duration_frames": 1},
            "render_settings": {"width": 4, "height": 4},
            "props": {"g": {"type": "number", "default": 0}},
            "nodes": [
                {"id": 1, "type": "background", "params": {"paint": "=rgba(prop('g'), 0, 0, 255)"}},
                {"id": 2, "type": "media_output"}
            ],
            "connections": [{"from_node": 1, "to_node": 2, "to_port": "source"}]
        }},
        "nodes": [
            {"id": 1, "type": "clip", "params": {
                "composition": "tile", "on_end": "hold", "props": {"g": "=frame * 60"}
            }},
            {"id": 2, "type": "motion_blur"},
            {"id": 3, "type": "media_output"}
        ],
        "connections": [
            {"from_node": 1, "to_node": 2, "to_port": "source"},
            {"from_node": 2, "to_node": 3, "to_port": "source"}
        ]
    }))
    .unwrap();
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    reference.set_static_output_reuse(false);
    for frame in [2.0, 3.0] {
        let actual = at(&mut renderer, &composition, frame);
        let expected = uncached(&mut reference, &composition, frame);
        assert!(actual == expected, "frame {frame}");
    }
}

#[test]
fn params_that_hold_are_not_evaluated_again_while_their_output_is_kept() {
    let layers = |position: Value| -> Composition {
        canvas(vec![
            background(1, [200, 30, 30, 255]),
            square(2, position, 8, [20, 40, 220, 255]),
            merge(3, &[1, 2]),
        ])
        .into()
    };
    let composition = layers(json!(
        "=tween(vec2(4, 4), vec2(12, 4), 20, 4, 'out_expo') + vec2(clamp(frame - 30, 0, 1), 0)"
    ));
    let kept = layers(json!([4, 4]));
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    let mut literal = gpu.renderer();
    at(&mut renderer, &composition, 0.0);
    at(&mut literal, &kept, 0.0);
    for frame in 1..6 {
        let evaluations = evaluation_count();
        let pixels = at(&mut renderer, &composition, f64::from(frame));
        assert_eq!(evaluation_count(), evaluations, "frame {frame}");
        let expected = uncached(&mut reference, &composition, f64::from(frame));
        assert!(pixels == expected, "frame {frame}");
        at(&mut literal, &kept, f64::from(frame));
        assert_eq!(
            renderer.recorded_pass_count(),
            literal.recorded_pass_count(),
            "frame {frame}"
        );
    }
}

#[test]
fn a_template_read_with_other_props_in_one_frame_gets_their_values() {
    // The blur's samples around frame 2.5 give the clip both props, each of which holds.
    let composition = lumen_engine::json::parse_value(&json!({
        "timeline": {"fps": 10, "duration_frames": 10},
        "render_settings": {"width": 4, "height": 4},
        "compositions": {"tile": {
            "timeline": {"fps": 10, "duration_frames": 1},
            "render_settings": {"width": 4, "height": 4},
            "props": {"g": {"type": "number", "default": 0}},
            "nodes": [
                {"id": 1, "type": "background", "params": {
                    "paint": "=rgba(prop('g'), tween(0, 255, 4, 2), 0, 255)"
                }},
                {"id": 2, "type": "media_output"}
            ],
            "connections": [{"from_node": 1, "to_node": 2, "to_port": "source"}]
        }},
        "nodes": [
            {"id": 1, "type": "clip", "params": {
                "composition": "tile", "on_end": "hold",
                "props": {"g": "=if(frame < 2.5, 40, 200)"}
            }},
            {"id": 2, "type": "motion_blur"},
            {"id": 3, "type": "media_output"}
        ],
        "connections": [
            {"from_node": 1, "to_node": 2, "to_port": "source"},
            {"from_node": 2, "to_node": 3, "to_port": "source"}
        ]
    }))
    .unwrap();
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    reference.set_static_output_reuse(false);
    for frame in [1.0, 2.0, 2.5, 3.0, 2.0, 5.0] {
        let actual = at(&mut renderer, &composition, frame);
        let expected = uncached(&mut reference, &composition, frame);
        assert!(actual == expected, "frame {frame}");
    }
}

#[test]
fn a_node_evaluates_again_only_its_moving_param_and_binds_with_the_values_found() {
    let composition: Composition = canvas(vec![
        background(1, [200, 30, 30, 255]),
        json!(filled_shape(
            2,
            json!({
                "position": "=vec2(frame, 4)",
                "width": "=tween(8, 4, 40, 4)",
                "height": "=tween(8, 4, 40, 4, 'out_expo')"
            }),
            json!({ "paint": "=rgba(20, 40, tween(220, 0, 40, 4), 255)" }),
        )),
        merge(3, &[1, 2]),
    ])
    .into();
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    at(&mut renderer, &composition, 0.0);
    for frame in 1..6 {
        let evaluations = evaluation_count();
        let pixels = at(&mut renderer, &composition, f64::from(frame));
        // The position, at the next frame, where retention looks to see whether the square holds.
        // This frame's was found then, and both retention and the square's bind reuse it.
        assert_eq!(evaluation_count() - evaluations, 1, "frame {frame}");
        let expected = uncached(&mut reference, &composition, f64::from(frame));
        assert!(pixels == expected, "frame {frame}");
    }
}

#[test]
fn a_kept_output_replaced_in_a_frame_that_read_it_renders_as_that_frame_alone() {
    // From frame 1 the time remap reads transform 2 at frame 5, where it moves, after this frame
    // has read it as kept; the blur draws a layer of its own size every frame.
    let composition: Composition = canvas(vec![
        square(1, json!([2, 2]), 6, [255, 204, 0, 255]),
        json!({ "id": 2, "type": "transform", "in": { "source": 1 },
            "params": { "translate_x": "=if(frame < 5, 0, 1)" } }),
        json!({ "id": 3, "type": "time_remap", "in": { "source": 2 },
            "params": { "frame": "=frame + 4" } }),
        json!({ "id": 4, "type": "transform", "in": { "source": 3 },
            "params": { "translate_x": 16 } }),
        square(5, json!([2, 10]), 4, [0, 0, 0, 255]),
        json!({ "id": 6, "type": "blur", "in": { "source": 5 },
            "params": { "radius": "=frame % 3 + 1" } }),
        merge(7, &[2, 4, 6]),
    ])
    .into();
    let gpu = gpu();
    let (mut renderer, mut reference) = (gpu.renderer(), gpu.renderer());
    for frame in 0..4 {
        let actual = at(&mut renderer, &composition, f64::from(frame));
        let expected = uncached(&mut reference, &composition, f64::from(frame));
        assert!(actual == expected, "frame {frame}");
    }
}

#[test]
fn a_slot_kept_again_at_each_sample_of_a_motion_blur_frees_what_each_sample_replaced() {
    // The time remap spreads the samples four frames or more apart, where the transform moves,
    // and the transform holds still between neighbouring frames, so each sample keeps it in
    // place of the last.
    let peak = |samples: i64| {
        let composition: Composition = scene(
            CANVAS,
            json!([
                square(1, json!([2, 2]), 12, [255, 204, 0, 255]),
                { "id": 2, "type": "transform", "in": { "source": 1 },
                    "params": { "translate_x": "=floor(frame / 4) / 256" } },
                { "id": 3, "type": "time_remap", "in": { "source": 2 },
                    "params": { "frame": "=frame * 1024" } },
                { "id": 4, "type": "motion_blur", "in": { "source": 3 },
                    "params": { "samples": samples, "shutter": 360 } },
            ]),
        )
        .frames(2048)
        .into();
        let mut renderer = gpu().renderer();
        at(&mut renderer, &composition, 1.0);
        renderer.frame_graph_stats().recorder.peak_frame_bytes
    };
    let (few, many) = (peak(4), peak(64));
    assert!(many == few, "{many} bytes at 64 samples, {few} at 4");
}
