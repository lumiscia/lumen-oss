//! FFmpeg-backed media resolvers.

mod audio;
mod image;
mod video;

pub use audio::FfmpegAudioResolver;
#[cfg(any(
    all(target_os = "linux", feature = "vulkan"),
    all(target_os = "macos", feature = "metal")
))]
pub(crate) use video::yuv_color;
pub use video::{FfmpegResolverOptions, FfmpegVideoResolver};

use lumen_ffmpeg::{FfmpegError, InputContext};

use crate::{
    error::{MediaError, MediaFailure},
    media::{AssetKind, Sniff, sniff},
};

/// `error`, which FFmpeg reported while `context` on `source`, as a decode failure that can be
/// tried again when FFmpeg ran out of memory, file descriptors or a device.
pub(super) fn ffmpeg_failure(
    source: &str,
    wanted: AssetKind,
    context: &str,
    error: &FfmpegError,
) -> MediaError {
    let failure = MediaFailure::decode(source, format!("{context}: {error}")).wanting(&[wanted]);
    if error.is_resource_exhaustion() {
        failure.transient().into()
    } else {
        failure.into()
    }
}

/// Why opening `source` as `wanted` media failed in FFmpeg.
pub(super) fn open_failure(source: &str, wanted: AssetKind, error: &FfmpegError) -> MediaFailure {
    let failure = if error.is_resource_exhaustion() {
        MediaFailure::decode(
            source,
            format!("failed opening the {}: {error}", wanted.name()),
        )
        .transient()
    } else if error.is_missing_file() {
        MediaFailure::not_found(source, "no such file")
    } else if error.is_unsupported() {
        MediaFailure::unsupported(source, error.message.clone())
    } else if error.is_invalid_data() {
        match head_sniff(source).other_than(wanted) {
            Some(found) => MediaFailure::wrong_kind(
                source,
                &[wanted],
                found,
                format!("the file is not {}", wanted_phrase(wanted)),
            ),
            None => MediaFailure::decode(
                source,
                format!("the file is not {} FFmpeg can read", wanted_phrase(wanted)),
            ),
        }
    } else {
        MediaFailure::decode(
            source,
            format!("failed opening the {}: {error}", wanted.name()),
        )
    };
    failure.wanting(&[wanted])
}

/// Why `input` has no usable `wanted` stream. A missing stream names the other kind of FFmpeg
/// media the file holds instead, if any.
pub(super) fn stream_failure(
    input: &InputContext,
    wanted: AssetKind,
    error: &FfmpegError,
) -> MediaFailure {
    if !error.lacks_stream() {
        return open_failure(input.path(), wanted, error);
    }
    let other = match wanted {
        AssetKind::Video => input.best_audio_stream().ok().map(|_| AssetKind::Audio),
        _ => input.best_video_stream().ok().map(|_| AssetKind::Video),
    };
    let details = format!("the file has no {} stream", wanted.name());
    MediaFailure::wrong_kind(input.path(), &[wanted], other, details).wanting(&[wanted])
}

/// Opens `source` for `wanted` media.
pub(super) fn open_input(source: &str, wanted: AssetKind) -> Result<InputContext, MediaError> {
    InputContext::open(source).map_err(|err| open_failure(source, wanted, &err).into())
}

fn wanted_phrase(wanted: AssetKind) -> String {
    wanted.to_string()
}

/// What the start of the file at `source` says it is.
fn head_sniff(source: &str) -> Sniff {
    use std::io::Read;
    let mut head = [0u8; 16];
    let read = std::fs::File::open(source).and_then(|mut file| file.read(&mut head));
    read.map_or(Sniff::Unknown, |read| sniff(&head[..read]))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn decoding_keeps_a_shortage_that_can_pass_transient() {
        for errno in [libc::EMFILE, libc::ENFILE, libc::ENOMEM] {
            let mut error = FfmpegError::new("avcodec_receive_frame", "resource");
            error.code = Some(-errno);
            let failure =
                ffmpeg_failure("a.mp4", AssetKind::Video, "failed receiving frame", &error);
            assert!(failure.is_transient(), "errno {errno}");
            assert_eq!(failure.failure().unwrap().code(), "media.decode");
        }
        let corrupt = FfmpegError::new("avcodec_receive_frame", "Invalid data");
        let failure = ffmpeg_failure(
            "a.mp4",
            AssetKind::Video,
            "failed receiving frame",
            &corrupt,
        );
        assert!(!failure.is_transient());
    }
}
