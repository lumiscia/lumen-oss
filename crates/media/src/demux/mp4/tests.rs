use crate::demux::{
    ColorTags, Error, Indexer, Indexing, Movie, Packet, Seek, mp4, mp4::MoovSearch,
};

fn be(value: u64, bytes: usize) -> Vec<u8> {
    value.to_be_bytes()[8 - bytes..].to_vec()
}

mod iso {
    use super::be;

    pub fn bx(kind: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
        let body = parts.concat();
        [be(8 + body.len() as u64, 4), kind.to_vec(), body].concat()
    }

    pub fn full(kind: &[u8; 4], version: u8, body: &[u8]) -> Vec<u8> {
        bx(kind, &[&[version, 0, 0, 1], body])
    }

    /// (count, value) runs, or plain values with `width` 4.
    pub fn table(kind: &[u8; 4], rows: &[Vec<u8>]) -> Vec<u8> {
        full(kind, 0, &[be(rows.len() as u64, 4), rows.concat()].concat())
    }

    pub struct Spec {
        /// Size, duration, composition offset and sync flag per sample.
        pub samples: Vec<(u32, u32, i32, bool)>,
        pub per_chunk: Vec<u32>,
        pub edits: Vec<(u32, i32)>,
        pub entry: Vec<u8>,
        pub matrix: [i32; 4],
        pub co64: bool,
        pub audio: bool,
    }

    pub fn avc_entry(profile: u8) -> Vec<u8> {
        avc_entry_with(profile, &[])
    }

    /// An `avc1` entry with `extra` boxes after its `avcC`.
    pub fn avc_entry_with(profile: u8, extra: &[u8]) -> Vec<u8> {
        let avcc = [
            1, profile, 0, 31, 0xff, 0xe1, 0, 4, 0x67, profile, 0, 31, 1, 0, 2, 0x68, 0xee,
        ];
        let mut body = vec![0; 6];
        body.extend([0, 1]);
        body.extend([0; 16]);
        body.extend(be(320, 2));
        body.extend(be(180, 2));
        body.extend([0; 46]);
        body.extend([0, 0x18, 0xff, 0xff]);
        body.extend(bx(b"avcC", &[&avcc]));
        body.extend(extra);
        bx(b"avc1", &[&body])
    }

    pub fn aac_entry(config: &[u8]) -> Vec<u8> {
        let mut info = vec![5, config.len() as u8];
        info.extend(config);
        let mut decoder = vec![4, 13 + info.len() as u8, 0x40, 0x15];
        decoder.extend([0; 11]);
        decoder.extend(info);
        let mut es = vec![3, 3 + decoder.len() as u8 + 3, 0, 1, 0];
        es.extend(decoder);
        es.extend([6, 1, 2]);
        let mut body = vec![0; 6];
        body.extend([0, 1]);
        body.extend([0; 8]);
        body.extend([0, 2, 0, 16, 0, 0, 0, 0]);
        body.extend(be(48000 << 16, 4));
        body.extend(full(b"esds", 0, &es));
        bx(b"mp4a", &[&body])
    }

    impl Spec {
        pub fn video(samples: Vec<(u32, u32, i32, bool)>) -> Self {
            Self {
                per_chunk: vec![samples.len() as u32],
                samples,
                edits: Vec::new(),
                entry: avc_entry(100),
                matrix: [0x10000, 0, 0, 0x10000],
                co64: false,
                audio: false,
            }
        }

        fn trak(&self, data_start: u64) -> Vec<u8> {
            let mut header = vec![0; 32];
            header.extend([0; 8]);
            let [a, b, c, d] = self.matrix;
            for value in [a, b, 0, c, d, 0, 0, 0, 0x4000_0000] {
                header.extend(be(value as u32 as u64, 4));
            }
            header.extend([0; 8]);
            let (scale, handler) = if self.audio {
                (48000, b"soun")
            } else {
                (15360, b"vide")
            };
            let mut media = vec![0; 8];
            media.extend(be(scale, 4));
            media.extend([0; 8]);
            let mut name = vec![0; 4];
            name.extend(handler);
            name.extend([0; 13]);
            let s = &self.samples;
            let has_ctts = s.iter().any(|x| x.2 != 0);
            let has_stss = s.iter().any(|x| !x.3);
            let mut chunks = Vec::new();
            let mut offset = data_start;
            let mut i = 0;
            for &n in &self.per_chunk {
                chunks.push(be(offset, if self.co64 { 8 } else { 4 }));
                for _ in 0..n {
                    offset += u64::from(s[i].0);
                    i += 1;
                }
            }
            let stbl = bx(
                b"stbl",
                &[
                    &table(b"stsd", std::slice::from_ref(&self.entry)),
                    &table(
                        b"stts",
                        &s.iter()
                            .map(|x| [be(1, 4), be(x.1.into(), 4)].concat())
                            .collect::<Vec<_>>(),
                    ),
                    &if has_ctts {
                        table(
                            b"ctts",
                            &s.iter()
                                .map(|x| [be(1, 4), be(x.2 as u32 as u64, 4)].concat())
                                .collect::<Vec<_>>(),
                        )
                    } else {
                        Vec::new()
                    },
                    &if has_stss {
                        table(
                            b"stss",
                            &(1..=s.len())
                                .filter(|&i| s[i - 1].3)
                                .map(|i| be(i as u64, 4))
                                .collect::<Vec<_>>(),
                        )
                    } else {
                        Vec::new()
                    },
                    &table(
                        b"stsc",
                        &self
                            .per_chunk
                            .iter()
                            .enumerate()
                            .map(|(i, &n)| {
                                [be(i as u64 + 1, 4), be(n.into(), 4), be(1, 4)].concat()
                            })
                            .collect::<Vec<_>>(),
                    ),
                    &full(
                        b"stsz",
                        0,
                        &[
                            be(0, 4),
                            be(s.len() as u64, 4),
                            s.iter().flat_map(|x| be(x.0.into(), 4)).collect(),
                        ]
                        .concat(),
                    ),
                    &table(if self.co64 { b"co64" } else { b"stco" }, &chunks),
                ],
            );
            let edits = if self.edits.is_empty() {
                Vec::new()
            } else {
                let rows: Vec<_> = self
                    .edits
                    .iter()
                    .map(|&(d, t)| {
                        [be(d.into(), 4), be(t as u32 as u64, 4), be(0x10000, 4)].concat()
                    })
                    .collect();
                bx(b"edts", &[&table(b"elst", &rows)])
            };
            bx(
                b"trak",
                &[
                    &full(b"tkhd", 0, &header[4..]),
                    &edits,
                    &bx(
                        b"mdia",
                        &[
                            &full(b"mdhd", 0, &media),
                            &full(b"hdlr", 0, &name),
                            &bx(b"minf", &[&stbl]),
                        ],
                    ),
                ],
            )
        }
    }

    /// `ftyp`, `mdat` and `moov` with every track's samples stored in order.
    pub fn file(tracks: &[Spec]) -> Vec<u8> {
        let ftyp = bx(b"ftyp", &[b"isom\0\0\0\0"]);
        let sizes: Vec<u64> = tracks
            .iter()
            .map(|t| t.samples.iter().map(|s| u64::from(s.0)).sum())
            .collect();
        let mdat = bx(b"mdat", &[&vec![0xaa; sizes.iter().sum::<u64>() as usize]]);
        let mut start = ftyp.len() as u64 + 8;
        let mut traks = Vec::new();
        for (track, size) in tracks.iter().zip(sizes) {
            traks.push(track.trak(start));
            start += size;
        }
        let mut movie = vec![0; 12];
        movie.extend(be(1000, 4));
        movie.extend([0; 84]);
        let mut children = full(b"mvhd", 0, &movie[4..]);
        children.extend(traks.concat());
        let moov = bx(b"moov", &[&children]);
        [ftyp, mdat, moov].concat()
    }
}

fn pts(packets: &[Packet]) -> Vec<i64> {
    packets.iter().map(|p| p.pts).collect()
}

#[test]
fn mp4_edits_shift_reordered_video_and_bound_the_presentation() {
    // Decode order I P B B at 512 ticks per picture with one picture of composition delay.
    let mut spec = iso::Spec::video(vec![
        (10, 512, 512, true),
        (11, 512, 1536, false),
        (12, 512, 0, false),
        (13, 512, 0, false),
    ]);
    spec.per_chunk = vec![3, 1];
    spec.co64 = true;
    spec.matrix = [0, 0x10000, -0x10000, 0];
    // An empty edit of 10 ms, then media from 512 ticks for 60 ms of movie time.
    spec.edits = vec![(10, -1), (60, 512)];
    let file = iso::file(&[spec]);
    let movie = mp4::open(&file).unwrap();
    let v = &movie.video;
    assert_eq!(
        (v.codec_string.as_str(), v.width, v.height, v.rotation),
        ("avc1.64001f", 320, 180, 90)
    );
    assert_eq!(pts(&v.packets), [0, 1536, 512, 1024]);
    // The normal edit ends the presentation before the last two pictures.
    assert_eq!(v.duration, 922);
    assert_eq!(v.presentation().collect::<Vec<_>>(), [0, 2]);
    // Samples follow the 24 bytes of ftyp and mdat headers; the last starts a second chunk.
    assert_eq!(v.packets[1].bytes, 34..45);
    assert_eq!(v.packets[3].bytes, 57..70);
    assert_eq!(v.frame_duration, Some(512));
    // Source time zero is the start of picture.
    assert_eq!(
        v.seek(0),
        Some(Seek {
            first: 0,
            target: 0
        })
    );
    assert_eq!(
        v.seek(700),
        Some(Seek {
            first: 0,
            target: 2
        })
    );
    assert_eq!(v.seek(v.duration), None);
    let moov = file.windows(4).position(|w| w == b"moov").unwrap() - 4;
    let from_box = mp4::open_movie(&file[moov..], file.len() as u64).unwrap();
    assert_eq!(from_box.video.packets, v.packets);
}

#[test]
fn mp4_audio_and_picture_share_the_video_stream_origin() {
    for edited in [true, false] {
        let mut video = iso::Spec::video(vec![(4, 512, 7680, true); 90]);
        if edited {
            video.edits = vec![(500, -1), (3000, 7680)];
        }
        let mut audio = iso::Spec::video(vec![(3, 1024, 0, true); 48]);
        audio.audio = true;
        audio.entry = iso::aac_entry(&[0x11, 0x90]);
        let movie = mp4::open(&iso::file(&[video, audio])).unwrap();
        assert_eq!(movie.frames(), 90);
        assert_eq!(movie.seek_frame(1).unwrap().target, 1);
        assert_eq!(movie.video.packets[0].pts, 0);
        let sound = movie.audio.track().unwrap();
        assert_eq!(sound.packets[0].pts, -24000);
        assert_eq!(sound.duration, 48 * 1024 - 24000);
        assert_eq!(sound.seek(0).unwrap().target, 23);
    }
}

#[test]
fn mp4_leading_pictures_start_at_an_earlier_sync_sample() {
    // The second sync sample has a picture before it in presentation order.
    let spec = iso::Spec::video(vec![
        (1, 10, 0, true),
        (1, 10, 0, false),
        (1, 10, 20, true),
        (1, 10, -10, false),
    ]);
    let movie = mp4::open(&iso::file(&[spec])).unwrap();
    assert_eq!(pts(&movie.video.packets), [0, 10, 40, 20]);
    assert_eq!(
        movie.video.seek(25),
        Some(Seek {
            first: 0,
            target: 3
        })
    );
    assert_eq!(
        movie.video.seek(45),
        Some(Seek {
            first: 2,
            target: 2
        })
    );
}

#[test]
fn a_faster_requested_grid_can_reach_a_picture_between_nominal_frames() {
    let mut samples = vec![(4, 512, 0, true); 15];
    samples[10].2 = 56; // 337 ms on a 30 fps track
    let movie = mp4::open(&iso::file(&[iso::Spec::video(samples)])).unwrap();
    assert_eq!(movie.seek_frame(10).unwrap().target, 9);
    assert_eq!(movie.seek_frame_at_rate(21, 60.0).unwrap().target, 10);
    assert_eq!(movie.seek_frame_at_rate(30, 60.0), None);
}

#[test]
fn open_gop_cut_does_not_select_unavailable_leading_pictures() {
    let spec = iso::Spec::video(vec![
        (1, 10, 20, true),
        (1, 10, -10, false),
        (1, 10, -10, false),
    ]);
    let movie = mp4::open(&iso::file(&[spec])).unwrap();
    assert_eq!(movie.video.packets.len(), 3);
    assert_eq!(movie.video.presentation().collect::<Vec<_>>(), [0]);
    assert_eq!(
        movie.seek_frame(0),
        Some(Seek {
            first: 0,
            target: 0
        })
    );
}

#[test]
fn mp4_silences_preroll_inside_an_empty_edit() {
    let video = iso::Spec::video(vec![(4, 15360, 0, true)]);
    let audio = iso::Spec {
        samples: vec![(3, 1024, 0, true); 4],
        per_chunk: vec![2, 2],
        edits: vec![(100, -1), (64, 1024)],
        entry: iso::aac_entry(&[0x11, 0x90]),
        matrix: [0x10000, 0, 0, 0x10000],
        co64: false,
        audio: true,
    };
    let movie = mp4::open(&iso::file(&[video, audio])).unwrap();
    let track = movie.audio.track().unwrap();
    assert_eq!(track.start, 4800);
    assert!(track.packets[0].pts > 0);
    assert_eq!(track.seek(4799), None);
    assert_eq!(
        track.seek(4800),
        Some(Seek {
            first: 0,
            target: 1
        })
    );
}

#[test]
fn mp4_aac_priming_and_preroll() {
    let video = iso::Spec::video(vec![(4, 15360, 0, true)]);
    let audio = iso::Spec {
        samples: vec![(3, 1024, 0, true); 4],
        per_chunk: vec![2, 2],
        edits: vec![(64, 1024)],
        entry: iso::aac_entry(&[0x11, 0x90]),
        matrix: [0x10000, 0, 0, 0x10000],
        co64: false,
        audio: true,
    };
    let movie = mp4::open(&iso::file(&[video, audio])).unwrap();
    let a = movie.audio.track().unwrap();
    assert_eq!(
        (
            a.codec_string.as_str(),
            a.sample_rate,
            a.channels,
            a.config.as_slice()
        ),
        ("mp4a.40.2", 48000, 2, &[0x11, 0x90][..])
    );
    assert_eq!(pts(&a.packets), [-1024, 0, 1024, 2048]);
    assert_eq!(a.duration, 3072);
    assert_eq!(
        a.seek(1500),
        Some(Seek {
            first: 1,
            target: 2
        })
    );
    assert_eq!(
        a.seek(10),
        Some(Seek {
            first: 0,
            target: 1
        })
    );
}

#[test]
fn mp4_rejects_unsupported_input_explicitly() {
    let one = || iso::Spec::video(vec![(4, 512, 0, true), (4, 512, 0, false)]);
    let check = |spec: iso::Spec, error: Error| {
        assert_eq!(mp4::open(&iso::file(&[spec])).unwrap_err(), error)
    };
    let mut spec = one();
    spec.entry = iso::avc_entry(110);
    check(
        spec,
        Error::Unsupported("H.264 profiles other than Baseline, Main and High"),
    );
    let mut spec = one();
    spec.entry[4..8].copy_from_slice(b"hvc1");
    check(spec, Error::Unsupported("MP4 video other than H.264"));
    let mut spec = one();
    spec.entry[4..8].copy_from_slice(b"avc3");
    check(
        spec,
        Error::Unsupported("H.264 with in-band parameter sets (avc3)"),
    );
    let mut spec = one();
    spec.edits = vec![(10, 0), (10, 512)];
    check(
        spec,
        Error::Unsupported("edit lists other than one edit after a gap"),
    );
    let mut spec = one();
    spec.matrix = [-0x10000, 0, 0, 0x10000];
    check(
        spec,
        Error::Unsupported("track matrices other than quarter-turn rotations"),
    );
    let mut spec = one();
    spec.samples[0].3 = false;
    spec.samples[1].3 = true;
    check(
        spec,
        Error::Invalid("track does not start with a sync packet"),
    );
    let mut spec = one();
    spec.per_chunk = vec![1];
    check(spec, Error::Invalid("chunks hold fewer samples than stsz"));

    for (config, error) in [
        ([0x29, 0x90], "AAC other than AAC-LC"),
        ([0x11, 0xb0], "AAC other than mono or stereo"),
        ([0x11, 0x94], "AAC with 960-sample frames"),
    ] {
        let video = one();
        let mut audio = iso::Spec::video(vec![(4, 1024, 0, true)]);
        audio.audio = true;
        audio.entry = iso::aac_entry(&config);
        let file = iso::file(&[video, audio]);
        let movie = mp4::open(&file).unwrap();
        assert_eq!(movie.audio.unsupported(), Some(error));
        assert!(movie.seek_frame(0).is_some());
    }

    let file = iso::file(&[one()]);
    let moof = [file.clone(), iso::bx(b"moof", &[])].concat();
    assert_eq!(
        mp4::open(&moof).unwrap_err(),
        Error::Unsupported("fragmented MP4")
    );
}

#[test]
fn mp4_reads_pixel_aspect_and_colour_tags() {
    let samples = vec![(4, 512, 0, true)];
    let open = |extra: &[u8]| {
        let mut spec = iso::Spec::video(samples.clone());
        spec.entry = iso::avc_entry_with(100, extra);
        mp4::open(&iso::file(&[spec])).unwrap().video
    };
    let square = open(&[]);
    assert_eq!((square.display_width, square.display_height), (320, 180));
    assert_eq!(square.color, ColorTags::default());

    // BT.601 full range on 4:3 pixels, an ICC profile before the nclx box, and trailing padding.
    let pasp = iso::bx(b"pasp", &[&be(4, 4), &be(3, 4)]);
    let icc = iso::bx(b"colr", &[b"prof", &[0; 8]]);
    let nclx = iso::bx(
        b"colr",
        &[b"nclx", &be(6, 2), &be(6, 2), &be(6, 2), &[0x80]],
    );
    let wide = open(&[pasp, icc, nclx, vec![0; 4]].concat());
    assert_eq!((wide.display_width, wide.display_height), (427, 180));
    assert_eq!(
        wide.color,
        ColorTags {
            primaries: Some(6),
            transfer: Some(6),
            matrix: Some(6),
            full_range: Some(true),
        }
    );

    // Narrow pixels grow the height. QuickTime nclc leaves the range out, and 2 is unspecified.
    let pasp = iso::bx(b"pasp", &[&be(1, 4), &be(2, 4)]);
    let nclc = iso::bx(b"colr", &[b"nclc", &be(1, 2), &be(2, 2), &be(1, 2)]);
    let tall = open(&[pasp, nclc].concat());
    assert_eq!((tall.display_width, tall.display_height), (320, 360));
    assert_eq!(
        tall.color,
        ColorTags {
            primaries: Some(1),
            transfer: None,
            matrix: Some(1),
            full_range: None,
        }
    );

    // A zero spacing is square, and a short colour box is ignored.
    let pasp = iso::bx(b"pasp", &[&be(0, 4), &be(1, 4)]);
    let short = iso::bx(b"colr", &[b"nclx", &be(1, 2)]);
    let ignored = open(&[pasp, short].concat());
    assert_eq!(
        (ignored.display_width, ignored.display_height, ignored.color),
        (320, 180, ColorTags::default())
    );
}

#[test]
fn mp4_finds_the_moov_box_from_range_reads() {
    let large = [&[0, 0, 0, 1][..], b"mdat", &be(1 << 33, 8)].concat();
    assert_eq!(
        mp4::find_moov(&large, 100, 1 << 34),
        Ok(MoovSearch::Read {
            pos: 100 + (1 << 33),
            len: 16
        })
    );
    assert_eq!(mp4::find_moov(&large, 100, 1 << 32), Err(Error::Truncated));
    let rest = [&[0, 0, 0, 0][..], b"moov", &[0; 8]].concat();
    assert_eq!(mp4::find_moov(&rest, 8, 40), Ok(MoovSearch::Found(8..40)));
    assert_eq!(
        mp4::find_moov(&rest[..4], 8, 40),
        Ok(MoovSearch::Read { pos: 8, len: 16 })
    );
    let moof = [&be(8, 4)[..], b"moof"].concat();
    assert_eq!(
        mp4::find_moov(&moof, 0, 8),
        Err(Error::Unsupported("fragmented MP4"))
    );
}

/// Every prefix and single-byte corruption must fail or succeed without panicking, and a bounded
/// container must notice truncation.
#[test]
fn truncated_and_corrupted_mp4_never_panics() {
    let video = iso::Spec::video(vec![(4, 512, 512, true), (4, 512, 0, false)]);
    let mut audio = iso::Spec::video(vec![(3, 1024, 0, true); 2]);
    audio.audio = true;
    audio.entry = iso::aac_entry(&[0x11, 0x90]);
    audio.edits = vec![(40, 1024)];
    let file = iso::file(&[video, audio]);
    mp4::open(&file).unwrap();
    for len in 0..file.len() {
        assert!(mp4::open(&file[..len]).is_err(), "prefix {len}");
    }
    let mut copy = file.clone();
    for i in 0..copy.len() {
        for value in [0x00, 0x01, 0x7f, 0x80, 0xff] {
            let original = std::mem::replace(&mut copy[i], value);
            let _ = mp4::open(&copy);
            copy[i] = original;
        }
    }
}

/// Feeds an indexer exactly the bytes it asks for.
fn index(file: &[u8]) -> Movie {
    let mut indexer = Indexer::new(file.len() as u64);
    loop {
        let at = indexer.position() as usize;
        let end = at + indexer.needed() as usize;
        match indexer.feed(&file[at..end]).unwrap() {
            Indexing::More(next) => indexer = next,
            Indexing::Done(movie) => return *movie,
        }
    }
}

#[test]
fn indexer_reads_box_headers_then_the_moov_box() {
    // An mdat past the first read leaves the moov box for later reads.
    let file = iso::file(&[iso::Spec::video(vec![(4, 512, 0, true); 2000])]);
    let mut indexer = Indexer::new(file.len() as u64);
    let probe = indexer.needed() as usize;
    assert!(probe < file.len());
    indexer = match indexer.feed(&file[..probe]).unwrap() {
        Indexing::More(next) => next,
        Indexing::Done(_) => panic!("the moov box lies past the first read"),
    };
    let moov = file.windows(4).position(|w| w == b"moov").unwrap() as u64 - 4;
    assert_eq!((indexer.position(), indexer.needed()), (moov, 16));
    // Too few bytes change nothing.
    let Indexing::More(indexer) = indexer.feed(&[]).unwrap() else {
        panic!("an empty read cannot finish the index");
    };
    assert_eq!(indexer.position(), moov);
    assert_eq!(
        index(&file).video.packets,
        mp4::open(&file).unwrap().video.packets
    );

    let mut bad = file.clone();
    bad[moov as usize + 4..moov as usize + 8].copy_from_slice(b"moof");
    let mut indexer = Indexer::new(bad.len() as u64);
    loop {
        let at = indexer.position() as usize;
        match indexer.feed(&bad[at..]) {
            Ok(Indexing::More(next)) => indexer = next,
            Ok(Indexing::Done(_)) => panic!("a fragmented file indexed"),
            Err(error) => break assert_eq!(error, Error::Unsupported("fragmented MP4")),
        }
    }
}

/// Track timing reads the sample tables of a codec that preview indexing rejects.
#[test]
fn track_samples_read_any_codec_by_track_id() {
    let spec = || {
        let mut spec = iso::Spec::video(vec![(4, 512, 1024, true), (5, 512, 0, false)]);
        spec.entry[4..8].copy_from_slice(b"hvc1");
        spec
    };
    let moov =
        |file: &[u8]| file[file.windows(4).position(|w| w == b"moov").unwrap() - 4..].to_vec();
    let file = iso::file(&[spec()]);
    assert_eq!(
        mp4::open(&file).unwrap_err(),
        Error::Unsupported("MP4 video other than H.264")
    );
    let track = mp4::TrackSamples::read(&moov(&file), file.len() as u64, 0).unwrap();
    assert_eq!(track.timescale, 15360);
    let sample = |bytes, composition_offset, key| mp4::Sample {
        bytes,
        duration: 512,
        composition_offset,
        key,
    };
    assert_eq!(
        track.samples,
        [sample(24..28, 1024, true), sample(28..33, 0, false)]
    );
    assert_eq!(
        mp4::TrackSamples::read(&moov(&file), file.len() as u64, 1).unwrap_err(),
        Error::Missing("track")
    );
    let mut duplicate = moov(&file);
    let sync = duplicate.windows(4).position(|w| w == b"stss").unwrap();
    duplicate[sync..sync + 4].copy_from_slice(b"ctts");
    assert_eq!(
        mp4::TrackSamples::read(&duplicate, file.len() as u64, 0).unwrap_err(),
        Error::Invalid("several ctts boxes")
    );
    let fragmented = iso::bx(b"moov", &[&moov(&file)[8..], &iso::bx(b"mvex", &[])]);
    assert_eq!(
        mp4::TrackSamples::read(&fragmented, file.len() as u64 + 8, 0).unwrap_err(),
        Error::Unsupported("fragmented MP4")
    );
    let mut repeated = spec();
    repeated.edits = vec![(10, 0), (10, 512)];
    let file = iso::file(&[repeated]);
    assert!(matches!(
        mp4::TrackSamples::read(&moov(&file), file.len() as u64, 0),
        Err(Error::Unsupported(_))
    ));
    let file = iso::file(&[spec(), spec()]);
    assert_eq!(
        mp4::TrackSamples::read(&moov(&file), file.len() as u64, 0).unwrap_err(),
        Error::Invalid("several tracks with one ID")
    );
}
