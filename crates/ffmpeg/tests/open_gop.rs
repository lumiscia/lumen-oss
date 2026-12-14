//! Random access into open GOPs, whose keyframes are followed in decode order by frames that show
//! before them and reference the GOP before.

mod support;

use std::collections::HashMap;

use lumen_ffmpeg::{DecodedVideoFrame, InputContext, VideoDecoder, VideoDecoderConfig};

/// Receives every frame left in the input, by presentation time.
fn decode_to_end(input: &mut InputContext, decoder: &mut VideoDecoder) -> Vec<(i64, Vec<u8>)> {
    let mut frames = Vec::new();
    let mut receive = |decoder: &mut VideoDecoder| {
        while let Some(frame) = decoder.receive_video_frame().expect("receive frame") {
            let DecodedVideoFrame::Yuv(frame) = frame else {
                panic!("expected a YUV frame");
            };
            frames.push((frame.pts.expect("frame time"), frame.data));
        }
    };
    while let Some(packet) = input.read_packet().expect("read packet") {
        decoder.send_packet(&packet).expect("send packet");
        receive(decoder);
    }
    decoder.send_eof().expect("send eof");
    receive(decoder);
    frames
}

/// Restarted at each keyframe, from the last back to the second, the decoder returns the
/// keyframe first and then exactly the frames a decode from the start shows. Leading frames,
/// whose references it never saw, never come out, and an H.264 decoder isn't sent them, as
/// VideoToolbox fails on them.
#[test]
fn a_decoder_restarted_at_an_open_gop_keyframe_returns_the_frames_from_it_on() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("open_gop_h264.mp4");
    let encoded = support::ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=64x64:r=30:d=2",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-bf",
            "3",
            "-g",
            "12",
            "-x264-params",
            "open-gop=1:scenecut=0",
            "-pix_fmt",
            "yuv420p",
        ],
        &path,
    );
    if !encoded {
        return;
    }
    let mut input = InputContext::open(path.to_string_lossy()).expect("open");
    let stream = input
        .best_video_stream()
        .expect("video stream")
        .stream_index;
    let mut keyframes = Vec::new();
    let mut leading = 0;
    while let Some(packet) = input.read_packet().expect("read packet") {
        let pts = packet.pts().expect("packet time");
        if packet.is_key() {
            keyframes.push(pts);
        } else if keyframes.last().is_some_and(|keyframe| pts < *keyframe) {
            leading += 1;
        }
    }
    assert!(
        keyframes.len() > 2 && leading > 0,
        "the fixture should have open GOPs"
    );

    let mut input = InputContext::open(path.to_string_lossy()).expect("open");
    let config = VideoDecoderConfig {
        stream_index: stream,
        ..Default::default()
    };
    let mut decoder = VideoDecoder::open(&input, config).expect("open decoder");
    let shown: HashMap<_, _> = decode_to_end(&mut input, &mut decoder)
        .into_iter()
        .collect();
    for keyframe in keyframes[1..].iter().rev() {
        input.seek_stream(stream, *keyframe).expect("seek");
        decoder.flush().expect("flush");
        let frames = decode_to_end(&mut input, &mut decoder);
        assert_eq!(frames.first().map(|(pts, _)| *pts), Some(*keyframe));
        for (pts, data) in frames {
            assert!(
                shown[&pts] == data,
                "frame at {pts} after a seek to {keyframe}"
            );
        }
    }
}
