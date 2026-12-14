//! `InputContext::indexed_presentation_times` must give a stream's packet times without reading
//! its packets, or nothing.

mod support;

use std::path::Path;

use lumen_ffmpeg::InputContext;

/// A B-frame HEVC clip with an open GOP.
const HEVC: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../engine/tests/fixtures/open_gop.mp4"
);

/// Checks that `stream`'s indexed times are present exactly when `indexed`, and then equal to its
/// packet times in decode order.
fn check(path: &Path, stream: Option<usize>, indexed: bool) {
    let mut input = InputContext::open(path.to_string_lossy()).expect("open");
    let stream = stream.unwrap_or_else(|| {
        input
            .best_video_stream()
            .expect("video stream")
            .stream_index
    });
    let times = input
        .indexed_presentation_times(stream)
        .expect("restore input");
    let name = path.display();
    assert_eq!(times.is_some(), indexed, "{name}");
    let mut packets = Vec::new();
    while let Some(packet) = input.read_packet().expect("read packet") {
        if packet.stream_index() == stream {
            packets.extend(packet.pts());
        }
    }
    if let Some(times) = times {
        assert_eq!(times, packets, "{name}");
    }
}

/// B-frame MP4s with a dropped sample. One has an empty edit. One's edit starts a third of a frame
/// before its first picture, which FFmpeg still presents at zero. Their H.264 times match their
/// packets. Negative composition offsets and MPEG-4 Part 2 have no indexed times.
#[test]
fn reordered_mp4_times_match_its_packets() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cases: [(&str, &str, &[&str], bool); 4] = [
        ("empty_edit", "libx264", &["-output_ts_offset", "0.5"], true),
        ("early_edit", "libx264", &[], true),
        (
            "negative_offsets",
            "libx264",
            &["-movflags", "negative_cts_offsets"],
            false,
        ),
        ("mpeg4", "mpeg4", &[], false),
    ];
    for (name, codec, extra, indexed) in cases {
        let path = dir.path().join(format!("{name}.mp4"));
        let mut args = vec![
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=64x64:r=30:d=2,select='not(eq(n\\,10))'",
            "-fps_mode",
            "passthrough",
            "-c:v",
            codec,
            "-bf",
            "2",
            "-video_track_timescale",
            "3000",
        ];
        args.extend(extra);
        if !support::ffmpeg(&args, &path) {
            continue;
        }
        if name == "early_edit" {
            // The single version 0 edit starts at the first picture, 200 ticks in. Move it to 166.
            let mut file = std::fs::read(&path).expect("read clip");
            let at = file
                .windows(4)
                .position(|w| w == b"elst")
                .expect("edit list")
                + 16;
            assert_eq!(file[at..at + 4], 200_i32.to_be_bytes());
            file[at..at + 4].copy_from_slice(&166_i32.to_be_bytes());
            std::fs::write(&path, file).expect("write clip");
        }
        check(&path, None, indexed);
        if name == "early_edit" {
            // A second track can reference the same samples with its own composition offsets.
            let mut file = std::fs::read(&path).expect("read movie");
            let at =
                |file: &[u8], tag: &[u8]| file.windows(4).position(|w| w == tag).expect("box") - 4;
            let (moov, trak) = (at(&file, b"moov"), at(&file, b"trak"));
            let size = |pos| u32::from_be_bytes(file[pos..pos + 4].try_into().unwrap());
            let (movie_size, len) = (size(moov), size(trak));
            let mut extra = file[trak..trak + len as usize].to_vec();
            let id = at(&extra, b"tkhd") + 20;
            extra[id..id + 4].copy_from_slice(&2u32.to_be_bytes());
            let offset = at(&extra, b"ctts") + 20;
            let first = u32::from_be_bytes(extra[offset..offset + 4].try_into().unwrap());
            extra[offset..offset + 4].copy_from_slice(&(first + 50).to_be_bytes());
            file[moov..moov + 4].copy_from_slice(&(movie_size + len).to_be_bytes());
            file.splice(trak..trak, extra);
            std::fs::write(&path, file).expect("write second track");
            check(&path, Some(0), true);
            check(&path, Some(1), true);
        }
    }
}

/// HEVC with a dropped picture each second, rotated and with sound in a MOV, as phones record it,
/// has indexed times with its moov at either end. Negative composition offsets have none.
#[test]
fn reordered_hevc_movie_times_match_its_packets() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cases: [(&str, &[&str], bool); 3] = [
        ("moov_last", &[], true),
        ("moov_first", &["-movflags", "faststart"], true),
        ("negative", &["-movflags", "negative_cts_offsets"], false),
    ];
    for (name, extra, indexed) in cases {
        let path = dir.path().join(format!("{name}.mov"));
        let mut args = vec![
            "-display_rotation",
            "90",
            "-i",
            HEVC,
            "-f",
            "lavfi",
            "-i",
            "sine=d=3",
            "-c:v",
            "copy",
            "-bsf:v",
            "setts=pts=PTS+floor(PTS/15360)*512:dts=DTS+floor(DTS/15360)*512",
            "-c:a",
            "aac",
            "-tag:v",
            "hvc1",
            "-shortest",
        ];
        args.extend(extra);
        if !support::ffmpeg(&args, &path) {
            continue;
        }
        check(&path, None, indexed);
    }
}
