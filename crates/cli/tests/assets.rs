//! `--assets` binds the names a composition uses as sources to files under the media root, for
//! `lumen check` without a GPU and for `lumen render` on lavapipe, which skips when lavapipe isn't
//! installed.

mod support;

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

use serde_json::{Value, json};
use support::lavapipe_icd;

fn lumen(icd: Option<&Path>, root: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lumen"));
    command
        .args(args)
        .args(["--media-root", root.to_str().unwrap()])
        .env_remove("LUMEN_FONT_DIR")
        .env_remove("LUMEN_VIDEO_ENCODER")
        .env_remove("LUMEN_HARDWARE_DECODE")
        .env("NO_COLOR", "1");
    if let Some(icd) = icd {
        command
            .env("VK_ICD_FILENAMES", icd)
            .env("LUMEN_GPU_FORCE_FALLBACK_ADAPTER", "1")
            .env("WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER", "1")
            .env("WGPU_BACKEND", "vulkan")
            .env("WGPU_POWER_PREF", "none");
    }
    command.output().expect("run lumen")
}

fn succeeded(output: Output) {
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn write(path: &Path, value: &Value) -> String {
    fs::write(path, value.to_string()).expect("write JSON");
    path.to_str().unwrap().to_string()
}

/// `source`, an asset of `kind`, shown full frame, with `music` played under it.
fn composition(kind: &str, source: &str) -> Value {
    json!({
        "timeline": { "fps": 30, "duration_frames": 2 },
        "render_settings": { "width": 16, "height": 16 },
        "assets": { source: kind, "music": "audio" },
        "audio": {
            "tracks": [{ "id": "main" }],
            "clips": [{
                "id": "music", "source": "music", "track_id": "main",
                "start_seconds": 0, "duration_seconds": 0.06
            }]
        },
        "nodes": [
            { "id": 1, "type": "media_in", "params": { "source": source } },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    })
}

/// 0.1 s of a stereo 16-bit square wave.
fn write_wav(path: &Path) {
    const RATE: u32 = 48_000;
    let samples: Vec<i16> = (0..RATE / 10)
        .map(|n| if n % 100 < 50 { 8_000 } else { -8_000 })
        .collect();
    let data_len = (samples.len() * 4) as u32;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    fs::write(path, wav).expect("write WAV");
}

#[test]
fn check_follows_bindings_and_rejects_a_bad_assets_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("clips")).unwrap();
    fs::write(root.join("clips/a.png"), b"").unwrap();
    fs::write(root.join("clips/a.wav"), b"").unwrap();
    let by_path = write(
        &root.join("path.json"),
        &composition("image", "clips/a.png"),
    );
    let composition = write(&root.join("c.json"), &composition("image", "logo"));
    let check = |assets: &Value| {
        let assets = write(&root.join("assets.json"), assets);
        lumen(None, root, &["check", &composition, "--assets", &assets])
    };

    let output = check(&json!({
        "logo": { "file": "clips/a.png" },
        "music": { "file": "clips/a.wav" }
    }));
    succeeded(output);

    let output = check(&json!({
        "logo": { "file": "clips/missing.png" },
        "music": { "file": "../outside.wav" }
    }));
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("error media.not_found at /nodes/0/params/source: image `logo` (node 1 `source`) not found: `logo` is bound to `clips/missing.png`"),
        "{stdout}"
    );
    assert!(
        stdout.contains("`music` is bound to `../outside.wav`: parent traversal"),
        "{stdout}"
    );

    // A declared name with no binding is a path under the media root, and a binding of it wins
    // with no fallback to that path.
    let output = lumen(
        None,
        root,
        &[
            "check",
            &by_path,
            "--assets",
            &write(
                &root.join("assets.json"),
                &json!({ "music": { "file": "clips/a.wav" } }),
            ),
        ],
    );
    succeeded(output);
    let output = lumen(
        None,
        root,
        &[
            "check",
            &by_path,
            "--assets",
            &write(
                &root.join("assets.json"),
                &json!({
                    "clips/a.png": { "file": "clips/missing.png" },
                    "music": { "file": "clips/a.wav" }
                }),
            ),
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("`clips/a.png` is bound to `clips/missing.png`"),
        "{stdout}"
    );

    let output = check(&json!({ "logo": { "asset": "abc" } }));
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("invalid assets file") && stderr.contains("unknown variant `asset`"),
        "{stderr}"
    );
    let output = lumen(
        None,
        root,
        &["check", &composition, "--assets", "nope.json"],
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("failed to read assets file"));
}

#[test]
fn a_font_binding_that_fails_is_an_error_for_every_family() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let composition = write(
        &root.join("c.json"),
        &json!({
            "timeline": { "duration_frames": 1 },
            "render_settings": { "width": 16, "height": 16 },
            "nodes": [
                { "id": 1, "type": "text", "params": { "content": [
                    { "text": "a", "font_family": "Roboto" },
                    { "text": "b", "font_family": "Brand" }
                ] } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        }),
    );
    let assets = write(
        &root.join("assets.json"),
        &json!({
            "Roboto": { "file": "missing.ttf" },
            "Brand": { "file": "missing.ttf" }
        }),
    );
    let output = lumen(None, root, &["check", &composition, "--assets", &assets]);
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    for span in 0..2 {
        let at = format!("error media.not_found at /nodes/0/params/content/{span}/font_family");
        assert!(stdout.contains(&at), "{stdout}");
    }
}

#[test]
fn render_reads_bound_images_videos_and_audio() {
    let Some(icd) = lavapipe_icd() else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("clips")).unwrap();
    image::RgbImage::from_pixel(16, 16, image::Rgb([0, 0, 255]))
        .save(root.join("clips/blue.png"))
        .unwrap();
    write_wav(&root.join("clips/tone.wav"));
    let red = json!({
        "timeline": { "fps": 30, "duration_frames": 2 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": [
            { "id": 1, "type": "background", "params": { "paint": "#ff0000", "width": 16, "height": 16 } },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    });
    let red = write(&root.join("red.json"), &red);
    let red_clip = root.join("clips/red.mp4");
    let red_clip = red_clip.to_str().unwrap();
    succeeded(lumen(
        Some(&icd),
        root,
        &["render", &red, "-o", red_clip, "--encoder", "libx264"],
    ));
    let assets = write(
        &root.join("assets.json"),
        &json!({
            "logo": { "file": "clips/blue.png" },
            "interview": { "file": "clips/red.mp4" },
            "music": { "file": "clips/tone.wav" }
        }),
    );

    let centre = |kind: &str, source: &str| {
        let composition = write(&root.join("c.json"), &composition(kind, source));
        let still = root.join("still.png");
        let still_path = still.to_str().unwrap();
        succeeded(lumen(
            Some(&icd),
            root,
            &[
                "render",
                &composition,
                "-o",
                still_path,
                "--assets",
                &assets,
            ],
        ));
        image::open(&still).unwrap().to_rgb8().get_pixel(8, 8).0
    };
    let [r, g, b] = centre("image", "logo");
    assert!(b > 200 && r < 40 && g < 40, "logo is blue: {:?}", [r, g, b]);
    let [r, g, b] = centre("video", "interview");
    assert!(
        r > 200 && g < 40 && b < 40,
        "interview is red: {:?}",
        [r, g, b]
    );

    let composition = write(&root.join("c.json"), &composition("video", "interview"));
    let video = root.join("out.mp4");
    let video_path = video.to_str().unwrap();
    succeeded(lumen(
        Some(&icd),
        root,
        &[
            "render",
            &composition,
            "-o",
            video_path,
            "--encoder",
            "libx264",
            "--assets",
            &assets,
        ],
    ));
    let mut reader = lumen_ffmpeg::AudioRangeReader::open(video_path).expect("open audio");
    let decoded = reader.read(0, 2_400).expect("read audio");
    let loudest = decoded
        .interleaved_f32
        .iter()
        .fold(0.0_f32, |max, sample| max.max(sample.abs()));
    assert!(loudest > 0.1, "music plays: peak {loudest}");
}
