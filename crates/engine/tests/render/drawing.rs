//! Drawings rendered in one pass by `render_2d`, against the same outlines each drawn by its own
//! `render_2d` and merged in order.

use serde_json::{Value, json};

use crate::support::{CLEAR, Case, Expect, Scene, check, filled_and_stroked, filled_shape, scene};

const SIZE: (u32, u32) = (160, 96);
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// An outline styled by fills and strokes: `kind` is `path_2d` or `shape_2d`, `geometry` its
/// outline and placement params, and each style the params of a `fill_2d` or `stroke_2d`.
struct Outline {
    kind: &'static str,
    geometry: Value,
    styles: Vec<(&'static str, Value)>,
}

/// The outlines as geometry nodes styled into one `render_2d`, each geometry shared by its
/// styles, and as one `render_2d` per style, each with its own geometry, in a
/// `multimerge`.
fn both(outlines: &[Outline]) -> (Scene, Scene) {
    let mut together = Vec::new();
    let mut apart = Vec::new();
    let mut drawn = Vec::new();
    let mut next = 1;
    for outline in outlines {
        let geometry = next;
        next += 1;
        together.push(json!({ "id": geometry, "type": outline.kind, "params": outline.geometry }));
        for style in &outline.styles {
            together.push(json!({ "id": next, "type": style.0, "params": style.1, "in": { "geometry": geometry } }));
            apart.push(
                json!({ "id": next + 200, "type": outline.kind, "params": outline.geometry }),
            );
            apart.push(json!({ "id": next + 400, "type": style.0, "params": style.1, "in": { "geometry": next + 200 } }));
            apart.push(json!({ "id": next, "type": "render_2d", "in": { "drawing": next + 400 } }));
            drawn.push(next);
            next += 1;
        }
    }
    together.push(json!({ "id": 100, "type": "merge_2d", "in": { "drawings": drawn } }));
    together.push(json!({ "id": 101, "type": "render_2d", "in": { "drawing": 100 } }));
    apart.push(json!({ "id": 100, "type": "multimerge", "in": { "layers": drawn } }));
    (scene(SIZE, json!(together)), scene(SIZE, json!(apart)))
}

fn matches_separate_renders(name: &str, outlines: &[Outline]) -> Case {
    let (together, apart) = both(outlines);
    Case::new(name, together, Expect::Matches(apart.into()))
}

const CIRCLE: &str = "M 0 -20 C 11 -20 20 -11 20 0 C 20 11 11 20 0 20 C -11 20 -20 11 -20 0 C -20 -11 -11 -20 0 -20 Z";

fn fills_and_strokes_match_separate_renders() -> Vec<Case> {
    vec![
        // The paths share the points and bands buffers, so each must read its own; the triangle's
        // fill and stroke share one outline.
        matches_separate_renders(
            "fills and strokes of paths draw as each drawn alone",
            &[
                Outline {
                    kind: "path_2d",
                    geometry: json!({ "data": CIRCLE, "position": [30, 48] }),
                    styles: vec![(
                        "stroke_2d",
                        json!({ "paint": [40, 200, 255, 255], "width": 4, "dash": [6, 3], "dash_offset": 2 }),
                    )],
                },
                Outline {
                    kind: "path_2d",
                    geometry: json!({ "data": CIRCLE, "position": [80, 48], "rotation": 30 }),
                    styles: vec![(
                        "stroke_2d",
                        json!({ "paint": [40, 200, 255, 255], "width": 4, "trim_start": 0.1, "trim_end": 0.7 }),
                    )],
                },
                Outline {
                    kind: "path_2d",
                    geometry: json!({
                        "data": "M 0 0 L 30 6 L 8 28 Z", "position": [112, 30], "anchor": [12, 12],
                        "rotation": -15, "scale": [1.3, 0.8]
                    }),
                    styles: vec![
                        (
                            "fill_2d",
                            json!({ "paint": [255, 120, 0, 200], "opacity": 0.8, "feather": 3 }),
                        ),
                        ("stroke_2d", json!({ "width": 2, "opacity": 0.8 })),
                    ],
                },
            ],
        ),
        // The square covers whole tiles, which list nothing below it, and part of the tiles along
        // its edges, where the stroke below still shows.
        matches_separate_renders(
            "an opaque path fill hides only what lies under it",
            &[
                Outline {
                    kind: "path_2d",
                    geometry: json!({ "data": "M 0 48 L 160 40", "position": [0, 0] }),
                    styles: vec![(
                        "stroke_2d",
                        json!({ "paint": [255, 0, 0, 255], "width": 6 }),
                    )],
                },
                Outline {
                    kind: "path_2d",
                    geometry: json!({
                        "data": "M 0 0 H 90 V 90 H 0 Z", "position": [80, 48], "anchor": [45, 45],
                        "rotation": 10
                    }),
                    styles: vec![("fill_2d", json!({ "paint": [0, 160, 255, 255] }))],
                },
            ],
        ),
        matches_separate_renders(
            "fills and strokes of shapes draw as each drawn alone, the last on top",
            &[
                Outline {
                    kind: "shape_2d",
                    geometry: json!({ "width": 70, "height": 40, "position": [16, 20], "border_radius": 10 }),
                    styles: vec![
                        ("fill_2d", json!({ "paint": [255, 0, 0, 160] })),
                        (
                            "stroke_2d",
                            json!({ "paint": [255, 255, 255, 255], "width": 3 }),
                        ),
                    ],
                },
                Outline {
                    kind: "shape_2d",
                    geometry: json!({
                        "geometry_kind": "ellipse", "width": 60, "height": 50, "position": [60, 30],
                        "anchor": [30, 25], "rotation": 25
                    }),
                    styles: vec![
                        (
                            "fill_2d",
                            json!({ "paint": [0, 80, 255, 200], "opacity": 0.7 }),
                        ),
                        ("stroke_2d", json!({ "paint": [0, 0, 0, 255], "width": 2 })),
                    ],
                },
            ],
        ),
    ]
}

/// A 40 pixel square at (40, 28), its outline grown or shrunk by `offset`, styled by `style`.
fn offset_square(offset: f64, style: (&str, Value)) -> Scene {
    scene(
        SIZE,
        json!([
            { "id": 1, "type": "path_2d", "params": { "data": "M 0 0 H 40 V 40 H 0 Z", "position": [40, 28] } },
            { "id": 2, "type": "offset_2d", "params": { "offset": offset / 2.0 }, "in": { "geometry": 1 } },
            { "id": 3, "type": "offset_2d", "params": { "offset": offset / 2.0 }, "in": { "geometry": 2 } },
            { "id": 4, "type": style.0, "params": style.1, "in": { "geometry": 3 } },
            { "id": 5, "type": "render_2d", "in": { "drawing": 4 } }
        ]),
    )
}

/// Chained offsets add up, and both the fill and the stroke follow the outline they leave.
fn offsets_move_fill_and_stroke_edges() -> Vec<Case> {
    let fill = || ("fill_2d", json!({}));
    let stroke = || {
        (
            "stroke_2d",
            json!({ "paint": [255, 255, 255, 255], "width": 4 }),
        )
    };
    vec![
        Case::new(
            "a fill grown twice by 4 draws as one grown by 8",
            offset_square(8.0, fill()),
            Expect::Matches(
                scene(
                    SIZE,
                    json!([
                        { "id": 1, "type": "path_2d", "params": { "data": "M 0 0 H 40 V 40 H 0 Z", "position": [40, 28] } },
                        { "id": 2, "type": "offset_2d", "params": { "offset": 8 }, "in": { "geometry": 1 } },
                        { "id": 3, "type": "fill_2d", "in": { "geometry": 2 } },
                        { "id": 4, "type": "render_2d", "in": { "drawing": 3 } }
                    ]),
                )
                .into(),
            ),
        ),
        // Grown by 8, the square's outline is a rounded rectangle with corners of radius 8.
        Case::new(
            "a grown stroke follows the rounded outline",
            offset_square(8.0, stroke()),
            Expect::Matches(
                scene(
                    SIZE,
                    json!([
                        { "id": 1, "type": "shape_2d", "params": {
                            "width": 56, "height": 56, "position": [32, 20], "border_radius": 8
                        } },
                        { "id": 2, "type": "stroke_2d", "params": { "paint": [255, 255, 255, 255], "width": 4 }, "in": { "geometry": 1 } },
                        { "id": 3, "type": "render_2d", "in": { "drawing": 2 } }
                    ]),
                )
                .into(),
            ),
        ),
        // Shrunk by 6, the stroke covers 4 to 8 pixels inside the square's edges.
        Case::new(
            "a shrunk stroke lies inside the outline",
            offset_square(-6.0, stroke()),
            Expect::Probes(vec![
                (46, 48, WHITE),
                (40, 48, CLEAR),
                (42, 48, CLEAR),
                (50, 48, CLEAR),
                (60, 48, CLEAR),
                (60, 34, WHITE),
                (73, 48, WHITE),
            ]),
        ),
    ]
}

/// Two squares, the second over the first, cast a hard shadow down and to the right: the
/// second's shadow lies under the first square, not over it.
fn shadows_draw_beneath_the_whole_drawing() -> Case {
    let square = |id: u32, position: [u32; 2]| json!({ "id": id, "type": "shape_2d", "params": { "width": 30, "height": 30, "position": position } });
    Case::new(
        "a shadow lies beneath every drawable of its drawing",
        scene(
            SIZE,
            json!([
                square(1, [60, 20]),
                square(2, [20, 20]),
                { "id": 3, "type": "fill_2d", "params": { "paint": [255, 255, 255, 255] }, "in": { "geometry": 1 } },
                { "id": 4, "type": "fill_2d", "params": { "paint": [255, 0, 0, 255] }, "in": { "geometry": 2 } },
                { "id": 5, "type": "merge_2d", "in": { "drawings": [3, 4] } },
                {
                    "id": 6, "type": "shadow_2d", "in": { "drawing": 5 },
                    "params": { "shadows": [{ "color": [0, 0, 0, 255], "offset": [44, 10], "radius": 0, "opacity": 1 }] }
                },
                { "id": 7, "type": "render_2d", "in": { "drawing": 6 } }
            ]),
        ),
        Expect::Probes(vec![
            // The red square's shadow reaches under the white square.
            (70, 40, WHITE),
            (30, 30, [255, 0, 0, 255]),
            (70, 55, BLACK),
            (110, 45, BLACK),
            (97, 45, CLEAR),
            (140, 45, CLEAR),
            (55, 10, CLEAR),
        ]),
    )
}

/// A feathered square fades the same whether it is a shape or a path.
fn feathered_shapes_fade_as_paths_do() -> Case {
    let fill = |geometry: Value| {
        scene(
            SIZE,
            json!([
                geometry,
                { "id": 2, "type": "fill_2d", "params": { "paint": [255, 255, 255, 255], "feather": 12 }, "in": { "geometry": 1 } },
                { "id": 3, "type": "render_2d", "in": { "drawing": 2 } }
            ]),
        )
    };
    let shape = fill(
        json!({ "id": 1, "type": "shape_2d", "params": { "width": 40, "height": 40, "position": [60, 28] } }),
    );
    let path = fill(
        json!({ "id": 1, "type": "path_2d", "params": { "data": "M 0 0 H 40 V 40 H 0 Z", "position": [60, 28] } }),
    );
    Case::new(
        "a feathered shape fades as the same path does",
        shape,
        Expect::Matches(path.into()),
    )
}

/// A feathered square fading over an opaque one leaves none of it uncovered, as tiles it seems to
/// cover still draw what is beneath.
fn feathered_shapes_over_opaque_ones_show_them() -> Case {
    let square = |position: [u32; 2], size: [u32; 2], fill: Value| Outline {
        kind: "shape_2d",
        geometry: json!({ "width": size[0], "height": size[1], "position": position }),
        styles: vec![("fill_2d", fill)],
    };
    matches_separate_renders(
        "a feathered square over an opaque one",
        &[
            square([0, 0], [160, 96], json!({ "paint": BLACK })),
            square([31, 16], [96, 96], json!({ "paint": WHITE, "feather": 32 })),
        ],
    )
}

/// Long ellipses over an opaque square, one feathered and one shrunk by an offset, hide only the
/// tiles they cover fully: none of the square shows differently than when each is drawn alone.
fn long_ellipses_over_opaque_ones_show_them() -> Case {
    let size = (640, 192);
    let ellipse = |y: u32| json!({ "geometry_kind": "ellipse", "width": 640, "height": 96, "position": [0, y] });
    let nodes = |together: bool| {
        let mut nodes = vec![
            json!({ "id": 1, "type": "shape_2d", "params": { "width": 640, "height": 192 } }),
            json!({ "id": 2, "type": "fill_2d", "params": { "paint": BLACK }, "in": { "geometry": 1 } }),
            json!({ "id": 3, "type": "shape_2d", "params": ellipse(0) }),
            json!({ "id": 4, "type": "fill_2d", "params": { "paint": WHITE, "feather": 48 }, "in": { "geometry": 3 } }),
            json!({ "id": 5, "type": "shape_2d", "params": ellipse(96) }),
            json!({ "id": 6, "type": "offset_2d", "params": { "offset": -24 }, "in": { "geometry": 5 } }),
            json!({ "id": 7, "type": "fill_2d", "params": { "paint": WHITE }, "in": { "geometry": 6 } }),
        ];
        if together {
            nodes.push(json!({ "id": 8, "type": "merge_2d", "in": { "drawings": [2, 4, 7] } }));
            nodes.push(json!({ "id": 9, "type": "render_2d", "in": { "drawing": 8 } }));
        } else {
            for (id, drawing) in [(8, 2), (9, 4), (10, 7)] {
                nodes.push(json!({ "id": id, "type": "render_2d", "in": { "drawing": drawing } }));
            }
            nodes.push(json!({ "id": 11, "type": "multimerge", "in": { "layers": [8, 9, 10] } }));
        }
        scene(size, json!(nodes))
    };
    Case::new(
        "long ellipses over an opaque square",
        nodes(true),
        Expect::Matches(nodes(false).into()),
    )
}

/// Transparent fills of a shape and a path cast no shadow, where an opaque one beside them does.
fn transparent_fills_cast_no_shadow() -> Case {
    let fill = |id: u32, geometry: u32, paint: [u8; 4]| json!({ "id": id, "type": "fill_2d", "params": { "paint": paint }, "in": { "geometry": geometry } });
    Case::new(
        "a shadow is as opaque as the paint it falls from",
        scene(
            SIZE,
            json!([
                { "id": 1, "type": "shape_2d", "params": { "width": 30, "height": 30, "position": [10, 10] } },
                { "id": 2, "type": "path_2d", "params": { "data": "M 0 0 H 30 V 30 H 0 Z", "position": [70, 10] } },
                { "id": 3, "type": "shape_2d", "params": { "width": 20, "height": 30, "position": [130, 10] } },
                fill(4, 1, [255, 0, 0, 0]),
                fill(5, 2, [255, 0, 0, 0]),
                fill(6, 3, [255, 255, 255, 255]),
                { "id": 7, "type": "merge_2d", "in": { "drawings": [4, 5, 6] } },
                {
                    "id": 8, "type": "shadow_2d", "in": { "drawing": 7 },
                    "params": { "shadows": [{ "color": [0, 0, 0, 255], "offset": [0, 45], "radius": 0, "opacity": 1 }] }
                },
                { "id": 9, "type": "render_2d", "in": { "drawing": 8 } }
            ]),
        ),
        Expect::Probes(vec![(25, 70, CLEAR), (85, 70, CLEAR), (140, 70, BLACK)]),
    )
}

/// Columns of a rotation by `angle` radians, and their product with a vector.
fn rotation(angle: f64) -> [[f64; 2]; 2] {
    let (sin, cos) = angle.sin_cos();
    [[cos, sin], [-sin, cos]]
}

fn apply(m: [[f64; 2]; 2], v: [f64; 2]) -> [f64; 2] {
    [
        m[0][0] * v[0] + m[1][0] * v[1],
        m[0][1] * v[0] + m[1][1] * v[1],
    ]
}

/// A merge with non-uniform scale around a rotated path shears it. The same canvas outline is a
/// `path_2d` whose points are turned first, then scaled and rotated: the map's singular value
/// decomposition. Its stroke is a band of the same untransformed width around the same points.
fn sheared_merges_draw_as_turned_paths() -> Case {
    let points = [[-20.0, -12.0], [22.0, -8.0], [14.0, 16.0], [-16.0, 10.0]];
    let data = |points: &[[f64; 2]]| {
        let mut data = String::new();
        for (index, [x, y]) in points.iter().enumerate() {
            data += &format!("{} {x} {y} ", if index == 0 { "M" } else { "L" });
        }
        data + "Z"
    };
    // `scale(2, 1) * rotation(30 degrees)`, decomposed as `rotation(after) * scale * rotation(turn)`.
    let r = rotation(30f64.to_radians());
    let [[a, c], [b, d]] = [[2.0 * r[0][0], r[0][1]], [2.0 * r[1][0], r[1][1]]];
    let (e, f, g, h) = ((a + d) / 2.0, (a - d) / 2.0, (c + b) / 2.0, (c - b) / 2.0);
    let (q, s) = (f64::hypot(e, h), f64::hypot(f, g));
    let (a1, a2) = (g.atan2(f), h.atan2(e));
    let turn = rotation((a2 - a1) / 2.0);
    let turned: Vec<[f64; 2]> = points.iter().map(|&point| apply(turn, point)).collect();
    let reference = json!({
        "data": data(&turned), "position": [80, 48], "scale": [q + s, q - s],
        "rotation": ((a2 + a1) / 2.0).to_degrees()
    });
    Case::new(
        "a sheared merge draws its path as the turned path",
        scene(
            SIZE,
            json!([
                { "id": 1, "type": "path_2d", "params": { "data": data(&points), "rotation": 30 } },
                { "id": 2, "type": "fill_2d", "params": { "paint": [255, 200, 0, 255] }, "in": { "geometry": 1 } },
                { "id": 3, "type": "stroke_2d", "params": { "width": 3 }, "in": { "geometry": 1 } },
                { "id": 4, "type": "merge_2d", "params": { "position": [80, 48], "scale": [2, 1] }, "in": { "drawings": [2, 3] } },
                { "id": 5, "type": "render_2d", "in": { "drawing": 4 } }
            ]),
        ),
        Expect::Matches(
            scene(
                SIZE,
                json!(filled_and_stroked(
                    1,
                    "path_2d",
                    reference,
                    json!({ "paint": [255, 200, 0, 255] }),
                    json!({ "width": 3 }),
                )),
            )
            .into(),
        ),
    )
}

#[test]
fn render_2d() {
    let mut cases = fills_and_strokes_match_separate_renders();
    cases.extend(offsets_move_fill_and_stroke_edges());
    cases.push(shadows_draw_beneath_the_whole_drawing());
    cases.push(sheared_merges_draw_as_turned_paths());
    cases.push(feathered_shapes_fade_as_paths_do());
    cases.push(feathered_shapes_over_opaque_ones_show_them());
    cases.push(long_ellipses_over_opaque_ones_show_them());
    cases.push(transparent_fills_cast_no_shadow());
    check(cases);
}

#[test]
fn render_2d_fails_on_placements_that_are_not_finite() {
    let nan = "0 * pow(10, 400)";
    for (geometry, placing, expected) in [
        (
            json!({ "rotation": "=pow(10, 400)" }),
            json!({ "type": "merge_2d" }),
            "shape_2d node 1 evaluation failed: `rotation` is not a finite number",
        ),
        (
            json!({}),
            json!({ "type": "merge_2d", "params": { "position": format!("=vec2({nan}, 0)") } }),
            "merge_2d node 3 evaluation failed: `position` is not a finite number",
        ),
        (
            json!({}),
            json!({ "type": "instance_2d", "params": { "count": 2, "scale": format!("=vec2(1, instance * {nan})") } }),
            "instance_2d node 3 evaluation failed: `scale` is not a finite number",
        ),
        (
            json!({}),
            json!({ "type": "shadow_2d", "params": { "shadows": [{ "offset": format!("=vec2({nan}, 0)") }] } }),
            "shadow_2d node 3 evaluation failed: `shadows.offset` is not a finite number",
        ),
    ] {
        let mut placing = placing;
        placing["id"] = json!(3);
        let key = if placing["type"] == "merge_2d" {
            "drawings"
        } else {
            "drawing"
        };
        placing["in"] = json!({ key: 2 });
        let error = crate::support::render_error(scene(
            SIZE,
            json!([
                { "id": 1, "type": "shape_2d", "params": geometry },
                { "id": 2, "type": "fill_2d", "in": { "geometry": 1 } },
                placing,
                { "id": 4, "type": "render_2d", "in": { "drawing": 3 } }
            ]),
        ));
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

#[test]
fn render_2d_skips_copies_faded_out_before_their_placement_is_checked() {
    let copies = |params: Value| {
        scene(
            SIZE,
            json!([
                { "id": 1, "type": "shape_2d", "params": { "width": 40, "height": 30, "position": [20, 20] } },
                { "id": 2, "type": "fill_2d", "params": { "paint": WHITE }, "in": { "geometry": 1 } },
                { "id": 3, "type": "instance_2d", "params": params, "in": { "drawing": 2 } },
                { "id": 4, "type": "render_2d", "in": { "drawing": 3 } }
            ]),
        )
    };
    check(vec![
        Case::new(
            "a copy at no opacity with an infinite scale is not drawn",
            copies(json!({
                "count": 2,
                "scale": "=vec2(pow(10, 400 * instance), 1)",
                "opacity": "=1 - instance",
            })),
            Expect::Matches(copies(json!({ "count": 1 })).into()),
        )
        .tolerance(0),
    ]);
}

/// Three filled pixels side by side, which a `switch_2d` picks one of by frame.
fn pixels() -> Scene {
    let mut nodes = Vec::new();
    for index in 0..3u32 {
        nodes.push(json!({ "id": 1 + index, "type": "path_2d", "params": { "data": "M 0 0 L 1 0 L 1 1 L 0 1 Z", "position": [index, 0] } }));
        nodes.push(json!({ "id": 11 + index, "type": "fill_2d", "params": { "paint": WHITE }, "in": { "geometry": 1 + index } }));
    }
    nodes.push(json!({ "id": 20, "type": "switch_2d", "params": { "selected_layer": "=frame" }, "in": { "drawings": [11, 12, 13] } }));
    nodes.push(json!({ "id": 21, "type": "merge_2d", "in": { "drawings": [20] } }));
    nodes.push(json!({ "id": 22, "type": "render_2d", "in": { "drawing": 21 } }));
    scene((3, 1), json!(nodes)).frames(4)
}

#[test]
fn switch_2d_draws_only_the_selected_drawing() {
    check(vec![
        Case::new(
            "frames 0 to 2 pick each pixel and frame 3 is out of range",
            pixels(),
            Expect::PerFrame(vec![
                Expect::Probes(vec![(0, 0, WHITE), (1, 0, CLEAR), (2, 0, CLEAR)]),
                Expect::Probes(vec![(0, 0, CLEAR), (1, 0, WHITE), (2, 0, CLEAR)]),
                Expect::Probes(vec![(0, 0, CLEAR), (1, 0, CLEAR), (2, 0, WHITE)]),
                Expect::Probes(vec![(0, 0, CLEAR), (1, 0, CLEAR), (2, 0, CLEAR)]),
            ]),
        )
        .frames([0.0, 1.0, 2.0, 3.0]),
    ]);
}

/// The issue's reveal wipe: a circle shown below a rectangle rising half a pixel past whole ones,
/// clipped in one `render_2d` when `clipped`, and otherwise masked by the rectangle drawn in a
/// `render_2d` of its own.
fn wipe(clipped: bool) -> Scene {
    let mut nodes = vec![
        json!({ "id": 1, "type": "shape_2d", "params": { "geometry_kind": "ellipse", "width": 80, "height": 80, "position": [40, 8] } }),
        json!({ "id": 2, "type": "fill_2d", "params": { "paint": "#ffd23f" }, "in": { "geometry": 1 } }),
        json!({ "id": 3, "type": "shape_2d", "params": { "width": 160, "height": 96, "position": "=vec2(0, 96 - frame * 6.5)" } }),
    ];
    if clipped {
        nodes.extend([
            json!({ "id": 4, "type": "merge_2d", "in": { "drawings": [2], "clip": 3 } }),
            json!({ "id": 5, "type": "render_2d", "in": { "drawing": 4 } }),
        ]);
    } else {
        nodes.extend([
            json!({ "id": 4, "type": "fill_2d", "in": { "geometry": 3 } }),
            json!({ "id": 5, "type": "render_2d", "in": { "drawing": 2 } }),
            json!({ "id": 6, "type": "render_2d", "in": { "drawing": 4 } }),
            json!({ "id": 7, "type": "background", "params": { "paint": CLEAR, "width": SIZE.0, "height": SIZE.1 } }),
            json!({ "id": 8, "type": "merge", "in": { "base": 7, "overlay": 5, "mask": 6 } }),
        ]);
    }
    scene(SIZE, json!(nodes)).frames(16)
}

/// A square with an ellipse cut out of it by an inverted clip, or, when `clipped` is false,
/// masked by the ellipse drawn in a `render_2d` of its own, inverted.
fn cut_out(clipped: bool) -> Scene {
    let mut nodes = vec![
        json!({ "id": 1, "type": "shape_2d", "params": { "width": 80, "height": 80, "position": [40, 8] } }),
        json!({ "id": 2, "type": "fill_2d", "params": { "paint": [40, 200, 255, 255] }, "in": { "geometry": 1 } }),
        json!({ "id": 3, "type": "shape_2d", "params": { "geometry_kind": "ellipse", "width": 50, "height": 34, "position": [55, 31], "anchor": [25, 17], "rotation": 30 } }),
    ];
    if clipped {
        nodes.extend([
            json!({ "id": 4, "type": "merge_2d", "params": { "clip_invert": true }, "in": { "drawings": [2], "clip": 3 } }),
            json!({ "id": 5, "type": "render_2d", "in": { "drawing": 4 } }),
        ]);
    } else {
        nodes.extend([
            json!({ "id": 4, "type": "fill_2d", "in": { "geometry": 3 } }),
            json!({ "id": 5, "type": "render_2d", "in": { "drawing": 2 } }),
            json!({ "id": 6, "type": "render_2d", "in": { "drawing": 4 } }),
            json!({ "id": 7, "type": "background", "params": { "paint": CLEAR, "width": SIZE.0, "height": SIZE.1 } }),
            json!({ "id": 8, "type": "merge", "params": { "invert": true }, "in": { "base": 7, "overlay": 5, "mask": 6 } }),
        ]);
    }
    scene(SIZE, json!(nodes))
}

#[test]
fn merge_2d_clips_its_drawings() {
    let blue = [40, 200, 255, 255];
    check(vec![
        Case::new(
            "a clip reveals the drawing as a mask of the clip's own render does",
            wipe(true),
            Expect::Matches(wipe(false).into()),
        )
        .frames([3.0, 9.0]),
        Case::new(
            "an inverted clip cuts its shape out as an inverted mask does",
            cut_out(true),
            Expect::Matches(cut_out(false).into()),
        ),
        Case::new(
            "an inverted clip leaves a hole",
            cut_out(true),
            Expect::Probes(vec![
                (80, 48, CLEAR),
                (44, 12, blue),
                (115, 85, blue),
                (130, 48, CLEAR),
            ]),
        ),
        // The outer merge moves the inner one and both clips, which overlap from (58, 14) to
        // (108, 44) on the canvas.
        Case::new(
            "a clipped merge inside a clipped merge shows only where both clips cover",
            scene(
                SIZE,
                json!([
                    { "id": 1, "type": "shape_2d", "params": { "width": 160, "height": 96 } },
                    { "id": 2, "type": "fill_2d", "params": { "paint": blue }, "in": { "geometry": 1 } },
                    { "id": 3, "type": "shape_2d", "params": { "width": 80, "height": 50, "position": [20, 10] } },
                    { "id": 4, "type": "merge_2d", "in": { "drawings": [2], "clip": 3 } },
                    { "id": 5, "type": "shape_2d", "params": { "width": 100, "height": 40, "position": [50, 0] } },
                    { "id": 6, "type": "merge_2d", "params": { "position": [8, 4] }, "in": { "drawings": [4], "clip": 5 } },
                    { "id": 7, "type": "render_2d", "in": { "drawing": 6 } }
                ]),
            ),
            Expect::Matches(
                scene(
                    SIZE,
                    json!(filled_shape(
                        1,
                        json!({ "width": 50, "height": 30, "position": [58, 14] }),
                        json!({ "paint": blue }),
                    )),
                )
                .into(),
            ),
        ),
    ]);
}

/// An outlined square sliding right 64 pixels a frame, at x = 40 on frame 2: fast enough that
/// `render_2d` gives it its most taps. A shutter of `motion_blur` is set on its `render_2d`, which
/// is wrapped in a `motion_blur` of `samples` when there are any.
fn sliding_outlined(motion_blur: f64, samples: Option<i64>) -> Scene {
    let mut nodes = vec![
        json!({ "id": 1, "type": "shape_2d", "params": { "width": 16, "height": 16, "position": "=vec2(frame * 64 - 88, 16)" } }),
        json!({ "id": 2, "type": "fill_2d", "params": { "paint": WHITE }, "in": { "geometry": 1 } }),
        json!({ "id": 3, "type": "stroke_2d", "params": { "paint": BLACK, "width": 4 }, "in": { "geometry": 1 } }),
        json!({ "id": 4, "type": "merge_2d", "in": { "drawings": [2, 3] } }),
        json!({ "id": 5, "type": "render_2d", "params": { "motion_blur": motion_blur }, "in": { "drawing": 4 } }),
    ];
    if let Some(samples) = samples {
        nodes.push(json!({ "id": 6, "type": "motion_blur", "params": { "samples": samples, "shutter": 180 }, "in": { "source": 5 } }));
    }
    scene((96, 48), json!(nodes)).frames(8)
}

/// A white outline of node `kind` with `outline` params placed by `placement`, drawn inside the
/// `instance_2d` and `merge_2d` nodes of `around`, innermost first, each with its params, under a
/// `render_2d` with a shutter of `motion_blur`, wrapped in a `motion_blur` of `samples` when there
/// are any.
fn placed_outline(
    kind: &str,
    outline: Value,
    placement: Value,
    around: &[(&str, Value)],
    motion_blur: f64,
    samples: Option<i64>,
) -> Scene {
    let mut params = outline;
    params
        .as_object_mut()
        .unwrap()
        .extend(placement.as_object().unwrap().clone());
    let mut nodes = vec![
        json!({ "id": 1, "type": kind, "params": params }),
        json!({ "id": 2, "type": "fill_2d", "params": { "paint": WHITE }, "in": { "geometry": 1 } }),
    ];
    let mut drawing = 2;
    for (index, (kind, params)) in around.iter().enumerate() {
        let id = 10 + index;
        let input = match *kind {
            "merge_2d" => json!({ "drawings": [drawing] }),
            _ => json!({ "drawing": drawing }),
        };
        nodes.push(json!({ "id": id, "type": kind, "params": params, "in": input }));
        drawing = id;
    }
    nodes.push(json!({ "id": 5, "type": "render_2d", "params": { "motion_blur": motion_blur }, "in": { "drawing": drawing } }));
    if let Some(samples) = samples {
        nodes.push(json!({ "id": 6, "type": "motion_blur", "params": { "samples": samples, "shutter": 180 }, "in": { "source": 5 } }));
    }
    scene((96, 48), json!(nodes)).frames(8)
}

/// A white square sliding right 24 pixels a frame, at x = 56 on frame 2.
fn sliding(motion_blur: f64, samples: Option<i64>) -> Scene {
    placed_outline(
        "shape_2d",
        json!({ "width": 16, "height": 16 }),
        json!({ "position": "=vec2(8 + frame * 24, 16)" }),
        &[],
        motion_blur,
        samples,
    )
}

#[test]
fn render_2d_blurs_placements_the_frame_cannot_show() {
    // The 16 pixel square is scaled to nothing on frame 2, and flips over the shutter.
    let flipping = |motion_blur, samples| {
        placed_outline(
            "shape_2d",
            json!({ "width": 16, "height": 16 }),
            json!({ "position": [40, 16], "scale": "=vec2((frame - 2) * 4, 1)" }),
            &[],
            motion_blur,
            samples,
        )
    };
    // The bar is as wide as drawn at the frame, and flips over the shutter, so the taps halfway
    // to either end have no width.
    let narrowing = |motion_blur, samples| {
        placed_outline(
            "path_2d",
            json!({ "data": "M 0 0 L 3.25 0 L 3.25 16 L 0 16 Z" }),
            json!({ "position": [40, 16], "scale": "=vec2(1 - 8 * abs(frame - 2), 1)" }),
            &[],
            motion_blur,
            samples,
        )
    };
    // An ellipse that turns a whole turn either side of the frame, so that it ends as it is at
    // the frame. Its smear is sampled by at most 32 taps, so it differs from 64 samples by more
    // than a still one does.
    let spinning = |motion_blur, samples| {
        placed_outline(
            "shape_2d",
            json!({ "geometry_kind": "ellipse", "width": 6, "height": 2 }),
            json!({ "position": [45, 23], "anchor": [3, 1], "rotation": "=1440 * frame" }),
            &[],
            motion_blur,
            samples,
        )
    };
    // The opacity of the copy can't be evaluated between frames.
    let fading = |opacity: Value, motion_blur, samples| {
        placed_outline(
            "shape_2d",
            json!({ "width": 16, "height": 16 }),
            json!({}),
            &[(
                "instance_2d",
                json!({ "count": 1, "position": "=vec2(8 + frame * 24, 16)", "opacity": opacity }),
            )],
            motion_blur,
            samples,
        )
    };
    let at = |case: Case| case.frames([2.0]);
    check(vec![
        at(Case::new(
            "a square scaled to nothing at the frame still blurs over the shutter",
            flipping(180.0, None),
            Expect::Matches(flipping(0.0, Some(64)).into()),
        )),
        at(Case::new(
            "taps that scale a bar to nothing draw nothing and still count",
            narrowing(180.0, None),
            Expect::Matches(narrowing(0.0, Some(64)).into()),
        )
        .tolerance(3)),
        at(Case::new(
            "whole turns over the shutter blur an ellipse that ends as it started",
            spinning(180.0, None),
            Expect::Matches(spinning(0.0, Some(64)).into()),
        )
        .tolerance(6)),
        at(Case::new(
            "an instance's opacity is only evaluated at the frame",
            fading(
                json!("=if(frame == floor(frame), 1, 'unused')"),
                180.0,
                None,
            ),
            Expect::Matches(fading(json!(1), 180.0, None).into()),
        )
        .tolerance(0)),
    ]);
}

#[test]
fn render_2d_blurs_turns_and_scales_through_its_parents() {
    // An ellipse a whole number of turns from where it is at the frame at both ends.
    let spinning = |motion_blur, samples| {
        placed_outline(
            "shape_2d",
            json!({ "geometry_kind": "ellipse", "width": 6, "height": 2 }),
            json!({ "position": [45, 23], "anchor": [3, 1], "rotation": "=45 + 1440 * frame" }),
            &[],
            motion_blur,
            samples,
        )
    };
    // A square scaled to nothing at the frame and at both ends, but not between them.
    let swapping = |motion_blur, samples| {
        placed_outline(
            "shape_2d",
            json!({ "width": 16, "height": 16 }),
            json!({
                "position": [40, 16],
                "scale": "=vec2(4 * abs(frame - 2), 1 - 4 * abs(frame - 2))",
            }),
            &[],
            motion_blur,
            samples,
        )
    };
    // A triangle around its middle, which a `merge_2d` turns 200 degrees after the frame.
    let triangle = json!({ "data": "M 0 0 L 16 8 L 0 16 Z" });
    let copied = |motion_blur, samples| {
        placed_outline(
            "path_2d",
            triangle.clone(),
            json!({ "position": [36, 16] }),
            &[
                ("instance_2d", json!({ "count": 1, "position": [4, 0] })),
                (
                    "merge_2d",
                    json!({ "anchor": [48, 24], "rotation": "=max(0, 800 * (frame - 2))" }),
                ),
            ],
            motion_blur,
            samples,
        )
    };
    // The triangle turns 100 degrees about its middle after the frame, in a mirrored `merge_2d`.
    let mirrored = |motion_blur, samples| {
        placed_outline(
            "path_2d",
            triangle.clone(),
            json!({
                "position": [40, 16],
                "anchor": [8, 8],
                "rotation": "=max(0, 400 * (frame - 2))",
            }),
            &[("merge_2d", json!({ "anchor": [48, 24], "scale": [-1, 1] }))],
            motion_blur,
            samples,
        )
    };
    // A square whose scale goes from 1 at the frame to -1 at both ends, through nothing.
    let shrinking = |motion_blur, samples| {
        placed_outline(
            "shape_2d",
            json!({ "width": 16, "height": 16 }),
            json!({
                "position": [40, 16],
                "anchor": [8, 8],
                "scale": "=vec2(1 - 8 * abs(frame - 2), 1 - 8 * abs(frame - 2))",
            }),
            &[],
            motion_blur,
            samples,
        )
    };
    // A circle turning about its middle under a still shadow, whose offset stays to its right.
    let shadowed = |rotation: Value| {
        placed_outline(
            "shape_2d",
            json!({ "geometry_kind": "ellipse", "width": 16, "height": 16 }),
            json!({ "position": [24, 16], "anchor": [8, 8], "rotation": rotation }),
            &[(
                "shadow_2d",
                json!({ "shadows": [{ "color": [255, 0, 0, 255], "offset": [16, 0], "radius": 0, "opacity": 1 }] }),
            )],
            180.0,
            None,
        )
    };
    // A still circle whose shadow a `merge_2d` turns about it half a turn each way within the
    // shutter, so it sweeps a full ring, though it is in the same place at both ends.
    let orbiting = |motion_blur, samples| {
        placed_outline(
            "shape_2d",
            json!({ "geometry_kind": "ellipse", "width": 8, "height": 8 }),
            json!({ "position": [44, 20] }),
            &[
                (
                    "shadow_2d",
                    json!({ "shadows": [{ "color": [255, 0, 0, 255], "offset": [16, 0], "radius": 0, "opacity": 1 }] }),
                ),
                (
                    "merge_2d",
                    json!({ "anchor": [48, 24], "rotation": "=720 * frame" }),
                ),
            ],
            motion_blur,
            samples,
        )
    };
    // A circle that turns against its `merge_2d`, so it holds still while its shadow sweeps the
    // ring `orbiting` does.
    let unturned = |motion_blur, samples| {
        placed_outline(
            "shape_2d",
            json!({ "geometry_kind": "ellipse", "width": 8, "height": 8 }),
            json!({ "position": [44, 20], "anchor": [4, 4], "rotation": "=-720 * frame" }),
            &[
                (
                    "shadow_2d",
                    json!({ "shadows": [{ "color": [255, 0, 0, 255], "offset": [16, 0], "radius": 0, "opacity": 1 }] }),
                ),
                (
                    "merge_2d",
                    json!({ "anchor": [48, 24], "rotation": "=720 * frame" }),
                ),
            ],
            motion_blur,
            samples,
        )
    };
    // `orbiting` under a still shadow, whose shadow of the turning shadow sweeps a ring to the
    // left of it.
    let nested = |motion_blur, samples| {
        placed_outline(
            "shape_2d",
            json!({ "geometry_kind": "ellipse", "width": 8, "height": 8 }),
            json!({ "position": [44, 20] }),
            &[
                (
                    "shadow_2d",
                    json!({ "shadows": [{ "color": [255, 0, 0, 255], "offset": [16, 0], "radius": 0, "opacity": 1 }] }),
                ),
                (
                    "merge_2d",
                    json!({ "anchor": [48, 24], "rotation": "=720 * frame" }),
                ),
                (
                    "shadow_2d",
                    json!({ "shadows": [{ "color": [0, 0, 255, 255], "offset": [-24, 0], "radius": 0, "opacity": 1 }] }),
                ),
            ],
            motion_blur,
            samples,
        )
    };
    let matches = |name: &str, picture: &dyn Fn(f64, Option<i64>) -> Scene| {
        Case::new(
            name,
            picture(180.0, None),
            Expect::Matches(picture(0.0, Some(64)).into()),
        )
        .frames([2.0])
    };
    // At most 32 taps sample each smear, which differs from 64 samples by as much as 32 samples
    // do.
    check(vec![
        matches("whole turns blur when the ends match the frame", &spinning).tolerance(6),
        matches(
            "a square blurs between the places it can't be drawn",
            &swapping,
        )
        .tolerance(4),
        matches("a copy turns once with its merge", &copied).tolerance(6),
        matches(
            "a mirrored merge turns what it holds the other way",
            &mirrored,
        )
        .tolerance(6),
        matches(
            "both scales flipping shrink a square through nothing",
            &shrinking,
        )
        .tolerance(3),
        matches("a shadow's offset turns along its merge's arc", &orbiting).tolerance(6),
        matches(
            "a still drawable's turning shadow takes a tap per pixel it sweeps",
            &unturned,
        )
        .tolerance(6),
        matches(
            "a shadow of a shadow turns each offset with its own merge",
            &nested,
        )
        .tolerance(6),
        Case::new(
            "a still shadow of a turning circle stays where its offset puts it",
            shadowed(json!("=360 * frame")),
            Expect::Matches(shadowed(json!(0)).into()),
        )
        .frames([2.0]),
    ]);
}

#[test]
fn render_2d_blurs_what_moves_within_its_shutter() {
    let at = |case: Case| case.frames([2.0]);
    let still = |motion_blur| {
        placed_outline(
            "shape_2d",
            json!({ "width": 16, "height": 16 }),
            json!({ "position": [56, 16] }),
            &[],
            motion_blur,
            None,
        )
    };
    check(vec![
        at(Case::new(
            "a sliding square matches a motion_blur of many samples",
            sliding(180.0, None),
            Expect::Matches(sliding(0.0, Some(64)).into()),
        )),
        at(Case::new(
            "a sliding square's fill and outline blur together",
            sliding_outlined(180.0, None),
            Expect::Matches(sliding_outlined(0.0, Some(64)).into()),
        )),
        at(Case::new(
            "a closed shutter draws the square at the frame",
            sliding(0.0, None),
            Expect::Matches(still(0.0).into()),
        )
        .tolerance(0)),
        at(Case::new(
            "a still square is unchanged",
            still(180.0),
            Expect::Matches(still(0.0).into()),
        )
        .tolerance(0)),
        at(Case::new(
            "the shutter is off inside a motion_blur that samples",
            sliding(180.0, Some(4)),
            Expect::Matches(sliding(0.0, Some(4)).into()),
        )
        .tolerance(0)),
    ]);
}

#[test]
fn render_2d_blurs_what_moves_under_a_clip_but_not_the_clip() {
    // The square slides across the clip's right edge, at x = 60.
    let clipped = |motion_blur: f64, samples: Option<i64>| {
        let mut nodes = vec![
            json!({ "id": 1, "type": "shape_2d", "params": { "width": 16, "height": 16, "position": "=vec2(8 + frame * 24, 16)" } }),
            json!({ "id": 2, "type": "fill_2d", "params": { "paint": WHITE }, "in": { "geometry": 1 } }),
            json!({ "id": 3, "type": "shape_2d", "params": { "width": 60, "height": 48 } }),
            json!({ "id": 4, "type": "merge_2d", "in": { "drawings": [2], "clip": 3 } }),
            json!({ "id": 5, "type": "render_2d", "params": { "motion_blur": motion_blur }, "in": { "drawing": 4 } }),
        ];
        if let Some(samples) = samples {
            nodes.push(json!({ "id": 6, "type": "motion_blur", "params": { "samples": samples, "shutter": 180 }, "in": { "source": 5 } }));
        }
        scene((96, 48), json!(nodes)).frames(8)
    };
    // The clip's right edge crosses the still square at the frame, at x = 48.
    let wiping = |motion_blur: f64| {
        scene(
            (96, 48),
            json!([
                { "id": 1, "type": "shape_2d", "params": { "width": 16, "height": 16, "position": [40, 16] } },
                { "id": 2, "type": "fill_2d", "params": { "paint": WHITE }, "in": { "geometry": 1 } },
                { "id": 3, "type": "shape_2d", "params": { "width": 96, "height": 48, "position": "=vec2(frame * 24 - 72, 0)" } },
                { "id": 4, "type": "merge_2d", "in": { "drawings": [2], "clip": 3 } },
                { "id": 5, "type": "render_2d", "params": { "motion_blur": motion_blur }, "in": { "drawing": 4 } }
            ]),
        )
        .frames(8)
    };
    check(vec![
        Case::new(
            "a square sliding under a still clip matches a motion_blur of many samples",
            clipped(180.0, None),
            Expect::Matches(clipped(0.0, Some(64)).into()),
        )
        .frames([2.0]),
        Case::new(
            "a moving clip cuts where it is at the frame",
            wiping(180.0),
            Expect::Matches(wiping(0.0).into()),
        )
        .frames([1.0])
        .tolerance(0),
    ]);
}
