//! Compares the demuxers with the packets ffprobe read from the committed fixtures. Rerun
//! `tests/fixtures/generate.sh` to regenerate both.
#![cfg(feature = "demux")]
use lumen_media::demux::{ColorTags, Movie, Track, mp4, webm};
use std::{fs, path::PathBuf};

fn fixture(name: &str) -> Vec<u8> {
    fs::read(fixtures().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn open(name: &str, data: &[u8]) -> Movie {
    let movie = if name.ends_with(".mp4") {
        mp4::open(data)
    } else {
        webm::open(data)
    };
    movie.unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// pts in seconds, size, pos and key flag per packet in file order, as ffprobe read them.
fn probed(name: &str, stream: char) -> Vec<(f64, u64, u64, bool)> {
    let path = fixtures().join(format!("{name}.{stream}.csv"));
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .lines()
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

fn check_packets(name: &str, track: &Track, stream: char) {
    let rows = probed(name, stream);
    assert_eq!(rows.len(), track.packets.len(), "{name} {stream}");
    // WebM tracks start at the first video block; FFmpeg keeps the raw block time.
    let origin = if name.ends_with(".webm") && stream == 'v' {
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
        if stream == 'v' {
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
fn packets_match_ffprobe_and_seeks_land_on_the_grid() {
    for name in [
        "avc.mp4",
        "vfr.mp4",
        "rotated.mp4",
        "ntsc.mp4",
        "vp9.webm",
        "alpha.webm",
        "long.webm",
    ] {
        let data = fixture(name);
        let movie = open(name, &data);
        assert!(
            mp4::open(&data[..data.len() / 2]).is_err()
                && webm::open(&data[..data.len() / 2]).is_err()
        );
        let video = &movie.video;
        check_packets(name, video, 'v');
        assert_eq!(video.alpha, name == "alpha.webm");
        assert_eq!(video.rotation, if name == "rotated.mp4" { 270 } else { 0 });
        // (numerator, denominator) of the frame rate, and the frame count.
        let ((rate, scale), frames) = match name {
            "long.webm" => ((30, 1), 1800),
            "ntsc.mp4" => ((30_000, 1001), 60),
            _ => ((30, 1), 120),
        };
        assert_eq!(
            video.micros(video.duration),
            frames * 1_000_000 * scale / rate,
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
        assert!(
            (movie.fps() - rate as f64 / scale as f64).abs() < 1e-5,
            "{name}"
        );
        assert_eq!(movie.seek_frame(movie.frames()), None);
        for frame in 0..frames {
            let ticks = i128::from(video.timescale) * i128::from(frame * scale);
            let time = ((2 * ticks + i128::from(rate)) / (2 * i128::from(rate))) as i64;
            let seek = video.seek(time).unwrap();
            assert_eq!(movie.seek_frame(frame as u32), Some(seek), "{name} {frame}");
            assert!(seek.first <= seek.target && video.packets[seek.first].key);
            let dropped = name == "vfr.mp4" && frame % 20 == 10;
            let expected = (frame - i64::from(dropped)) * 1_000_000 * scale / rate;
            assert!(
                (video.micros(video.packets[seek.target].pts) - expected).abs() <= 1000,
                "{name} frame {frame}"
            );
        }
        assert!(video.seek(video.duration).is_none());

        let tagged = ColorTags {
            primaries: Some(1),
            transfer: Some(1),
            matrix: Some(1),
            full_range: Some(false),
        };
        let color = match name {
            "ntsc.mp4" | "vp9.webm" | "long.webm" => tagged,
            "alpha.webm" => ColorTags {
                full_range: Some(false),
                ..ColorTags::default()
            },
            _ => ColorTags::default(),
        };
        assert_eq!(video.color, color, "{name}");
        let coded = if name == "alpha.webm" {
            (32, 18)
        } else {
            (64, 36)
        };
        assert_eq!((video.width, video.height), coded, "{name}");
        // 4:3 pixels widen the picture.
        let display = if name == "ntsc.mp4" { (85, 36) } else { coded };
        assert_eq!(
            (video.display_width, video.display_height),
            display,
            "{name}"
        );

        if matches!(name, "rotated.mp4" | "long.webm" | "ntsc.mp4") {
            assert!(movie.audio.is_none());
            continue;
        }
        let audio = movie.audio.as_ref().unwrap();
        check_packets(name, audio, 'a');
        assert_eq!((audio.channels, audio.sample_rate), (1, 48_000), "{name}");
        assert_eq!(audio.micros(audio.duration), 4_000_000, "{name}");
        // AAC priming and Opus pre-skip come before the first sample.
        let first = audio.packets[0].pts;
        assert_eq!(
            first,
            if name.ends_with(".mp4") { -1024 } else { -312 },
            "{name}"
        );
        if name.ends_with(".webm") {
            // The final DiscardPadding drops 648 of the last packet's 960 samples.
            let last = audio.packets.last().unwrap();
            assert_eq!(last.duration, 960, "{name}");
            assert_eq!(last.pts + 960 - audio.duration, 648, "{name}");
        }
        let seek = audio.seek(48_000).unwrap();
        assert!(
            audio.packets[seek.target].pts <= 48_000
                && audio.packets[seek.first].pts <= 48_000 - audio.preroll
        );
    }
}

#[test]
fn streamed_webm_matches_the_full_index() {
    for name in ["vp9.webm", "alpha.webm", "long.webm"] {
        let data = fixture(name);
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
    }
}

/// A host reads only top-level box headers and then the `moov` box.
#[test]
fn mp4_range_reads_match_the_full_index() {
    for name in ["avc.mp4", "noedit.mp4", "late.mp4"] {
        let data = fixture(name);
        let full = open(name, &data);
        let len = data.len() as u64;
        let mut pos = 0;
        let moov = loop {
            let header = &data[pos as usize..(pos + 16).min(len) as usize];
            let found = mp4::top_level(header, pos, len).unwrap();
            if &found.kind == b"moov" {
                break pos as usize..found.end as usize;
            }
            pos = found.end;
        };
        let ranged = mp4::open_movie(&data[moov], len).unwrap();
        assert_eq!(ranged.video.packets, full.video.packets, "{name}");
        assert_eq!(
            ranged.audio.map(|a| a.packets),
            full.audio.map(|a| a.packets),
            "{name}"
        );
    }
}

#[test]
fn rounded_vfr_and_an_audio_edit_inside_a_packet() {
    let movie = mp4::open(&fixture("rounded.mp4")).unwrap();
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
    let movie = mp4::open(&fixture("short.mp4")).unwrap();
    // The cut leaves pictures at 9, 76 and 142 ms; a frame between them holds the earlier one.
    let retained: Vec<_> = movie.video.presentation().collect();
    assert_eq!(retained.len(), 3);
    for (frame, target) in [0, 0, 1, 1, 2].into_iter().enumerate() {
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
fn picture_start_is_the_origin_for_both_tracks() {
    for name in ["late.mp4", "noedit.mp4", "open.mp4"] {
        let movie = open(name, &fixture(name));
        let mut times: Vec<_> = probed(name, 'v').into_iter().map(|p| p.0).collect();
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
            let first = probed(name, 'a')[0].0;
            assert!(
                (pts as f64 - (first - times[0]) * 1e6).abs() <= 1.5,
                "{name}"
            );
        }
    }
}
