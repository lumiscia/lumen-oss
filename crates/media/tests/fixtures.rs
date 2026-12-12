#![cfg(all(feature = "mp4", feature = "webm"))]

use lumen_media::demux::{mp4, webm};
use std::{fs, path::Path, process::Command};

#[test]
#[ignore = "run packages/lumen-preview/spike/fixtures.sh first, requires ffprobe"]
fn browser_fixtures_match_native_packets_and_seek_grid() {
    let fixtures =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/lumen-preview/spike/generated");
    for name in ["avc.mp4", "vfr.mp4", "vp9.webm", "alpha.webm"] {
        let path = fixtures.join(name);
        let data = fs::read(&path).unwrap();
        let mp4 = name.ends_with(".mp4");
        let open = if mp4 { mp4::open } else { webm::open };
        let movie = open(&data).unwrap();
        assert!(open(&data[..data.len() / 2]).is_err());
        assert_eq!(movie.frames, 120);
        let audio = movie.audio.as_ref().unwrap();
        assert_eq!(audio.micros(audio.duration), 4_000_000);
        assert_eq!(
            audio.packets.first().unwrap().pts,
            if mp4 { -1024 } else { -312 }
        );
        let video = &movie.video;
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "packet=pts_time,size,pos,flags:packet_side_data=",
                "-of",
                "csv=p=0",
            ])
            .arg(path)
            .output()
            .unwrap();
        assert!(probe.status.success());
        let output = String::from_utf8(probe.stdout).unwrap();
        let rows: Vec<_> = output.lines().filter(|s| !s.is_empty()).collect();
        assert_eq!(rows.len(), video.packets.len());
        for (row, p) in rows.into_iter().zip(&video.packets) {
            let mut columns = row.split(',');
            let pts = columns.next().unwrap().parse::<f64>().unwrap();
            assert_eq!((pts * 1e6).round() as i64, video.micros(p.pts), "{name}");
            assert_eq!(
                columns.next().unwrap().parse::<usize>().unwrap(),
                p.bytes.len()
            );
            // ffprobe reports the WebM block start, four bytes before the fixture payload.
            let offset = columns.next().unwrap().parse::<usize>().unwrap();
            assert_eq!(offset + if mp4 { 0 } else { 4 }, p.bytes.start);
            assert_eq!(columns.next().unwrap().starts_with('K'), p.key);
            assert_eq!(
                p.alpha
                    .as_ref()
                    .is_some_and(|r| !data[r.clone()].is_empty()),
                name == "alpha.webm"
            );
        }
        for frame in 0..movie.frames {
            let (key, target) = movie.seek(frame).unwrap();
            assert!(key <= target && video.packets[key].key);
            let held = name == "vfr.mp4" && frame % 20 == 10;
            let expected = f64::from(frame - u32::from(held)) / 30.;
            let actual = video.micros(video.packets[target].pts) as f64 / 1e6;
            assert!((actual - expected).abs() < 0.001, "{name} frame {frame}");
        }
        assert!(movie.seek(movie.frames).is_none());
    }
}

#[test]
#[ignore = "run packages/lumen-preview/spike/fixtures.sh first"]
fn cued_cluster_matches_the_full_decode_window() {
    let fixtures =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/lumen-preview/spike/generated");
    for name in ["vp9.webm", "alpha.webm", "long.webm"] {
        let data = fs::read(fixtures.join(name)).unwrap();
        let full = webm::open(&data).unwrap();
        let mut seek = webm::Seek::new(&data[..4096], data.len()).unwrap();
        let element = |seek: &webm::Seek, offset| {
            let len = seek.extent(offset, &data[offset..offset + 12]).unwrap();
            &data[offset..offset + len]
        };
        let cues = element(&seek, seek.cues_offset);
        assert!(seek.load_cues(&cues[..cues.len() - 1]).is_err());
        seek.load_cues(cues).unwrap();
        for frame in 0..full.frames {
            let offset = seek.cluster_offset(frame).unwrap();
            let cluster = element(&seek, offset);
            assert!(seek.cluster_bound(frame) >= offset + cluster.len());
            if frame == 0 {
                assert!(seek.window(frame, &cluster[..cluster.len() - 1]).is_err());
            }
            let actual = seek.window(frame, cluster).unwrap();
            let (key, target) = full.seek(frame).unwrap();
            let expected = &full.video.packets[key..=target];
            assert_eq!(expected.len(), actual.packets.len());
            for (a, b) in actual.packets.iter().zip(expected) {
                assert_eq!(a.pts, b.pts);
                assert_eq!(a.key, b.key);
                assert_eq!(a.bytes.start + offset..a.bytes.end + offset, b.bytes);
                assert_eq!(
                    a.alpha.as_ref().map(|r| r.start + offset..r.end + offset),
                    b.alpha
                );
            }
        }
    }
}
