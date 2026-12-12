use super::{BATCH_STRIDE, ColorTags, Error, Seek, mp4, webm};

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

mod ebml {
    use super::be;

    pub fn el(id: u32, parts: &[&[u8]]) -> Vec<u8> {
        let body = parts.concat();
        let id = be(id.into(), 4)
            .into_iter()
            .skip_while(|&b| b == 0)
            .collect::<Vec<_>>();
        let mut size = vec![1];
        size.extend(be(body.len() as u64, 7));
        [id, size, body].concat()
    }

    pub fn unknown(id: u32) -> Vec<u8> {
        let mut out = be(id.into(), 4);
        out.extend([1, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        out
    }

    pub fn uint(id: u32, value: u64) -> Vec<u8> {
        el(id, &[&be(value, 8)])
    }

    pub fn block(track: u8, relative: i16, flags: u8, payload: &[u8]) -> Vec<u8> {
        [
            &[0x80 | track][..],
            &relative.to_be_bytes(),
            &[flags],
            payload,
        ]
        .concat()
    }
}

const VP9_KEY: [u8; 6] = [0x82, 0x49, 0x83, 0x42, 0x00, 0x00];
const VP9_INTER: [u8; 3] = [0x86, 0x00, 0x00];
const OPUS_20MS: [u8; 2] = [0x08, 0xff];

fn opus_head() -> Vec<u8> {
    let mut head = b"OpusHead".to_vec();
    head.extend([1, 2, 0x38, 0x01, 0x80, 0xbb, 0, 0, 0, 0, 0]);
    head
}

struct WebmSpec {
    segment_ms: Option<f64>,
    omit_relative: bool,
    unknown_sizes: bool,
    video_codec: &'static [u8],
    track_extra: Vec<u8>,
    /// Children of the Video element after its size and alpha mode.
    video_extra: Vec<u8>,
    second_cluster: Vec<Vec<u8>>,
}

impl Default for WebmSpec {
    fn default() -> Self {
        Self {
            segment_ms: None,
            omit_relative: false,
            unknown_sizes: false,
            video_codec: b"V_VP9",
            track_extra: Vec::new(),
            video_extra: Vec::new(),
            second_cluster: vec![
                ebml::el(0xa3, &[&ebml::block(1, 0, 0x80, &VP9_KEY)]),
                ebml::el(
                    0xa0,
                    &[
                        &ebml::el(0xa1, &[&ebml::block(2, 13, 0, &OPUS_20MS)]),
                        &ebml::uint(0x75a2, 10_000_000),
                    ],
                ),
            ],
        }
    }
}

/// Video at 0, 33 and 67 ms with alpha on the first picture; five 20 ms Opus packets, three of
/// them laced, with 6.5 ms codec delay and 10 ms of end padding; Cues for both clusters.
fn webm_file(spec: &WebmSpec) -> Vec<u8> {
    use ebml::{el, uint};
    let header = el(0x1a45_dfa3, &[&el(0x4282, &[b"webm"])]);
    let duration = spec
        .segment_ms
        .map(|ms| el(0x4489, &[&ms.to_be_bytes()]))
        .unwrap_or_default();
    let info = el(0x1549_a966, &[&uint(0x2a_d7b1, 1_000_000), &duration]);
    let video = el(
        0xae,
        &[
            &uint(0xd7, 1),
            &uint(0x83, 1),
            &el(0x86, &[spec.video_codec]),
            &if spec.segment_ms.is_none() {
                uint(0x23_e383, 33_333_333)
            } else {
                vec![]
            },
            &el(
                0xe0,
                &[
                    &uint(0xb0, 16),
                    &uint(0xba, 16),
                    &uint(0x53c0, 1),
                    &spec.video_extra,
                ],
            ),
            &spec.track_extra,
        ],
    );
    let audio = el(
        0xae,
        &[
            &uint(0xd7, 2),
            &uint(0x83, 2),
            &el(0x86, &[b"A_OPUS"]),
            &el(0x63a2, &[&opus_head()]),
            &uint(0x56aa, 6_500_000),
            &uint(0x56bb, 80_000_000),
        ],
    );
    let tracks = el(0x1654_ae6b, &[&video, &audio]);
    let laced = [&[2u8, 2, 2][..], &OPUS_20MS, &OPUS_20MS, &OPUS_20MS].concat();
    let alpha = el(
        0x75a1,
        &[&el(
            0xa6,
            &[&uint(0xee, 1), &el(0xa5, &[&[0x82, 0x49, 0x83, 0x42]])],
        )],
    );
    let first = [
        uint(0xe7, 0),
        el(0xa3, &[&ebml::block(2, 0, 0x82, &laced)]),
        el(
            0xa0,
            &[&el(0xa1, &[&ebml::block(1, 0, 0, &VP9_KEY)]), &alpha],
        ),
        el(0xa3, &[&ebml::block(1, 33, 0, &VP9_INTER)]),
        el(0xa3, &[&ebml::block(2, 61, 0x80, &OPUS_20MS)]),
    ]
    .concat();
    let second = [vec![uint(0xe7, 67)], spec.second_cluster.clone()]
        .concat()
        .concat();
    let cluster = |body: &[u8]| {
        if spec.unknown_sizes {
            [ebml::unknown(0x1f43_b675), body.to_vec()].concat()
        } else {
            el(0x1f43_b675, &[body])
        }
    };
    let (first, second) = (cluster(&first), cluster(&second));
    let seek_head_size = el(
        0x114d_9b74,
        &[&el(
            0x4dbb,
            &[&el(0x53ab, &[&[0x1c, 0x53, 0xbb, 0x6b]]), &uint(0x53ac, 0)],
        )],
    )
    .len();
    let clusters_at = (seek_head_size + info.len() + tracks.len()) as u64;
    let cues_at = clusters_at + (first.len() + second.len()) as u64;
    let seek_head = el(
        0x114d_9b74,
        &[&el(
            0x4dbb,
            &[
                &el(0x53ab, &[&[0x1c, 0x53, 0xbb, 0x6b]]),
                &uint(0x53ac, cues_at),
            ],
        )],
    );
    let point = |time, cluster, relative| {
        el(
            0xbb,
            &[
                &uint(0xb3, time),
                &el(
                    0xb7,
                    &[
                        &uint(0xf7, 1),
                        &uint(0xf1, cluster),
                        &if spec.omit_relative {
                            vec![]
                        } else {
                            uint(0xf0, relative)
                        },
                    ],
                ),
            ],
        )
    };
    let cues = el(
        0x1c53_bb6b,
        &[
            &point(0, clusters_at, 0),
            &point(67, clusters_at + first.len() as u64, 11),
        ],
    );
    let body = [seek_head, info, tracks, first, second, cues].concat();
    let segment = if spec.unknown_sizes {
        [ebml::unknown(0x1853_8067), body].concat()
    } else {
        el(0x1853_8067, &[&body])
    };
    [header, segment].concat()
}

fn pts(packets: &[super::Packet]) -> Vec<i64> {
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
        let sound = movie.audio.unwrap();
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
    let track = mp4::open(&iso::file(&[video, audio]))
        .unwrap()
        .audio
        .unwrap();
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
    let a = movie.audio.unwrap();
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
        assert!(movie.audio.is_none());
        assert_eq!(movie.unsupported_audio, Some(error));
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
fn webm_reads_display_size_and_colour() {
    use ebml::{el, uint};
    let open = |video_extra: Vec<u8>| {
        let file = webm_file(&WebmSpec {
            video_extra,
            ..WebmSpec::default()
        });
        webm::open(&file).unwrap().video
    };
    let plain = open(Vec::new());
    assert_eq!(
        (plain.display_width, plain.display_height, plain.color),
        (16, 16, ColorTags::default())
    );

    let colour = el(
        0x55b0,
        &[
            &uint(0x55b1, 1),
            &uint(0x55b9, 1),
            &uint(0x55ba, 1),
            &uint(0x55bb, 1),
        ],
    );
    let wide = open([uint(0x54b0, 32), uint(0x54ba, 18), colour].concat());
    assert_eq!((wide.width, wide.height), (16, 16));
    assert_eq!((wide.display_width, wide.display_height), (28, 16));
    assert_eq!(
        wide.color,
        ColorTags {
            primaries: Some(1),
            transfer: Some(1),
            matrix: Some(1),
            full_range: Some(false),
        }
    );

    // DisplayUnit 3 is an aspect ratio; range 3 defers to the matrix and transfer.
    let colour = el(0x55b0, &[&uint(0x55b1, 6), &uint(0x55b9, 3)]);
    let tall = open([uint(0x54b2, 3), uint(0x54b0, 1), uint(0x54ba, 2), colour].concat());
    assert_eq!((tall.display_width, tall.display_height), (16, 32));
    assert_eq!(
        tall.color,
        ColorTags {
            matrix: Some(6),
            ..ColorTags::default()
        }
    );

    // An unknown DisplayUnit keeps square pixels.
    let unknown = open([uint(0x54b2, 4), uint(0x54b0, 32)].concat());
    assert_eq!((unknown.display_width, unknown.display_height), (16, 16));
}

#[test]
fn mp4_top_level_headers_for_range_reads() {
    let large = [&[0, 0, 0, 1][..], b"mdat", &be(1 << 33, 8)].concat();
    let header = mp4::top_level(&large, 100, 1 << 34).unwrap();
    assert_eq!(
        (header.kind, header.start, header.end),
        (*b"mdat", 116, 100 + (1 << 33))
    );
    assert_eq!(mp4::top_level(&large, 100, 1 << 32), Err(Error::Truncated));
    let rest = mp4::top_level(&[0, 0, 0, 0, b'm', b'o', b'o', b'v'], 8, 40).unwrap();
    assert_eq!(rest.end, 40);
}

#[test]
fn webm_reads_laced_padded_and_alpha_blocks() {
    let file = webm_file(&WebmSpec::default());
    let movie = webm::open(&file).unwrap();
    let v = &movie.video;
    assert_eq!(
        (
            v.codec_string.as_str(),
            v.timescale,
            v.alpha,
            v.frame_duration
        ),
        ("vp09.00.10.08", 1000, true, Some(33))
    );
    assert_eq!(pts(&v.packets), [0, 33, 67]);
    assert_eq!(
        v.packets
            .iter()
            .map(|p| (p.duration, p.key))
            .collect::<Vec<_>>(),
        [(33, true), (34, false), (33, true)]
    );
    assert_eq!(v.duration, 100);
    let alpha = v.packets[0].alpha.clone().unwrap();
    assert_eq!(
        &file[alpha.start as usize..alpha.end as usize],
        [0x82, 0x49, 0x83, 0x42]
    );
    assert!(v.packets[1].alpha.is_none());
    let key = &v.packets[2].bytes;
    assert_eq!(&file[key.start as usize..key.end as usize], VP9_KEY);

    let a = movie.audio.unwrap();
    // Laced frames and the late block follow sample counts; codec delay shifts the start.
    assert_eq!(pts(&a.packets), [-312, 648, 1608, 2568, 3528]);
    assert_eq!(a.duration, 3528 + 960 - 480);
    assert_eq!(a.preroll, 3840);
    for p in &a.packets {
        assert_eq!(
            &file[p.bytes.start as usize..p.bytes.end as usize],
            OPUS_20MS
        );
    }
    assert_eq!(
        a.seek(4000),
        Some(Seek {
            first: 0,
            target: 4
        })
    );
}

#[test]
fn webm_streams_unknown_sizes_one_need_at_a_time() {
    for unknown_sizes in [false, true] {
        let file = webm_file(&WebmSpec {
            unknown_sizes,
            ..WebmSpec::default()
        });
        let full = webm::open(&file).unwrap();
        let mut reader = webm::Reader::new(&file, file.len() as u64).unwrap();
        let mut want = 1;
        let mut calls = 0;
        loop {
            let at = reader.position() as usize;
            calls += 1;
            match reader.feed(&file[at..(at + want).min(file.len())]).unwrap() {
                webm::Progress::Done => break,
                webm::Progress::Need(n) => want = n as usize,
            }
        }
        assert!(calls > 10);
        let streamed = reader.finish().unwrap();
        assert_eq!(streamed.video.packets, full.video.packets);
        assert_eq!(streamed.audio.unwrap().packets, full.audio.unwrap().packets);
    }
}

#[test]
fn webm_sparse_seeks_without_relative_positions_or_default_durations() {
    let file = webm_file(&WebmSpec {
        omit_relative: true,
        segment_ms: Some(180.0),
        ..WebmSpec::default()
    });
    let mut cued = webm::Cued::new(&file, file.len() as u64).unwrap();
    let at = cued.cues_offset() as usize;
    cued.load_cues(&file[at..]).unwrap();
    for (time, pts, duration) in [(40, 33, 34), (110, 67, 113)] {
        let range = cued.range(time).unwrap();
        let bytes = &file[range.start as usize..range.end as usize];
        let packets = cued.window(time, range.start, bytes).unwrap();
        let frame = packets.last().unwrap();
        assert_eq!((frame.pts, frame.duration), (pts, duration));
    }
}

#[test]
fn webm_cues_window_matches_the_full_index() {
    let file = webm_file(&WebmSpec::default());
    let full = webm::open(&file).unwrap();
    let mut cued = webm::Cued::new(&file, file.len() as u64).unwrap();
    let at = cued.cues_offset() as usize;
    let size = cued.cues_size(&file[at..]).unwrap() as usize;
    cued.load_cues(&file[at..at + size]).unwrap();
    for time in [0, 20, 33, 66, 67, 90] {
        let range = cued.range(time).unwrap();
        let window = cued
            .window(
                time,
                range.start,
                &file[range.start as usize..range.end as usize],
            )
            .unwrap();
        let seek = full.video.seek(time).unwrap();
        let fields = |p: &super::Packet| (p.pts, p.key, p.bytes.clone(), p.alpha.clone());
        let expected = &full.video.packets[seek.first..=seek.target];
        assert_eq!(
            window.iter().map(fields).collect::<Vec<_>>(),
            expected.iter().map(fields).collect::<Vec<_>>(),
            "{time}"
        );
    }
    // Without the next keyframe's cluster, a target at the end of a window is unconfirmed.
    let range = cued.range(40).unwrap();
    let short = &file[range.start as usize..range.end as usize - 20];
    assert_eq!(cued.window(40, range.start, short), Err(Error::Truncated));
}

#[test]
fn webm_rejects_unsupported_input_explicitly() {
    let check = |spec: WebmSpec, error: Error| {
        assert_eq!(webm::open(&webm_file(&spec)).unwrap_err(), error)
    };
    check(
        WebmSpec {
            video_codec: b"V_VP8",
            ..WebmSpec::default()
        },
        Error::Unsupported("WebM video other than VP9"),
    );
    check(
        WebmSpec {
            track_extra: ebml::el(0x6d80, &[]),
            ..WebmSpec::default()
        },
        Error::Unsupported("compressed or encrypted WebM tracks"),
    );
    let block = |track, relative, flags, payload: &[u8]| {
        ebml::el(0xa3, &[&ebml::block(track, relative, flags, payload)])
    };
    for (second_cluster, error) in [
        (
            vec![block(1, 0, 0x82, &[0, 0x82, 0x49, 0x83, 0x42])],
            Error::Unsupported("laced WebM video"),
        ),
        (
            vec![block(1, 0, 0x80, &[0x92, 0x49, 0x83, 0x42, 0])],
            Error::Unsupported("VP9 profiles other than 0"),
        ),
        (
            vec![block(1, -40, 0, &VP9_INTER)],
            Error::Unsupported("VP9 timestamps that go backwards"),
        ),
        (
            vec![
                ebml::el(
                    0xa0,
                    &[
                        &ebml::el(0xa1, &[&ebml::block(2, 0, 0, &OPUS_20MS)]),
                        &ebml::uint(0x75a2, 1),
                    ],
                ),
                block(2, 20, 0x80, &OPUS_20MS),
            ],
            Error::Unsupported("DiscardPadding before the last audio block"),
        ),
        (
            vec![block(1, 0, 0, &[0x40])],
            Error::Invalid("VP9 frame marker"),
        ),
    ] {
        check(
            WebmSpec {
                second_cluster,
                ..WebmSpec::default()
            },
            error,
        );
    }
    // A keyframe flag on an inter frame does not make a sync packet.
    let file = webm_file(&WebmSpec {
        second_cluster: vec![block(1, 0, 0x80, &VP9_INTER)],
        ..WebmSpec::default()
    });
    assert!(!webm::open(&file).unwrap().video.packets[2].key);
}

/// Every prefix and single-byte corruption must fail or succeed without panicking, and bounded
/// containers must notice truncation.
#[test]
fn truncated_and_corrupted_input_never_panics() {
    let video = iso::Spec::video(vec![(4, 512, 512, true), (4, 512, 0, false)]);
    let mut audio = iso::Spec::video(vec![(3, 1024, 0, true); 2]);
    audio.audio = true;
    audio.entry = iso::aac_entry(&[0x11, 0x90]);
    audio.edits = vec![(40, 1024)];
    let mp4 = iso::file(&[video, audio]);
    let bounded = webm_file(&WebmSpec::default());
    let open = webm_file(&WebmSpec {
        unknown_sizes: true,
        ..WebmSpec::default()
    });
    for (file, is_mp4) in [(&mp4, true), (&bounded, false), (&open, false)] {
        let read = |data: &[u8]| {
            if is_mp4 {
                mp4::open(data)
            } else {
                webm::open(data)
            }
        };
        read(file).unwrap();
        for len in 0..file.len() {
            let result = read(&file[..len]);
            if !std::ptr::eq(file, &open) {
                assert!(result.is_err(), "prefix {len}");
            }
        }
        let mut copy = file.clone();
        for i in 0..copy.len() {
            for value in [0x00, 0x01, 0x7f, 0x80, 0xff] {
                let original = std::mem::replace(&mut copy[i], value);
                let _ = read(&copy);
                copy[i] = original;
            }
        }
    }
}

#[test]
fn batches_flatten_packets_for_a_wasm_boundary() {
    let movie = webm::open(&webm_file(&WebmSpec::default())).unwrap();
    let mut out = Vec::new();
    movie.video.write_batch(1..10, &mut out);
    assert_eq!(out.len(), 2 * BATCH_STRIDE);
    let p = &movie.video.packets[1];
    assert_eq!(
        out[..7],
        [
            p.bytes.start as f64,
            p.bytes.end as f64,
            33_000.0,
            34_000.0,
            0.0,
            0.0,
            0.0
        ]
    );
    let a = movie.audio.unwrap();
    assert_eq!(a.micros(-312), -6500);
    assert_eq!(a.micros(1), 21);
}
