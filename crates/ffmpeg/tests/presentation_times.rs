//! `InputContext::indexed_presentation_times` must give a stream's packet times without reading
//! its packets, or nothing.

mod support;

use lumen_ffmpeg::InputContext;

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
        let mut input = InputContext::open(path.to_string_lossy()).expect("open");
        let stream = input
            .best_video_stream()
            .expect("video stream")
            .stream_index;
        let times = input
            .indexed_presentation_times(stream)
            .expect("restore input");
        assert_eq!(times.is_some(), indexed, "{name}");
        let mut packets = Vec::new();
        while let Some(packet) = input.read_packet().expect("read packet") {
            if packet.stream_index() == stream {
                packets.extend(packet.pts());
            }
        }
        let Some(mut times) = times else { continue };
        times.sort_unstable();
        packets.sort_unstable();
        assert_eq!(times, packets, "{name}");
        if name == "early_edit" {
            assert_eq!(packets[0], 0);
            drop(input);

            // A second track can reference the same samples with independent timing.
            let mut file = std::fs::read(&path).expect("read movie");
            let at = |tag: &[u8]| file.windows(4).position(|w| w == tag).expect("box") - 4;
            let (moov, trak, id) = (at(b"moov"), at(b"trak"), at(b"tkhd") + 20);
            let size = |pos| u32::from_be_bytes(file[pos..pos + 4].try_into().unwrap());
            let (movie_size, len) = (size(moov), size(trak));
            let mut extra = file[trak..trak + len as usize].to_vec();
            extra[id - trak..id - trak + 4].copy_from_slice(&2u32.to_be_bytes());
            file[moov..moov + 4].copy_from_slice(&(movie_size + len).to_be_bytes());
            file.splice(trak..trak, extra);
            std::fs::write(&path, file).expect("write second track");
            let mut input = InputContext::open(path.to_string_lossy()).expect("open tracks");
            assert!(input.indexed_presentation_times(0).unwrap().is_some());
            assert!(input.indexed_presentation_times(1).unwrap().is_none());
        }
    }
}
