use crate::demux::{BATCH_STRIDE, ColorTags, Error, Indexer, Indexing, Movie, Packet, Seek, webm};

fn be(value: u64, bytes: usize) -> Vec<u8> {
    value.to_be_bytes()[8 - bytes..].to_vec()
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
    /// Sets the Segment Duration and leaves out DefaultDuration.
    segment_ms: Option<f64>,
    unknown_sizes: bool,
    video_codec: &'static [u8],
    track_extra: Vec<u8>,
    audio_codec: &'static [u8],
    audio_private: Vec<u8>,
    audio_extra: Vec<u8>,
    /// Children of the Video element after its size and alpha mode.
    video_extra: Vec<u8>,
    second_cluster: Vec<Vec<u8>>,
}

impl Default for WebmSpec {
    fn default() -> Self {
        Self {
            segment_ms: None,
            unknown_sizes: false,
            video_codec: b"V_VP9",
            track_extra: Vec::new(),
            audio_codec: b"A_OPUS",
            audio_private: opus_head(),
            audio_extra: Vec::new(),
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
            &el(0x86, &[spec.audio_codec]),
            &el(0x63a2, &[&spec.audio_private]),
            &uint(0x56aa, 6_500_000),
            &uint(0x56bb, 80_000_000),
            &spec.audio_extra,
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
                    &[&uint(0xf7, 1), &uint(0xf1, cluster), &uint(0xf0, relative)],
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

fn pts(packets: &[Packet]) -> Vec<i64> {
    packets.iter().map(|p| p.pts).collect()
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
fn webm_final_picture_lasts_until_the_segment_duration() {
    let file = webm_file(&WebmSpec {
        segment_ms: Some(180.0),
        ..WebmSpec::default()
    });
    let v = webm::open(&file).unwrap().video;
    assert_eq!(v.frame_duration, None);
    assert_eq!(
        v.packets.iter().map(|p| p.duration).collect::<Vec<_>>(),
        [33, 34, 113]
    );
    assert_eq!(v.duration, 180);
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

#[test]
fn webm_leaves_out_unsupported_sound_and_keeps_the_picture() {
    let surround = {
        let mut head = opus_head();
        head[9] = 6;
        head[18] = 1;
        head.extend([4, 2, 0, 4, 1, 2, 3, 5]);
        head
    };
    for (spec, reason) in [
        (
            WebmSpec {
                audio_codec: b"A_VORBIS",
                ..WebmSpec::default()
            },
            "WebM audio other than Opus",
        ),
        (
            WebmSpec {
                audio_extra: ebml::el(0x6d80, &[]),
                ..WebmSpec::default()
            },
            "compressed or encrypted WebM tracks",
        ),
        (
            WebmSpec {
                audio_private: surround,
                ..WebmSpec::default()
            },
            "Opus other than mono or stereo",
        ),
    ] {
        let movie = webm::open(&webm_file(&spec)).unwrap();
        assert!(movie.audio.is_none(), "{reason}");
        assert_eq!(movie.unsupported_audio, Some(reason));
        assert_eq!(pts(&movie.video.packets), [0, 33, 67]);
    }
    let supported = webm::open(&webm_file(&WebmSpec::default())).unwrap();
    assert_eq!(supported.unsupported_audio, None);
    for (index, value) in [(9, 0), (18, 1)] {
        let mut spec = WebmSpec::default();
        spec.audio_private[index] = value;
        assert!(matches!(
            webm::open(&webm_file(&spec)),
            Err(Error::Invalid(_))
        ));
    }
    let mut matrix = WebmSpec::default();
    matrix.audio_private[9] = 4;
    matrix.audio_private[18] = 3;
    matrix.audio_private.extend([2, 2]);
    matrix.audio_private.extend([0, 0x40].repeat(16));
    assert!(
        webm::open(&webm_file(&matrix))
            .unwrap()
            .unsupported_audio
            .is_some()
    );
    matrix.audio_private[9] = 2;
    assert!(matches!(
        webm::open(&webm_file(&matrix)),
        Err(Error::Invalid(_))
    ));
    matrix.audio_private[9] = 4;
    matrix.audio_private.pop();
    assert!(matches!(
        webm::open(&webm_file(&matrix)),
        Err(Error::Invalid(_))
    ));
    let unknown_size = WebmSpec {
        audio_codec: b"A_VORBIS",
        audio_extra: vec![0xec, 0xff],
        ..WebmSpec::default()
    };
    assert!(matches!(
        webm::open(&webm_file(&unknown_size)),
        Err(Error::Unsupported(
            "unknown-size element inside a block or header"
        ))
    ));
    let corrupt = WebmSpec {
        audio_private: b"OpusTail".to_vec(),
        ..WebmSpec::default()
    };
    assert_eq!(
        webm::open(&webm_file(&corrupt)).unwrap_err(),
        Error::Invalid("OpusHead")
    );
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

/// Every prefix and single-byte corruption must fail or succeed without panicking, and a bounded
/// container must notice truncation.
#[test]
fn truncated_and_corrupted_webm_never_panics() {
    for unknown_sizes in [false, true] {
        let file = webm_file(&WebmSpec {
            unknown_sizes,
            ..WebmSpec::default()
        });
        webm::open(&file).unwrap();
        for len in 0..file.len() {
            let result = webm::open(&file[..len]);
            if !unknown_sizes {
                assert!(result.is_err(), "prefix {len}");
            }
        }
        let mut copy = file.clone();
        for i in 0..copy.len() {
            for value in [0x00, 0x01, 0x7f, 0x80, 0xff] {
                let original = std::mem::replace(&mut copy[i], value);
                let _ = webm::open(&copy);
                copy[i] = original;
            }
        }
    }
}

#[test]
fn indexer_streams_webm_elements_past_the_first_read() {
    let inter = |relative| ebml::el(0xa3, &[&ebml::block(1, relative, 0, &VP9_INTER)]);
    let file = webm_file(&WebmSpec {
        second_cluster: (0..300).map(|i| inter(i * 33)).collect(),
        ..WebmSpec::default()
    });
    let mut indexer = Indexer::new(file.len() as u64);
    assert!((indexer.needed() as usize) < file.len());
    let mut reads = 0;
    let movie = loop {
        let at = indexer.position() as usize;
        let end = at + indexer.needed() as usize;
        reads += 1;
        match indexer.feed(&file[at..end]).unwrap() {
            Indexing::More(next) => indexer = next,
            Indexing::Done(movie) => break *movie,
        }
    };
    assert!(reads > 2);
    let whole: Movie = webm::open(&file).unwrap();
    assert_eq!(movie.video.packets, whole.video.packets);
    assert_eq!(movie.audio.unwrap().packets, whole.audio.unwrap().packets);
}
