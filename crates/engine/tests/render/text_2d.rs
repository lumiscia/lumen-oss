//! `text_2d`: glyph outlines styled by the drawing nodes and drawn by a `render_2d`.

use lumen_engine::{composition::Composition, gpu::RenderTarget};
use serde_json::{Value, json};

use crate::support::{Frame, TestMedia, gpu, render, scene};

const INTER: &[u8] = include_bytes!("../../../text/assets/inter/InterVariable-Latin.ttf");
const SIZE: (u32, u32) = (320, 96);

fn media() -> TestMedia {
    TestMedia::default().font("Inter", "text-inter", INTER.to_vec())
}

/// `text` filled white by a `fill_2d`, with the `text_2d` params `text`.
fn filled(text: Value) -> Value {
    json!([
        { "id": 1, "type": "text_2d", "params": text },
        { "id": 2, "type": "fill_2d", "params": { "paint": [255, 255, 255, 255] }, "in": { "geometry": 1 } },
        { "id": 3, "type": "render_2d", "in": { "drawing": 2 } },
    ])
}

/// Each pixel's alpha.
fn coverage(frame: &Frame) -> Vec<f64> {
    frame
        .rgba
        .chunks(4)
        .map(|pixel| f64::from(pixel[3]) / 255.0)
        .collect()
}

#[test]
fn filled_text_covers_what_a_text_node_does() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    let media = media();
    // Inter's variable outlines overlap where strokes join, as in `E`, `H` and `A`, which the
    // even-odd rule would leave as holes.
    for (family, content) in [("Roboto", "Lumen gyre"), ("Inter", "HEAT kfx")] {
        let text = json!({
            "content": content, "font_family": family, "font_size": 64, "position": [12, 10],
        });
        let outlined = render(
            &mut renderer,
            &scene(SIZE, filled(text.clone())).into(),
            0.0,
            &media,
        );
        let mut params = text;
        params["color"] = json!([255, 255, 255, 255]);
        let reference = render(
            &mut renderer,
            &scene(SIZE, json!([{ "id": 1, "type": "text", "params": params }])).into(),
            0.0,
            &media,
        );
        let (outlined, reference) = (coverage(&outlined), coverage(&reference));
        let total: f64 = reference.iter().sum();
        let differing: f64 = outlined
            .iter()
            .zip(&reference)
            .map(|(a, b)| (a - b).abs())
            .sum();
        let worst = outlined
            .iter()
            .zip(&reference)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        // Antialiasing differs along the edges; a glyph out of place, or a hole, differs by
        // whole pixels.
        assert!(total > 2000.0, "{family}: the text covers {total} pixels");
        assert!(
            differing < 0.04 * total,
            "{family}: coverage differs by {differing} of {total} pixels"
        );
        assert!(worst < 0.6, "{family}: a pixel differs by {worst}");
    }
}

#[test]
fn one_text_feeds_several_styles_and_is_shaped_once() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    let media = TestMedia::default();
    let composition = |content: &str| -> Composition {
        scene(
            SIZE,
            json!([
                { "id": 1, "type": "text_2d", "params": { "content": content, "font_size": 72, "position": [12, 8] } },
                { "id": 2, "type": "fill_2d", "params": { "paint": [255, 255, 255, 255] }, "in": { "geometry": 1 } },
                { "id": 3, "type": "stroke_2d", "params": { "paint": [255, 0, 0, 255], "width": "=2 + frame" }, "in": { "geometry": 1 } },
                { "id": 4, "type": "stroke_2d", "params": { "paint": [0, 0, 255, 255], "width": 3, "dash": [6, 3] }, "in": { "geometry": 5 } },
                { "id": 5, "type": "offset_2d", "params": { "offset": 6 }, "in": { "geometry": 1 } },
                { "id": 6, "type": "merge_2d", "in": { "drawings": [4, 2, 3] } },
                { "id": 7, "type": "render_2d", "in": { "drawing": 6 } },
            ]),
        )
        .frames(4)
        .into()
    };
    let title = composition("Title");
    for at in [0.0, 1.0, 2.0] {
        let frame = render(&mut renderer, &title, at, &media);
        let red = frame
            .rgba
            .chunks(4)
            .filter(|pixel| pixel[0] > 200 && pixel[1] < 60)
            .count();
        let blue = frame
            .rgba
            .chunks(4)
            .filter(|pixel| pixel[2] > 200 && pixel[0] < 60)
            .count();
        assert!(
            red > 100 && blue > 100,
            "frame {at}: {red} red, {blue} blue"
        );
    }
    assert_eq!(renderer.text_2d_shapes(), 1, "the text is shaped once");
    render(&mut renderer, &composition("Titles"), 0.0, &media);
    assert_eq!(renderer.text_2d_shapes(), 2, "new text is shaped again");
}

#[test]
fn moving_text_is_shaped_and_built_once() {
    let gpu = gpu();
    let media = TestMedia::default();
    let filled_text = |position: Value| {
        json!([
            { "id": 1, "type": "text_2d", "params": { "content": "Moving", "font_size": 48, "position": position } },
            { "id": 2, "type": "fill_2d", "params": { "paint": [255, 255, 255, 255] }, "in": { "geometry": 1 } },
        ])
    };
    let mut by_position = filled_text(json!("=vec2(12 + 9 * frame, 20)"));
    by_position
        .as_array_mut()
        .unwrap()
        .push(json!({ "id": 3, "type": "render_2d", "in": { "drawing": 2 } }));
    let mut by_merge = filled_text(json!([12, 20]));
    by_merge.as_array_mut().unwrap().extend([
        json!({ "id": 4, "type": "merge_2d", "params": { "position": "=vec2(9 * frame, 3 * frame)" }, "in": { "drawings": [2] } }),
        json!({ "id": 3, "type": "render_2d", "in": { "drawing": 4 } }),
    ]);
    let mut renderer = gpu.renderer();
    for nodes in [by_position, by_merge] {
        let composition: Composition = scene(SIZE, nodes).frames(4).into();
        render(&mut renderer, &composition, 0.0, &media);
        let (shaped, built) = (renderer.text_2d_shapes(), renderer.render_2d_paths_built());
        let frames: Vec<Frame> = [1.0, 2.0, 3.0]
            .map(|at| render(&mut renderer, &composition, at, &media))
            .into();
        assert_eq!(renderer.text_2d_shapes(), shaped, "the text is shaped once");
        assert_eq!(
            renderer.render_2d_paths_built(),
            built,
            "moving the text keeps its paths"
        );
        assert_ne!(frames[0].rgba, frames[2].rgba, "the text moves");
        for frame in [&frames[0], &frames[2]] {
            let fresh = render(&mut gpu.renderer(), &composition, frame.at, &media);
            assert!(
                frame.rgba == fresh.rgba,
                "frame {} differs from a fresh render of it",
                frame.at
            );
        }
    }
}

#[test]
fn turning_text_under_a_stretch_matches_a_fresh_render() {
    let gpu = gpu();
    let media = TestMedia::default();
    let composition: Composition = scene(
        (800, 400),
        json!([
            { "id": 1, "type": "text_2d", "params": { "content": "Moving", "font_size": 48, "position": [180, 130], "rotation": "=1 + frame" } },
            { "id": 2, "type": "fill_2d", "params": { "paint": [255, 255, 255, 255] }, "in": { "geometry": 1 } },
            { "id": 4, "type": "merge_2d", "params": { "scale": [2, 1] }, "in": { "drawings": [2] } },
            { "id": 3, "type": "render_2d", "in": { "drawing": 4 } },
        ]),
    )
    .frames(2)
    .into();
    let mut renderer = gpu.renderer();
    render(&mut renderer, &composition, 0.0, &media);
    let frame = render(&mut renderer, &composition, 1.0, &media);
    let fresh = render(&mut gpu.renderer(), &composition, 1.0, &media);
    assert!(
        frame.rgba == fresh.rgba,
        "the turned outline is built again"
    );
}

#[test]
fn text_past_its_limits_is_a_render_error() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    renderer.set_max_text_glyphs(4);
    let media = TestMedia::default();
    let text = |params: Value| -> Composition { scene(SIZE, filled(params)).into() };
    // Whitespace is not drawn, so it does not count toward the limit.
    render(
        &mut renderer,
        &text(json!({ "content": "ab  cd" })),
        0.0,
        &media,
    );
    let mut error = |params: Value| {
        renderer
            .render(&text(params), 0.0, &media, RenderTarget::Owned)
            .expect_err("the text is past a limit")
            .to_string()
    };
    let glyphs = error(json!({ "content": "abcde" }));
    assert!(
        glyphs.contains("text_2d node 1")
            && glyphs.contains("text outlines 5 glyphs, more than the limit of 4"),
        "{glyphs}"
    );
    let size = error(json!({ "content": "a", "font_size": "=1e300" }));
    assert!(
        size.contains("text_2d node 1") && size.contains("`font_size` must be at most"),
        "{size}"
    );
}

#[test]
fn baseline_alignment_puts_fonts_of_different_metrics_on_one_baseline() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    let media = media();
    // The bottom row of an `H`, which has no descender, from `y`.
    let mut bottom = |family: &str, alignment: &str, y: u32| {
        let text = json!({
            "content": "H", "font_family": family, "font_size": 300,
            "position": [20, y], "alignment_vertical": alignment,
        });
        let frame = render(
            &mut renderer,
            &scene((320, 400), filled(text)).into(),
            0.0,
            &media,
        );
        (0..frame.height)
            .rev()
            .find(|&y| (0..frame.width).any(|x| frame.pixel(x, y)[3] > 128))
            .expect("the `H` is drawn")
    };
    // Inter and Roboto have different ascents and descents, so `top` lets their baselines part.
    let (inter, roboto) = (bottom("Inter", "top", 20), bottom("Roboto", "top", 20));
    assert!(inter.abs_diff(roboto) >= 4, "top: {inter} and {roboto}");
    let (inter, roboto) = (
        bottom("Inter", "baseline", 300),
        bottom("Roboto", "baseline", 300),
    );
    assert!(
        inter.abs_diff(roboto) <= 1,
        "baseline: {inter} and {roboto}"
    );
    assert!(inter.abs_diff(300) <= 1, "the baseline is at 300: {inter}");
}

#[test]
fn text_and_text_2d_put_the_point_their_alignment_names_at_position() {
    let gpu = gpu();
    let mut renderer = gpu.renderer();
    let media = media();
    // The first column with ink in `rows`, and the one past the last.
    let ink = |frame: &Frame, rows: std::ops::Range<u32>| {
        let columns = (0..frame.width)
            .filter(|&x| rows.clone().any(|y| frame.pixel(x, y)[3] > 128))
            .map(f64::from);
        let first = columns.clone().fold(f64::INFINITY, f64::min);
        [first, columns.fold(f64::NEG_INFINITY, f64::max) + 1.0]
    };
    for max_width in [0, 200] {
        for (alignment, anchor) in [("center", 0.5), ("right", 1.0)] {
            let params = json!({
                "content": "HHHH\nH", "font_family": "Inter", "font_size": 32,
                "position": [160, 8], "max_width": max_width, "alignment_horizontal": alignment,
            });
            let mut text = params.clone();
            text["color"] = json!([255, 255, 255, 255]);
            let frames = [
                scene(SIZE, json!([{ "id": 1, "type": "text", "params": text }])),
                scene(SIZE, filled(params)),
            ]
            .map(|scene| render(&mut renderer, &scene.into(), 0.0, &media));
            for frame in &frames {
                // An `H` sits within its advance by a side bearing of about 2 px.
                for rows in [0..46, 46..SIZE.1] {
                    let [first, last] = ink(frame, rows.clone());
                    let at = first + anchor * (last - first);
                    assert!(
                        (at - 160.0).abs() <= 3.0,
                        "{alignment}, max_width {max_width}, rows {rows:?}: ink {first}..{last}"
                    );
                }
            }
        }
    }
}
