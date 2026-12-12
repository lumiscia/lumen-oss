//! Compares the demuxers with ffprobe on encoded files. Run `tests/fixtures/generate.sh` first.
#![cfg(feature = "demux")]
use lumen_media::demux::{Movie, Track, mp4, webm};
use std::{fs, path::PathBuf, process::Command};

fn fixture(name: &str) -> (PathBuf, Vec<u8>) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/generated")
        .join(name);
    let data =
        fs::read(&path).unwrap_or_else(|e| panic!("{name}: {e}; run tests/fixtures/generate.sh"));
    (path, data)
}

fn open(name: &str, data: &[u8]) -> Movie {
    let movie = if name.ends_with(".mp4") {
        mp4::open(data)
    } else {
        webm::open(data)
    };
    movie.unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// pts, size, pos and key flag per packet, in file order.
fn probe(path: &PathBuf, stream: &str) -> Vec<(f64, u64, u64, bool)> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            stream,
            "-show_entries",
            "packet=pts_time,size,pos,flags",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .expect("ffprobe on PATH");
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let c: Vec<_> = line.split(',').collect();
            (
                c[0].parse().unwrap(),
                c[1].parse().unwrap(),
                c[2].parse().unwrap(),
                c[3].starts_with('K'),
            )
        })
        .collect()
}

fn check_packets(name: &str, path: &PathBuf, track: &Track, stream: &str) {
    let rows = probe(path, stream);
    assert_eq!(rows.len(), track.packets.len(), "{name} {stream}");
    // WebM tracks start at the first video block; FFmpeg keeps the raw block time.
    let origin = if name.ends_with(".webm") && stream == "v:0" {
        rows[0].0
    } else {
        0.0
    };
    let block_header = if name.ends_with(".webm") { 4 } else { 0 };
    for (i, ((pts, size, pos, key), p)) in rows.into_iter().zip(&track.packets).enumerate() {
        assert_eq!(
            p.bytes.end - p.bytes.start,
            size,
            "{name} {stream} size {i}"
        );
        assert_eq!(
            pos + block_header,
            p.bytes.start,
            "{name} {stream} offset {i}"
        );
        if stream == "v:0" {
            assert_eq!(
                ((pts - origin) * 1e6).round() as i64,
                track.micros(p.pts),
                "{name} pts {i}"
            );
            assert_eq!(key, p.key, "{name} key {i}");
        }
    }
}

#[test]
#[ignore = "needs tests/fixtures/generate.sh and ffprobe"]
fn packets_match_ffprobe_and_seeks_land_on_the_grid() {
    for name in [
        "avc.mp4",
        "vfr.mp4",
        "rotated.mp4",
        "vp9.webm",
        "alpha.webm",
        "long.webm",
    ] {
        let (path, data) = fixture(name);
        let movie = open(name, &data);
        assert!(
            mp4::open(&data[..data.len() / 2]).is_err()
                && webm::open(&data[..data.len() / 2]).is_err()
        );
        let video = &movie.video;
        check_packets(name, &path, video, "v:0");
        assert_eq!(video.alpha, name == "alpha.webm");
        assert_eq!(video.rotation, if name == "rotated.mp4" { 270 } else { 0 });
        let frames = if name == "long.webm" { 1800 } else { 120 };
        assert_eq!(
            video.micros(video.duration),
            frames * 1_000_000 / 30,
            "{name}"
        );
        for p in &video.packets {
            assert_eq!(
                p.alpha.as_ref().is_some_and(|r| r.end > r.start),
                video.alpha,
                "{name}"
            );
        }
        assert_eq!(i64::from(movie.frames()), frames, "{name}");
        assert!((movie.fps() - 30.0).abs() < 1e-5, "{name}");
        assert_eq!(movie.seek_frame(movie.frames()), None);
        for frame in 0..frames {
            let time = (video.timescale as f64 * frame as f64 / 30.0).round() as i64;
            let seek = video.seek(time).unwrap();
            assert_eq!(movie.seek_frame(frame as u32), Some(seek), "{name} {frame}");
            assert!(seek.first <= seek.target && video.packets[seek.first].key);
            let dropped = name == "vfr.mp4" && frame % 20 == 10;
            let expected = (frame - i64::from(dropped)) * 1_000_000 / 30;
            assert!(
                (video.micros(video.packets[seek.target].pts) - expected).abs() <= 1000,
                "{name} frame {frame}"
            );
        }
        assert!(video.seek(video.duration).is_none());
        if name == "rotated.mp4" || name == "long.webm" {
            assert!(movie.audio.is_none());
            continue;
        }
        let audio = movie.audio.as_ref().unwrap();
        check_packets(name, &path, audio, "a:0");
        assert_eq!(audio.micros(audio.duration), 4_000_000, "{name}");
        let first = audio.packets[0].pts;
        assert_eq!(
            first,
            if name.ends_with(".mp4") { -1024 } else { -312 },
            "{name}"
        );
        let seek = audio.seek(48_000).unwrap();
        assert!(
            audio.packets[seek.target].pts <= 48_000
                && audio.packets[seek.first].pts <= 48_000 - audio.preroll
        );
    }
}

#[test]
#[ignore = "needs tests/fixtures/generate.sh"]
fn streamed_and_cued_webm_match_the_full_index() {
    for name in ["vp9.webm", "alpha.webm", "long.webm"] {
        let (_, data) = fixture(name);
        let full = open(name, &data);

        let mut reader = webm::Reader::new(&data[..4096], data.len() as u64).unwrap();
        let mut want = 1000;
        loop {
            let at = reader.position() as usize;
            match reader.feed(&data[at..(at + want).min(data.len())]).unwrap() {
                webm::Progress::Done => break,
                webm::Progress::Need(n) => want = (n as usize).max(1000),
            }
        }
        let streamed = reader.finish().unwrap();
        assert_eq!(streamed.video.packets, full.video.packets);
        assert_eq!(
            streamed.audio.map(|a| a.packets),
            full.audio.map(|a| a.packets)
        );

        let mut cued = webm::Cued::new(&data[..4096], data.len() as u64).unwrap();
        assert_eq!(cued.video().unwrap().codec_string, full.video.codec_string);
        let at = cued.cues_offset() as usize;
        let size = cued.cues_size(&data[at..at + 12]).unwrap() as usize;
        assert!(cued.load_cues(&data[at..at + size - 1]).is_err());
        cued.load_cues(&data[at..at + size]).unwrap();
        let video = &full.video;
        for i in video.presentation() {
            let time = video.packets[i].pts;
            let range = cued.range(time).unwrap();
            let window = cued
                .window(
                    time,
                    range.start,
                    &data[range.start as usize..range.end as usize],
                )
                .unwrap();
            let seek = video.seek(time).unwrap();
            let expected = &video.packets[seek.first..=seek.target];
            assert_eq!(window.len(), expected.len(), "{name} {time}");
            for (a, b) in window.iter().zip(expected) {
                assert_eq!(
                    (a.pts, a.key, &a.bytes, &a.alpha),
                    (b.pts, b.key, &b.bytes, &b.alpha),
                    "{name} {time}"
                );
            }
        }
    }
}

#[test]
#[ignore = "needs tests/fixtures/generate.sh"]
fn rounded_vfr_and_an_audio_edit_inside_a_packet() {
    let (_, bytes) = fixture("rounded.mp4");
    let movie = mp4::open(&bytes).unwrap();
    assert_eq!(movie.frames(), 120);
    for frame in 0..movie.frames() {
        let seek = movie.seek_frame(frame).unwrap();
        let pts = movie.video.packets[seek.target].pts;
        let shown = frame - u32::from(frame % 20 == 10);
        assert!(
            (movie.video.micros(pts) - i64::from(shown) * 1_000_000 / 30).abs() <= 1_000,
            "frame {frame}"
        );
    }
    let (_, bytes) = fixture("short.mp4");
    let movie = mp4::open(&bytes).unwrap();
    let retained: Vec<_> = movie.video.presentation().collect();
    for (frame, target) in [0, 1, 1, 1, 2].into_iter().enumerate() {
        assert_eq!(
            movie.seek_frame(frame as u32).unwrap().target,
            retained[target]
        );
    }
    let audio = movie.audio.unwrap();
    let packet = &audio.packets[audio.seek(0).unwrap().target];
    assert!(packet.pts < 0 && packet.pts + i64::from(packet.duration) > 0);
    assert!(audio.duration > 0);
}

#[test]
#[ignore = "needs tests/fixtures/generate.sh"]
fn picture_start_is_the_origin_for_both_tracks() {
    for name in ["late.mp4", "noedit.mp4", "open.mp4"] {
        let (path, data) = fixture(name);
        let movie = open(name, &data);
        let mut times: Vec<_> = probe(&path, "v:0").into_iter().map(|p| p.0).collect();
        times.sort_by(f64::total_cmp);
        assert_eq!(movie.frames() as usize, times.len(), "{name}");
        for (frame, time) in times.iter().enumerate() {
            let seek = movie.seek_frame(frame as u32).unwrap();
            let pts = movie.video.micros(movie.video.packets[seek.target].pts);
            assert!(
                (pts as f64 - (time - times[0]) * 1e6).abs() <= 1.5,
                "{name} {frame}"
            );
        }
        if name != "open.mp4" {
            let audio = movie.audio.unwrap();
            let pts = audio.micros(audio.packets[0].pts);
            let first = probe(&path, "a:0")[0].0;
            assert!(
                (pts as f64 - (first - times[0]) * 1e6).abs() <= 1.5,
                "{name}"
            );
        }
    }
}
