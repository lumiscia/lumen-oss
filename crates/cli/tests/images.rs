#![cfg(target_os = "linux")]

//! Drives the real `lumen` binary on lavapipe to write stills, image sequences and ranged
//! videos. Skips when lavapipe isn't installed.

mod support;

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use lumen_ffmpeg::{DecodeMode, DecodedVideoFrame, InputContext, VideoDecoder, VideoDecoderConfig};
use serde_json::json;
use support::lavapipe_icd;

fn lumen(icd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lumen"))
        .args(args)
        .env_remove("LUMEN_VIDEO_ENCODER")
        .env_remove("LUMEN_HARDWARE_DECODE")
        .env("VK_ICD_FILENAMES", icd)
        .env("LUMEN_GPU_FORCE_FALLBACK_ADAPTER", "1")
        .env("WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER", "1")
        .env("WGPU_BACKEND", "vulkan")
        .env("WGPU_POWER_PREF", "none")
        .env("NO_COLOR", "1")
        .output()
        .expect("run lumen")
}

/// Red grows with the frame number, so a frame's image says which frame it is.
fn write_composition(directory: &Path) -> PathBuf {
    let path = directory.join("composition.json");
    let composition = json!({
        "timeline": { "fps": 30, "duration_frames": 30 },
        "render_settings": { "width": 64, "height": 48 },
        "assets": { "spare.png": "image" },
        "nodes": [
            {
                "id": 1,
                "type": "background",
                "params": { "paint": "=tween(#000000, #ff0000, 0, 29, 'linear')", "width": 64, "height": 48 }
            },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "from_port": "output", "to_node": 2, "to_port": "source" }]
    });
    fs::write(&path, composition.to_string()).expect("write composition");
    path
}

fn red_of(path: &Path) -> u8 {
    let image = image::open(path).expect("decode image").to_rgb8();
    assert_eq!(image.dimensions(), (64, 48));
    image.get_pixel(32, 24)[0]
}

fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(directory)
        .expect("read dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    names.sort();
    names
}

fn video_frames(path: &Path) -> usize {
    let mut input = InputContext::open(path.to_string_lossy().to_string()).expect("open video");
    let stream_index = input
        .best_video_stream()
        .expect("video stream")
        .stream_index;
    let mut decoder = VideoDecoder::open(
        &input,
        VideoDecoderConfig {
            stream_index,
            mode: DecodeMode::Cpu,
        },
    )
    .expect("open decoder");
    let mut count = 0;
    let mut take = |decoder: &mut VideoDecoder| {
        while let Some(frame) = decoder.receive_video_frame().expect("receive frame") {
            assert!(matches!(frame, DecodedVideoFrame::Yuv(_)));
            count += 1;
        }
    };
    while let Some(packet) = input.read_packet().expect("read packet") {
        decoder.send_packet(&packet).expect("send packet");
        take(&mut decoder);
    }
    decoder.send_eof().expect("send eof");
    take(&mut decoder);
    count
}

#[test]
fn writes_stills_sequences_and_ranged_videos() {
    let Some(icd) = lavapipe_icd() else { return };
    let directory = tempfile::tempdir().unwrap();
    let composition = write_composition(directory.path());
    let composition = composition.to_str().unwrap();
    let out = directory.path().join("out");
    let run = |args: &[&str]| {
        let output = lumen(&icd, &[&["render", composition], args].concat());
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            stderr
                .matches("warning asset.unused at /assets/spare.png:")
                .count(),
            1,
            "{stderr}"
        );
        String::from_utf8(output.stdout).expect("utf-8 stdout")
    };

    let profile = run(&[
        "--profile-nodes",
        "--output",
        out.join("early.png").to_str().unwrap(),
        "--frame",
        "3",
    ]);
    assert!(
        profile.contains("gpu resources peak_frame_bytes="),
        "{profile}"
    );
    run(&[
        "--output",
        out.join("late.png").to_str().unwrap(),
        "--frame",
        "20",
    ]);
    run(&["--output", out.join("first.jpg").to_str().unwrap()]);
    let (early, late) = (
        red_of(&out.join("early.png")),
        red_of(&out.join("late.png")),
    );
    assert!(late > early + 80, "{early} then {late}");
    assert!(red_of(&out.join("first.jpg")) < 20);

    let sequence = out.join("seq/shot_%d.png");
    let stdout = run(&["--output", sequence.to_str().unwrap(), "--frames", "5..9"]);
    assert_eq!(
        stdout
            .lines()
            .filter_map(|line| line.strip_prefix("output written to "))
            .collect::<Vec<_>>(),
        (5..9)
            .map(|frame| out.join(format!("seq/shot_{frame:04}.png")))
            .map(|path| path.to_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        names(&out.join("seq")),
        [
            "shot_0005.png",
            "shot_0006.png",
            "shot_0007.png",
            "shot_0008.png"
        ]
    );
    assert_eq!(red_of(&out.join("seq/shot_0008.png")), {
        run(&[
            "--output",
            out.join("eight.png").to_str().unwrap(),
            "--frame",
            "8",
        ]);
        red_of(&out.join("eight.png"))
    });
    run(&[
        "--output",
        out.join("list/shot_%d.png").to_str().unwrap(),
        "--frame",
        "8,5",
    ]);
    assert_eq!(names(&out.join("list")), ["shot_0005.png", "shot_0008.png"]);
    run(&[
        "--output",
        out.join("jseq/%03d.jpg").to_str().unwrap(),
        "--frames",
        "..3",
        "--jpeg-quality",
        "60",
    ]);
    assert_eq!(names(&out.join("jseq")), ["000.jpg", "001.jpg", "002.jpg"]);

    run(&[
        "--output",
        out.join("clip.mp4").to_str().unwrap(),
        "--frames",
        "10..22",
    ]);
    assert_eq!(video_frames(&out.join("clip.mp4")), 12);
}

#[test]
fn refuses_ranges_the_timeline_does_not_have_without_writing_anything() {
    let Some(icd) = lavapipe_icd() else { return };
    let directory = tempfile::tempdir().unwrap();
    let composition = write_composition(directory.path());
    let composition = composition.to_str().unwrap();
    let out = directory.path().join("out");
    for (output, frames) in [
        ("a_%d.png", "20..31"),
        ("a.mp4", "5..5"),
        ("a.png", "30..31"),
    ] {
        let output = lumen(
            &icd,
            &[
                "render",
                composition,
                "--output",
                out.join(output).to_str().unwrap(),
                "--frames",
                frames,
            ],
        );
        assert!(!output.status.success(), "{frames}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("frame range"));
    }
    assert!(!out.exists() || names(&out).is_empty());
}

#[test]
fn renders_a_composition_read_from_stdin() {
    let Some(icd) = lavapipe_icd() else { return };
    let directory = tempfile::tempdir().unwrap();
    let composition = fs::read(write_composition(directory.path())).unwrap();
    let out = directory.path().join("stdin.png");
    let mut child = Command::new(env!("CARGO_BIN_EXE_lumen"))
        .args(["render", "-", "--frame", "29", "-o", out.to_str().unwrap()])
        .env("VK_ICD_FILENAMES", icd)
        .env("LUMEN_GPU_FORCE_FALLBACK_ADAPTER", "1")
        .env("WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER", "1")
        .env("WGPU_BACKEND", "vulkan")
        .env("WGPU_POWER_PREF", "none")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run lumen");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&composition)
        .expect("write stdin");
    let output = child.wait_with_output().expect("wait for lumen");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(red_of(&out), 255);
}
