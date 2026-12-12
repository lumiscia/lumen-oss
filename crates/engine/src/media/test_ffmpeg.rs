//! Test fixtures written with the ffmpeg CLI.

use std::{path::Path, process::Command, sync::OnceLock};

/// Runs `ffmpeg -y -hide_banner -loglevel error <args> <output>`. Returns false after saying why
/// when the CLI isn't installed or its build lacks an encoder that `-c`, `-c:v` or `-c:a` names,
/// so the caller can skip. Panics on any other failure: a fixture that should have been written
/// fails its test.
pub(crate) fn ffmpeg(args: &[&str], output: &Path) -> bool {
    let Some(encoders) = encoders() else {
        eprintln!("ffmpeg CLI not installed; skipping");
        return false;
    };
    let named = args
        .windows(2)
        .filter(|pair| matches!(pair[0], "-c" | "-c:v" | "-c:a") && pair[1] != "copy");
    if let Some(missing) = named
        .map(|pair| pair[1])
        .find(|name| !encoders.iter().any(|encoder| encoder == name))
    {
        eprintln!("this ffmpeg CLI has no {missing} encoder; skipping");
        return false;
    }
    let mut command = Command::new("ffmpeg");
    command
        .args(["-y", "-hide_banner", "-loglevel", "error"])
        .args(args)
        .arg(output);
    let result = command
        .output()
        .unwrap_or_else(|error| panic!("failed to run {command:?}: {error}"));
    assert!(
        result.status.success(),
        "{command:?} failed ({}): {}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
    true
}

/// The CLI's encoder names, or `None` when it isn't installed.
fn encoders() -> Option<&'static [String]> {
    static ENCODERS: OnceLock<Option<Vec<String>>> = OnceLock::new();
    ENCODERS
        .get_or_init(|| {
            let listed = match Command::new("ffmpeg")
                .args(["-hide_banner", "-encoders"])
                .output()
            {
                Ok(listed) => listed,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
                Err(error) => panic!("failed to run ffmpeg -encoders: {error}"),
            };
            assert!(listed.status.success(), "ffmpeg -encoders failed");
            let text = String::from_utf8_lossy(&listed.stdout);
            let rows = text
                .lines()
                .skip_while(|line| !line.trim().starts_with("---"));
            Some(
                rows.skip(1)
                    .filter_map(|line| line.split_whitespace().nth(1).map(str::to_owned))
                    .collect(),
            )
        })
        .as_deref()
}
