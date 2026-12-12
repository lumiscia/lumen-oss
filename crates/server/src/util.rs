use std::hash::{Hash, Hasher};

pub(crate) fn new_render_id() -> String {
    format!("r_{}", uuid::Uuid::new_v4().simple())
}

/// The current time as RFC 3339 in UTC, to the second.
pub(crate) fn current_timestamp() -> String {
    rfc3339(unix_now())
}

pub(crate) fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

pub(crate) fn rfc3339(unix_seconds: u64) -> String {
    let (days, time) = (unix_seconds / 86_400, unix_seconds % 86_400);
    // Civil date from days since 1970-01-01, counting years from March so leap days come last.
    let shifted = days as i64 + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time / 3_600,
        time % 3_600 / 60,
        time % 60
    )
}

pub(crate) fn input_hash(
    composition: &serde_json::Value,
    media: &std::collections::HashMap<String, String>,
    assets: &std::collections::HashMap<String, lumen_server_api::AssetBinding>,
    encoder: Option<&lumen_ffmpeg::VideoEncoderChoice>,
    output: &lumen_engine::render::RenderOutput,
    render_scale: f32,
) -> String {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    composition.to_string().hash(&mut hash);
    encoder.hash(&mut hash);
    if *output != lumen_engine::render::RenderOutput::default() {
        serde_json::to_string(output)
            .unwrap_or_default()
            .hash(&mut hash);
    }
    if render_scale != 1.0 {
        render_scale.to_bits().hash(&mut hash);
    }
    let mut media_entries = media.iter().collect::<Vec<_>>();
    media_entries.sort_by(|a, b| a.0.cmp(b.0));
    for (key, value) in media_entries {
        key.hash(&mut hash);
        value.hash(&mut hash);
    }
    let mut asset_entries = assets.iter().collect::<Vec<_>>();
    asset_entries.sort_by(|a, b| a.0.cmp(b.0));
    for (name, binding) in asset_entries {
        "asset".hash(&mut hash);
        name.hash(&mut hash);
        binding.media.hash(&mut hash);
    }
    format!("{:x}", hash.finish())
}

/// Long enough for an FFmpeg or expression error and the codec, stream, node or frame it ends
/// with, which are what a client needs to act on.
pub(super) const MAX_ERROR_MESSAGE_CHARS: usize = 1024;

/// `message` without the absolute file paths in it, each replaced by `<path>`, except `written`,
/// a source as the composition wrote it, which the client knows: where the server keeps its files
/// is not for a client to learn.
pub(super) fn hide_server_paths(message: &str, written: &str) -> String {
    // Only a source that would be hidden needs keeping.
    if written.is_empty() || hide_paths(written) == written {
        return hide_paths(message);
    }
    message
        .split(written)
        .map(hide_paths)
        .collect::<Vec<_>>()
        .join(written)
}

/// Whether `text` starts as an absolute path does: with `/`, a `file:` URL, a Windows drive or
/// a UNC share.
fn starts_a_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    text.starts_with('/')
        || text.starts_with("\\\\")
        || text.starts_with("file:")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\'))
}

/// A path starts after whitespace, a quote or a bracket. In quotes it runs to the closing quote,
/// spaces included; otherwise to the end of its line, a bracket, a comma, a quote or the `: `
/// that an error puts after a file's name, so the rest of a name with spaces is hidden with it at
/// the cost of the words between. A lone `/segment` is not taken for a path.
fn hide_paths(message: &str) -> String {
    const QUOTES: &str = "`'\"";
    const OPENERS: &str = "([=";
    const ENDERS: &str = ")]<>,;\n";
    let mut hidden = String::with_capacity(message.len());
    let mut previous: Option<char> = None;
    let mut rest = message;
    while let Some(c) = rest.chars().next() {
        let at_start =
            previous.is_none_or(|p| p.is_whitespace() || QUOTES.contains(p) || OPENERS.contains(p));
        if !(at_start && starts_a_path(rest)) {
            hidden.push(c);
            previous = Some(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let end = match previous.filter(|&p| QUOTES.contains(p)) {
            Some(quote) => rest.find([quote, '\n']),
            None => rest
                .char_indices()
                .find(|&(at, c)| {
                    ENDERS.contains(c)
                        || QUOTES.contains(c)
                        || (c == ':' && rest[at + 1..].starts_with(' '))
                })
                .map(|(at, _)| at),
        }
        .unwrap_or(rest.len());
        let word = &rest[..end];
        let path = word.trim_end_matches(['.', ' ']);
        if path.starts_with('/') && path.matches('/').count() < 2 {
            hidden.push_str(word);
        } else {
            hidden.push_str("<path>");
            hidden.push_str(&word[path.len()..]);
        }
        previous = word.chars().last();
        rest = &rest[end..];
    }
    hidden
}

pub(super) fn sanitize_error_message(message: &str) -> String {
    let trimmed = message.trim();
    if trimmed.chars().count() <= MAX_ERROR_MESSAGE_CHARS {
        return trimmed.to_string();
    }
    trimmed.chars().take(MAX_ERROR_MESSAGE_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_paths_are_hidden_and_other_text_is_kept() {
        assert_eq!(
            hide_server_paths(
                "audio `asset:a` failed: avformat_open_input: /var/lib/lumen/assets/ab12/file.wav: No such file (path `/srv/media/a b.wav`)",
                "asset:a"
            ),
            "audio `asset:a` failed: avformat_open_input: <path>: No such file (path `<path>`)"
        );
        let kept = "image `https://x.test/a/b.png` is 3/4 of a/b, see `/root` or C: and file";
        assert_eq!(hide_server_paths(kept, ""), kept);
        // A name with spaces is hidden whole, and so are the other forms of a path.
        for (message, hidden) in [
            (
                "open '/srv/private media/assets/key/content' failed",
                "open '<path>' failed",
            ),
            (
                "open /srv/private media/assets/key/content: No such file",
                "open <path>: No such file",
            ),
            ("at file:///srv/private/assets/content.", "at <path>."),
            (
                r"read C:\lumen\assets\a b.wav: denied (\\host\share\x)",
                "read <path>: denied (<path>)",
            ),
            (
                "see D:/lumen/assets/a.wav, then stop",
                "see <path>, then stop",
            ),
        ] {
            assert_eq!(hide_server_paths(message, "asset:a"), hidden);
            // A source that is no path keeps nothing back.
            assert_eq!(hide_server_paths(message, "/"), hidden);
        }
        // The path the composition wrote is its own to read back.
        assert_eq!(
            hide_server_paths(
                "image `/tmp/a/x.png` not found at /srv/m/x.png",
                "/tmp/a/x.png"
            ),
            "image `/tmp/a/x.png` not found at <path>"
        );
    }

    #[test]
    fn timestamps_are_rfc3339_in_utc() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_793_743_787), "2026-11-03T22:09:47Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339(4_107_542_399), "2100-02-28T23:59:59Z");
    }

    #[test]
    fn keeps_the_context_a_long_error_ends_with_and_bounds_the_rest() {
        let suffixed = format!("{} codec=H264 stream=0", "é".repeat(600));
        assert_eq!(sanitize_error_message(&suffixed), suffixed);

        let huge = "x".repeat(10 * MAX_ERROR_MESSAGE_CHARS);
        assert_eq!(
            sanitize_error_message(&huge).chars().count(),
            MAX_ERROR_MESSAGE_CHARS
        );
    }
}
