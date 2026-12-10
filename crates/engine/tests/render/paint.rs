//! Gradients drawn by `background`, with a black-to-white ramp so a pixel's value is its position
//! along the gradient.

use serde_json::{Value, json};

use crate::support::{Case, Expect, check, scene};

fn grey(value: u8) -> [u8; 4] {
    [value, value, value, 255]
}

fn ramp(width: u32, height: u32, mut paint: Value) -> crate::support::Scene {
    paint["stops"] = json!([
        { "offset": 0, "color": [0, 0, 0, 255] },
        { "offset": 1, "color": [255, 255, 255, 255] },
    ]);
    background(width, height, paint)
}

fn background(width: u32, height: u32, paint: Value) -> crate::support::Scene {
    scene(
        (width, height),
        json!([{ "id": 1, "type": "background", "params": {
            "paint": paint, "width": width, "height": height, "paint_supersample": false
        } }]),
    )
}

/// A row of `x` positions on a 16 × 1 canvas, where the gradient reaches 1 at x = 8.
fn along_the_row(paint: Value, values: [u8; 5]) -> (crate::support::Scene, Expect) {
    let probes = [0, 4, 8, 12, 15]
        .into_iter()
        .zip(values)
        .map(|(x, value)| (x, 0, grey(value)))
        .collect();
    (ramp(16, 1, paint), Expect::Probes(probes))
}

#[test]
fn spread_modes_continue_a_gradient_past_its_end() {
    let spreads = [
        ("pad", [16, 143, 255, 255, 255]),
        ("repeat", [16, 143, 16, 143, 239]),
        ("reflect", [16, 143, 239, 112, 16]),
    ];
    let mut cases = Vec::new();
    for (spread, values) in spreads {
        let linear = json!({
            "type": "linear_gradient", "start": [0, 0], "end": [0.5, 0], "spread": spread
        });
        let radial = json!({
            "type": "radial_gradient", "center": [0, 0.5], "radius": [0.5, 0.5], "spread": spread
        });
        let user_space = json!({
            "type": "linear_gradient", "units": "user_space", "start": [0, 0], "end": [8, 0],
            "spread": spread
        });
        for (kind, paint) in [
            ("linear", linear),
            ("radial", radial),
            ("user space", user_space),
        ] {
            // Every kind spreads its position alike, so the other kinds take one spread.
            if kind != "linear" && spread != "reflect" {
                continue;
            }
            let (scene, expect) = along_the_row(paint, values);
            cases.push(Case::new(format!("{kind} {spread}"), scene, expect).tolerance(2));
        }
    }
    check(cases);
}

#[test]
fn a_padded_gradient_ends_on_its_last_stop() {
    let blue = [0, 0, 255, 255];
    let cases = [("coincident", 1.0), ("distinct", 0.999999)]
        .into_iter()
        .map(|(name, red_offset)| {
            let paint = json!({
                "type": "linear_gradient", "start": [0, 0], "end": [0.01, 0],
                "stops": [[red_offset, [255, 0, 0]], [1.0, [0, 0, 255]]],
            });
            Case::new(
                name,
                background(1, 1, paint),
                Expect::Probes(vec![(0, 0, blue)]),
            )
        })
        .collect();
    check(cases);
}

#[test]
fn conic_gradients_sweep_clockwise_from_the_left_and_ignore_the_spread() {
    let probes = |values: [u8; 6]| {
        let positions = [(3, 2), (2, 3), (0, 1), (1, 0), (3, 1), (0, 3)];
        Expect::Probes(
            positions
                .into_iter()
                .zip(values)
                .map(|((x, y), value)| (x, y, grey(value)))
                .collect(),
        )
    };
    let conic = |extra: Value| {
        let mut paint = json!({ "type": "conic_gradient", "center": [0.5, 0.5] });
        paint
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        paint
    };
    let mut cases = Vec::new();
    for spread in ["pad", "repeat", "reflect"] {
        cases.push(
            Case::new(
                format!("conic {spread}"),
                ramp(4, 4, conic(json!({ "spread": spread }))),
                probes([141, 178, 13, 51, 114, 223]),
            )
            .tolerance(2),
        );
    }
    cases.push(
        Case::new(
            "conic rotated a quarter turn",
            ramp(4, 4, conic(json!({ "angle": 90 }))),
            probes([77, 114, 204, 242, 51, 159]),
        )
        .tolerance(2),
    );
    check(cases);
}

/// Seven black stops, then a white one at the end of a 16 × 1 linear gradient.
fn black_then_white(black_stops: usize) -> Value {
    let mut stops = vec![json!([1.0, [255, 255, 255]])];
    stops.extend((0..black_stops).map(|index| json!([index as f64 / 7.0, [0, 0, 0]])));
    json!({ "type": "linear_gradient", "stops": stops })
}

#[test]
fn a_gradient_uses_all_eight_stops_and_refuses_a_ninth() {
    check(vec![
        Case::new(
            "eight stops",
            background(16, 1, black_then_white(7)),
            Expect::Probes(vec![(0, 0, grey(0)), (15, 0, grey(199))]),
        )
        .tolerance(2),
    ]);

    let error = lumen_engine::json::parse_value(&background(16, 1, black_then_white(8)).0)
        .expect_err("nine stops must not load");
    let error = format!("{error:#}");
    assert!(
        error.contains("9 stops") && error.contains("at most 8"),
        "{error}"
    );
}

#[test]
fn linear_srgb_interpolation_blends_in_linear_light() {
    let paint = |interpolation: &str| {
        json!({
            "type": "linear_gradient", "start": [0, 0], "end": [1, 0],
            "interpolation": interpolation
        })
    };
    let translucent = json!({
        "type": "linear_gradient", "start": [0, 0], "end": [1, 0],
        "interpolation": "linear_srgb",
        "stops": [
            { "offset": 0, "color": [255, 255, 255, 255] },
            { "offset": 1, "color": [0, 0, 0, 0] },
        ]
    });
    let midpoint = |scene| Expect::Probes(vec![(8, 0, scene)]);
    check(vec![
        Case::new(
            "srgb",
            ramp(17, 1, paint("srgb")),
            midpoint([128, 128, 128, 255]),
        )
        .tolerance(2),
        Case::new(
            "linear_srgb",
            ramp(17, 1, paint("linear_srgb")),
            midpoint([188, 188, 188, 255]),
        )
        .tolerance(2),
        // Premultiplied linear white at half alpha is still white, so no dark fringe appears.
        Case::new(
            "linear_srgb to a transparent stop",
            background(17, 1, translucent),
            midpoint([128, 128, 128, 128]),
        )
        .tolerance(2),
    ]);
}

#[test]
fn a_focal_point_moves_the_start_of_a_radial_gradient() {
    let radial = |extra: Value| {
        let mut paint = json!({ "type": "radial_gradient", "center": [0.5, 0.5], "radius": 0.5 });
        paint
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        paint
    };
    let row = |paint| ramp(16, 1, paint);
    let probes = |values: [u8; 5]| {
        Expect::Probes(
            [0, 4, 8, 12, 15]
                .into_iter()
                .zip(values)
                .map(|(x, value)| (x, 0, grey(value)))
                .collect(),
        )
    };
    check(vec![
        Case::new(
            "no focal",
            row(radial(json!({}))),
            probes([239, 112, 16, 143, 239]),
        )
        .tolerance(2),
        Case::new(
            "focal at the center",
            row(radial(json!({ "focal": [0.5, 0.5] }))),
            Expect::Matches(row(radial(json!({}))).into()),
        ),
        // The focal point is the centre of pixel 4, which is where t reaches 0.
        Case::new(
            "off-centre focal",
            row(radial(json!({ "focal": [0.28125, 0.5] }))),
            probes([227, 0, 89, 177, 244]),
        )
        .tolerance(2),
        Case::new(
            "focal outside the radius",
            row(radial(json!({ "focal": [2, 0.5] }))),
            probes([247, 183, 119, 55, 7]),
        )
        .tolerance(2),
        Case::new(
            "focal on the radius",
            row(radial(json!({ "focal": [1, 0.5] }))),
            probes([247, 183, 119, 55, 7]),
        )
        .tolerance(2),
    ]);
}

#[test]
fn a_gradient_point_from_an_expression_matches_its_literal_at_each_frame() {
    let fill = |end: Value| {
        scene(
            (40, 4),
            json!(crate::support::filled_shape(
                1,
                json!({ "position": [20, 2], "width": 80, "height": 8 }),
                json!({ "paint": {
                    "type": "linear", "units": "user_space", "start": [0, 0], "end": end,
                    "stops": [[0, [0, 0, 0]], [1, [255, 255, 255]]]
                } }),
            )),
        )
        .frames(4)
    };
    check(vec![
        Case::new(
            "end at vec2(frame * 10, 0)",
            fill(json!("=vec2(frame * 10, 0)")),
            Expect::PerFrame(vec![
                Expect::Matches(fill(json!([10, 0])).into()),
                Expect::Matches(fill(json!([30, 0])).into()),
            ]),
        )
        .frames([1.0, 3.0]),
    ]);
}

#[test]
fn a_stop_color_from_an_expression_matches_its_literal() {
    let ramp_from = |color: Value| {
        background(
            16,
            1,
            json!({ "type": "linear", "stops": [[0, color], [1, [255, 255, 255]]] }),
        )
        .frames(4)
    };
    check(vec![
        Case::new(
            "rgb(frame * 50, 0, 255) at frame 2",
            ramp_from(json!("=rgb(frame * 50, 0, 255)")),
            Expect::Matches(ramp_from(json!([100, 0, 255])).into()),
        )
        .frames([2.0]),
    ]);
}
