#![cfg(target_os = "linux")]

//! Renders placed template audio through the real `lumen` binary on lavapipe and checks the
//! envelope of the encoded sound. Skips like the engine's GPU tests when lavapipe isn't installed.

mod support;

use std::{f64::consts::PI, fs, path::Path, process::Command};

use lumen_ffmpeg::AudioRangeReader;
use serde_json::json;
use support::lavapipe_icd;

const RATE: usize = 48_000;
const TONE_HZ: f64 = 440.0;
const AMPLITUDE: f64 = 0.5;

/// One second of a stereo 16-bit sine, the same in both channels.
fn write_tone(path: &Path) {
    let samples: Vec<i16> = (0..RATE)
        .map(|n| {
            let value = AMPLITUDE * (2.0 * PI * TONE_HZ * n as f64 / RATE as f64).sin();
            (value * f64::from(i16::MAX)).round() as i16
        })
        .collect();
    let data_len = (samples.len() * 4) as u32;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&(RATE as u32).to_le_bytes());
    wav.extend_from_slice(&(RATE as u32 * 4).to_le_bytes());
    wav.extend_from_slice(&4_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    fs::write(path, wav).expect("write tone");
}

/// A 0.5 s template sound with a 100 ms fade in, placed at 0.5 s and again at 1.5 s at half gain.
fn composition() -> serde_json::Value {
    let background = |id: u64| json!({ "id": id, "type": "background", "params": { "width": 64, "height": 64 } });
    let sting = |id: &str, start_frame: u64, gain: f64| {
        json!({
            "id": id, "composition": "sting", "track_id": "main",
            "start_frame": start_frame, "gain": gain
        })
    };
    json!({
        "timeline": { "fps": 30, "duration_frames": 75 },
        "render_settings": { "width": 64, "height": 64 },
        "assets": { "tone.wav": "audio" },
        "compositions": {
            "sting": {
                "timeline": { "fps": 30, "duration_frames": 30 },
                "audio": {
                    "tracks": [{ "id": "main" }],
                    "clips": [{
                        "id": "tone", "source": "tone.wav", "track_id": "main",
                        "start_seconds": 0, "duration_seconds": 0.5, "fade_in_seconds": 0.1
                    }]
                },
                "nodes": [background(1), { "id": 2, "type": "media_output" }],
                "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
            }
        },
        "audio": {
            "tracks": [{ "id": "main" }],
            "clips": [sting("first", 15, 1.0), sting("second", 45, 0.5)]
        },
        "nodes": [background(1), { "id": 2, "type": "media_output" }],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    })
}

/// The left channel's RMS over `[from, to)` seconds.
fn rms(left: &[f32], from: f64, to: f64) -> f64 {
    let window = &left[(from * RATE as f64) as usize..(to * RATE as f64) as usize];
    (window.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / window.len() as f64).sqrt()
}

/// Upward zero crossings per second over `[from, to)` seconds: the frequency of a sine.
fn frequency(left: &[f32], from: f64, to: f64) -> f64 {
    let window = &left[(from * RATE as f64) as usize..(to * RATE as f64) as usize];
    let crossings = window
        .windows(2)
        .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
        .count();
    crossings as f64 / (to - from)
}

#[test]
fn template_audio_plays_at_each_audio_placement() {
    let Some(icd) = lavapipe_icd() else { return };
    let directory = tempfile::tempdir().expect("temp dir");
    write_tone(&directory.path().join("tone.wav"));
    let composition_path = directory.path().join("composition.json");
    fs::write(&composition_path, composition().to_string()).expect("write composition");
    let video = directory.path().join("out.mp4");

    let output = Command::new(env!("CARGO_BIN_EXE_lumen"))
        .args(["render", composition_path.to_str().unwrap()])
        .args(["--media-root", directory.path().to_str().unwrap()])
        .args(["--output", video.to_str().unwrap()])
        .args(["--encoder", "libx264"])
        .env_remove("LUMEN_VIDEO_ENCODER")
        .env("VK_ICD_FILENAMES", &icd)
        .env("LUMEN_GPU_FORCE_FALLBACK_ADAPTER", "1")
        .env("WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER", "1")
        .env("WGPU_BACKEND", "vulkan")
        .env("WGPU_POWER_PREF", "none")
        .env("NO_COLOR", "1")
        .output()
        .expect("run lumen");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let mut reader = AudioRangeReader::open(video.to_str().unwrap()).expect("open audio");
    let decoded = reader.read(0, RATE * 5 / 2).expect("read audio");
    let left: Vec<f32> = decoded.interleaved_f32.iter().step_by(2).copied().collect();
    let full = AMPLITUDE / 2_f64.sqrt();

    for (from, to) in [(0.0, 0.45), (1.05, 1.45), (2.05, 2.4)] {
        assert!(
            rms(&left, from, to) < 0.01,
            "silent from {from} s to {to} s"
        );
    }
    // The first placement: the equal-power fade is at sin(π/4) of full halfway through.
    let halfway = rms(&left, 0.545, 0.555);
    assert!(
        (halfway - full * (PI / 4.0).sin()).abs() < 0.04,
        "fade halfway: {halfway}"
    );
    let steady = rms(&left, 0.65, 0.95);
    assert!((steady - full).abs() < 0.02, "first placement: {steady}");
    assert!((frequency(&left, 0.65, 0.95) - TONE_HZ).abs() < 10.0);
    // The second plays the same sound at half gain.
    let quieter = rms(&left, 1.65, 1.95);
    assert!(
        (quieter - full / 2.0).abs() < 0.02,
        "second placement: {quieter}"
    );
    assert!((frequency(&left, 1.65, 1.95) - TONE_HZ).abs() < 10.0);
}
