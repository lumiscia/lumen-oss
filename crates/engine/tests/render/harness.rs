//! The guarantees the harness itself makes.

use std::panic::{AssertUnwindSafe, catch_unwind};

use serde_json::json;

use crate::support::{
    CLEAR, Case, Expect, GREEN, RED, Scene, check_matching, filled_shape, panic_message, scene,
    within_rounding,
};

fn solid((width, height): (u32, u32), color: [u8; 4]) -> Scene {
    scene(
        (width, height),
        json!([{ "id": 1, "type": "background", "params": {
            "paint": color, "width": width, "height": height
        } }]),
    )
}

/// A 14 × 11 translucent orange shape at `position`, through `effect`, on a 384 × 288 canvas.
fn shape_through(position: serde_json::Value, effect: serde_json::Value) -> Scene {
    let mut nodes = filled_shape(
        1,
        json!({ "position": position, "width": 14, "height": 11 }),
        json!({ "paint": [255, 100, 0, 200] }),
    );
    let mut effect = effect;
    effect["id"] = json!(2);
    effect["in"] = json!({ "source": 1 });
    nodes.push(effect);
    scene((384, 288), json!(nodes))
}

#[test]
fn failures_name_every_failed_row_and_the_filter_selects_rows() {
    let rows = || {
        vec![
            Case::new("wrong color", solid((2, 2), RED), Expect::Uniform(GREEN)),
            Case::new("right color", solid((2, 2), RED), Expect::Uniform(RED)),
            Case::new(
                "wrong bound",
                shape_through(
                    json!([2, 3]),
                    json!({ "type": "blur", "params": { "radius": 3 } }),
                ),
                Expect::Nonblank,
            )
            .bounded(false),
            Case::new("blank", solid((2, 2), CLEAR), Expect::Nonblank),
        ]
    };
    let cases = rows();
    let failure = catch_unwind(AssertUnwindSafe(|| check_matching(cases, None))).unwrap_err();
    let message = panic_message(&*failure);
    assert!(message.starts_with("3 of 4 rows failed"), "{message}");
    assert!(
        message.contains("wrong color: frame 0: pixel (0, 0)"),
        "{message}"
    );
    assert!(message.contains("wrong bound: "), "{message}");
    assert!(message.contains("blank: frame 0 is blank"), "{message}");
    assert!(!message.contains("right color"), "{message}");

    check_matching(rows(), Some("right"));
}

#[test]
fn rounding_oracle_allows_only_rare_single_steps() {
    let reference = vec![100; 4000];
    let with = |changes: &[(usize, u8)]| {
        let mut pixels = reference.clone();
        for &(index, value) in changes {
            pixels[index] = value;
        }
        pixels
    };
    let off_by_one = |count: usize| (0..count).map(|index| (index, 101)).collect::<Vec<_>>();

    assert_eq!(within_rounding(&reference, &reference), Ok(()));
    assert_eq!(within_rounding(&with(&off_by_one(4)), &reference), Ok(()));
    assert_eq!(
        within_rounding(&with(&off_by_one(5)), &reference),
        Err("5 of 4000 bytes differ".to_string())
    );
    assert_eq!(
        within_rounding(&with(&[(7, 102)]), &reference),
        Err("byte 7 (pixel 1, channel 3) is 102, expected 100".to_string())
    );
    assert!(within_rounding(&reference[..4], &reference).is_err());
    assert!(within_rounding(&[], &[]).is_err());
}
