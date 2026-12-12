//! `lumen check` reads a composition without a GPU and says what is wrong with it.

use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

use serde_json::{Value, json};

fn check(composition: &Value, format: &[&str]) -> Output {
    let dir = tempfile::tempdir().expect("temp dir");
    check_in(dir.path(), composition, format)
}

/// `lumen check` of `composition`, written into `dir`, which is also its media root.
fn check_in(dir: &std::path::Path, composition: &Value, format: &[&str]) -> Output {
    let path = dir.join("composition.json");
    std::fs::write(&path, composition.to_string()).expect("write composition");
    Command::new(env!("CARGO_BIN_EXE_lumen"))
        .args(["check", path.to_str().unwrap()])
        .args(format)
        .args(["--media-root", dir.to_str().unwrap()])
        .env_remove("LUMEN_FONT_DIR")
        .output()
        .expect("run lumen")
}

fn text_composition(family: &str) -> Value {
    json!({
        "timeline": { "duration_frames": 1 },
        "render_settings": { "width": 16, "height": 16 },
        "nodes": [
            { "id": 1, "type": "text", "params": { "content": "a", "font_family": family } },
            { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    })
}

#[test]
fn errors_exit_1_and_warnings_alone_exit_0() {
    let mut invalid = text_composition("Roboto");
    invalid["nodes"][0]["params"]["opacityy"] = json!(1);
    let output = check(&invalid, &["--format", "json"]);
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
    assert_eq!(report["ok"], json!(false));
    assert_eq!(
        report["diagnostics"][0]["code"],
        json!("node.unknown_param")
    );
    assert_eq!(
        report["diagnostics"][0]["path"],
        json!("/nodes/0/params/opacityy")
    );

    let output = check(&text_composition("No Such Family 272"), &[]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("warning font.fallback at /nodes/0/params/font_family: "),
        "{stdout}"
    );
    assert!(stdout.contains("0 errors, 1 warnings"), "{stdout}");

    let output = check(&text_composition("Roboto"), &["--format", "json"]);
    assert_eq!(output.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
    assert_eq!(report, json!({ "ok": true, "diagnostics": [] }));
}

#[test]
fn missing_media_and_stored_media_ids_are_errors() {
    let output = check(&text_composition("asset:01JCA2QX"), &["--format", "json"]);
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
    let diagnostics = report["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0]["code"], json!("node.invalid_param"));
    assert_eq!(diagnostics[0]["path"], json!("/nodes/0/params/font_family"));

    // A path is looked up under the media root without opening the file, so the composition
    // itself passes as an image source.
    let media = |source: &str| {
        json!({
            "timeline": { "duration_frames": 1 },
            "render_settings": { "width": 16, "height": 16 },
            "assets": { source: "image" },
            "nodes": [
                { "id": 1, "type": "media_in", "params": { "source": source } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        })
    };
    let output = check(&media("composition.json"), &["--format", "json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    for missing in ["nope.png", "../composition.json"] {
        let output = check(&media(missing), &["--format", "json"]);
        assert_eq!(output.status.code(), Some(1));
        let report: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
        let diagnostics = report["diagnostics"].as_array().expect("diagnostics");
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0]["code"], json!("media.not_found"));
        assert_eq!(diagnostics[0]["path"], json!("/nodes/0/params/source"));
    }
}

#[test]
fn a_timing_value_reads_the_metadata_of_a_file_under_the_media_root() {
    let dir = tempfile::tempdir().expect("temp dir");
    let composition = json!({
        "timeline": { "fps": 29.97, "duration_frames": "=media_frames('intro.mp4')" },
        "render_settings": { "width": 16, "height": 16 },
        "assets": { "intro.mp4": "video" },
        "nodes": [{ "id": 1, "type": "background" }, { "id": 2, "type": "media_output" }],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
    });
    let output = check_in(dir.path(), &composition, &["--format", "json"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
    let found: Vec<_> = (report["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter())
    .map(|d| (d["code"].clone(), d["path"].clone()))
    .collect();
    assert_eq!(
        found,
        [(json!("media.not_found"), json!("/timeline/duration_frames"))]
    );

    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../media/tests/fixtures/ntsc.mp4"
    );
    std::fs::copy(fixture, dir.path().join("intro.mp4")).expect("copy the fixture");
    let output = check_in(dir.path(), &composition, &["--format", "json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

#[test]
fn a_dash_reads_the_composition_from_stdin() {
    let run = |input: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_lumen"))
            .args(["check", "-"])
            .env_remove("LUMEN_FONT_DIR")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run lumen");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("write stdin");
        child.wait_with_output().expect("wait for lumen")
    };

    let output = run(&text_composition("Roboto").to_string());
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout, "<stdin>: 0 errors, 0 warnings\n");

    let output = run("");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("stdin"), "{stderr}");
}
