//! Audio preparation: loading a composition whose precompositions carry sound, planning its
//! whole timeline as the browser preview does, and planning one second as a render chunk does.
//!
//! Each case places `n` two-second templates one after another, each with a `clip` node for its
//! picture and an audio clip for its sound. The root runs ten seconds past the last, so the tail
//! plan has every placement outside its range.

use std::time::{Duration, Instant};

use anyhow::anyhow;
use serde_json::{Value, json};

use crate::bench::report::{SummaryReport, format_duration};

const FPS: u64 = 30;
const TEMPLATE_FRAMES: u64 = 60;
const TAIL_FRAMES: u64 = 300;
const SAMPLE_RATE: u64 = 48_000;

#[derive(Clone, Copy)]
struct Case {
    placements: usize,
    /// Each placement plays its own template instead of one shared template.
    independent: bool,
    animated: bool,
    /// The placed template plays a second template that holds the sound.
    nested: bool,
}

impl Case {
    fn name(&self) -> String {
        format!(
            "{}{}{}",
            if self.independent {
                "independent"
            } else {
                "shared"
            },
            if self.animated { "-animated" } else { "" },
            if self.nested { "-nested" } else { "" },
        )
    }

    fn template_name(&self, index: usize) -> String {
        if self.independent {
            format!("card{index}")
        } else {
            "card".to_string()
        }
    }

    fn root_frames(&self) -> u64 {
        self.placements as u64 * TEMPLATE_FRAMES + TAIL_FRAMES
    }
}

fn picture() -> (Value, Value) {
    (
        json!([
            { "id": 1, "type": "background" },
            { "id": 2, "type": "media_output" }
        ]),
        json!([{ "from_node": 1, "to_node": 2, "to_port": "source" }]),
    )
}

fn sound(case: &Case) -> Value {
    let gain = if case.animated {
        json!("=0.5 + 0.5 * sin(time * 6)")
    } else {
        json!(0.8)
    };
    json!({
        "tracks": [{ "id": "t" }],
        "clips": [{
            "id": "c", "source": "tone", "track_id": "t",
            "start_seconds": 0, "duration_seconds": 2, "gain": gain
        }]
    })
}

fn template(case: &Case) -> Value {
    let (nodes, connections) = if case.nested {
        (
            json!([
                { "id": 1, "type": "clip", "params": { "composition": "inner", "duration_frames": TEMPLATE_FRAMES } },
                { "id": 2, "type": "media_output" }
            ]),
            json!([{ "from_node": 1, "to_node": 2, "to_port": "source" }]),
        )
    } else {
        picture()
    };
    let mut template = json!({
        "timeline": { "fps": FPS, "duration_frames": TEMPLATE_FRAMES },
        "nodes": nodes,
        "connections": connections
    });
    template["audio"] = if case.nested {
        json!({
            "tracks": [{ "id": "t" }],
            "clips": [{
                "id": "p", "composition": "inner", "track_id": "t",
                "duration_frames": TEMPLATE_FRAMES
            }]
        })
    } else {
        sound(case)
    };
    template
}

fn document(case: &Case) -> Value {
    let mut compositions = serde_json::Map::new();
    for index in 0..case.placements {
        compositions.insert(case.template_name(index), template(case));
    }
    if case.nested {
        let (nodes, connections) = picture();
        compositions.insert(
            "inner".to_string(),
            json!({
                "timeline": { "fps": FPS, "duration_frames": TEMPLATE_FRAMES },
                "audio": sound(case),
                "nodes": nodes,
                "connections": connections
            }),
        );
    }
    let mut nodes = vec![
        json!({ "id": 1, "type": "multimerge" }),
        json!({ "id": 2, "type": "media_output" }),
    ];
    let mut connections = vec![json!({ "from_node": 1, "to_node": 2, "to_port": "source" })];
    let mut clips = Vec::new();
    for index in 0..case.placements {
        let id = 10 + index as u64;
        let timing = json!({
            "composition": case.template_name(index),
            "start_frame": index as u64 * TEMPLATE_FRAMES,
            "duration_frames": TEMPLATE_FRAMES
        });
        nodes.push(json!({ "id": id, "type": "clip", "params": timing }));
        connections.push(json!({ "from_node": id, "to_node": 1, "to_port": "layers" }));
        let mut clip = timing;
        clip["id"] = json!(format!("p{index}"));
        clip["track_id"] = json!("t");
        clips.push(clip);
    }
    json!({
        "timeline": { "fps": FPS, "duration_frames": case.root_frames() },
        "render_settings": { "width": 64, "height": 36 },
        "assets": { "tone": "audio" },
        "compositions": compositions,
        "audio": { "tracks": [{ "id": "t" }], "clips": clips },
        "nodes": nodes,
        "connections": connections
    })
}

fn sample(frame: u64) -> u64 {
    frame * SAMPLE_RATE / FPS
}

fn mean(
    iterations: usize,
    mut run: impl FnMut() -> anyhow::Result<()>,
) -> anyhow::Result<Duration> {
    let started = Instant::now();
    for _ in 0..iterations {
        run()?;
    }
    Ok(started.elapsed().div_f64(iterations as f64))
}

/// One template of 2,048 one-frame clips, placed 512 times for a frame every 30 frames from frame
/// 30, so the first frame of the root has none of them.
fn outside_document() -> Value {
    let clips: Vec<Value> = (0..2_048)
        .map(|index| {
            json!({
                "id": format!("c{index}"), "source": "tone", "track_id": "t",
                "start_seconds": 0, "duration_seconds": 1.0 / FPS as f64
            })
        })
        .collect();
    let (nodes, connections) = picture();
    let placements: Vec<Value> = (0..512)
        .map(|index| {
            json!({
                "id": format!("p{index}"), "composition": "card", "track_id": "t",
                "start_frame": 30 + index * 30, "duration_frames": 1
            })
        })
        .collect();
    json!({
        "timeline": { "fps": FPS, "duration_frames": 30 + 512 * 30 },
        "render_settings": { "width": 64, "height": 36 },
        "assets": { "tone": "audio" },
        "compositions": {
            "card": {
                "timeline": { "fps": FPS, "duration_frames": 1 },
                "audio": { "tracks": [{ "id": "t" }], "clips": clips },
                "nodes": nodes.clone(),
                "connections": connections.clone()
            }
        },
        "audio": { "tracks": [{ "id": "t" }], "clips": placements },
        "nodes": nodes,
        "connections": connections
    })
}

/// Plans the root's first frame of [`outside_document`], which nothing sounds in.
fn run_outside(iterations: usize) -> anyhow::Result<()> {
    let composition = lumen_engine::json::parse_value(&outside_document())
        .map_err(|error| anyhow!("outside: {error}"))?;
    let frame = SAMPLE_RATE / FPS;
    let time = mean(iterations, || {
        let plan = lumen_engine::audio::plan(&composition, None, 0, frame)?;
        anyhow::ensure!(plan.segments.is_empty(), "the first frame should be silent");
        Ok(())
    })?;
    println!(
        "audio_bench case=outside placements=512 first_frame_plan_us={:.1}",
        time.as_secs_f64() * 1e6
    );
    Ok(())
}

pub fn run() -> anyhow::Result<()> {
    let (iterations, outside) = parse_args()?;
    if outside {
        return run_outside(iterations);
    }
    let mut summary = SummaryReport::new(
        "Audio preparation benchmark summary",
        [
            "case",
            "placements",
            "load",
            "preview plan",
            "1 s plan (middle)",
            "1 s plan (tail)",
        ],
    );
    let mut cases = Vec::new();
    for placements in [2, 20, 50, 100] {
        for (independent, animated, nested) in [
            (false, false, false),
            (true, false, false),
            (false, true, false),
            (true, true, false),
            (false, false, true),
        ] {
            cases.push(Case {
                placements,
                independent,
                animated,
                nested,
            });
        }
    }
    for case in cases {
        let document = document(&case);
        let load = || {
            lumen_engine::json::parse_value(&document)
                .map_err(|error| anyhow!("{}: {error}", case.name()))
        };
        let composition = load()?;
        let load_time = mean(iterations, || load().map(drop))?;
        let preview = mean(iterations, || {
            lumen_engine::audio::preview_plan(&composition, None)?;
            Ok(())
        })?;
        let middle = sample(case.placements as u64 / 2 * TEMPLATE_FRAMES);
        let range = |start: u64| {
            mean(iterations, || {
                lumen_engine::audio::plan(&composition, None, start, SAMPLE_RATE)?;
                Ok(())
            })
        };
        let middle_time = range(middle)?;
        let tail_time = range(sample(case.placements as u64 * TEMPLATE_FRAMES + FPS))?;
        println!(
            "audio_bench case={} placements={} load_us={:.1} preview_plan_us={:.1} middle_plan_us={:.1} tail_plan_us={:.1}",
            case.name(),
            case.placements,
            load_time.as_secs_f64() * 1e6,
            preview.as_secs_f64() * 1e6,
            middle_time.as_secs_f64() * 1e6,
            tail_time.as_secs_f64() * 1e6,
        );
        summary.push_row(vec![
            case.name(),
            case.placements.to_string(),
            format_duration(load_time),
            format_duration(preview),
            format_duration(middle_time),
            format_duration(tail_time),
        ]);
    }
    summary.print();
    Ok(())
}

fn parse_args() -> anyhow::Result<(usize, bool)> {
    let mut iterations = 5;
    let mut outside = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--iterations" => {
                iterations = args
                    .next()
                    .and_then(|value| value.parse::<usize>().ok())
                    .filter(|&count| count > 0)
                    .ok_or_else(|| anyhow!("--iterations takes a positive integer"))?;
            }
            // Only the clips placed outside the planned range, for a peak-memory measurement.
            "--outside" => outside = true,
            "--help" | "-h" => {
                println!("usage: lumen-bench-audio [--iterations N] [--outside]");
                std::process::exit(0);
            }
            _ => return Err(anyhow!("unknown argument `{arg}`")),
        }
    }
    Ok((iterations, outside))
}
