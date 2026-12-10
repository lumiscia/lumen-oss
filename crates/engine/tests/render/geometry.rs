//! Drawn shapes and paths, transforms, sampling, crop and resize against hand-computed pixels and
//! independent geometry: supersampled outlines and exact ellipse distances.

use std::f64::consts::{PI, TAU};

use serde_json::{Map, Value, json};

use crate::color::{light, srgb8};
use crate::support::{
    BLACK, BLUE, CLEAR, Case, Expect, Frame, GREEN, RED, Scene, TestMedia, WHITE, check, gpu,
    render, scene,
};

/// The nodes of one outline drawn into `render_2d` 1. `params` holds, flat, the `shape_2d` or
/// `path_2d` params of `kind`, the fill's (`fill_enabled`, default on, `fill_paint`, `feather`
/// and `offset`, which grows the fill alone), the stroke's (`stroke_enabled`, default off, and
/// `stroke_paint`, `stroke_width`, `trim_*` and `stroke_dash*`) and an `opacity` for both.
fn outline_nodes(kind: &str, params: Value) -> Vec<Value> {
    let mut params = params.as_object().unwrap().clone();
    let mut take = |keys: &[(&str, &str)]| -> Map<String, Value> {
        keys.iter()
            .filter_map(|(from, to)| Some((to.to_string(), params.remove(*from)?)))
            .collect()
    };
    let outline_keys: &[(&str, &str)] = match kind {
        "shape" => &[
            ("geometry_kind", "geometry_kind"),
            ("width", "width"),
            ("height", "height"),
            ("border_radius", "border_radius"),
        ],
        _ => &[("data", "data")],
    };
    let mut geometry = take(outline_keys);
    geometry.extend(take(&[
        ("position", "position"),
        ("scale", "scale"),
        ("rotation", "rotation"),
        ("anchor", "anchor"),
    ]));
    let mut fill = take(&[("fill_paint", "paint"), ("feather", "feather")]);
    let mut stroke = take(&[
        ("stroke_paint", "paint"),
        ("stroke_width", "width"),
        ("trim_start", "trim_start"),
        ("trim_end", "trim_end"),
        ("stroke_dash", "dash"),
        ("stroke_dash_offset", "dash_offset"),
        ("cap", "cap"),
        ("join", "join"),
        ("miter_limit", "miter_limit"),
    ]);
    let enabled = |params: &mut Map<String, Value>, key: &str, default: bool| {
        params
            .remove(key)
            .map_or(default, |value| value.as_bool().unwrap())
    };
    let (fill_enabled, stroke_enabled) = (
        enabled(&mut params, "fill_enabled", true),
        enabled(&mut params, "stroke_enabled", false),
    );
    if let Some(opacity) = params.remove("opacity") {
        fill.insert("opacity".into(), opacity.clone());
        stroke.insert("opacity".into(), opacity);
    }
    let offset = params.remove("offset");
    assert!(params.is_empty(), "unhandled params {params:?}");

    let mut nodes = vec![json!({ "id": 10, "type": format!("{kind}_2d"), "params": geometry })];
    let mut fill_geometry = 10;
    if let Some(offset) = offset {
        nodes.push(json!({ "id": 11, "type": "offset_2d", "params": { "offset": offset }, "in": { "geometry": 10 } }));
        fill_geometry = 11;
    }
    let mut drawings = Vec::new();
    if fill_enabled {
        nodes.push(json!({ "id": 12, "type": "fill_2d", "params": fill, "in": { "geometry": fill_geometry } }));
        drawings.push(12);
    }
    if stroke_enabled {
        nodes.push(
            json!({ "id": 13, "type": "stroke_2d", "params": stroke, "in": { "geometry": 10 } }),
        );
        drawings.push(13);
    }
    nodes.push(json!({ "id": 14, "type": "merge_2d", "in": { "drawings": drawings } }));
    nodes.push(json!({ "id": 1, "type": "render_2d", "in": { "drawing": 14 } }));
    nodes
}

fn shape(size: (u32, u32), params: Value) -> Scene {
    scene(size, json!(outline_nodes("shape", params)))
}

fn path(size: (u32, u32), params: Value) -> Scene {
    scene(size, json!(outline_nodes("path", params)))
}

/// `params` with the fields of `more` added over them.
fn with(mut params: Value, more: Value) -> Value {
    params
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    params
}

fn pixels(frame: &Frame) -> impl Iterator<Item = &[u8; 4]> {
    frame.rgba.as_chunks::<4>().0.iter()
}

fn alpha_of(frame: &Frame, x: usize, y: usize) -> u8 {
    frame.pixel(x as u32, y as u32)[3]
}

/// The largest difference between each pixel's alpha and `expected(x, y)`, and where it is.
fn max_alpha_error(frame: &Frame, expected: impl Fn(usize, usize) -> u8) -> (u8, (usize, usize)) {
    let width = frame.width as usize;
    let (error, index) = pixels(frame)
        .enumerate()
        .map(|(index, pixel)| {
            (
                pixel[3].abs_diff(expected(index % width, index / width)),
                index,
            )
        })
        .max()
        .unwrap();
    (error, (index % width, index / width))
}

fn has_alpha_above(frame: &Frame, limit: u8) -> bool {
    pixels(frame).any(|pixel| pixel[3] > limit)
}

fn shape_coverage() -> Vec<Case> {
    // A line 4 wide that crosses the canvas, with a stroke at width 0 or below it.
    let line = |stroke_width: f64| {
        path(
            (64, 64),
            json!({
                "data": "M 10.5 10.5 L 50.5 10.5", "fill_enabled": false, "stroke_enabled": true,
                "stroke_width": stroke_width
            }),
        )
    };
    let closed = "M 10.3 10.7 L 60.2 20.1 L 30.4 70.6 Z";
    let open = "M 10.3 10.7 L 60.2 20.1 L 30.4 70.6";
    let zero_size = |width: u32, height: u32| {
        shape(
            (8, 4),
            json!({
                "position": [3, 0], "width": width, "height": height, "stroke_enabled": true,
                "stroke_paint": GREEN, "fill_paint": RED
            }),
        )
    };

    let fractional_width = |width: f64| {
        shape(
            (8, 4),
            json!({ "position": [2, 0], "width": width, "height": 4, "fill_paint": RED }),
        )
    };

    let wide = |width: f64| {
        shape(
            (64, 64),
            json!({ "position": [20, 20], "width": width, "height": 30, "fill_paint": RED }),
        )
    };

    vec![
        Case::new(
            "a shape wider than f32 holds to the pixel draws as one 10000000 wide",
            wide(1e12),
            Expect::Matches(wide(1e7).into()),
        )
        .tolerance(0),
        Case::new(
            "a fractional width covers the fraction of its last pixel",
            fractional_width(2.5),
            Expect::Probes(vec![
                (2, 1, RED),
                (3, 1, RED),
                (4, 1, [128, 0, 0, 128]),
                (5, 1, CLEAR),
            ]),
        )
        .tolerance(2),
        Case::new(
            "a width under a pixel draws a pixel wide",
            fractional_width(0.25),
            Expect::Probes(vec![(1, 1, CLEAR), (2, 1, RED), (3, 1, CLEAR)]),
        ),
        Case::new(
            "a fill and stroke at opacity 0 draw nothing",
            path(
                (8, 4),
                json!({
                    "data": "M 1 0 H 7 V 4 H 1 Z", "stroke_enabled": true, "stroke_width": 2,
                    "fill_paint": RED, "stroke_paint": GREEN, "opacity": 0
                }),
            ),
            Expect::Probes(vec![(1, 1, CLEAR), (4, 2, CLEAR), (6, 3, CLEAR)]),
        ),
        Case::new(
            "rounded rectangle clears its corners",
            shape(
                (20, 20),
                json!({
                    "width": 16, "height": 16, "border_radius": 8, "position": [2, 2],
                    "fill_paint": RED
                }),
            ),
            Expect::Probes(vec![
                (10, 10, RED),
                (10, 3, RED),
                (3, 10, RED),
                (16, 10, RED),
                (10, 16, RED),
                (2, 2, CLEAR),
                (17, 2, CLEAR),
                (2, 17, CLEAR),
                (17, 17, CLEAR),
                (0, 0, CLEAR),
                (19, 19, CLEAR),
            ]),
        ),
        Case::new(
            "ellipse fills its inscribed ellipse",
            shape(
                (24, 18),
                json!({
                    "geometry_kind": "ellipse", "width": 20, "height": 10, "position": [2, 4],
                    "fill_paint": GREEN
                }),
            ),
            Expect::Probes(vec![
                (12, 9, GREEN),
                (4, 9, GREEN),
                (19, 9, GREEN),
                (12, 5, GREEN),
                (12, 12, GREEN),
                (2, 4, CLEAR),
                (21, 4, CLEAR),
                (2, 13, CLEAR),
                (21, 13, CLEAR),
                (12, 2, CLEAR),
                (12, 15, CLEAR),
            ]),
        ),
        Case::new("a shape 1 wide and 4 tall draws", zero_size(1, 4), {
            // Half the pixel is stroke, over the fill: half the light of each.
            let half = srgb8(0.5);
            Expect::Probes(vec![
                (3, 1, [half, half, 0, 255]),
                (3, 2, [half, half, 0, 255]),
                (0, 1, CLEAR),
                (6, 1, CLEAR),
            ])
        }),
        Case::new(
            "a shape with no width draws nothing",
            zero_size(0, 4),
            Expect::Uniform(CLEAR),
        ),
        Case::new(
            "a shape with no height draws nothing",
            zero_size(8, 0),
            Expect::Uniform(CLEAR),
        ),
        Case::new(
            "a shape with no size draws nothing",
            zero_size(0, 0),
            Expect::Uniform(CLEAR),
        ),
        Case::new(
            "trimming a path's stroke away leaves its fill whole",
            path(
                (8, 4),
                json!({
                    "data": "M 1.25 0.75 L 6.75 0.75 L 6.75 3.25 L 1.25 3.25 Z",
                    "stroke_enabled": true, "stroke_paint": [255, 0, 0, 255],
                    "stroke_width": 1, "trim_start": "=frame * 0.5",
                    "trim_end": "=1 - frame * 0.5"
                }),
            )
            .frames(2),
            Expect::Custom(Box::new(|frames| {
                // The stroke's top-left corner reaches a quarter into pixel (0, 0).
                let stroked = frames[0].pixel(0, 0);
                assert!(stroked[0] > 0 && stroked[3] > 0, "(0, 0) is {stroked:?}");
                // The pixel centre is 0.25 inside the left edge and 0.25 outside the top one.
                for (x, y, alpha) in [(3, 2, 255), (1, 0, 64), (0, 0, 0)] {
                    let actual = alpha_of(&frames[1], x, y);
                    assert!(actual.abs_diff(alpha) <= 1, "({x}, {y}) is {actual}");
                }
            })),
        )
        .frames([0.0, 1.0]),
        Case::new(
            "an open path fills like the same path closed",
            path((80, 80), json!({ "data": open })),
            Expect::Matches(path((80, 80), json!({ "data": closed })).into()),
        )
        .tolerance(0),
        Case::new(
            "a closed path fills its inside",
            path((80, 80), json!({ "data": closed })),
            Expect::Probes(vec![(34, 34, WHITE), (70, 60, CLEAR), (5, 70, CLEAR)]),
        ),
        Case::new(
            "a closed path antialiases its oblique edges",
            path((80, 80), json!({ "data": closed })),
            Expect::Custom(Box::new(|frames| {
                assert!(partially_covered(&frames[0]) > 0, "no antialiased edge");
            })),
        ),
        Case::new("a stroke 4 wide draws", line(4.0), {
            Expect::Probes(vec![(30, 10, BLACK), (30, 14, CLEAR), (30, 6, CLEAR)])
        }),
        Case::new(
            "a stroke of no width draws nothing",
            line(0.0),
            Expect::Uniform(CLEAR),
        ),
        Case::new(
            "a stroke of negative width draws nothing",
            line(-2.0),
            Expect::Uniform(CLEAR),
        ),
        Case::new(
            "a path stroke under a pixel wide covers its width at a pixel centre",
            path(
                (16, 8),
                json!({
                    "data": "M 2.5 4.5 L 12.5 4.5", "fill_enabled": false, "stroke_enabled": true,
                    "stroke_width": 0.1, "stroke_paint": GREEN
                }),
            ),
            Expect::Probes(vec![(7, 4, [0, 26, 0, 26]), (7, 3, CLEAR), (7, 5, CLEAR)]),
        )
        .tolerance(2),
        Case::new(
            "a shape stroke under a pixel wide covers its width at a pixel centre",
            shape(
                (16, 8),
                json!({
                    "position": [2.5, 0], "width": 8, "height": 8, "fill_enabled": false,
                    "stroke_enabled": true, "stroke_width": 0.1, "stroke_paint": GREEN
                }),
            ),
            Expect::Probes(vec![(2, 4, [0, 26, 0, 26]), (1, 4, CLEAR), (3, 4, CLEAR)]),
        )
        .tolerance(2),
        banded_path_fill(),
    ]
}

/// A square holding a pentagram, filled with even-odd coverage and stroked, then scaled and
/// rotated. Every pixel clear of an edge is compared with a point-in-polygon test.
fn banded_path_fill() -> Case {
    let star: Vec<[f64; 2]> = (0..5)
        .map(|index| {
            let angle = (index * 2) as f64 * TAU / 5.0;
            [64.0 + 50.0 * angle.sin(), 64.0 - 50.0 * angle.cos()]
        })
        .collect();
    let square = [[6.0, 6.0], [122.0, 6.0], [122.0, 122.0], [6.0, 122.0]];
    let contours = [square.to_vec(), star];
    let mut data = String::new();
    let mut segments = Vec::new();
    for contour in &contours {
        for (index, &from) in contour.iter().enumerate() {
            let to = contour[(index + 1) % contour.len()];
            segments.push((from, to));
            for step in 0..300 {
                let t = step as f64 / 300.0;
                let command = if index == 0 && step == 0 { "M" } else { "L" };
                data += &format!(
                    "{command} {:.4} {:.4} ",
                    from[0] + (to[0] - from[0]) * t,
                    from[1] + (to[1] - from[1]) * t
                );
            }
        }
        data += "Z ";
    }
    let (scale, rotation) = ((1.1, 0.8), 20.0_f64);
    Case::new(
        "banded path fill keeps holes and self-intersections",
        path(
            (128, 128),
            json!({
                "data": data, "fill_paint": RED, "stroke_enabled": true, "stroke_paint": BLUE,
                "stroke_width": 3, "scale": [scale.0, scale.1], "rotation": rotation,
                "anchor": [64, 64]
            }),
        ),
        Expect::Custom(Box::new(move |frames| {
            let (sin, cos) = rotation.to_radians().sin_cos();
            // Stroked, filled, holes in the square, and outside it.
            let mut checked = [0; 4];
            for y in 0..128 {
                for x in 0..128 {
                    let (dx, dy) = (x as f64 + 0.5 - 64.0, y as f64 + 0.5 - 64.0);
                    let local = [
                        64.0 + (cos * dx + sin * dy) / scale.0,
                        64.0 + (-sin * dx + cos * dy) / scale.1,
                    ];
                    let mut inside = false;
                    let mut distance = f64::MAX;
                    for &(a, b) in &segments {
                        if (a[1] > local[1]) != (b[1] > local[1])
                            && local[0] < (b[0] - a[0]) * (local[1] - a[1]) / (b[1] - a[1]) + a[0]
                        {
                            inside = !inside;
                        }
                        let ab = [b[0] - a[0], b[1] - a[1]];
                        let h = (((local[0] - a[0]) * ab[0] + (local[1] - a[1]) * ab[1])
                            / (ab[0] * ab[0] + ab[1] * ab[1]))
                            .clamp(0.0, 1.0);
                        distance = distance
                            .min((local[0] - a[0] - ab[0] * h).hypot(local[1] - a[1] - ab[1] * h));
                    }
                    // The stroke covers 1.5 untransformed pixels either side of an edge, which is
                    // 1.25 canvas pixels at 0.8x, so a pixel farther than 4 from it is clear.
                    let expected = if distance < 0.5 {
                        BLUE
                    } else if distance > 1.5 + 2.5 {
                        if inside { RED } else { CLEAR }
                    } else {
                        continue;
                    };
                    let in_square = local.iter().all(|value| (6.0..122.0).contains(value));
                    let class = match (distance < 0.5, inside, in_square) {
                        (true, _, _) => 0,
                        (_, true, _) => 1,
                        (_, false, true) => 2,
                        (_, false, false) => 3,
                    };
                    checked[class] += 1;
                    assert_eq!(
                        frames[0].pixel(x, y),
                        expected,
                        "pixel ({x}, {y}), inside {inside}, distance {distance:.2}"
                    );
                }
            }
            assert!(checked.iter().all(|&count| count > 300), "{checked:?}");
        })),
    )
}

/// A scaled drawable against the same geometry drawn at its final size. A separate row shows
/// that the direct drawing is not blank.
fn equivalent_to_direct(
    name: &str,
    tolerance: u8,
    scaled: Scene,
    direct: impl Fn() -> Scene,
) -> Case {
    Case::new(name, scaled, Expect::Matches(direct().into())).tolerance(tolerance)
}

fn ellipse_stroke(params: Value) -> Value {
    with(
        json!({
            "geometry_kind": "ellipse", "position": [20.25, 30.5], "stroke_enabled": true,
            "fill_paint": RED, "stroke_paint": BLUE
        }),
        params,
    )
}

fn direct_ellipse() -> Scene {
    shape(
        (128, 128),
        ellipse_stroke(json!({ "width": 80, "height": 72, "stroke_width": 6 })),
    )
}

fn scaled_ellipse() -> Scene {
    shape(
        (128, 128),
        ellipse_stroke(json!({
            "width": 10, "height": 9, "scale": [8, 8], "stroke_width": 0.75
        })),
    )
}

fn direct_rectangle() -> Scene {
    shape(
        (128, 128),
        json!({ "width": 80, "height": 60, "position": [25.3, 25.6] }),
    )
}

fn scaled_rectangle() -> Scene {
    shape(
        (128, 128),
        json!({
            "width": 10, "height": 30, "position": [60.3, 40.6], "anchor": [5, 15],
            "scale": [8, 2]
        }),
    )
}

fn transform_equivalence() -> Vec<Case> {
    let edge_rectangle = || {
        shape(
            (128, 128),
            json!({ "width": 100, "height": 10, "position": [8, 8.2] }),
        )
    };
    let anisotropic = json!({ "position": [8, 8.2], "scale": [100, 0.1] });

    vec![
        equivalent_to_direct(
            "stroked ellipse scaled 8x",
            2,
            scaled_ellipse(),
            direct_ellipse,
        ),
        Case::new(
            "the directly drawn stroked ellipse has fill and stroke",
            direct_ellipse(),
            Expect::Probes(vec![(60, 66, RED), (60, 30, BLUE), (2, 2, CLEAR)]),
        ),
        // Corner distances under non-uniform scale are a first-order estimate.
        equivalent_to_direct(
            "rectangle scaled 8x2 about an anchor",
            32,
            scaled_rectangle(),
            direct_rectangle,
        ),
        Case::new(
            "the directly drawn rectangle is filled",
            direct_rectangle(),
            Expect::Probes(vec![(65, 55, WHITE), (20, 55, CLEAR), (110, 55, CLEAR)]),
        ),
        equivalent_to_direct(
            "shape scaled (100, 0.1) antialiases the nearest canvas edge",
            2,
            shape(
                (128, 128),
                with(anisotropic.clone(), json!({ "width": 1, "height": 100 })),
            ),
            edge_rectangle,
        ),
        equivalent_to_direct(
            "path scaled (100, 0.1) antialiases the nearest canvas edge",
            2,
            path(
                (128, 128),
                with(anisotropic, json!({ "data": "M0 0 H1 V100 H0 Z" })),
            ),
            edge_rectangle,
        ),
        Case::new(
            "the directly drawn rectangle has a partly covered edge",
            edge_rectangle(),
            Expect::Probes(vec![(58, 8, [204; 4]), (30, 12, WHITE), (30, 4, CLEAR)]),
        ),
    ]
}

fn partially_covered(frame: &Frame) -> usize {
    pixels(frame)
        .filter(|pixel| pixel[3] > 0 && pixel[3] < 255)
        .count()
}

/// A wider antialiasing ramp can stay inside the rows' per-pixel tolerance.
#[test]
fn scaling_keeps_the_edge_as_narrow_as_the_direct_drawing() {
    let gpu = gpu();
    let media = TestMedia::default();
    for (name, scaled, direct) in [
        ("stroked ellipse", scaled_ellipse(), direct_ellipse()),
        ("rectangle", scaled_rectangle(), direct_rectangle()),
    ] {
        let scaled = gpu.with_renderer(|renderer| render(renderer, &scaled.into(), 0.0, &media));
        let direct = gpu.with_renderer(|renderer| render(renderer, &direct.into(), 0.0, &media));
        assert!(
            partially_covered(&direct) > 0,
            "{name}: no antialiased edge"
        );
        assert!(
            partially_covered(&scaled).abs_diff(partially_covered(&direct)) <= 2,
            "{name}: {} partly covered pixels against {}",
            partially_covered(&scaled),
            partially_covered(&direct)
        );
    }
}

/// A shape's own rotation, scale and anchor against a transform node about the same pivot.
#[test]
fn shape_rotation_and_anchor_match_the_transform_node() {
    let rounded = |transformed: bool| {
        json!({
            "width": 48, "height": 24, "border_radius": 6, "position": [30, 50],
            "stroke_enabled": true, "stroke_width": 3, "fill_paint": [255, 128, 0, 255],
            "stroke_paint": [0, 64, 255, 255], "anchor": [12, 6],
            "scale": if transformed { [1.25, 0.8] } else { [1.0, 1.0] },
            "rotation": if transformed { 30.0 } else { 0.0 },
        })
    };
    let own = shape((128, 128), rounded(true));
    let mut nodes = outline_nodes("shape", rounded(false));
    nodes.push(
        json!({ "id": 2, "type": "transform", "in": { "source": 1 }, "params": {
        "scale_x": 1.25, "scale_y": 0.8, "rotate": 30, "pivot_x": 42, "pivot_y": 56,
        "custom_pivot": true
    } }),
    );
    let via_node = scene((128, 128), json!(nodes));
    let gpu = gpu();
    let media = TestMedia::default();
    let own = gpu.with_renderer(|renderer| render(renderer, &own.into(), 0.0, &media));
    let via_node = gpu.with_renderer(|renderer| render(renderer, &via_node.into(), 0.0, &media));

    let alpha = |frame: &Frame| -> u64 { pixels(frame).map(|pixel| u64::from(pixel[3])).sum() };
    let differences: Vec<u8> = own
        .rgba
        .iter()
        .zip(&via_node.rgba)
        .map(|(a, b)| a.abs_diff(*b))
        .collect();
    let mean = differences.iter().map(|&d| f64::from(d)).sum::<f64>() / differences.len() as f64;
    assert!(alpha(&via_node) > 0, "the transform node drew nothing");
    assert!(
        alpha(&own).abs_diff(alpha(&via_node)) * 100 < alpha(&via_node),
        "coverage {} against {}",
        alpha(&own),
        alpha(&via_node)
    );
    assert!(mean < 1.0, "mean difference {mean}");
    // Only the resampled edges of the raster may differ noticeably, by less than half the light.
    let light =
        |frame: &Frame| -> Vec<f64> { pixels(frame).flat_map(|pixel| light(*pixel)).collect() };
    let worst = light(&own)
        .iter()
        .zip(light(&via_node))
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    assert!(worst < 0.5, "worst difference {worst}");
}

/// Maps a canvas point to untransformed pixels with the drawable transform's conventions.
fn drawable_to_local(
    point: (f64, f64),
    pivot: (f64, f64),
    scale: (f64, f64),
    rotation: f64,
) -> (f64, f64) {
    let (sin, cos) = rotation.to_radians().sin_cos();
    let (dx, dy) = (point.0 - pivot.0, point.1 - pivot.1);
    (
        pivot.0 + (cos * dx + sin * dy) / scale.0,
        pivot.1 + (cos * dy - sin * dx) / scale.1,
    )
}

/// Alpha of an outline in untransformed pixels, drawn about `pivot` and supersampled
/// per canvas pixel. The samples are a sphere of radius half a pixel projected onto the
/// canvas, so a straight edge at any angle covers them linearly across one pixel, as
/// analytic antialiasing does, and any difference comes from the distance estimate.
fn supersampled_alpha(
    (width, height): (usize, usize),
    pivot: (f64, f64),
    scale: (f64, f64),
    rotation: f64,
    inside: fn(f64, f64) -> bool,
) -> Vec<u8> {
    const RINGS: usize = 32;
    const ANGLES: usize = 16;
    let golden_angle = PI * (3.0 - 5f64.sqrt());
    let offsets: Vec<(f64, f64)> = (0..RINGS * ANGLES)
        .map(|sample| {
            let (ring, angle) = (sample / ANGLES, sample % ANGLES);
            let height = (ring as f64 + 0.5) / RINGS as f64;
            let radius = 0.5 * (1.0 - height * height).sqrt();
            let angle = TAU * (angle as f64 + 0.5) / ANGLES as f64 + ring as f64 * golden_angle;
            (0.5 + radius * angle.cos(), 0.5 + radius * angle.sin())
        })
        .collect();
    let inside_canvas = |point: (f64, f64)| {
        let (x, y) = drawable_to_local(point, pivot, scale, rotation);
        inside(x, y)
    };
    (0..width * height)
        .map(|index| {
            let origin = ((index % width) as f64, (index / width) as f64);
            let centre = inside_canvas((origin.0 + 0.5, origin.1 + 0.5));
            // Pixels whose surroundings out to a pixel agree with their centre are uniform.
            let uniform = (0..16).all(|step| {
                let angle = TAU * step as f64 / 16.0;
                inside_canvas((origin.0 + 0.5 + angle.cos(), origin.1 + 0.5 + angle.sin()))
                    == centre
            });
            if uniform {
                return if centre { 255 } else { 0 };
            }
            let covered = offsets
                .iter()
                .filter(|(dx, dy)| inside_canvas((origin.0 + dx, origin.1 + dy)))
                .count();
            (covered as f64 * 255.0 / offsets.len() as f64).round() as u8
        })
        .collect()
}

// Outlines in untransformed pixels. The shapes are centred on (70.3, 60.2).
fn capsule(x: f64, y: f64) -> bool {
    (x - x.clamp(60.0, 90.0)).hypot(y - 80.0) <= 2.0
}

fn stroked_rectangle(x: f64, y: f64) -> bool {
    let (x, y) = ((x - 70.3).abs(), (y - 60.2).abs());
    (x - 20.0).max(0.0).hypot((y - 20.0).max(0.0)) <= 2.0 && !(x < 18.0 && y < 18.0)
}

fn rounded_rectangle(x: f64, y: f64) -> bool {
    let (x, y) = ((x - 70.3).abs(), (y - 60.2).abs());
    (x - 5.0).max(0.0).hypot((y - 5.0).max(0.0)) <= 15.0
}

/// `rounded_rectangle`'s square, without its rounding, grown by 5.
fn grown_square(x: f64, y: f64) -> bool {
    let (x, y) = ((x - 70.3).abs(), (y - 60.2).abs());
    (x - 20.0).max(0.0).hypot((y - 20.0).max(0.0)) <= 5.0
}

/// `rounded_rectangle`'s square, without its rounding, shrunk by 5.
fn shrunk_square(x: f64, y: f64) -> bool {
    (x - 70.3).abs() <= 15.0 && (y - 60.2).abs() <= 15.0
}

fn ellipse_outline(x: f64, y: f64) -> bool {
    let (x, y) = ((x - 70.3).abs(), (y - 60.2).abs());
    (x / 20.0).powi(2) + (y / 10.0).powi(2) <= 1.0
}

/// The `[start, end)` columns of each run of opaque pixels in row `y`.
fn opaque_runs(frame: &Frame, y: usize) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut start = None;
    for x in 0..=frame.width as usize {
        let opaque = x < frame.width as usize && alpha_of(frame, x, y) == 255;
        match (opaque, start) {
            (true, None) => start = Some(x),
            (false, Some(from)) => {
                runs.push((from, x));
                start = None;
            }
            _ => {}
        }
    }
    runs
}

fn dash_rows() -> Vec<Case> {
    // A line 2 wide whose rows 3 and 4 are opaque where a pixel centre lies within a dash, as
    // a pixel centre half a pixel past either end of one is inside its round cap only partly.
    let line = |dash: Value, more: Value| {
        path(
            (64, 8),
            with(
                json!({
                    "data": "M 2 4 L 62 4", "fill_enabled": false, "stroke_enabled": true,
                    "stroke_width": 2, "stroke_dash": dash
                }),
                more,
            ),
        )
    };
    let runs = |expected: Vec<(usize, usize)>| {
        Expect::Custom(Box::new(move |frames| {
            for y in [3, 4] {
                assert_eq!(opaque_runs(&frames[0], y), expected, "row {y}");
            }
        }))
    };
    let stroked_in = |size: (u32, u32), data: &str, more: Value| {
        path(
            size,
            with(
                json!({
                    "data": data, "fill_enabled": false, "stroke_enabled": true,
                    "stroke_width": 3, "stroke_paint": WHITE
                }),
                more,
            ),
        )
    };
    let stroked = |data: &str, more: Value| stroked_in((48, 48), data, more);
    let far_dashes = |data: &str| {
        path(
            (160, 160),
            json!({
                "data": data, "fill_enabled": false, "stroke_enabled": true,
                "stroke_width": 0.1, "stroke_dash": [1, 1], "scale": [20, 20]
            }),
        )
    };
    let tiny = |data: &str, dash: Value| {
        path(
            (200, 160),
            json!({
                "data": data, "fill_enabled": false, "stroke_enabled": true,
                "stroke_width": 0.002, "stroke_dash": dash, "stroke_dash_offset": 0.012,
                "scale": [10000, 10000], "position": [30, 80]
            }),
        )
    };
    let corner = "M 4 4 L 30 4 L 30 30";
    let corner_dashes = "M 4 4 L 24 4 M 26 4 L 30 4 L 30 20 M 30 22 L 30 30";
    let corner_dash = |more: Value| with(json!({ "stroke_dash": [20, 2] }), more);
    vec![
        Case::new(
            "a dashed line draws its dashes and skips its gaps",
            line(json!([10, 6]), json!({})),
            runs(vec![(2, 12), (18, 28), (34, 44), (50, 60)]),
        ),
        Case::new(
            "an odd number of dash lengths repeats",
            line(json!([6, 4, 2]), json!({})),
            runs(vec![
                (2, 8),
                (12, 14),
                (20, 24),
                (26, 32),
                (36, 38),
                (44, 48),
                (50, 56),
                (60, 62),
            ]),
        ),
        Case::new(
            "an animated dash offset moves the dashes toward the start",
            line(
                json!([10, 6]),
                json!({ "stroke_dash_offset": "=frame * 4" }),
            )
            .frames(2),
            Expect::Custom(Box::new(|frames| {
                let expected = [
                    vec![(2, 12), (18, 28), (34, 44), (50, 60)],
                    vec![(2, 8), (14, 24), (30, 40), (46, 56)],
                ];
                for (frame, expected) in frames.iter().zip(expected) {
                    assert_eq!(opaque_runs(frame, 4), expected, "frame {}", frame.at);
                }
            })),
        )
        .frames([0.0, 1.0]),
        Case::new(
            "trimming clips dashes measured along the whole contour",
            line(
                json!([10, 6]),
                json!({ "trim_start": 0.1, "trim_end": 0.75 }),
            ),
            runs(vec![(8, 12), (18, 28), (34, 44)]),
        ),
        Case::new(
            "an empty or all-zero dash pattern strokes solidly",
            line(json!([0, 0]), json!({})),
            Expect::Matches(line(json!([]), json!({})).into()),
        )
        .tolerance(0),
        Case::new(
            "zero-length dashes draw round dots",
            path(
                (40, 16),
                json!({
                    "data": "M 4 8 L 36 8", "fill_enabled": false, "stroke_enabled": true,
                    "stroke_width": 4, "stroke_dash": [0, 8]
                }),
            ),
            Expect::Probes(vec![
                (11, 7, BLACK),
                (12, 8, BLACK),
                (36, 8, BLACK),
                (16, 7, CLEAR),
                (16, 8, CLEAR),
                (12, 5, CLEAR),
            ]),
        ),
        Case::new(
            "dashes have round caps like separate strokes",
            stroked("M 4 24 L 44 24", json!({ "stroke_dash": [10, 6] })),
            Expect::Matches(
                stroked("M 4 24 L 14 24 M 20 24 L 30 24 M 36 24 L 44 24", json!({})).into(),
            ),
        )
        .tolerance(2),
        Case::new(
            "a dash crossing a corner joins like a solid stroke",
            stroked(corner, corner_dash(json!({}))),
            Expect::Matches(stroked(corner_dashes, json!({})).into()),
        )
        .tolerance(2),
        Case::new(
            "a dash crossing a corner joins like a solid stroke under non-uniform scale",
            stroked(
                corner,
                corner_dash(json!({ "scale": [1.5, 0.75], "rotation": 25 })),
            ),
            Expect::Matches(
                stroked(
                    corner_dashes,
                    json!({ "scale": [1.5, 0.75], "rotation": 25 }),
                )
                .into(),
            ),
        )
        .tolerance(2),
        Case::new(
            "under non-uniform scale a dash beyond the nearest point can cover a pixel",
            stroked(
                "M 0 0 L 20 20",
                json!({
                    "stroke_dash": [0.1, 0.1], "stroke_width": 10, "scale": [20, 0.05],
                    "position": [10, 10]
                }),
            ),
            Expect::Matches(
                stroked(
                    &diagonal_dashes(),
                    json!({ "stroke_width": 10, "scale": [20, 0.05], "position": [10, 10] }),
                )
                .into(),
            ),
        )
        .tolerance(2),
        Case::new(
            "a dash ending at a corner keeps its cap under non-uniform scale",
            // The dash ends 4e-6 before the corner, nearer than f32 can tell apart from it.
            stroked_in(
                (160, 64),
                "M 0 0 L 64 0 L 64 40",
                json!({
                    "stroke_dash": [72, 100], "stroke_dash_offset": 8.000004,
                    "stroke_width": 4, "scale": [2, 0.75], "position": [12, 20]
                }),
            ),
            Expect::Matches(
                stroked_in(
                    (160, 64),
                    "M 0 0 L 64 0",
                    json!({ "stroke_width": 4, "scale": [2, 0.75], "position": [12, 20] }),
                )
                .into(),
            ),
        )
        .tolerance(2),
        Case::new(
            "a short segment ending a long contour keeps its dash spacing",
            path(
                (128, 96),
                json!({
                    "data": "M 1 -10000000 L 1 4 L 6 4", "fill_enabled": false,
                    "stroke_enabled": true, "stroke_width": 0.1, "stroke_dash": [4, 4],
                    "scale": [20, 20]
                }),
            ),
            Expect::Probes(vec![(90, 80, CLEAR), (110, 80, BLACK)]),
        ),
        Case::new(
            "a short segment after a long diagonal one keeps its dash phase",
            far_dashes("M -10000000 -10000000 L 1 4 L 6 4"),
            Expect::Probes(vec![(37, 79, BLACK)]),
        ),
        Case::new(
            "dashes near the far end of a long segment keep their spacing",
            far_dashes("M 1 -10000000 L 1 4"),
            // The start differs only by whole dash periods.
            Expect::Matches(far_dashes("M 1 -4 L 1 4").into()),
        )
        .tolerance(2),
        Case::new(
            "a dash on a segment shorter than 0.01 has no seam where its nearer end switches",
            tiny("M 0 0 L 0.012 0", json!([0.008, 0.008])),
            Expect::Matches(tiny("M 0.004 0 L 0.012 0", json!([])).into()),
        )
        .tolerance(2),
        Case::new(
            "a dash period that underflows f32 strokes solidly",
            line(json!([1e-50, 1e-50]), json!({})),
            Expect::Matches(line(json!([]), json!({})).into()),
        )
        .tolerance(0),
    ]
}

fn cap_and_join_rows() -> Vec<Case> {
    let stroked = |data: &str, width: f64, more: Value| {
        path(
            (160, 80),
            with(
                json!({
                    "data": data, "fill_enabled": false, "stroke_enabled": true,
                    "stroke_width": width, "stroke_paint": WHITE
                }),
                more,
            ),
        )
    };
    let runs = |rows: &'static [usize], expected: Vec<(usize, usize)>| {
        Expect::Custom(Box::new(move |frames| {
            for &y in rows {
                assert_eq!(opaque_runs(&frames[0], y), expected, "row {y}");
            }
        }))
    };
    let first_inked = |expected: usize| {
        Expect::Custom(Box::new(move |frames| {
            let runs = opaque_runs(&frames[0], 40);
            assert_eq!(runs.first().map(|run| run.0), Some(expected));
        }))
    };
    // A right angle turning down at (120, 40), whose outer corner is at (130, 30).
    let corner = "M 40 40 L 120 40 L 120 70";
    // A turn of about 169 degrees at (120, 40), mitred out to about (140, 38) when the limit
    // allows its ratio of about 10.2.
    let sharp = "M 20 40 L 120 40 L 20 60";
    let dashed_corner = json!({
        "stroke_dash": [20, 2], "scale": [1.5, 0.75], "rotation": 25, "position": [10, 0]
    });
    vec![
        Case::new(
            "a butt-capped dash inks just its length",
            stroked(
                "M 40 16 L 150 16",
                12.0,
                json!({ "stroke_dash": [4, 36], "cap": "butt" }),
            ),
            runs(&[11, 16, 20], vec![(40, 44), (80, 84), (120, 124)]),
        ),
        Case::new(
            "an open path with butt caps starts at its first point",
            stroked(corner, 20.0, json!({ "cap": "butt" })),
            first_inked(40),
        ),
        Case::new(
            "an open path with square caps starts half its width before its first point",
            stroked(corner, 20.0, json!({ "cap": "square" })),
            first_inked(30),
        ),
        Case::new(
            "a miter join on a right angle reaches the corner",
            stroked(corner, 20.0, json!({ "join": "miter" })),
            Expect::Probes(vec![(129, 30, WHITE), (125, 34, WHITE), (131, 30, CLEAR)]),
        ),
        Case::new(
            "a bevel join cuts across the corner",
            stroked(corner, 20.0, json!({ "join": "bevel" })),
            Expect::Probes(vec![(121, 33, WHITE), (125, 34, CLEAR), (129, 30, CLEAR)]),
        ),
        Case::new(
            "an open path back at its first point ends in caps, not a join",
            stroked(
                "M 40 40 L 120 40 L 120 70 L 40 70 L 40 40",
                20.0,
                json!({ "cap": "butt", "join": "miter" }),
            ),
            Expect::Probes(vec![(45, 34, WHITE), (34, 45, WHITE), (34, 34, CLEAR)]),
        ),
        Case::new(
            "a butt-capped dash of no length draws nothing",
            stroked(
                "M 20 10 L 70 60",
                10.0,
                json!({ "stroke_dash": [0, 20], "cap": "butt" }),
            ),
            Expect::Custom(Box::new(|frames| {
                assert!(!has_alpha_above(&frames[0], 0));
            })),
        ),
        Case::new(
            "a sharp angle past the miter limit bevels",
            stroked(sharp, 4.0, json!({ "join": "miter" })),
            Expect::Probes(vec![(125, 39, CLEAR)]),
        ),
        Case::new(
            "a sharp angle within a raised miter limit is mitred",
            stroked(sharp, 4.0, json!({ "join": "miter", "miter_limit": 12 })),
            Expect::Probes(vec![(125, 39, WHITE)]),
        ),
        Case::new(
            "a zero-length dash at a closed contour's start survives the dash that ends there",
            path(
                (200, 200),
                json!({
                    "data": "M 100 100 L 175 100 L 137.5 164.951905 Z", "fill_enabled": false,
                    "stroke_enabled": true, "stroke_width": 20, "stroke_paint": WHITE,
                    "cap": "square", "stroke_dash": [0, 20, 10, 20]
                }),
            ),
            Expect::Probes(vec![(109, 91, WHITE)]),
        ),
        Case::new(
            "round caps and joins are the defaults",
            stroked(
                corner,
                4.0,
                with(
                    dashed_corner.clone(),
                    json!({ "cap": "round", "join": "round" }),
                ),
            ),
            Expect::Matches(stroked(corner, 4.0, dashed_corner).into()),
        )
        .tolerance(0),
    ]
}

/// `M 0 0 L 20 20` dashed by `[0.1, 0.1]`, as one contour per dash.
fn diagonal_dashes() -> String {
    let length = 20.0 * std::f64::consts::SQRT_2;
    let point = |distance: f64| distance.min(length) / std::f64::consts::SQRT_2;
    (0..)
        .map(|index| 0.2 * f64::from(index))
        .take_while(|&start| start < length)
        .map(|start| {
            let (from, to) = (point(start), point(start + 0.1));
            format!("M {from} {from} L {to} {to}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A shape or path drawn at `scale` and `rotation` against its supersampled outline.
fn outline_rows() -> Vec<Case> {
    const SIZE: (u32, u32) = (240, 168);
    let square = json!({
        "width": 40, "height": 40, "position": [50.3, 40.2], "fill_paint": WHITE,
        "stroke_paint": WHITE
    });
    // Sharp corners have no distance gradient, so analytic antialiasing cannot match area
    // coverage within a pixel of them. Under scale (4, 1) the stroke's ends and outer corners
    // curve with a radius of half a canvas pixel, where even the exact distance differs from
    // coverage by about 28, so those rows get a looser tolerance.
    let inner_corners: Vec<(f64, f64)> =
        [(-18.0, -18.0), (18.0, -18.0), (-18.0, 18.0), (18.0, 18.0)]
            .map(|(x, y)| (70.3 + x, 60.2 + y))
            .to_vec();

    let mut rows = Vec::new();
    for (scale, rotation) in [((1.0, 1.0), 0.0), ((4.0, 1.0), 0.0), ((4.0, 1.0), 25.0)] {
        let stroke_tolerance = if scale == (1.0, 1.0) { 10 } else { 32 };
        let transform = json!({ "scale": [scale.0, scale.1], "rotation": rotation });
        let drawn = [
            (
                "path caps",
                path(
                    SIZE,
                    with(
                        json!({
                            "data": "M5 20 L35 20", "position": [55, 60], "anchor": [20, 20],
                            "fill_enabled": false, "stroke_enabled": true, "stroke_width": 4,
                            "stroke_paint": WHITE
                        }),
                        transform.clone(),
                    ),
                ),
                (75.0, 80.0),
                capsule as fn(f64, f64) -> bool,
                Vec::new(),
                stroke_tolerance,
            ),
            (
                "stroked rectangle",
                shape(
                    SIZE,
                    with(
                        with(
                            square.clone(),
                            json!({ "fill_enabled": false, "stroke_enabled": true, "stroke_width": 4 }),
                        ),
                        transform.clone(),
                    ),
                ),
                (50.3, 40.2),
                stroked_rectangle,
                inner_corners.clone(),
                stroke_tolerance,
            ),
            (
                "rounded rectangle",
                shape(
                    SIZE,
                    with(
                        with(square.clone(), json!({ "border_radius": 15 })),
                        transform.clone(),
                    ),
                ),
                (50.3, 40.2),
                rounded_rectangle,
                Vec::new(),
                8,
            ),
            (
                "ellipse",
                shape(
                    SIZE,
                    with(
                        with(
                            square.clone(),
                            json!({
                                "geometry_kind": "ellipse", "height": 20, "position": [50.3, 50.2]
                            }),
                        ),
                        transform.clone(),
                    ),
                ),
                (50.3, 50.2),
                ellipse_outline,
                Vec::new(),
                12,
            ),
            (
                "path grown by its offset",
                path(
                    SIZE,
                    with(
                        json!({
                            "data": "M 0 0 H 40 V 40 H 0 Z", "position": [50.3, 40.2],
                            "fill_paint": WHITE, "offset": 5
                        }),
                        transform.clone(),
                    ),
                ),
                (50.3, 40.2),
                grown_square,
                Vec::new(),
                12,
            ),
            (
                "path shrunk by its offset",
                path(
                    SIZE,
                    with(
                        json!({
                            "data": "M 0 0 H 40 V 40 H 0 Z", "position": [50.3, 40.2],
                            "fill_paint": WHITE, "offset": -5
                        }),
                        transform.clone(),
                    ),
                ),
                (50.3, 40.2),
                shrunk_square,
                [(-15.0, -15.0), (15.0, -15.0), (-15.0, 15.0), (15.0, 15.0)]
                    .map(|(x, y)| (70.3 + x, 60.2 + y))
                    .to_vec(),
                8,
            ),
        ];
        for (name, drawing, pivot, inside, sharp_corners, tolerance) in drawn {
            let inner_corner_pixel =
                name == "stroked rectangle" && scale == (4.0, 1.0) && rotation == 0.0;
            rows.push(Case::new(
                format!("{name} at scale {scale:?}, {rotation} degrees"),
                drawing,
                Expect::Custom(Box::new(move |frames| {
                    let reference = supersampled_alpha(
                        (SIZE.0 as usize, SIZE.1 as usize),
                        pivot,
                        scale,
                        rotation,
                        inside,
                    );
                    let near_sharp_corner = |x: usize, y: usize| {
                        let centre = (x as f64 + 0.5, y as f64 + 0.5);
                        sharp_corners.iter().any(|&corner| {
                            let (x, y) = drawable_to_local(centre, pivot, scale, rotation);
                            let local = (x - corner.0, y - corner.1);
                            // Back to canvas pixels about the corner.
                            let (sin, cos) = rotation.to_radians().sin_cos();
                            let (dx, dy) = (local.0 * scale.0, local.1 * scale.1);
                            (cos * dx - sin * dy).hypot(sin * dx + cos * dy) < 1.5
                        })
                    };
                    assert!(reference.contains(&255), "the outline is off the canvas");
                    let (error, (x, y)) = max_alpha_error_where(
                        &frames[0],
                        |x, y| reference[y * SIZE.0 as usize + x],
                        |x, y| !near_sharp_corner(x, y),
                    );
                    assert!(error <= tolerance, "alpha differs by {error} at ({x}, {y})");
                    if inner_corner_pixel {
                        assert_eq!(alpha_of(&frames[0], 54, 43), 255, "inside corner");
                    }
                })),
            ));
        }
    }
    rows
}

/// A feathered or shrunk square, from 20 to 60 on both axes once drawn.
fn soft_square(params: Value) -> Scene {
    path(
        (100, 80),
        with(
            json!({ "data": "M 20 20 H 60 V 60 H 20 Z", "fill_paint": WHITE }),
            params,
        ),
    )
}

/// Checks that the left edge of `soft_square` fades over 20 canvas pixels plus one of
/// antialiasing, centred on the edge, along a row away from its corners.
fn fades_across_the_left_edge(frames: &[Frame]) {
    let alpha: Vec<u8> = (0..=40).map(|x| alpha_of(&frames[0], x, 40)).collect();
    assert_eq!(alpha[9], 0, "{alpha:?}");
    assert!(alpha[8] == 0 && alpha[30] == 255, "{alpha:?}");
    assert!(
        alpha.windows(2).all(|pair| pair[0] <= pair[1]),
        "the fade is not monotonic: {alpha:?}"
    );
    // Pixel centres either side of the edge are equally far from it.
    let sum = u16::from(alpha[19]) + u16::from(alpha[20]);
    assert!(sum.abs_diff(255) <= 1, "{alpha:?}");
    assert!(
        alpha[10..30].iter().all(|&value| value > 0 && value < 255),
        "{alpha:?}"
    );
}

fn soft_fill_rows() -> Vec<Case> {
    let mut rows = vec![
        Case::new(
            "a feather fades the fill across its edge",
            soft_square(json!({ "feather": 20 })),
            Expect::Custom(Box::new(fades_across_the_left_edge)),
        )
        .bounded(true),
        Case::new(
            "a feather is measured in untransformed pixels",
            path(
                (100, 80),
                json!({
                    "data": "M 10 20 H 30 V 60 H 10 Z", "fill_paint": WHITE, "feather": 10,
                    "scale": [2, 1]
                }),
            ),
            Expect::Custom(Box::new(fades_across_the_left_edge)),
        )
        .bounded(true),
        Case::new(
            "a feathered offset fill keeps its fade outside the outline",
            soft_square(json!({ "offset": 5, "feather": 20, "stroke_enabled": true })),
            Expect::Custom(Box::new(|frames| {
                // The fade is centred 5 pixels left of the outline at 20.
                let alpha = |x| u16::from(alpha_of(&frames[0], x, 40));
                assert_eq!((alpha(4), alpha(25)), (0, 255));
                assert!((alpha(14) + alpha(15)).abs_diff(255) <= 1);
            })),
        ),
        Case::new(
            "a fill shrunk almost to its middle keeps its last pixels",
            soft_square(json!({ "offset": -19 })),
            Expect::Probes(vec![
                (39, 39, WHITE),
                (40, 40, WHITE),
                (38, 40, CLEAR),
                (41, 40, CLEAR),
                (40, 38, CLEAR),
            ]),
        ),
        Case::new(
            "a fill grown by a huge offset covers the canvas",
            soft_square(json!({ "offset": 1e30 })),
            Expect::Uniform(WHITE),
        ),
        Case::new(
            "a fill shrunk past its middle vanishes",
            soft_square(json!({ "offset": -21, "feather": 0.5 })),
            Expect::Uniform(CLEAR),
        ),
        Case::new(
            "a fill shrunk away leaves its stroke",
            soft_square(json!({ "offset": -40, "stroke_enabled": true, "stroke_paint": WHITE })),
            Expect::Matches(
                soft_square(
                    json!({ "fill_enabled": false, "stroke_enabled": true, "stroke_paint": WHITE }),
                )
                .into(),
            ),
        )
        .tolerance(0),
    ];
    // Offsets and feathers far past the path's size reach only as far as they say.
    let tiny = |params: Value| {
        path(
            (300, 300),
            with(
                json!({ "data": "M 0 0 H 40 V 40 H 0 Z", "fill_paint": WHITE,
                    "scale": [0.0001, 0.0001] }),
                params,
            ),
        )
    };
    rows.extend([
        Case::new(
            "a huge offset grows the fill by just that much",
            tiny(json!({ "offset": 2000000 })),
            Expect::Probes(vec![(100, 100, WHITE), (150, 150, CLEAR)]),
        ),
        Case::new(
            "a huge feather fades out by half its width",
            tiny(json!({ "feather": 4000000 })),
            Expect::Probes(vec![(150, 150, CLEAR)]),
        ),
    ]);
    // A corner pixel under non-uniform scale, where the nearest edge in canvas pixels is not the
    // nearest untransformed, draws the same as offsets and feathers go to 0.
    for placement in [
        json!({ "position": [20.04, 20.4], "scale": [10, 1] }),
        json!({ "position": [50.3, 20.7], "scale": [3, 0.5], "rotation": 30 }),
    ] {
        let corner = |params: Value| {
            let mut params = with(placement.clone(), params);
            params["data"] = json!("M 0 0 H 40 V 40 H 0 Z");
            params["fill_paint"] = json!(WHITE);
            path((200, 120), params)
        };
        for params in [
            json!({ "offset": 0.000001 }),
            json!({ "offset": -0.000001 }),
            json!({ "feather": 0.000001 }),
        ] {
            rows.push(Case::new(
                format!("{params} at {placement} draws as a sharp fill"),
                corner(params),
                Expect::Matches(corner(json!({})).into()),
            ));
        }
    }
    // A vertex added along a straight edge changes nothing, however wide the offset and fade.
    let rectangle = |data: &str, params: Value| {
        let mut params = with(
            json!({ "data": data, "fill_paint": WHITE, "scale": [3, 0.5] }),
            params,
        );
        params["data"] = json!(data);
        path((256, 256), params)
    };
    for position in [json!([40, 40]), json!([40.4, 40.5])] {
        for mut params in [
            json!({ "offset": 10, "feather": 10 }),
            json!({ "offset": -10, "feather": 10 }),
            json!({ "offset": 10, "feather": 60 }),
            json!({ "offset": 0.1, "feather": 0.1 }),
            json!({ "offset": 0.15 }),
        ] {
            params["position"] = position.clone();
            rows.push(Case::new(
                format!("a straight edge split in two draws as one with {params}"),
                rectangle("M 0 0 H 50 V 100 V 200 H 0 Z", params.clone()),
                Expect::Matches(rectangle("M 0 0 H 50 V 200 H 0 Z", params).into()),
            ));
        }
    }
    // Where the nearest edge of a shrunk corner changes, the coverage changes continuously with
    // the scale.
    let shrunk = |scale_x: f64| {
        path(
            (120, 80),
            json!({ "data": "M 0 0 H 40 V 40 H 0 Z", "fill_paint": WHITE, "offset": -10,
                "position": [20.2, 25.45], "scale": [scale_x, 0.5] }),
        )
    };
    rows.push(Case::new(
        "a shrunk corner under non-uniform scale draws continuously",
        shrunk(3.00001),
        Expect::Matches(shrunk(3.0).into()),
    ));
    // A pixel at a corner crossing the original outline changes continuously.
    let crossing = |x: f64, params: &Value| {
        path(
            (120, 80),
            with(
                json!({ "data": "M 0 0 H 40 V 40 H 0 Z", "fill_paint": WHITE,
                    "position": [x, 40.49], "scale": [3, 0.5] }),
                params.clone(),
            ),
        )
    };
    for params in [
        json!({ "offset": 0.15 }),
        json!({ "offset": 0.15, "feather": 0.1 }),
        json!({ "offset": -0.15 }),
    ] {
        rows.push(Case::new(
            format!("a corner pixel crossing the outline draws continuously with {params}"),
            crossing(40.5001, &params),
            Expect::Matches(crossing(40.4999, &params).into()),
        ));
    }
    // A pixel centred exactly on an edge draws as those either side of it, split or not.
    let on_edge = |data: &str, x: f64, feather: f64| {
        path(
            (80, 60),
            json!({ "data": data, "fill_paint": WHITE, "position": [x, 24.25],
                "scale": [3, 0.5], "offset": -0.5, "feather": feather }),
        )
    };
    // Near the end of a long edge, past it, a pixel draws continuously and as a split edge does.
    let near_end = |data: &str, y: f64, feather: f64| {
        path(
            (80, 60),
            json!({ "data": data, "fill_paint": WHITE, "position": [24.86, y],
                "scale": [3, 0.5], "offset": 0.3, "feather": feather }),
        )
    };
    for feather in [0.0, 0.1] {
        rows.extend([
            Case::new(
                format!("a pixel near a long edge's end draws continuously with feather {feather}"),
                near_end("M 0 0 H 40 V 200000 H 0 Z", 24.5799, feather),
                Expect::Matches(near_end("M 0 0 H 40 V 200000 H 0 Z", 24.58, feather).into()),
            ),
            Case::new(
                format!(
                    "a pixel near a long edge's end draws as when it is split, feather {feather}"
                ),
                near_end("M 0 0 H 40 V 200000 H 0 V 20 Z", 24.5799, feather),
                Expect::Matches(near_end("M 0 0 H 40 V 200000 H 0 Z", 24.5799, feather).into()),
            ),
        ]);
    }
    for feather in [0.0, 0.1] {
        rows.extend([
            Case::new(
                format!(
                    "a pixel exactly on a shrunk edge draws continuously with feather {feather}"
                ),
                on_edge("M 0 0 H 40 V 40 H 0 Z", 24.5, feather),
                Expect::Matches(on_edge("M 0 0 H 40 V 40 H 0 Z", 24.4999, feather).into()),
            ),
            Case::new(
                format!(
                    "a pixel exactly on a split shrunk edge draws as unsplit with feather {feather}"
                ),
                on_edge("M 0 0 H 40 V 40 H 0 V 20 Z", 24.5, feather),
                Expect::Matches(on_edge("M 0 0 H 40 V 40 H 0 Z", 24.5, feather).into()),
            ),
        ]);
    }
    // Edges that coincide cancel under the even-odd rule, and are no edge to offset from.
    let cancelled = |data: &str, offset: f64| {
        path(
            (120, 80),
            json!({ "data": data, "fill_paint": WHITE, "offset": offset }),
        )
    };
    rows.extend([
        Case::new(
            "adjoining squares shrink as one",
            cancelled("M 20 20 H 60 V 60 H 20 Z M 60 20 H 100 V 60 H 60 Z", -5.0),
            Expect::Probes(vec![
                (59, 40, WHITE),
                (60, 40, WHITE),
                (23, 40, CLEAR),
                (26, 40, WHITE),
            ]),
        ),
        Case::new(
            "a square beside part of another's edge shrinks as one with it",
            cancelled("M 20 20 H 60 V 60 H 20 Z M 60 30 H 80 V 50 H 60 Z", -3.0),
            Expect::Probes(vec![(60, 40, WHITE), (58, 24, CLEAR), (56, 24, WHITE)]),
        ),
        Case::new(
            "adjoining squares draw no seam along their shared side",
            cancelled(
                "M 20 20 H 60.3 V 60 H 20 Z M 60.3 20 H 100 V 60 H 60.3 Z",
                0.0,
            ),
            Expect::Probes(vec![(59, 40, WHITE), (60, 40, WHITE)]),
        ),
        Case::new(
            "a contour drawn twice fills nothing to grow",
            cancelled("M 20 20 H 60 V 60 H 20 Z M 20 20 H 60 V 60 H 20 Z", 5.0),
            Expect::Uniform(CLEAR),
        ),
    ]);
    rows
}

/// Like `max_alpha_error`, over the pixels `include` accepts.
fn max_alpha_error_where(
    frame: &Frame,
    expected: impl Fn(usize, usize) -> u8,
    include: impl Fn(usize, usize) -> bool,
) -> (u8, (usize, usize)) {
    let width = frame.width as usize;
    let (error, index) = pixels(frame)
        .enumerate()
        .filter(|(index, _)| include(index % width, index / width))
        .map(|(index, pixel)| {
            (
                pixel[3].abs_diff(expected(index % width, index / width)),
                index,
            )
        })
        .max()
        .unwrap();
    (error, (index % width, index / width))
}

/// Signed distance from `(x, y)` to the ellipse with radii `(a, b)` about the origin. The
/// nearest point is `(a² x / (t + a²), b² y / (t + b²))` for the root `t` of the function
/// below, which falls from infinity to -1 as `t` rises from `-min(a, b)²`.
fn ellipse_distance(x: f64, y: f64, a: f64, b: f64) -> f64 {
    let (x, y) = (x.abs().max(1e-9), y.abs().max(1e-9));
    let nearest = |t: f64| (a * a * x / (t + a * a), b * b * y / (t + b * b));
    let (mut low, mut high) = (-a.min(b).powi(2), a.max(b) * x.hypot(y));
    for _ in 0..80 {
        let t = 0.5 * (low + high);
        let (px, py) = nearest(t);
        if (px / a).powi(2) + (py / b).powi(2) > 1.0 {
            low = t;
        } else {
            high = t;
        }
    }
    let (px, py) = nearest(0.5 * (low + high));
    (x - px).hypot(y - py) * if low < 0.0 { -1.0 } else { 1.0 }
}

/// A 256 × 256 row whose alpha at each pixel centre must follow the exact canvas distance ramp,
/// so that any difference comes from the shader's distance.
fn exact_distance(
    name: &str,
    drawing: Scene,
    distance: impl Fn(f64, f64) -> f64 + 'static,
) -> Case {
    Case::new(
        name,
        drawing,
        Expect::Custom(Box::new(move |frames| {
            let frame = &frames[0];
            let (error, (x, y)) = max_alpha_error(frame, |x, y| {
                let exact = (0.5 - distance(x as f64 + 0.5, y as f64 + 0.5)).clamp(0.0, 1.0);
                (exact * 255.0).round() as u8
            });
            assert!(has_alpha_above(frame, 64), "nothing is drawn");
            assert!(error <= 2, "alpha differs by {error} at ({x}, {y})");
        })),
    )
}

fn ellipse_distance_rows() -> Vec<Case> {
    const CANVAS: (u32, u32) = (256, 256);
    // Each ellipse has a tip, on its outline, at the centre of pixel (100, 100), and its body
    // runs along the row or column through it, so the neighbouring pixels are inside the
    // ellipse close to its major axis.
    let tip = |name: &str, width: u32, height: u32, position: [f64; 2], centre: (f64, f64)| {
        exact_distance(
            name,
            shape(
                CANVAS,
                json!({
                    "geometry_kind": "ellipse", "width": width, "height": height,
                    "position": position
                }),
            ),
            move |x, y| {
                ellipse_distance(
                    x - centre.0,
                    y - centre.1,
                    width as f64 / 2.0,
                    height as f64 / 2.0,
                )
            },
        )
    };
    // The right tip is at (99.5, 101.5), and pixel (100, 100) is 1.41 px from it, inside the 2.5
    // px half stroke.
    let stroked_tip = |position: [f64; 2], extra: Value| {
        shape(
            CANVAS,
            with(
                json!({
                    "geometry_kind": "ellipse", "width": 68797, "height": 1,
                    "position": position, "fill_enabled": false, "stroke_enabled": true
                }),
                extra,
            ),
        )
    };
    // Squashed vertically, a tip's falloff runs diagonally, so the antialiasing ramp must follow
    // the displacement rather than the tip's horizontal surface normal.
    let squashed_tip = |x: f64| {
        stroked_tip(
            [x, 99.9255],
            json!({ "anchor": [34398.5, 0.5], "scale": [1, 0.1], "stroke_width": 2.5 }),
        )
    };
    // Positions a hair apart put pixel (102, 100) on either side of the evolute cusp, where the
    // iteration used to collapse onto the centre and draw a stray opaque pixel.
    let near_circle = |x: f64| {
        let drawing = shape(
            CANVAS,
            json!({
                "geometry_kind": "ellipse", "width": 202, "height": 200, "position": [x, 0.5],
                "fill_enabled": false, "stroke_enabled": true, "stroke_width": 5
            }),
        );
        Case::new(
            format!("a near-circle stroke at x = {x} is empty near its centre"),
            drawing,
            Expect::Custom(Box::new(move |frames| {
                let frame = &frames[0];
                let width = frame.width as usize;
                assert!(
                    pixels(frame).any(|pixel| pixel[3] == 255),
                    "the ring is not drawn"
                );
                let stray: Vec<_> = pixels(frame)
                    .enumerate()
                    .filter(|&(index, pixel)| {
                        let (px, py) = ((index % width) as f64 + 0.5, (index / width) as f64 + 0.5);
                        pixel[3] != 0
                            && ellipse_distance(px - (x + 101.0), py - 100.5, 101.0, 100.0) < -10.0
                    })
                    .map(|(index, _)| (index % width, index / width))
                    .collect();
                assert!(stray.is_empty(), "stray stroke pixels at {stray:?}");
            })),
        )
    };

    let wide_stroke = shape(
        CANVAS,
        json!({
            "geometry_kind": "ellipse", "width": 40, "height": 20, "position": [50.5, 40.5],
            "fill_enabled": false, "stroke_enabled": true, "stroke_width": 24,
            "stroke_paint": WHITE
        }),
    );
    // Scaled by (4, 0.1) about its start, the stroke is a band 0.4 canvas pixels tall from
    // x = 70.5 to 190.5, and each cap an ellipse with radii (8, 0.2).
    let compressed_caps = path(
        CANVAS,
        json!({
            "data": "M5 20 L35 20", "position": [50.5, 40.5], "anchor": [0, 20],
            "scale": [4, 0.1], "fill_enabled": false, "stroke_enabled": true,
            "stroke_width": 4, "stroke_paint": WHITE
        }),
    );
    // A sliver a millionth of a pixel wide covers at most half of the pixels it crosses and
    // nothing beyond its ends.
    let sliver = shape(
        CANVAS,
        json!({
            "geometry_kind": "ellipse", "width": 40, "height": 20, "position": [128.5, 128.5],
            "anchor": [20, 10], "scale": [0.000001, 1]
        }),
    );

    vec![
        // A stroke wider than the ellipse is tall covers its whole inside.
        exact_distance("wide ellipse stroke", wide_stroke, |x, y| {
            ellipse_distance(x - 70.5, y - 50.5, 20.0, 10.0).abs() - 12.0
        }),
        exact_distance(
            "path caps compressed to slivers",
            compressed_caps,
            |x, y| {
                let (x, y) = (x - 130.5, y - 60.5);
                let (bx, by) = (x.abs() - 60.0, y.abs() - 0.2);
                let band = bx.max(0.0).hypot(by.max(0.0)) + bx.max(by).min(0.0);
                let caps = ellipse_distance(x + 60.0, y, 8.0, 0.2).min(ellipse_distance(
                    x - 60.0,
                    y,
                    8.0,
                    0.2,
                ));
                band.min(caps)
            },
        ),
        Case::new(
            "a sliver covers at most half of the pixels it crosses",
            sliver,
            Expect::Custom(Box::new(|frames| {
                let frame = &frames[0];
                for (index, pixel) in pixels(frame).enumerate() {
                    let (x, y) = (index % 256, index / 256);
                    let limit = if x == 148 && (128..=148).contains(&y) {
                        128
                    } else {
                        0
                    };
                    assert!(pixel[3] <= limit, "alpha {} at ({x}, {y})", pixel[3]);
                }
                let centre = alpha_of(frame, 148, 138);
                assert!(
                    centre >= 100,
                    "the sliver's centre pixel has alpha {centre}"
                );
            })),
        ),
        tip("ellipse 2000x2", 2000, 2, [-1899.5, 99.5], (-899.5, 100.5)),
        tip(
            "ellipse 20000x100",
            20000,
            100,
            [-19899.5, 50.5],
            (-9899.5, 100.5),
        ),
        tip("ellipse 2x2000", 2, 2000, [99.5, -1899.5], (100.5, -899.5)),
        Case::new(
            "an eccentric ellipse's stroked tip keeps its corner pixels",
            stroked_tip([-68697.5, 101.0], json!({ "stroke_width": 5 })),
            Expect::Probes(vec![(100, 100, BLACK)]),
        ),
        Case::new(
            "a squashed stroked tip follows the displacement",
            stroked_tip(
                [-68697.5, 100.1],
                json!({ "anchor": [68797, 0.5], "scale": [1, 0.1], "stroke_width": 2.5 }),
            ),
            Expect::Probes(vec![(100, 100, [0, 0, 0, 121])]),
        )
        .tolerance(6),
        near_circle(-0.4889678955078125),
        near_circle(-0.48895263671875),
        near_circle(-0.488983154296875),
        // A thousandth of a pixel of motion must not flip the edge between two normals.
        Case::new(
            "a squashed tip at x = -68697.378",
            squashed_tip(-68697.378),
            Expect::Probes(vec![(100, 100, [0, 0, 0, 131])]),
        ),
        Case::new(
            "a squashed tip a thousandth of a pixel on",
            squashed_tip(-68697.379),
            Expect::Probes(vec![(100, 100, [0, 0, 0, 131])]),
        ),
    ]
}

fn gradient_pixels() -> Vec<(u32, u32, [u8; 4])> {
    (0..4)
        .flat_map(|y| {
            (0..8).map(move |x| {
                let t = (f64::from(x) + 0.5) / 8.0;
                let channel = |value: f64| (value * 255.0).round() as u8;
                (x, y, [channel(1.0 - t), 0, channel(t), 255])
            })
        })
        .collect()
}

fn sampling_rows() -> Vec<Case> {
    let gradient = |width: u32, height: u32| {
        json!({
            "type": "background", "id": 1, "params": {
                "paint": { "type": "linear_gradient", "stops": [[0, RED], [1, BLUE]] },
                "width": width, "height": height, "paint_supersample": false
            }
        })
    };
    let resized = |source: (u32, u32)| {
        scene(
            (8, 4),
            json!([
                gradient(source.0, source.1),
                { "id": 2, "type": "resize", "in": { "source": 1 }, "params": {
                    "x": 0, "y": 0, "width": 8, "height": 4, "mode": "stretch",
                    "sampling": "linear"
                } },
            ]),
        )
    };
    vec![
        Case::new(
            "a gradient is red to blue across its width",
            scene((8, 4), json!([gradient(8, 4)])),
            Expect::Probes(gradient_pixels()),
        ),
        Case::new(
            "an identity transform with linear sampling reproduces the gradient",
            scene(
                (8, 4),
                json!([
                    gradient(8, 4),
                    { "id": 2, "type": "transform", "in": { "source": 1 }, "params": {
                        "sampling": "linear"
                    } },
                ]),
            ),
            Expect::Probes(gradient_pixels()),
        ),
        Case::new(
            "an identity linear resize reproduces the gradient",
            resized((8, 4)),
            Expect::Probes(gradient_pixels()),
        ),
        Case::new(
            "a linear upscale keeps the source's edges opaque",
            resized((4, 2)),
            Expect::AlphaRows(vec!["########"; 4]),
        ),
    ]
}

fn crop_and_resize_rows() -> Vec<Case> {
    let background = |width: u32, height: u32| {
        json!({
            "id": 1, "type": "background", "params": {
                "paint": RED, "width": width, "height": height, "paint_supersample": true
            }
        })
    };
    let crop =
        |params: Value| json!({ "id": 2, "type": "crop", "in": { "source": 1 }, "params": params });
    let resize = |source: u32, params: Value| json!({ "id": 3, "type": "resize", "in": { "source": source }, "params": params });
    let region = |x: u32, y: u32, width: Value, height: u32| json!({ "x": x, "y": y, "width": width, "height": height });
    let placed = |mode: &str| json!({ "x": 0, "y": 0, "width": 4, "height": 4, "mode": mode, "sampling": "linear" });

    vec![
        Case::new(
            "crop keeps its region in place",
            scene(
                (8, 4),
                json!([background(8, 4), crop(region(2, 1, json!(3), 2))]),
            ),
            Expect::AlphaRows(vec!["........", "..###...", "..###...", "........"]),
        ),
        Case::new(
            "crop accepts sizes beyond i32",
            scene(
                (8, 4),
                json!([
                    background(8, 4),
                    crop(region(0, 0, json!(1u64 << 31), u32::MAX))
                ]),
            ),
            Expect::AlphaRows(vec!["########"; 4]),
        ),
        Case::new(
            "crop follows an animated width",
            scene(
                (8, 4),
                json!([background(8, 4), crop(region(2, 1, json!("=frame"), 2))]),
            )
            .frames(6),
            Expect::PerFrame(vec![
                Expect::AlphaRows(vec!["........", "..##....", "..##....", "........"]),
                Expect::AlphaRows(vec!["........", "..#####.", "..#####.", "........"]),
            ]),
        )
        .frames([2.0, 5.0]),
        Case::new(
            "resize places its output",
            scene(
                (8, 4),
                json!([
                    background(4, 2),
                    resize(
                        1,
                        json!({
                            "x": 3, "y": 1, "width": 2, "height": 2, "mode": "stretch",
                            "sampling": "nearest"
                        })
                    ),
                ]),
            ),
            Expect::AlphaRows(vec!["........", "...##...", "...##...", "........"]),
        ),
        Case::new(
            "resize follows an animated width",
            scene(
                (8, 4),
                json!([
                    background(4, 2),
                    resize(
                        1,
                        json!({
                            "x": 3, "y": 1, "width": "=frame", "height": 2, "mode": "stretch",
                            "sampling": "nearest"
                        })
                    ),
                ]),
            )
            .frames(5),
            Expect::PerFrame(vec![
                Expect::AlphaRows(vec!["........", "...#....", "...#....", "........"]),
                Expect::AlphaRows(vec!["........", "...####.", "...####.", "........"]),
            ]),
        )
        .frames([1.0, 4.0]),
        Case::new(
            "resize fits the cropped region, not the source",
            scene(
                (8, 4),
                json!([
                    background(8, 4),
                    crop(region(2, 0, json!(4), 4)),
                    resize(2, placed("fit"))
                ]),
            ),
            Expect::AlphaRows(vec!["####...."; 4]),
        ),
        Case::new(
            "resize fills from the cropped region, not the source",
            scene(
                (8, 4),
                json!([
                    background(8, 4),
                    crop(region(0, 0, json!(2), 4)),
                    resize(
                        2,
                        json!({
                            "x": 0, "y": 0, "width": 2, "height": 4, "mode": "fill",
                            "sampling": "linear"
                        })
                    ),
                ]),
            ),
            Expect::AlphaRows(vec!["##......"; 4]),
        ),
        Case::new(
            "resize fits an animated crop region",
            scene(
                (8, 4),
                json!([
                    background(8, 4),
                    crop(region(0, 0, json!("=frame"), 4)),
                    resize(2, placed("fit")),
                ]),
            )
            .frames(5),
            // A 2 × 4 region is centred in the 4 × 4 box, and a 4 × 4 region fills it.
            Expect::PerFrame(vec![
                Expect::AlphaRows(vec![".##....."; 4]),
                Expect::AlphaRows(vec!["####...."; 4]),
            ]),
        )
        .frames([2.0, 4.0]),
        Case::new(
            "resize fits the cropped region through an opacity node",
            scene(
                (8, 4),
                json!([
                    background(8, 4),
                    crop(region(2, 0, json!(4), 4)),
                    { "id": 4, "type": "opacity", "in": { "source": 2 }, "params": { "opacity": 1 } },
                    resize(4, placed("fit")),
                ]),
            ),
            Expect::AlphaRows(vec!["####...."; 4]),
        ),
    ]
}

#[test]
fn shapes_and_paths_cover_the_pixels_they_describe() {
    check(shape_coverage());
}

#[test]
fn dashed_strokes_draw_their_pattern_along_each_contour() {
    check(dash_rows());
}

#[test]
fn strokes_end_and_turn_corners_as_their_caps_and_joins_say() {
    check(cap_and_join_rows());
}

#[test]
fn transforms_and_scaling_equal_drawing_the_geometry_directly() {
    check(transform_equivalence());
}

#[test]
fn outlines_match_supersampling_under_scale_and_rotation() {
    check(outline_rows());
}

#[test]
fn offset_and_feathered_fills_move_and_soften_their_edge() {
    check(soft_fill_rows());
}

#[test]
fn ellipse_alpha_follows_the_exact_distance() {
    check(ellipse_distance_rows());
}

#[test]
fn sampling_keeps_gradients_and_edges() {
    check(sampling_rows());
}

#[test]
fn crop_and_resize_place_and_size_their_output() {
    check(crop_and_resize_rows());
}
