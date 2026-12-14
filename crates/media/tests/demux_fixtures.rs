//! Compares the demuxers with the packets ffprobe read from the committed fixtures. Rerun
//! `tests/fixtures/generate.sh` to regenerate both.
#![cfg(feature = "demux")]
use lumen_media::demux::{
    ColorTags, Error, Indexer, Indexing, Movie, Track, mp4, mp4::MoovSearch, webm,
};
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

/// One packet as ffprobe read it.
struct Row {
    seconds: f64,
    size: u64,
    pos: u64,
    key: bool,
    discard: bool,
}

/// The packets of one stream in file order.
fn probed(name: &str, stream: char) -> Vec<Row> {
    let path = fixtures().join(format!("{name}.{stream}.csv"));
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .lines()
        .map(|line| {
            let c: Vec<_> = line.split(',').collect();
            Row {
                seconds: c[0].parse().unwrap(),
                size: c[1].parse().unwrap(),
                pos: c[2].parse().unwrap(),
                key: c[3].starts_with('K'),
                discard: c[3].get(1..2) == Some("D"),
            }
        })
        .collect()
}

/// Compares every packet's byte range, key flag and time. `origin` is the picture start in
/// ffprobe's seconds, and `lead` the ticks the index puts before it that FFmpeg does not.
fn check_packets(name: &str, track: &Track, stream: char, origin: f64, lead: i64) {
    let rows = probed(name, stream);
    assert_eq!(rows.len(), track.packets.len(), "{name} {stream}");
    let block_header = if name.ends_with(".webm") { 4 } else { 0 };
    let scale = f64::from(track.timescale);
    // ffprobe prints whole microseconds, which snap back to the track's ticks.
    let ticks = |seconds: f64| (seconds * scale).round() as i64;
    for (i, (row, p)) in rows.into_iter().zip(&track.packets).enumerate() {
        assert_eq!(
            (p.bytes.start, p.bytes.end - p.bytes.start),
            (row.pos + block_header, row.size),
            "{name} {stream} range {i}"
        );
        assert_eq!(row.key, p.key, "{name} {stream} key {i}");
        let micros = track.micros(p.pts);
        if name.ends_with(".webm") && stream == 'a' {
            // WebM keeps whole milliseconds, and FFmpeg rounded each Opus time (20k - 6.5 ms)
            // half away from zero.
            assert_eq!(
                (micros as f64 / 1000.0).round() as i64 * 1000,
                ((row.seconds - origin) * 1e6).round() as i64,
                "{name} {stream} pts {i}: {micros} µs"
            );
        } else {
            let exact = (ticks(row.seconds) - ticks(origin) + lead) as f64 * 1e6 / scale;
            assert_eq!(micros, exact.round() as i64, "{name} {stream} pts {i}");
        }
    }
}

/// Every committed CSV is compared with the index, and a fixture has an audio CSV exactly when
/// it has sound the index reads.
#[test]
fn every_packet_matches_ffprobe() {
    let mut compared = Vec::new();
    for name in [
        "avc.mp4",
        "noedit.mp4",
        "late.mp4",
        "open.mp4",
        "vfr.mp4",
        "rounded.mp4",
        "short.mp4",
        "rotated.mp4",
        "ntsc.mp4",
        "vp9.webm",
        "alpha.webm",
        "vorbis.webm",
    ] {
        let movie = open(name, &fixture(name));
        // The index starts both tracks at the first picture shown; FFmpeg keeps the container's
        // times.
        let origin = probed(name, 'v')
            .iter()
            .filter(|row| !row.discard)
            .map(|row| row.seconds)
            .fold(f64::INFINITY, f64::min);
        // short.mp4's edit starts 138 ticks (1/15360 s) before the first picture it keeps.
        // FFmpeg moves that picture to zero and leaves the sound where the edit puts it.
        let lead = if name == "short.mp4" { 138 } else { 0 };
        check_packets(name, &movie.video, 'v', origin, lead);
        compared.push(format!("{name}.v.csv"));
        if let Some(audio) = movie.audio.track() {
            check_packets(name, audio, 'a', origin, 0);
            compared.push(format!("{name}.a.csv"));
        }
    }
    let mut committed: Vec<_> = fs::read_dir(fixtures())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|file| file.ends_with(".csv"))
        .collect();
    committed.sort();
    compared.sort();
    assert_eq!(committed, compared);
}

#[test]
fn tracks_and_seeks_match_the_fixtures() {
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
            assert!(movie.audio.track().is_none());
            continue;
        }
        let audio = movie.audio.track().unwrap();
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

/// The long file remuxes the same four seconds fifteen times across cluster boundaries.
#[test]
fn long_webm_repeats_the_reference_packets() {
    let original = fixture("vp9.webm");
    let repeated = fixture("long.webm");
    let short = open("vp9.webm", &original).video;
    let long = open("long.webm", &repeated).video;
    assert_eq!(long.packets.len(), 15 * short.packets.len());
    let mut end = 0;
    for (i, packet) in long.packets.iter().enumerate() {
        let source = &short.packets[i % short.packets.len()];
        let pass = (i / short.packets.len()) as i64;
        assert_eq!(
            long.micros(packet.pts),
            short.micros(source.pts) + pass * 4_000_000,
            "pts {i}"
        );
        assert_eq!(packet.key, source.key, "key {i}");
        assert!(packet.bytes.start >= end, "range {i}");
        end = packet.bytes.end;
        assert_eq!(
            &repeated[packet.bytes.start as usize..packet.bytes.end as usize],
            &original[source.bytes.start as usize..source.bytes.end as usize],
            "payload {i}",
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
            streamed.audio.track().map(|a| &a.packets),
            full.audio.track().map(|a| &a.packets)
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
            match mp4::find_moov(header, pos, len).unwrap() {
                MoovSearch::Found(moov) => break moov.start as usize..moov.end as usize,
                MoovSearch::Read { pos: next, .. } => pos = next,
            }
        };
        let ranged = mp4::open_movie(&data[moov], len).unwrap();
        assert_eq!(ranged.video.packets, full.video.packets, "{name}");
        assert_eq!(
            ranged.audio.track().map(|a| &a.packets),
            full.audio.track().map(|a| &a.packets),
            "{name}"
        );
    }
}

/// Sound with no picture is told apart from a file that is broken or outside the subset.
#[test]
fn sound_without_a_video_track_is_audio_only() {
    let error = |name: &str| {
        let data = fixture(name);
        let len = data.len() as u64;
        Indexer::new(len).feed(&data).err()
    };
    assert_eq!(error("sound.mp4"), Some(Error::AudioOnly));
    assert_eq!(error("sound.webm"), Some(Error::AudioOnly));
    assert!(matches!(error("vp8.webm"), Some(Error::Unsupported(_))));

    let mut wav = b"RIFF\x24\x00\x00\x00WAVEfmt ".to_vec();
    wav.resize(44, 0);
    assert_eq!(
        Indexer::new(wav.len() as u64).feed(&wav).err(),
        Some(Error::AudioOnly)
    );
}

/// A WebM picture plays without sound the index doesn't read. `every_packet_matches_ffprobe`
/// compares its packets.
#[test]
fn webm_picture_with_unsupported_sound_is_indexed() {
    let movie = open("vorbis.webm", &fixture("vorbis.webm"));
    assert_eq!(
        movie.audio.unsupported(),
        Some("WebM audio other than Opus")
    );
    assert_eq!(movie.frames(), 30);
    assert!(movie.seek_frame(29).is_some());
}

/// A movie whose first box size happens to read as an audio signature is still a movie.
#[test]
fn a_movie_led_by_free_space_is_indexed() {
    let movie = fixture("rotated.mp4");
    // An `ID3` size and an MPEG frame sync size.
    for lead in [0x4944_3300_u64, 0xffe0_0000] {
        let file_len = lead + movie.len() as u64;
        let byte = |pos: u64| match pos {
            0..4 => (lead as u32).to_be_bytes()[pos as usize],
            4..8 => b"free"[pos as usize - 4],
            _ if pos < lead => 0,
            _ => movie[(pos - lead) as usize],
        };
        let mut indexer = Indexer::new(file_len);
        let indexed = loop {
            let pos = indexer.position();
            let data: Vec<u8> = (pos..pos + indexer.needed()).map(byte).collect();
            match indexer
                .feed(&data)
                .unwrap_or_else(|e| panic!("{lead:#x}: {e}"))
            {
                Indexing::More(next) => indexer = next,
                Indexing::Done(indexed) => break indexed,
            }
        };
        assert_eq!(indexed.video.packets.len(), 120, "{lead:#x}");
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
    let audio = movie.audio.track().unwrap();
    let packet = &audio.packets[audio.seek(0).unwrap().target];
    assert!(packet.pts < 0 && packet.pts + i64::from(packet.duration) > 0);
    assert!(audio.duration > 0);
}

#[test]
fn picture_start_is_the_origin_for_both_tracks() {
    for name in ["late.mp4", "noedit.mp4", "open.mp4"] {
        let movie = open(name, &fixture(name));
        let mut times: Vec<_> = probed(name, 'v').iter().map(|row| row.seconds).collect();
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
            let audio = movie.audio.track().unwrap();
            let pts = audio.micros(audio.packets[0].pts);
            let first = probed(name, 'a')[0].seconds;
            assert!(
                (pts as f64 - (first - times[0]) * 1e6).abs() <= 1.5,
                "{name}"
            );
        }
    }
}
