use std::{
    collections::HashMap,
    f64::consts::{FRAC_PI_2, PI},
    sync::{
        Arc, RwLock,
        atomic::{AtomicUsize, Ordering},
    },
};

use serde_json::{Value, json};

use super::*;
use crate::{composition::Composition, error::MediaError, media::MediaIdentity};

#[derive(Debug, Default)]
struct TestProvider {
    sources: RwLock<HashMap<String, (MediaIdentity, Arc<AudioBuffer>)>>,
    /// How many ranges were read from any source.
    reads: Arc<AtomicUsize>,
}

impl TestProvider {
    fn with(sources: &[(&str, AudioBuffer)]) -> Self {
        let provider = Self::default();
        for (source, buffer) in sources {
            provider.set(source, source, buffer.clone());
        }
        provider
    }

    /// Serves `buffer` as `source`, under the identity keyed `id`.
    fn set(&self, source: &str, id: &str, buffer: AudioBuffer) {
        let served = (MediaIdentity::of_key(id), Arc::new(buffer));
        self.sources
            .write()
            .unwrap()
            .insert(source.to_string(), served);
    }
}

impl crate::media::MediaStore for TestProvider {
    fn audio(
        &self,
        source: &str,
    ) -> Result<crate::media::ResolvedMedia<dyn AudioResolver>, MediaError> {
        let (identity, buffer) = self
            .sources
            .read()
            .unwrap()
            .get(source)
            .cloned()
            .ok_or_else(|| MediaError::source_not_found(source, "not registered"))?;
        let reads = Arc::clone(&self.reads);
        Ok((identity, Box::new(TestResolver { buffer, reads })))
    }
}

struct TestResolver {
    buffer: Arc<AudioBuffer>,
    reads: Arc<AtomicUsize>,
}

impl AudioResolver for TestResolver {
    fn resolve_range(
        &self,
        start_sample: u64,
        frames: usize,
    ) -> Result<Arc<AudioBuffer>, MediaError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        let start = usize::try_from(start_sample).unwrap_or(usize::MAX);
        let end = start.saturating_add(frames).min(self.buffer.frames());
        let channels = self
            .buffer
            .channels()
            .iter()
            .map(|channel| {
                let mut out = vec![0.0; frames];
                if start < channel.len() {
                    out[..end - start].copy_from_slice(&channel[start..end]);
                }
                out
            })
            .collect();
        Ok(Arc::new(AudioBuffer::from_channels(channels)))
    }
}

const RATE: usize = AUDIO_SAMPLE_RATE as usize;

/// A mono source holding `value` for `seconds`.
fn constant(value: f32, seconds: f64) -> AudioBuffer {
    AudioBuffer::from_channels(vec![vec![value; (seconds * RATE as f64) as usize]])
}

/// A mono source whose sample `n` is `n / RATE`, so the output says which source sample played.
fn ramp(seconds: f64) -> AudioBuffer {
    let frames = (seconds * RATE as f64) as usize;
    AudioBuffer::from_channels(vec![(0..frames).map(|n| n as f32 / RATE as f32).collect()])
}

fn with(mut value: Value, extra: Value) -> Value {
    value
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    value
}

/// A clip on track `main` playing media `source`.
fn audio_clip(
    id: &str,
    source: &str,
    start_seconds: f64,
    duration_seconds: f64,
    extra: Value,
) -> Value {
    with(
        json!({
            "id": id, "source": source, "track_id": "main",
            "start_seconds": start_seconds, "duration_seconds": duration_seconds
        }),
        extra,
    )
}

/// A clip on track `main` placing the audio of `composition`.
fn placed(id: &str, composition: &str, extra: Value) -> Value {
    with(
        json!({ "id": id, "composition": composition, "track_id": "main" }),
        extra,
    )
}

fn audio(clips: Vec<Value>) -> Value {
    json!({ "tracks": [{ "id": "main" }], "clips": clips })
}

/// Nodes and connections that show `layers` merged in order, or a background when there are none.
fn graph(layers: Vec<Value>) -> (Value, Value) {
    let mut nodes = vec![json!({ "id": 1, "type": "background" })];
    let mut connections = Vec::new();
    let mut shown = 1;
    for (index, layer) in layers.into_iter().enumerate() {
        let id = 10 + 2 * index as u64;
        let mut layer = layer;
        layer["id"] = json!(id);
        nodes.push(layer);
        nodes.push(json!({ "id": id + 1, "type": "merge" }));
        connections.push(json!({ "from_node": shown, "to_node": id + 1, "to_port": "base" }));
        connections.push(json!({ "from_node": id, "to_node": id + 1, "to_port": "overlay" }));
        shown = id + 1;
    }
    nodes.push(json!({ "id": 2, "type": "media_output" }));
    connections.push(json!({ "from_node": shown, "to_node": 2, "to_port": "source" }));
    (Value::from(nodes), Value::from(connections))
}

fn clip_node(params: Value) -> Value {
    json!({ "type": "clip", "params": params })
}

fn template(fps: f64, frames: u32, audio: Option<Value>, layers: Vec<Value>) -> Value {
    let (nodes, connections) = graph(layers);
    let mut template = json!({
        "timeline": { "fps": fps, "duration_frames": frames },
        "nodes": nodes,
        "connections": connections
    });
    if let Some(audio) = audio {
        template["audio"] = audio;
    }
    template
}

fn document(
    fps: f64,
    frames: u32,
    audio: Option<Value>,
    compositions: Value,
    layers: Vec<Value>,
) -> Value {
    let (nodes, connections) = graph(layers);
    let mut document = json!({
        "timeline": { "fps": fps, "duration_frames": frames },
        "render_settings": { "width": 4, "height": 4 },
        "compositions": compositions,
        "nodes": nodes,
        "connections": connections
    });
    if let Some(audio) = audio {
        document["audio"] = audio;
    }
    declare_sources(&mut document);
    document
}

/// Declares the literal source of every audio clip in `document` and its templates as audio.
fn declare_sources(document: &mut Value) {
    let scenes = std::iter::once(&*document).chain(
        document["compositions"]
            .as_object()
            .into_iter()
            .flat_map(|templates| templates.values()),
    );
    let sources: Vec<String> = scenes
        .flat_map(|scene| {
            scene["audio"]["clips"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|clip| clip["source"].as_str().map(str::to_string))
        .filter(|source| !source.starts_with('='))
        .collect();
    for source in sources {
        document["assets"][source] = json!("audio");
    }
}

fn composition(document: &Value) -> Composition {
    let mut document = document.clone();
    declare_sources(&mut document);
    crate::json::parse_value(&document).unwrap_or_else(|error| panic!("{error}"))
}

/// The code and path of the first diagnostic loading `document` fails with.
fn rejected(document: &Value) -> (String, String, String) {
    let error = crate::json::parse_value(document).unwrap_err();
    let diagnostic = &error.diagnostics()[0];
    (
        diagnostic.code.to_string(),
        diagnostic.path.clone(),
        diagnostic.message.clone(),
    )
}

/// Both channels of root samples `[start, start + frames)`, mixed `chunk` samples at a time.
fn mix_stereo(
    composition: &Composition,
    provider: &TestProvider,
    start: u64,
    frames: usize,
    chunk: usize,
) -> [Vec<f32>; 2] {
    let mut mixer = AudioMixer::new(composition, provider);
    let mut out = [Vec::with_capacity(frames), Vec::with_capacity(frames)];
    let mut at = 0;
    while at < frames {
        let count = chunk.min(frames - at);
        let mixed = mixer.mix_range(start + at as u64, count).unwrap();
        for (channel, samples) in out.iter_mut().zip(mixed.channels()) {
            channel.extend_from_slice(samples);
        }
        at += count;
    }
    out
}

/// The left channel of root samples `[start, start + frames)`, mixed `chunk` samples at a time.
fn mix(
    composition: &Composition,
    provider: &TestProvider,
    start: u64,
    frames: usize,
    chunk: usize,
) -> Vec<f32> {
    let [left, _] = mix_stereo(composition, provider, start, frames, chunk);
    left
}

fn seconds(sample: usize) -> f64 {
    sample as f64 / RATE as f64
}

/// The first and last samples louder than `threshold`.
fn audible_span(samples: &[f32], threshold: f32) -> Option<(usize, usize)> {
    let first = samples.iter().position(|sample| sample.abs() > threshold)?;
    let last = samples
        .iter()
        .rposition(|sample| sample.abs() > threshold)?;
    Some((first, last))
}

#[test]
fn a_source_with_a_new_identity_is_read_again_and_an_unchanged_one_is_not() {
    let provider = TestProvider::with(&[("tone", constant(0.5, 1.0))]);
    let document = document(
        30.0,
        30,
        Some(audio(vec![audio_clip("a", "tone", 0.0, 1.0, json!({}))])),
        json!({}),
        vec![],
    );
    let composition = composition(&document);
    let mut mixer = AudioMixer::new(&composition, &provider);
    let first = mixer.mix_range(1_000, 4).unwrap();
    let reads = provider.reads.load(Ordering::Relaxed);
    assert_eq!(
        mixer.mix_range(1_000, 4).unwrap().channels(),
        first.channels()
    );
    assert_eq!(
        provider.reads.load(Ordering::Relaxed),
        reads,
        "blocks are kept"
    );

    provider.set("tone", "louder", constant(0.25, 1.0));
    let replaced = mixer.mix_range(1_000, 4).unwrap();
    assert_eq!(replaced.channels()[0], vec![0.25; 4]);
    assert!(provider.reads.load(Ordering::Relaxed) > reads);
}

#[test]
fn mixes_stereo_with_mute_solo_and_gain() {
    let provider = TestProvider::with(&[(
        "tone",
        AudioBuffer::from_channels(vec![vec![1.0; RATE], vec![0.5; RATE]]),
    )]);
    let document = document(
        30.0,
        30,
        Some(json!({
            "tracks": [
                { "id": "solo", "solo": true, "gain": 0.5 },
                { "id": "muted", "muted": true }
            ],
            "clips": [
                audio_clip("a", "tone", 0.0, 1.0, json!({ "track_id": "solo", "gain": 0.5 })),
                audio_clip("b", "tone", 0.0, 1.0, json!({ "track_id": "muted" }))
            ]
        })),
        json!({}),
        vec![],
    );
    let composition = composition(&document);
    let mixed = AudioMixer::new(&composition, &provider)
        .mix_range(500, 4)
        .unwrap();
    assert_eq!(mixed.channels()[0], vec![0.25; 4]);
    assert_eq!(mixed.channels()[1], vec![0.125; 4]);
}

#[test]
fn an_animated_gain_follows_its_expression_without_steps() {
    let provider = TestProvider::with(&[("tone", constant(0.5, 3.0))]);
    let document = document(
        30.0,
        90,
        Some(audio(vec![audio_clip(
            "ramp",
            "tone",
            0.0,
            3.0,
            json!({ "gain": "=time / 2" }),
        )])),
        json!({}),
        vec![],
    );
    let composition = composition(&document);
    let whole = mix(&composition, &provider, 0, 2 * RATE, 2 * RATE);
    for sample in [1_000, 12_345, RATE, 90_000] {
        let expected = 0.5 * seconds(sample) / 2.0;
        assert!(
            (f64::from(whole[sample]) - expected).abs() < 1e-6,
            "at {sample}: {} vs {expected}",
            whole[sample]
        );
    }
    // Past the edge ramp, each sample rises by the same step: no jump at control points.
    let step = 0.5 / 2.0 / RATE as f64;
    for pair in whole[1_000..].windows(2) {
        assert!((f64::from(pair[1] - pair[0]) - step).abs() < 1e-6);
    }
    // Chunks of any size mix the same samples.
    assert_eq!(mix(&composition, &provider, 0, 2 * RATE, 777), whole);
}

#[test]
fn a_gain_can_duck_one_track_under_another() {
    let provider =
        TestProvider::with(&[("music", constant(0.4, 4.0)), ("voice", constant(0.2, 4.0))]);
    let document = document(
        30.0,
        120,
        Some(json!({
            "tracks": [
                { "id": "music", "gain": "=if(time >= 1 && time < 3, 0.25, 1)" },
                { "id": "voice" }
            ],
            "clips": [
                audio_clip("bed", "music", 0.0, 4.0, json!({ "track_id": "music" })),
                audio_clip("vo", "voice", 1.0, 2.0, json!({ "track_id": "voice" }))
            ]
        })),
        json!({}),
        vec![],
    );
    let composition = composition(&document);
    let mixed = mix(&composition, &provider, 0, 4 * RATE, RATE);
    assert!((mixed[RATE / 2] - 0.4).abs() < 1e-6);
    assert!((mixed[2 * RATE] - (0.1 + 0.2)).abs() < 1e-6);
    assert!((mixed[7 * RATE / 2] - 0.4).abs() < 1e-6);
    // The switch moves over one control interval instead of stepping.
    let switch = &mixed[RATE - CONTROL_FRAMES as usize..RATE + 1];
    let biggest = switch
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max);
    assert!(biggest < 0.01, "{biggest}");
}

#[test]
fn time_on_an_ntsc_timeline_is_the_time_of_the_sample() {
    let provider = TestProvider::with(&[("tone", constant(0.5, 1.0))]);
    let document = document(
        29.97,
        30_060,
        Some(json!({
            "tracks": [{ "id": "main", "gain": "=if(time >= 1001, 1, 0)" }],
            "clips": [audio_clip("c", "tone", 1001.0, 1.0, json!({}))]
        })),
        json!({}),
        vec![],
    );
    // At whole-rate timing the gain is 1 from the clip's first sample, under its edge ramp.
    let mut whole_rate = document.clone();
    whole_rate["timeline"]["fps"] = json!(30);
    let mixed = |document: &Value| {
        mix(
            &composition(document),
            &provider,
            1001 * RATE as u64,
            1024,
            1024,
        )
    };
    assert_eq!(mixed(&document), mixed(&whole_rate));
}

#[test]
fn fades_are_equal_power_and_exact_at_the_ends() {
    let provider = TestProvider::with(&[("tone", constant(1.0, 4.0))]);
    let document = document(
        30.0,
        120,
        Some(audio(vec![audio_clip(
            "faded",
            "tone",
            0.5,
            3.0,
            json!({ "fade_in_seconds": 1, "fade_out_seconds": 1 }),
        )])),
        json!({}),
        vec![],
    );
    let composition = composition(&document);
    let mixed = mix(&composition, &provider, 0, 4 * RATE, 4 * RATE);
    let start = RATE / 2;
    let end = start + 3 * RATE;
    let edge = |offset: usize| (offset as f64 / 384.0).min(1.0);
    let expected_in =
        |offset: usize| (offset as f64 / RATE as f64 * FRAC_PI_2).sin() * edge(offset);
    assert_eq!(mixed[start - 1], 0.0);
    assert_eq!(mixed[start], 0.0);
    for offset in [1, 383, 384, 1_000, RATE / 2, RATE - 1, RATE] {
        assert!(
            (f64::from(mixed[start + offset]) - expected_in(offset)).abs() < 1e-6,
            "fade in at {offset}"
        );
    }
    assert!((mixed[start + RATE / 2] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    assert!((mixed[start + 3 * RATE / 2] - 1.0).abs() < 1e-6);
    for remaining in [1, 383, 1_000, RATE / 2, RATE] {
        assert!(
            (f64::from(mixed[end - remaining]) - expected_in(remaining)).abs() < 1e-6,
            "fade out {remaining} before the end"
        );
    }
    assert_eq!(mixed[end], 0.0);
}

#[test]
fn fades_longer_than_a_short_clip_multiply_without_a_click() {
    let provider = TestProvider::with(&[("tone", constant(1.0, 1.0))]);
    let document = document(
        30.0,
        30,
        Some(audio(vec![audio_clip(
            "blip",
            "tone",
            0.0,
            0.01,
            json!({ "fade_in_seconds": 1, "fade_out_seconds": 1 }),
        )])),
        json!({}),
        vec![],
    );
    let composition = composition(&document);
    let mixed = mix(&composition, &provider, 0, 600, 600);
    let length = 480;
    assert!(mixed.iter().all(|sample| (0.0..=1.0).contains(sample)));
    assert!(mixed[length..].iter().all(|sample| *sample == 0.0));
    // Symmetric, rising to the middle and falling after it, so no sample jumps.
    for offset in 1..length / 2 {
        assert!(mixed[offset] >= mixed[offset - 1]);
        assert!((mixed[offset] - mixed[length - offset]).abs() < 1e-6);
    }
    assert!(mixed[length / 2] > 0.0);
}

#[test]
fn fade_curves_shape_fades_and_equal_power_is_the_default() {
    let provider = TestProvider::with(&[("tone", constant(1.0, 2.0))]);
    let faded = |curve: Value| {
        let mut extra = json!({ "fade_in_seconds": 1 });
        if !curve.is_null() {
            extra["fade_in_curve"] = curve;
        }
        let document = document(
            30.0,
            60,
            Some(audio(vec![audio_clip("clip", "tone", 0.0, 2.0, extra)])),
            json!({}),
            vec![],
        );
        mix(&composition(&document), &provider, 0, 2 * RATE, 2 * RATE)
    };
    let default = faded(Value::Null);
    assert_eq!(default, faded(json!("equal_power")));
    for (curve, gain) in [
        (json!("equal_power"), std::f64::consts::FRAC_1_SQRT_2),
        (json!("linear"), 0.5),
        (json!("s_curve"), 0.5),
    ] {
        let mixed = faded(curve.clone());
        assert!(
            (f64::from(mixed[RATE / 2]) - gain).abs() < 1e-6,
            "{curve} halfway"
        );
        assert!((mixed[RATE] - 1.0).abs() < 1e-6, "{curve} at its end");
    }
    // An s-curve starts flatter than a line and passes it after the middle.
    let (linear, s_curve) = (faded(json!("linear")), faded(json!("s_curve")));
    assert!(s_curve[RATE / 4] < linear[RATE / 4]);
    assert!(s_curve[3 * RATE / 4] > linear[3 * RATE / 4]);
}

/// Clip `a` fades out over the 0.4 s clip `b` fades in over, both on `curve`, `a` playing the
/// left channel of a source and `b` the right, so each channel of the mix is one clip's gain.
fn crossfade(curve: &str) -> Vec<[f32; 2]> {
    let both = AudioBuffer::from_channels(vec![vec![1.0; 2 * RATE], vec![0.0; 2 * RATE]]);
    let swapped = AudioBuffer::from_channels(vec![vec![0.0; 2 * RATE], vec![1.0; 2 * RATE]]);
    let provider = TestProvider::with(&[("left", both), ("right", swapped)]);
    let document = document(
        30.0,
        60,
        Some(audio(vec![
            audio_clip(
                "a",
                "left",
                0.0,
                1.0,
                json!({ "fade_out_seconds": 0.4, "fade_out_curve": curve }),
            ),
            audio_clip(
                "b",
                "right",
                0.6,
                1.0,
                json!({ "fade_in_seconds": 0.4, "fade_in_curve": curve }),
            ),
        ])),
        json!({}),
        vec![],
    );
    let composition = composition(&document);
    let [left, right] = mix_stereo(&composition, &provider, 0, 2 * RATE, 2 * RATE);
    left.iter().zip(&right).map(|(l, r)| [*l, *r]).collect()
}

#[test]
fn matching_fades_crossfade_at_constant_power_or_level() {
    // The crossfade runs from 0.6 s to 1 s. Past the 384-sample ramps at the edges of the clips,
    // equal-power gains keep their squares summing to 1, and the other curves their sum.
    let (from, to) = (RATE * 6 / 10 + 384, RATE - 384);
    for curve in ["equal_power", "linear", "s_curve"] {
        let mixed = crossfade(curve);
        for at in (from..to).step_by(97) {
            let [a, b] = mixed[at].map(f64::from);
            let sum = if curve == "equal_power" {
                a * a + b * b
            } else {
                a + b
            };
            assert!((sum - 1.0).abs() < 1e-6, "{curve} at {at}: {a} and {b}");
        }
        assert!(mixed[RATE * 6 / 10 - 1] == [1.0, 0.0], "{curve} before");
        assert!(mixed[RATE + 384] == [0.0, 1.0], "{curve} after");
    }
}

#[test]
fn curved_fades_mix_alike_whole_or_in_chunks() {
    let provider = TestProvider::with(&[("ramp", ramp(3.0))]);
    let document = document(
        30.0,
        90,
        Some(audio(vec![audio_clip(
            "clip",
            "ramp",
            0.1,
            2.0,
            json!({
                "fade_in_seconds": 0.7,
                "fade_in_curve": "s_curve",
                "fade_out_seconds": 0.9,
                "fade_out_curve": "linear",
                "speed": 1.25,
                "gain": "=0.5 + 0.25 * fract(time)",
            }),
        )])),
        json!({}),
        vec![],
    );
    let composition = composition(&document);
    let whole = mix(&composition, &provider, 0, 3 * RATE, 3 * RATE);
    assert!(whole.iter().any(|sample| *sample != 0.0));
    for chunk in [1_000, 4_801, 12_000] {
        assert_eq!(
            mix(&composition, &provider, 0, 3 * RATE, chunk),
            whole,
            "chunks of {chunk}"
        );
    }
    let later = mix(&composition, &provider, 50_000, 30_000, 7_000);
    assert_eq!(later, whole[50_000..80_000]);
}

#[test]
fn speed_reverse_and_range_map_clip_time_onto_the_source() {
    let provider = TestProvider::with(&[("ramp", ramp(4.0))]);
    // The source sample each root sample of a 1 s clip reads, from 0.5 s into the source, at a
    // quarter gain so the ramp stays under the mix's clamp.
    let played = |mut extra: Value| {
        extra["range_start_seconds"] = json!(0.5);
        extra["gain"] = json!(0.25);
        let document = document(
            30.0,
            30,
            Some(audio(vec![audio_clip("c", "ramp", 0.0, 1.0, extra)])),
            json!({}),
            vec![],
        );
        let composition = composition(&document);
        let whole = mix(&composition, &provider, 0, RATE, RATE);
        assert_eq!(mix(&composition, &provider, 0, RATE, 777), whole);
        move |offset: usize| f64::from(whole[offset]) * 4.0 * RATE as f64
    };
    let start = 24_000.0;
    let check = |extra: Value, expected: &dyn Fn(f64) -> f64| {
        let read = played(extra.clone());
        for offset in [1_000, 9_599, 12_345, 30_000, 47_000] {
            let expected = start + expected(offset as f64);
            assert!(
                (read(offset) - expected).abs() < 0.05,
                "{extra} at {offset}: read {} instead of {expected}",
                read(offset)
            );
        }
    };
    let looped = |extra: Value| with(json!({ "range_end_seconds": 0.6, "on_end": "loop" }), extra);
    check(json!({ "speed": 2 }), &|offset| 2.0 * offset);
    check(json!({ "speed": 0.75 }), &|offset| 0.75 * offset);
    check(json!({ "reverse": true }), &|offset| 47_999.0 - offset);
    check(json!({ "reverse": true, "speed": 2 }), &|offset| {
        95_999.0 - 2.0 * offset
    });
    check(looped(json!({})), &|offset| offset % 4_800.0);
    check(looped(json!({ "reverse": true })), &|offset| {
        4_799.0 - offset % 4_800.0
    });
    check(looped(json!({ "speed": 1.5 })), &|offset| {
        (1.5 * offset) % 4_800.0
    });
    // Between the last sample of a loop and the next, it reads on into the loop's start.
    let read = played(looped(json!({ "speed": 0.5 })));
    assert!((read(9_599) - (start + 4_799.0 / 2.0)).abs() < 0.05);
    // A range that isn't looped plays once, then is silent.
    let read = played(json!({ "range_end_seconds": 0.6 }));
    assert!((read(1_000) - (start + 1_000.0)).abs() < 0.05);
    assert_eq!(read(9_599), 0.0);

    // Between samples, a range that ends holds its last sample, and a loop reads on into its start.
    let short = |samples: Vec<f32>, extra: Value| {
        let provider = TestProvider::with(&[("short", AudioBuffer::from_channels(vec![samples]))]);
        let clip = audio_clip("c", "short", 0.0, 800.0 / RATE as f64, extra);
        let document = document(30.0, 30, Some(audio(vec![clip])), json!({}), vec![]);
        mix(&composition(&document), &provider, 0, 800, 800)
    };
    let held = short(
        vec![0.0, 0.8],
        json!({ "range_end_seconds": 1.0 / RATE as f64, "duration_seconds": 2.0 / RATE as f64, "speed": 0.5 }),
    );
    assert_eq!(held[..3], [0.0, 0.0, 0.0]);
    let looped = short(
        vec![0.1, 0.5, 0.9, 0.0],
        json!({ "range_end_seconds": 3.0 / RATE as f64, "on_end": "loop", "speed": 0.5 }),
    );
    assert!((looped[400] - 0.9).abs() < 1e-6, "{}", looped[400]);
    assert!((looped[401] - 0.5).abs() < 1e-6, "{}", looped[401]);
}

/// A reversed clip longer than the spool keeps in memory reads each block of its range once and
/// plays it backwards, from memory and the spool file alike.
#[test]
fn a_long_reversed_clip_reads_each_block_once() {
    const SECONDS: usize = 30;
    let provider = TestProvider::with(&[("ramp", ramp(SECONDS as f64))]);
    let document = document(
        30.0,
        30 * SECONDS as u32,
        Some(audio(vec![audio_clip(
            "c",
            "ramp",
            0.0,
            SECONDS as f64,
            json!({ "reverse": true, "gain": 1.0 / 32.0 }),
        )])),
        json!({}),
        vec![],
    );
    let composition = composition(&document);
    let length = SECONDS * RATE;
    let played = mix(&composition, &provider, 0, length, RATE);
    let blocks = length.div_ceil(4_096);
    assert!(provider.reads.load(Ordering::Relaxed) <= blocks + 1);
    for offset in [1_000, 100_000, 700_000, 1_400_000] {
        let read = f64::from(played[offset]) * 32.0 * RATE as f64;
        let expected = (length - 1 - offset) as f64;
        assert!(
            (read - expected).abs() < 0.5,
            "at {offset}: read {read} instead of {expected}"
        );
    }
}

#[test]
fn pan_is_equal_power_and_leaves_a_centred_clip_alone() {
    let provider = TestProvider::with(&[(
        "tone",
        AudioBuffer::from_channels(vec![vec![0.5; RATE], vec![0.25; RATE]]),
    )]);
    let panned = |pan: f64| {
        let document = document(
            30.0,
            30,
            Some(audio(vec![audio_clip(
                "c",
                "tone",
                0.0,
                1.0,
                json!({ "pan": pan }),
            )])),
            json!({}),
            vec![],
        );
        let mixed = AudioMixer::new(&composition(&document), &provider)
            .mix_range(10_000, 1)
            .unwrap();
        [mixed.channels()[0][0], mixed.channels()[1][0]].map(f64::from)
    };
    let half = std::f64::consts::FRAC_1_SQRT_2;
    for (pan, expected) in [
        (0.0, [0.5, 0.25]),
        (-1.0, [0.75, 0.0]),
        (1.0, [0.0, 0.75]),
        (-0.5, [0.5 + 0.25 * half, 0.25 * half]),
        (0.5, [0.5 * half, 0.25 + 0.5 * half]),
    ] {
        let mixed = panned(pan);
        assert!(
            (0..2).all(|channel| (mixed[channel] - expected[channel]).abs() < 1e-6),
            "pan {pan}: {mixed:?} instead of {expected:?}"
        );
    }
}

#[test]
fn media_clip_values_out_of_range_are_rejected_at_their_key() {
    for (extra, field) in [
        (json!({ "speed": 0 }), "speed"),
        (json!({ "speed": -1 }), "speed"),
        (json!({ "pan": 1.5 }), "pan"),
        (json!({ "pan": -2 }), "pan"),
        (json!({ "start_seconds": -1 }), "start_seconds"),
        (json!({ "duration_seconds": 0 }), "duration_seconds"),
        (
            json!({ "range_start_seconds": -0.5 }),
            "range_start_seconds",
        ),
        (
            json!({ "range_start_seconds": 0.5, "range_end_seconds": 0.5 }),
            "range_end_seconds",
        ),
        (json!({ "fade_in_seconds": -1 }), "fade_in_seconds"),
        (json!({ "on_end": "hold" }), "on_end"),
        (json!({ "on_end": "ping_pong" }), "on_end"),
        (json!({ "start_frame": 3 }), "start_frame"),
        (json!({ "props": {} }), "props"),
        (json!({ "composition": "card" }), "composition"),
    ] {
        let document = document(
            30.0,
            30,
            Some(audio(vec![audio_clip(
                "c",
                "tone",
                0.0,
                0.1,
                extra.clone(),
            )])),
            json!({ "card": template(30.0, 30, None, vec![]) }),
            vec![],
        );
        let (code, path, message) = rejected(&document);
        assert_eq!(code, "audio.invalid", "{extra}: {message}");
        assert_eq!(
            path,
            format!("/audio/clips/0/{field}"),
            "{extra}: {message}"
        );
    }
    // A loop needs the range's end to know its length.
    let document = document(
        30.0,
        30,
        Some(audio(vec![audio_clip(
            "c",
            "tone",
            0.0,
            0.1,
            json!({ "on_end": "loop" }),
        )])),
        json!({}),
        vec![],
    );
    let (code, path, _) = rejected(&document);
    assert_eq!(
        (code.as_str(), path.as_str()),
        ("timing.unknown_length", "/audio/clips/0/on_end")
    );
}

#[test]
fn a_timing_prop_forwarded_through_sound_and_picture_stays_static() {
    let picture = clip_node(json!({ "composition": "card", "start_frame": "=prop('offset')" }));
    let mut inner = template(30.0, 30, None, vec![picture]);
    inner["props"] = json!({ "offset": { "type": "number" } });

    let sound = placed(
        "pass",
        "inner",
        json!({ "props": { "offset": "=prop('at')" } }),
    );
    let mut outer = template(30.0, 30, Some(audio(vec![sound])), vec![]);
    outer["props"] = json!({ "at": { "type": "number" } });

    let placement = placed("play", "outer", json!({ "props": { "at": "=frame" } }));
    let card = template(30.0, 30, None, vec![]);
    let doc = document(
        30.0,
        30,
        Some(audio(vec![placement])),
        json!({ "inner": inner, "outer": outer, "card": card }),
        vec![],
    );
    let (code, path, _) = rejected(&doc);
    assert_eq!(code, "timing.not_static");
    assert_eq!(path, "/audio/clips/0/props/at");
}

#[test]
fn composition_clip_values_it_cant_play_are_rejected_at_their_key() {
    let mut card = template(
        30.0,
        30,
        Some(audio(vec![audio_clip(
            "c",
            "tone",
            0.0,
            0.1,
            json!({ "gain": "=prop('level')" }),
        )])),
        vec![],
    );
    card["props"] = json!({ "level": { "type": "number", "default": 1 } });
    let mut endless = template(30.0, 30, None, vec![]);
    endless.as_object_mut().unwrap().remove("timeline");
    let documents = |clip: Value| {
        document(
            30.0,
            30,
            Some(audio(vec![clip])),
            json!({ "card": card.clone(), "endless": endless.clone() }),
            vec![],
        )
    };
    for (clip, code, field) in [
        (
            placed("p", "card", json!({ "speed": 2 })),
            "audio.invalid",
            "speed",
        ),
        (
            placed("p", "card", json!({ "pan": 0.5 })),
            "audio.invalid",
            "pan",
        ),
        (
            placed("p", "card", json!({ "reverse": true })),
            "audio.invalid",
            "reverse",
        ),
        (
            placed("p", "card", json!({ "on_end": "ping_pong" })),
            "audio.invalid",
            "on_end",
        ),
        (
            placed("p", "card", json!({ "start_seconds": 1 })),
            "audio.invalid",
            "start_seconds",
        ),
        (
            placed("p", "card", json!({ "range_start_seconds": 0.5 })),
            "audio.invalid",
            "range_start_seconds",
        ),
        (
            placed("p", "card", json!({ "source": "tone" })),
            "audio.invalid",
            "composition",
        ),
        (
            json!({ "id": "p", "track_id": "main" }),
            "audio.invalid",
            "composition",
        ),
        (
            placed("p", "missing", json!({})),
            "audio.invalid",
            "composition",
        ),
        (
            placed(
                "p",
                "card",
                json!({ "range_start_frame": 10, "range_end_frame": 10 }),
            ),
            "audio.invalid",
            "range_end_frame",
        ),
        (
            placed("p", "card", json!({ "duration_frames": -2 })),
            "audio.invalid",
            "duration_frames",
        ),
        (
            placed("p", "card", json!({ "start_frame": "=frame" })),
            "timing.not_static",
            "start_frame",
        ),
        (
            placed(
                "p",
                "card",
                json!({ "props": { "level": "=node(1, 'opacity')" } }),
            ),
            "audio.invalid",
            "props/level",
        ),
        (
            placed("p", "endless", json!({ "on_end": "loop" })),
            "timing.unknown_length",
            "on_end",
        ),
    ] {
        let (found, path, message) = rejected(&documents(clip.clone()));
        assert_eq!(found, code, "{clip}: {message}");
        assert_eq!(path, format!("/audio/clips/0/{field}"), "{clip}: {message}");
        if field == "reverse" || clip["on_end"] == "ping_pong" {
            assert!(message.contains("yet"), "{message}");
        }
    }
    // An empty name places nothing, even beside a clip that plays.
    let clips = vec![
        placed("p", "", json!({})),
        audio_clip("m", "tone", 0.0, 0.1, json!({})),
    ];
    let empty = document(30.0, 30, Some(audio(clips)), json!({}), vec![]);
    assert_eq!(rejected(&empty).1, "/audio/clips/0/composition");
    // Inside a template, the path is the template's.
    let outer = template(
        30.0,
        30,
        Some(audio(vec![placed("p", "card", json!({ "speed": 2 }))])),
        vec![],
    );
    let document = document(
        30.0,
        30,
        Some(audio(vec![placed("q", "outer", json!({}))])),
        json!({ "card": card, "outer": outer }),
        vec![],
    );
    assert_eq!(
        rejected(&document).1,
        "/compositions/outer/audio/clips/0/speed"
    );
    // `endless` loops once given the range to loop.
    composition(&documents(placed(
        "p",
        "endless",
        json!({ "on_end": "loop", "range_end_frame": 10 }),
    )));
}

/// A template that sounds `source` from 0.5 s to 0.75 s of its own time, 2 s long at `fps`.
fn burst_template(fps: f64, source: &str, extra: Value) -> Value {
    template(
        fps,
        (2.0 * fps) as u32,
        Some(audio(vec![audio_clip("burst", source, 0.5, 0.25, extra)])),
        vec![],
    )
}

/// The audible span of a root that places `burst` with the timing `extra`.
fn burst_span(extra: Value, template_fps: f64, root_fps: f64) -> Option<(usize, usize)> {
    let provider = TestProvider::with(&[("tone", constant(1.0, 2.0))]);
    let document = document(
        root_fps,
        (6.0 * root_fps) as u32,
        Some(audio(vec![placed("p", "burst", extra)])),
        json!({ "burst": burst_template(template_fps, "tone", json!({})) }),
        vec![],
    );
    let composition = composition(&document);
    let mixed = mix(&composition, &provider, 0, 6 * RATE, 6 * RATE);
    audible_span(&mixed, 1e-6)
}

#[test]
fn a_source_a_template_cant_play_names_the_template_and_clip() {
    let document = document(
        30.0,
        180,
        Some(audio(vec![placed("p", "burst", json!({}))])),
        json!({ "burst": burst_template(30.0, "gone", json!({})) }),
        vec![],
    );
    let composition = composition(&document);
    let provider = TestProvider::default();
    let error = AudioMixer::new(&composition, &provider)
        .mix_range(0, 6 * RATE)
        .unwrap_err();
    let failure = error.media_failure().expect("a media failure");
    assert_eq!(failure.code(), "media.not_found");
    assert_eq!(failure.source, "gone");
    assert_eq!(failure.wanted, [crate::media::AssetKind::Audio]);
    assert_eq!(
        failure.at,
        Some(crate::media::MediaLocation::AudioClip {
            template: Some("burst".to_string()),
            track: "main".to_string(),
            clip: "burst".to_string(),
            index: 0,
            prop: None,
        })
    );
    let diagnostic = crate::diagnostic::Diagnostic::from_error(&error, &document);
    assert_eq!(diagnostic.code, "media.not_found");
    assert_eq!(diagnostic.path, "/compositions/burst/audio/clips/0/source");
}

/// The place the mix of `document` fails at, when every source is missing.
fn failing_clip(document: &Value) -> crate::media::MediaLocation {
    let composition = composition(document);
    let provider = TestProvider::default();
    let error = AudioMixer::new(&composition, &provider)
        .mix_range(0, RATE)
        .unwrap_err();
    error
        .media_failure()
        .and_then(|failure| failure.at.clone())
        .unwrap_or_else(|| panic!("a located media failure: {error}"))
}

#[test]
fn a_failing_source_names_the_clip_that_plays_it_not_another_with_the_same_source() {
    use crate::media::MediaLocation::AudioClip;

    let muted = json!({ "id": "off", "muted": true });
    let tracks = json!([{ "id": "main" }, muted]);
    let clip =
        |id: &str, track: &str| audio_clip(id, "gone", 0.0, 0.5, json!({ "track_id": track }));
    // A muted clip of the root comes first; the one that plays is the second.
    let root = json!({ "tracks": tracks, "clips": [clip("silent", "off"), clip("heard", "main")] });
    assert_eq!(
        failing_clip(&document(30.0, 60, Some(root), json!({}), vec![])),
        AudioClip {
            template: None,
            track: "main".to_string(),
            clip: "heard".to_string(),
            index: 1,
            prop: None,
        }
    );
    // Another template, which nothing plays, has the same source in an earlier-sorting name.
    let unused = template(
        30.0,
        60,
        Some(audio(vec![audio_clip(
            "other",
            "gone",
            0.0,
            0.5,
            json!({}),
        )])),
        vec![],
    );
    let played = template(
        30.0,
        60,
        Some(audio(vec![audio_clip(
            "burst",
            "gone",
            0.0,
            0.5,
            json!({}),
        )])),
        vec![],
    );
    let document = document(
        30.0,
        60,
        Some(audio(vec![placed("p", "b_played", json!({}))])),
        json!({ "a_unused": unused, "b_played": played }),
        vec![],
    );
    assert_eq!(
        failing_clip(&document),
        AudioClip {
            template: Some("b_played".to_string()),
            track: "main".to_string(),
            clip: "burst".to_string(),
            index: 0,
            prop: None,
        }
    );
}

#[test]
fn a_template_sounds_at_its_placement_and_range() {
    // Placed at 1 s: the burst plays from 1.5 s for 0.25 s.
    assert_eq!(
        burst_span(json!({ "start_frame": 30 }), 30.0, 30.0),
        Some((3 * RATE / 2 + 1, 7 * RATE / 4 - 1))
    );
    // Trimmed by 0.25 s of the template: from 1.25 s.
    assert_eq!(
        burst_span(
            json!({ "start_frame": 30, "range_start_frame": 7.5 }),
            30.0,
            30.0
        ),
        Some((5 * RATE / 4 + 1, 3 * RATE / 2 - 1))
    );
    // A 24 fps template in a 30 fps composition keeps its own seconds.
    assert_eq!(
        burst_span(json!({ "start_frame": 30 }), 24.0, 30.0),
        Some((3 * RATE / 2 + 1, 7 * RATE / 4 - 1))
    );
    // A placement that ends at 1.6 s cuts the burst there.
    assert_eq!(
        burst_span(
            json!({ "start_frame": 30, "duration_frames": 18 }),
            30.0,
            30.0
        ),
        Some((3 * RATE / 2 + 1, 8 * RATE / 5 - 1))
    );
    // One that ends before the burst plays nothing of it.
    assert_eq!(
        burst_span(
            json!({ "start_frame": 30, "duration_frames": 12 }),
            30.0,
            30.0
        ),
        None
    );
}

#[test]
fn a_held_composition_clip_is_silent_after_its_range_and_a_looped_one_repeats_it() {
    // The range ends at 0.6 s of the template, cutting the burst there; holding it adds silence.
    assert_eq!(
        burst_span(
            json!({ "start_frame": 30, "range_end_frame": 18, "on_end": "hold" }),
            30.0,
            30.0
        ),
        Some((3 * RATE / 2 + 1, 8 * RATE / 5 - 1))
    );
    // Looping the template's first second plays the burst every second from 1.5 s.
    let provider = TestProvider::with(&[("tone", constant(1.0, 2.0))]);
    let document = document(
        30.0,
        180,
        Some(audio(vec![placed(
            "p",
            "burst",
            json!({ "start_frame": 30, "duration_frames": 90, "range_end_frame": 30, "on_end": "loop" }),
        )])),
        json!({ "burst": burst_template(30.0, "tone", json!({})) }),
        vec![],
    );
    let mixed = mix(&composition(&document), &provider, 0, 6 * RATE, 6 * RATE);
    for start in [1.5, 2.5, 3.5] {
        let first = (start * RATE as f64) as usize;
        assert_eq!(mixed[first - 1], 0.0, "before {start}");
        assert!(
            (mixed[first + RATE / 8] - 1.0).abs() < 1e-6,
            "inside {start}"
        );
        assert!(mixed[first + RATE / 4] < 1e-6, "after {start}");
    }
    assert!(mixed[4 * RATE..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_visual_clip_of_a_template_is_silent() {
    let provider = TestProvider::with(&[("tone", constant(1.0, 2.0))]);
    let document = document(
        30.0,
        90,
        None,
        json!({ "burst": burst_template(30.0, "tone", json!({})) }),
        vec![clip_node(json!({ "composition": "burst" }))],
    );
    let composition = composition(&document);
    assert!(
        plan(&composition, None, 0, 3 * RATE as u64)
            .unwrap()
            .voices
            .is_empty()
    );
    assert!(
        mix(&composition, &provider, 0, 3 * RATE, RATE)
            .iter()
            .all(|sample| *sample == 0.0)
    );
}

#[test]
fn a_clip_starts_on_the_sample_its_frame_is_at_through_nested_rates() {
    let segments = |document: &Value, start: u64| {
        plan(&composition(document), None, start, RATE as u64)
            .unwrap()
            .segments
    };
    // Frame 31 at 30 fps is sample 49,600.
    let tone = template(
        30.0,
        30,
        Some(audio(vec![audio_clip("c", "tone", 0.0, 0.5, json!({}))])),
        vec![],
    );
    let at_31 = document(
        30.0,
        90,
        Some(audio(vec![placed(
            "p",
            "tone",
            json!({ "start_frame": 31 }),
        )])),
        json!({ "tone": tone.clone() }),
        vec![],
    );
    let found = segments(&at_31, 49_000);
    assert_eq!((found[0].start, found[0].position), (49_600, 0.0));
    // Frame 30 at 29.97 fps is 1.001 s, sample 48,048, and frame 1 of a 24 fps template placed
    // there 2,000 samples later.
    let inner = template(
        30.0,
        30,
        Some(audio(vec![audio_clip("c", "tone", 0.0, 0.5, json!({}))])),
        vec![],
    );
    let outer = template(
        24.0,
        48,
        Some(audio(vec![placed(
            "p",
            "inner",
            json!({ "start_frame": 1 }),
        )])),
        vec![],
    );
    let nested = document(
        29.97,
        90,
        Some(audio(vec![placed(
            "p",
            "outer",
            json!({ "start_frame": 30 }),
        )])),
        json!({ "inner": inner, "outer": outer }),
        vec![],
    );
    let found = segments(&nested, 49_000);
    assert_eq!((found[0].start, found[0].position), (50_048, 0.0));
    // A clip 11 ms into a film-rate template starts on sample 528, and one placed a tenth of a
    // sample late on the next.
    let card = template(
        24_000.0 / 1001.0,
        48,
        Some(audio(vec![audio_clip(
            "tone",
            "tone",
            0.011,
            3_600.0,
            json!({}),
        )])),
        vec![],
    );
    let film = |start_frame: f64| {
        document(
            24.0,
            48,
            Some(audio(vec![placed(
                "p",
                "card",
                json!({ "start_frame": start_frame }),
            )])),
            json!({ "card": card.clone() }),
            vec![],
        )
    };
    let found = segments(&film(0.0), 0);
    assert_eq!((found[0].start, found[0].position), (528, 0.0));
    assert_eq!(segments(&film(5e-5), 0)[0].start, 529);
}

#[test]
fn a_partial_render_mixes_the_samples_of_the_whole() {
    let provider = TestProvider::with(&[("ramp", ramp(3.0))]);
    let mut inner = template(
        30.0,
        60,
        Some(audio(vec![audio_clip(
            "c",
            "ramp",
            0.01,
            1.5,
            json!({ "fade_in_seconds": 0.2, "gain": "=0.5 + 0.25 * sin(time * 3) * prop('level')" }),
        )])),
        vec![],
    );
    inner["props"] = json!({ "level": { "type": "number", "default": 1 } });
    let outer = template(
        24.0,
        72,
        Some(audio(vec![placed(
            "p",
            "inner",
            json!({ "start_frame": 1, "props": { "level": "=time" }, "fade_out_seconds": 0.3 }),
        )])),
        vec![],
    );
    let document = document(
        29.97,
        120,
        Some(audio(vec![placed(
            "p",
            "outer",
            json!({ "start_frame": 30, "fade_in_seconds": 0.1 }),
        )])),
        json!({ "inner": inner, "outer": outer }),
        vec![],
    );
    let composition = composition(&document);
    let whole = mix(&composition, &provider, 0, 4 * RATE, 4 * RATE);
    assert!(whole.iter().any(|sample| *sample != 0.0));
    for (start, frames) in [(50_000, 3_000), (49_999, 70_001), (123_456, 7)] {
        assert_eq!(
            mix(&composition, &provider, start as u64, frames, frames),
            whole[start..start + frames],
            "from {start}"
        );
    }
}

/// A stereo sine of `hz` at full scale, the same in both channels.
fn sine(hz: f64, seconds: f64) -> AudioBuffer {
    let frames = (seconds * RATE as f64) as usize;
    let channel: Vec<f32> = (0..frames)
        .map(|n| (2.0 * PI * hz * n as f64 / RATE as f64).sin() as f32)
        .collect();
    AudioBuffer::from_channels(vec![channel.clone(), channel])
}

#[test]
fn the_mix_of_a_sine_through_fades_pan_and_a_nested_placement_is_exact() {
    const HZ: f64 = 440.0;
    let provider = TestProvider::with(&[("sine", sine(HZ, 4.0))]);
    let inner = template(
        25.0,
        50,
        Some(audio(vec![audio_clip(
            "c",
            "sine",
            0.02,
            1.0,
            json!({ "range_start_seconds": 0.1 }),
        )])),
        vec![],
    );
    let document = document(
        30.0,
        120,
        Some(audio(vec![
            audio_clip(
                "s",
                "sine",
                0.5,
                1.0,
                json!({ "gain": 0.5, "fade_in_seconds": 0.25, "fade_in_curve": "linear", "pan": 0.5 }),
            ),
            placed(
                "p",
                "inner",
                json!({
                    "start_frame": 75, "gain": 0.5,
                    "fade_out_seconds": 0.5, "fade_out_curve": "linear"
                }),
            ),
        ])),
        json!({ "inner": inner }),
        vec![],
    );
    let [left, right] = mix_stereo(&composition(&document), &provider, 0, 4 * RATE, 4 * RATE);

    let wave = |source: f64| (2.0 * PI * HZ * source / RATE as f64).sin();
    let edges = |offset: f64, length: f64| (offset / 384.0).min((length - offset) / 384.0).min(1.0);
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let expected = |n: usize| -> [f64; 2] {
        let n = n as f64;
        let mut out = [0.0; 2];
        // Clip `s`: root samples 24,000 to 72,000, a 12,000-sample linear fade in, panned half right.
        if (24_000.0..72_000.0).contains(&n) {
            let offset = n - 24_000.0;
            let gain = 0.5 * (offset / 12_000.0).min(1.0) * edges(offset, 48_000.0);
            let value = wave(offset) * gain;
            out[0] += value * half;
            out[1] += value + value * half;
        }
        // Clip `c` of `inner`, placed at 2.5 s: root samples 120,960 to 168,960, reading from
        // source sample 4,800, under the placement's linear fade over its last 24,000 samples.
        if (120_960.0..168_960.0).contains(&n) {
            let offset = n - 120_960.0;
            let fade = ((192_000.0 - n) / 24_000.0).min(1.0);
            let value = wave(4_800.0 + offset) * 0.5 * fade * edges(offset, 48_000.0);
            out[0] += value;
            out[1] += value;
        }
        out
    };
    for n in 0..4 * RATE {
        let [l, r] = expected(n);
        assert!(
            (f64::from(left[n]) - l).abs() < 1e-5 && (f64::from(right[n]) - r).abs() < 1e-5,
            "sample {n}: [{}, {}] instead of [{l}, {r}]",
            left[n],
            right[n]
        );
    }
}

#[test]
fn each_placement_has_its_own_props_and_time() {
    let provider = TestProvider::with(&[("tone", constant(1.0, 2.0))]);
    let mut sound = burst_template(30.0, "tone", json!({ "gain": "=prop('level')" }));
    sound["props"] = json!({ "level": { "type": "number", "default": 1 } });
    let document = document(
        30.0,
        120,
        Some(audio(vec![
            placed("a", "sound", json!({ "props": { "level": 0.5 } })),
            placed(
                "b",
                "sound",
                json!({ "start_frame": 30, "props": { "level": 0.25 } }),
            ),
        ])),
        json!({ "sound": sound }),
        vec![],
    );
    let composition = composition(&document);
    let mixed = mix(&composition, &provider, 0, 4 * RATE, 4 * RATE);
    assert!((mixed[5 * RATE / 8] - 0.5).abs() < 1e-6);
    assert!((mixed[13 * RATE / 8] - 0.25).abs() < 1e-6);
}

#[test]
fn solo_is_scoped_to_its_timeline_and_a_muted_track_mutes_what_it_places() {
    let provider = TestProvider::with(&[
        ("music", constant(0.1, 2.0)),
        ("kept", constant(0.2, 2.0)),
        ("dropped", constant(0.4, 2.0)),
    ]);
    let soloed = template(
        30.0,
        60,
        Some(json!({
            "tracks": [{ "id": "solo", "solo": true }, { "id": "other" }],
            "clips": [
                audio_clip("k", "kept", 0.0, 2.0, json!({ "track_id": "solo" })),
                audio_clip("d", "dropped", 0.0, 2.0, json!({ "track_id": "other" }))
            ]
        })),
        vec![],
    );
    let level = |tracks: Value| {
        let document = document(
            30.0,
            60,
            Some(json!({
                "tracks": tracks,
                "clips": [
                    audio_clip("m", "music", 0.0, 2.0, json!({ "track_id": "music" })),
                    placed("p", "soloed", json!({ "track_id": "fx" }))
                ]
            })),
            json!({ "soloed": soloed.clone() }),
            vec![],
        );
        f64::from(mix(&composition(&document), &provider, RATE as u64 / 2, 1, 1)[0])
    };
    // The template's solo keeps its own other track quiet, not the root's music.
    let both = level(json!([{ "id": "music" }, { "id": "fx" }]));
    assert!((both - 0.3).abs() < 1e-6, "{both}");
    let muted = level(json!([{ "id": "music" }, { "id": "fx", "muted": true }]));
    assert!((muted - 0.1).abs() < 1e-6, "{muted}");
    let solo = level(json!([{ "id": "music", "solo": true }, { "id": "fx" }]));
    assert!((solo - 0.1).abs() < 1e-6, "{solo}");
}

#[test]
fn placing_a_composition_without_sound_plays_silence_with_a_warning() {
    let document = document(
        30.0,
        60,
        Some(audio(vec![placed("quiet", "card", json!({}))])),
        json!({ "card": template(30.0, 30, None, vec![]) }),
        vec![],
    );
    let composition = composition(&document);
    assert!(
        plan(&composition, None, 0, RATE as u64)
            .unwrap()
            .segments
            .is_empty()
    );
    let found: Vec<_> = crate::json::check_value(&document, None, None)
        .into_iter()
        .map(|diagnostic| (diagnostic.code, diagnostic.severity, diagnostic.path))
        .collect();
    assert_eq!(
        found,
        [(
            "audio.silent_composition",
            crate::diagnostic::Severity::Warning,
            "/audio/clips/0".to_string()
        )]
    );
}

#[test]
fn gains_that_read_what_audio_has_no_value_for_are_rejected() {
    let document = |gain: &str, in_template: bool| {
        let clip = audio_clip("c", "tone", 0.0, 0.1, json!({ "gain": gain }));
        if in_template {
            let mut sound = template(30.0, 30, Some(audio(vec![clip])), vec![]);
            sound["props"] = json!({ "level": { "type": "number" } });
            document(30.0, 30, None, json!({ "sound": sound }), vec![])
        } else {
            document(30.0, 30, Some(audio(vec![clip])), json!({}), vec![])
        }
    };
    let rejected_gain = |gain: &str, in_template: bool| {
        let (code, path, message) = rejected(&document(gain, in_template));
        assert_eq!(code, "audio.invalid", "{gain}: {message}");
        (message, path)
    };
    for (gain, read) in [
        ("=node(1, 'opacity')", "reads node 1"),
        ("=glyph / 2", "reads `glyph`"),
        ("=instance / 2", "reads `instance`"),
        ("=text_width('hi') / 100", "measures text with `text_width`"),
        (
            "=prop('level')",
            "only available inside a composition template",
        ),
    ] {
        let (message, path) = rejected_gain(gain, false);
        assert!(message.contains(read), "{message}");
        assert!(message.contains("clip `c` gain"), "{message}");
        assert_eq!(path, "/audio/clips/0/gain");
    }
    let (message, path) = rejected_gain("=prop('missing')", true);
    assert!(message.contains("unknown prop `missing`"), "{message}");
    assert_eq!(path, "/compositions/sound/audio/clips/0/gain");
    composition(&document("=prop('level') * time", true));
}

/// `depth` templates, each placing the one before it, the first of which has sound, and a root
/// that places the last.
fn nested_placements(depth: usize) -> Value {
    let mut compositions = serde_json::Map::new();
    compositions.insert(
        "t0".to_string(),
        template(
            30.0,
            30,
            Some(audio(vec![audio_clip("c", "tone", 0.0, 0.1, json!({}))])),
            vec![],
        ),
    );
    for level in 1..depth {
        let plays = placed("p", &format!("t{}", level - 1), json!({}));
        compositions.insert(
            format!("t{level}"),
            template(30.0, 30, Some(audio(vec![plays])), vec![]),
        );
    }
    document(
        30.0,
        30,
        Some(audio(vec![placed(
            "p",
            &format!("t{}", depth - 1),
            json!({}),
        )])),
        Value::Object(compositions),
        vec![],
    )
}

#[test]
fn audio_places_compositions_down_to_the_depth_limit() {
    let provider = TestProvider::with(&[("tone", constant(1.0, 1.0))]);
    let depth = crate::scope::MAX_GRAPH_DEPTH as usize;
    let allowed = composition(&nested_placements(depth));
    let mixed = mix(&allowed, &provider, 0, 1_024, 1_024);
    assert!(mixed.iter().any(|sample| *sample > 0.0));
    let too_deep = composition(&nested_placements(depth + 1));
    let error = plan(&too_deep, None, 0, 512).unwrap_err();
    assert_eq!(error.code(), "audio.limit");
    assert!(error.to_string().contains("more than 48 deep"), "{error}");
}

#[test]
fn nested_audio_sounds_right_after_a_parent_loop_restarts() {
    let provider = TestProvider::with(&[("tone", constant(1.0, 1.0))]);
    let document = document(
        30.0,
        120,
        Some(audio(vec![placed(
            "p",
            "outer",
            json!({ "on_end": "loop" }),
        )])),
        json!({
            "blip": template(
                30.0,
                30,
                Some(audio(vec![audio_clip("c", "tone", 0.0, 0.2, json!({}))])),
                vec![],
            ),
            "outer": template(
                30.0,
                30,
                Some(audio(vec![placed("p", "blip", json!({ "duration_frames": 1 }))])),
                vec![],
            ),
        }),
        vec![],
    );
    let composition = composition(&document);
    // The restart is at sample 48000, 384 samples into the interval; the blip lasts 1 frame.
    let mixed = mix(&composition, &provider, 47_616, 512, 512);
    assert!(mixed[..384].iter().all(|sample| *sample == 0.0));
    assert!((f64::from(mixed[384 + 100]) - 100.0 / 384.0).abs() < 1e-6);
    assert!((f64::from(mixed[511]) - 127.0 / 384.0).abs() < 1e-6);
}

#[test]
fn a_loop_inside_a_loop_sounds_after_the_outer_wrap() {
    let provider = TestProvider::with(&[("tone", constant(1.0, 3.0))]);
    let burst = template(
        30.0,
        90,
        Some(audio(vec![audio_clip("c", "tone", 0.0, 2.0, json!({}))])),
        vec![],
    );
    let outer = template(
        30.0,
        90,
        Some(audio(vec![placed(
            "p",
            "burst",
            json!({ "range_end_frame": 10, "on_end": "loop" }),
        )])),
        vec![],
    );
    let document = document(
        30.0,
        120,
        Some(audio(vec![placed(
            "p",
            "outer",
            json!({ "range_end_frame": 30, "on_end": "loop" }),
        )])),
        json!({ "burst": burst, "outer": outer }),
        vec![],
    );
    let composition = composition(&document);
    let mixed = mix(&composition, &provider, 47_616, 512, 512);
    // Both loops restart at sample 48000, 384 samples into the interval, and the cut fades out
    // into it.
    assert!((f64::from(mixed[100]) - 284.0 / 384.0).abs() < 1e-6);
    assert!(mixed[384].abs() < 1e-6);
    assert!((f64::from(mixed[384 + 100]) - 100.0 / 384.0).abs() < 1e-6);
    assert!((f64::from(mixed[511]) - 127.0 / 384.0).abs() < 1e-6);
}

#[test]
fn props_set_by_expression_move_the_gain_between_control_points() {
    let provider = TestProvider::with(&[("tone", constant(1.0, 3.0))]);
    let mut inner = template(
        30.0,
        120,
        Some(audio(vec![audio_clip(
            "c",
            "tone",
            0.0,
            1.5,
            json!({ "gain": "=prop('level')" }),
        )])),
        vec![],
    );
    inner["props"] = json!({ "level": { "type": "number", "default": 0 } });
    let mut outer = template(
        30.0,
        120,
        Some(audio(vec![placed(
            "p",
            "inner",
            json!({ "props": { "level": "=prop('level') * 2" } }),
        )])),
        vec![],
    );
    outer["props"] = json!({ "level": { "type": "number", "default": 0 } });
    let document = document(
        30.0,
        120,
        Some(audio(vec![placed(
            "p",
            "outer",
            json!({ "props": { "level": "=time" } }),
        )])),
        json!({ "inner": inner, "outer": outer }),
        vec![],
    );
    let composition = composition(&document);
    let mixed = mix(&composition, &provider, 0, RATE / 2, RATE / 2);
    // Twice the root's time, a value that rises smoothly instead of stepping every interval.
    for sample in [1_000, 12_345, 20_000] {
        let expected = 2.0 * seconds(sample);
        assert!(
            (f64::from(mixed[sample]) - expected).abs() < 1e-6,
            "at {sample}: {} vs {expected}",
            mixed[sample]
        );
    }
}

/// `levels` templates, each placing the one before it twice, the first of which has sound, and a
/// root that places the last once.
fn fan_out(levels: usize) -> Value {
    let mut compositions = serde_json::Map::new();
    compositions.insert(
        "t0".to_string(),
        template(
            30.0,
            30,
            Some(audio(vec![audio_clip("c", "tone", 0.0, 0.1, json!({}))])),
            vec![],
        ),
    );
    for level in 1..levels {
        let previous = format!("t{}", level - 1);
        let plays = vec![
            placed("a", &previous, json!({})),
            placed("b", &previous, json!({})),
        ];
        compositions.insert(
            format!("t{level}"),
            template(30.0, 30, Some(audio(plays)), vec![]),
        );
    }
    document(
        30.0,
        30,
        Some(audio(vec![placed(
            "p",
            &format!("t{}", levels - 1),
            json!({}),
        )])),
        Value::Object(compositions),
        vec![],
    )
}

#[test]
fn templates_placed_too_many_times_fail_validation_quickly() {
    for levels in [14, 40] {
        let started = std::time::Instant::now();
        let (code, _, message) = rejected(&fan_out(levels));
        assert_eq!(code, "audio.invalid", "{levels} levels");
        assert!(message.contains("at most 4096"), "{message}");
        assert!(started.elapsed().as_secs_f64() < 2.0, "{levels} levels");
    }
    composition(&fan_out(10));
}

#[test]
fn planning_stops_when_too_many_placements_play_at_once() {
    let wide = composition(&fan_out(11));
    let error = plan(&wide, None, 0, 512).unwrap_err();
    assert_eq!(error.code(), "audio.limit");
    assert!(
        error.to_string().contains("placements of compositions"),
        "{error}"
    );
    let within = composition(&fan_out(10));
    assert_eq!(plan(&within, None, 0, 512).unwrap().voices.len(), 512);
}

#[test]
fn the_preview_plan_has_a_size_limit() {
    let animated = |frames: u32, fps: f64| {
        composition(&document(
            fps,
            frames,
            Some(json!({
                "tracks": [{ "id": "main", "gain": "=0.5 + sin(time) / 2" }],
                "clips": [audio_clip("c", "tone", 0.0, 1.0, json!({}))]
            })),
            json!({}),
            vec![],
        ))
    };
    let error = plan::preview_plan_within(&animated(300, 30.0), None, 50).unwrap_err();
    assert_eq!(error.code(), "audio.limit");
    assert!(error.to_string().contains("segments"), "{error}");
    let error = preview_plan(&animated(12_000, 1.0), None).unwrap_err();
    assert!(error.to_string().contains("control intervals"), "{error}");
    plan::preview_plan_within(&animated(300, 30.0), None, 5_000).unwrap();
}

#[test]
fn audio_with_too_many_tracks_or_clips_fails_validation() {
    let tracks: Vec<Value> = (0..=MAX_AUDIO_TRACKS)
        .map(|index| json!({ "id": format!("t{index}") }))
        .collect();
    let (code, _, message) = rejected(&document(
        30.0,
        30,
        Some(json!({ "tracks": tracks, "clips": [] })),
        json!({}),
        vec![],
    ));
    assert_eq!(code, "audio.invalid");
    assert!(message.contains("at most 512"));
    let clips: Vec<Value> = (0..=MAX_AUDIO_CLIPS)
        .map(|index| audio_clip(&format!("c{index}"), "tone", 0.0, 0.01, json!({})))
        .collect();
    let (_, _, message) = rejected(&document(
        30.0,
        30,
        Some(audio(clips.clone())),
        json!({}),
        vec![],
    ));
    assert!(message.contains("at most 8192"));
    // The same limits hold inside a template.
    let (_, _, message) = rejected(&document(
        30.0,
        30,
        None,
        json!({ "inner": template(30.0, 30, Some(audio(clips)), vec![]) }),
        vec![],
    ));
    assert!(message.contains("at most 8192"));
}

#[test]
fn planning_does_not_look_at_clips_that_are_not_playing() {
    let mut clips: Vec<Value> = (0..MAX_AUDIO_CLIPS - 1)
        .map(|index| {
            let track = format!("t{}", index % MAX_AUDIO_TRACKS);
            audio_clip(
                &format!("late{index}"),
                "tone",
                600.0 + index as f64 / 1_000.0,
                0.1,
                json!({ "track_id": track }),
            )
        })
        .collect();
    clips.push(audio_clip(
        "now",
        "tone",
        0.0,
        0.1,
        json!({ "track_id": "t0" }),
    ));
    let tracks: Vec<Value> = (0..MAX_AUDIO_TRACKS)
        .map(|index| json!({ "id": format!("t{index}") }))
        .collect();
    let composition = composition(&document(
        30.0,
        30,
        Some(json!({ "tracks": tracks, "clips": clips })),
        json!({}),
        vec![],
    ));
    // Every interval of the first second, which only one clip plays in.
    let intervals = RATE as u64 / CONTROL_FRAMES;
    let examined = plan::clips_examined(&composition, 0, intervals * CONTROL_FRAMES).unwrap();
    assert!(examined <= intervals as usize * 16, "{examined} looked at");
    let planned = plan(&composition, None, 0, 4_800).unwrap();
    assert_eq!(planned.voices.len(), 1);
}

#[test]
fn a_templates_audio_sources_are_listed_with_the_template() {
    let composition = composition(&document(
        30.0,
        30,
        None,
        json!({ "blip": template(30.0, 30, Some(audio(vec![audio_clip("c", "tone.wav", 0.0, 0.1, json!({}))])), vec![]) }),
        vec![],
    ));
    let inventory = composition.media_dependencies();
    assert_eq!(inventory.media.len(), 1);
    assert_eq!(inventory.media[0].source, "tone.wav");
    assert_eq!(
        inventory.media[0].uses[0].at,
        crate::media::MediaLocation::AudioClip {
            template: Some("blip".to_string()),
            track: "main".to_string(),
            clip: "c".to_string(),
            index: 0,
            prop: None,
        }
    );
}

#[test]
fn a_plan_has_a_size_limit() {
    let clips: Vec<Value> = (0..64)
        .map(|index| audio_clip(&format!("c{index}"), "tone", 0.0, 1.0, json!({})))
        .collect();
    let composition = composition(&document(
        30.0,
        30,
        Some(json!({
            "tracks": [{ "id": "main", "gain": "=0.5 + sin(time) / 2" }],
            "clips": clips
        })),
        json!({}),
        vec![],
    ));
    let error = plan::plan_within(&composition, None, 0, RATE as u64, 1_000).unwrap_err();
    assert_eq!(error.code(), "audio.limit");
    assert!(error.to_string().contains("segments"), "{error}");
    plan::plan_within(&composition, None, 0, 4 * CONTROL_FRAMES, 1_000).unwrap();
}

/// A composition, its sources as repeating stereo patterns of a number of frames, so a wrong
/// source offset changes the samples, and the root samples to mix.
struct MixCase {
    name: &'static str,
    document: Value,
    sources: Vec<(&'static str, Vec<[f32; 2]>, usize)>,
    start_sample: u64,
    frames: usize,
}

fn mix_fixture(
    name: &'static str,
    document: Value,
    sources: Vec<(&'static str, Vec<[f32; 2]>, usize)>,
    start_sample: u64,
    frames: usize,
) -> MixCase {
    MixCase {
        name,
        document,
        sources,
        start_sample,
        frames,
    }
}

fn mix_fixtures() -> Vec<MixCase> {
    let pattern = vec![
        [0.5, -0.25],
        [0.25, 0.75],
        [-0.5, 0.125],
        [0.75, -0.75],
        [-0.125, 0.5],
        [0.375, -0.375],
        [-0.75, 0.25],
    ];
    let tone = || vec![("tone", pattern.clone(), 96_000)];
    let root = |tracks: Value, clips: Vec<Value>| {
        document(
            1.0,
            60,
            Some(json!({ "tracks": tracks, "clips": clips })),
            json!({}),
            vec![],
        )
    };
    let main = || json!([{ "id": "main" }]);
    let clip =
        |id: &str, start: f64, duration: f64| audio_clip(id, "tone", start, duration, json!({}));
    let on = |track: &str, mut clip: Value| {
        clip["track_id"] = json!(track);
        clip
    };
    let long_clip = || clip("clip", 0.1, 1.0);
    let overlap = |id: &str, source: &str| audio_clip(id, source, 0.0, 1.0, json!({}));
    let overlap_sources = || {
        vec![
            ("up", vec![[0.8, -0.8]], 96_000),
            ("down", vec![[-0.8, 0.8]], 96_000),
        ]
    };
    let templated = |placement: Value| {
        let mut burst = burst_template(
            30.0,
            "tone",
            json!({ "gain": "=0.5 + prop('lift')", "fade_in_seconds": 0.02 }),
        );
        burst["props"] = json!({ "lift": { "type": "number", "default": 0 } });
        let outer = template(
            30.0,
            90,
            Some(audio(vec![placed(
                "p",
                "burst",
                json!({ "start_frame": 3 }),
            )])),
            vec![],
        );
        document(
            30.0,
            90,
            Some(audio(vec![placement])),
            json!({ "burst": burst, "outer": outer }),
            vec![],
        )
    };

    vec![
        mix_fixture(
            "start position and source offset",
            root(
                main(),
                vec![audio_clip(
                    "clip",
                    "tone",
                    0.1,
                    1.0,
                    json!({ "range_start_seconds": 0.002 }),
                )],
            ),
            tone(),
            6_000,
            16,
        ),
        mix_fixture(
            "track and clip gain multiply",
            root(
                json!([{ "id": "main", "gain": 0.5 }]),
                vec![audio_clip(
                    "clip",
                    "tone",
                    0.1,
                    1.0,
                    json!({ "gain": 0.25 }),
                )],
            ),
            tone(),
            6_000,
            16,
        ),
        mix_fixture(
            "fades in over 384 samples from the clip start",
            root(main(), vec![long_clip()]),
            tone(),
            4_796,
            16,
        ),
        mix_fixture(
            "fade-in reaches full gain",
            root(main(), vec![long_clip()]),
            tone(),
            5_176,
            16,
        ),
        mix_fixture(
            "fades out over the last 384 samples",
            root(main(), vec![long_clip()]),
            tone(),
            52_416,
            16,
        ),
        mix_fixture(
            "reaches silence at the clip end",
            root(main(), vec![long_clip()]),
            tone(),
            52_792,
            16,
        ),
        mix_fixture(
            "a short clip fades over half its length",
            root(main(), vec![clip("clip", 0.0, 0.01)]),
            tone(),
            232,
            16,
        ),
        mix_fixture(
            "a very short clip fades over half its length",
            root(main(), vec![clip("clip", 0.0, 0.001)]),
            tone(),
            16,
            40,
        ),
        mix_fixture(
            "a solo track silences the others",
            root(
                json!([{ "id": "solo", "solo": true }, { "id": "other" }]),
                vec![
                    on("solo", clip("kept", 0.0, 1.0)),
                    on("other", clip("dropped", 0.0, 1.0)),
                ],
            ),
            tone(),
            1_000,
            16,
        ),
        mix_fixture(
            "a muted track is silent",
            root(
                json!([{ "id": "muted", "muted": true }, { "id": "audible" }]),
                vec![
                    on("muted", clip("dropped", 0.0, 1.0)),
                    on("audible", clip("kept", 0.0, 1.0)),
                ],
            ),
            tone(),
            1_000,
            16,
        ),
        mix_fixture(
            "a silent track adds nothing",
            root(json!([{ "id": "main", "gain": 0 }]), vec![long_clip()]),
            tone(),
            6_000,
            16,
        ),
        mix_fixture(
            "overlaps sum before clamping once",
            root(
                main(),
                vec![overlap("a", "up"), overlap("b", "up"), overlap("c", "down")],
            ),
            overlap_sources(),
            1_000,
            4,
        ),
        mix_fixture(
            "the mix clamps in both directions",
            root(main(), vec![overlap("a", "up"), overlap("b", "up")]),
            overlap_sources(),
            1_000,
            4,
        ),
        mix_fixture(
            "a source shorter than its clip ends in silence",
            root(main(), vec![clip("clip", 0.0, 1.0)]),
            vec![("tone", pattern.clone(), 1_000)],
            992,
            16,
        ),
        mix_fixture(
            "a window can span the gap between two clips",
            root(
                main(),
                vec![clip("first", 0.0, 0.01), clip("second", 0.011, 0.01)],
            ),
            tone(),
            470,
            80,
        ),
        mix_fixture(
            "an animated gain moves linearly between control points",
            // Arches of a parabola rather than a sine: `sin` differs in its last bits between
            // platforms' math libraries, and these gains are compared exactly.
            root(
                json!([{ "id": "main", "gain": "=4 * fract(time * 3) * (1 - fract(time * 3))" }]),
                vec![clip("clip", 0.0, 2.0)],
            ),
            tone(),
            1_000,
            1_200,
        ),
        mix_fixture(
            "equal-power fades in and out",
            root(
                main(),
                vec![audio_clip(
                    "clip",
                    "tone",
                    0.0,
                    0.1,
                    json!({ "fade_in_seconds": 0.06, "fade_out_seconds": 0.06 }),
                )],
            ),
            tone(),
            0,
            4_800,
        ),
        mix_fixture(
            "linear and s-curve fades",
            root(
                main(),
                vec![audio_clip(
                    "clip",
                    "tone",
                    0.0,
                    0.1,
                    json!({
                        "fade_in_seconds": 0.06,
                        "fade_in_curve": "linear",
                        "fade_out_seconds": 0.06,
                        "fade_out_curve": "s_curve",
                    }),
                )],
            ),
            tone(),
            0,
            4_800,
        ),
        mix_fixture(
            "a crossfade between two clips on a track",
            root(
                main(),
                vec![
                    audio_clip("a", "tone", 0.0, 0.06, json!({ "fade_out_seconds": 0.03 })),
                    audio_clip(
                        "b",
                        "tone",
                        0.03,
                        0.06,
                        json!({ "fade_in_seconds": 0.03, "range_start_seconds": 0.007 }),
                    ),
                ],
            ),
            tone(),
            1_000,
            2_000,
        ),
        mix_fixture(
            "a faster clip resamples its source",
            root(
                main(),
                vec![audio_clip(
                    "clip",
                    "tone",
                    0.1,
                    1.0,
                    json!({ "speed": 1.5, "range_start_seconds": 0.002 }),
                )],
            ),
            tone(),
            6_000,
            16,
        ),
        mix_fixture(
            "a reversed clip plays its range backwards",
            root(
                main(),
                vec![audio_clip(
                    "clip",
                    "tone",
                    0.1,
                    1.0,
                    json!({ "reverse": true, "speed": 0.75 }),
                )],
            ),
            tone(),
            6_000,
            16,
        ),
        mix_fixture(
            "a looped source range wraps into its start",
            root(
                main(),
                vec![audio_clip(
                    "clip",
                    "tone",
                    0.0,
                    1.0,
                    json!({
                        "range_start_seconds": 0.001, "range_end_seconds": 0.002,
                        "on_end": "loop", "speed": 0.75
                    }),
                )],
            ),
            tone(),
            1_000,
            200,
        ),
        mix_fixture(
            "a reversed loop",
            root(
                main(),
                vec![audio_clip(
                    "clip",
                    "tone",
                    0.0,
                    1.0,
                    json!({
                        "range_end_seconds": 0.001, "on_end": "loop",
                        "reverse": true, "speed": 1.25
                    }),
                )],
            ),
            tone(),
            1_000,
            200,
        ),
        mix_fixture(
            "pans by equal power",
            root(
                main(),
                vec![
                    audio_clip("left", "tone", 0.0, 1.0, json!({ "pan": -0.5 })),
                    audio_clip("right", "tone", 0.0, 1.0, json!({ "pan": 1, "gain": 0.5 })),
                ],
            ),
            tone(),
            1_000,
            16,
        ),
        mix_fixture(
            "a template plays at its placement",
            templated(placed("p", "burst", json!({ "start_frame": 10 }))),
            tone(),
            39_000,
            2_000,
        ),
        mix_fixture(
            "a looped range cuts and restarts its template",
            templated(placed(
                "p",
                "burst",
                json!({ "range_start_frame": 10, "range_end_frame": 20, "on_end": "loop" }),
            )),
            tone(),
            15_600,
            1_000,
        ),
        mix_fixture(
            "a placement fades what it places, nested",
            templated(placed(
                "p",
                "outer",
                json!({
                    "start_frame": 2, "gain": 0.5, "fade_in_seconds": 0.75,
                    "fade_out_seconds": 0.25, "duration_frames": 30
                }),
            )),
            tone(),
            30_000,
            30_000,
        ),
    ]
}

/// The render's mix of a case, interleaved, and the preview's mixer holding the case's sources.
fn both_mixers(case: &MixCase) -> (Vec<f32>, PlanMixer) {
    let composition = composition(&case.document);
    let provider = TestProvider::default();
    let mut preview = PlanMixer::default();
    preview.set_plan(preview_plan(&composition, None).unwrap());
    for (id, pattern, frames) in &case.sources {
        let frame = |frame: usize| pattern[frame % pattern.len()];
        let channel = |index: usize| (0..*frames).map(|at| frame(at)[index]).collect();
        provider.set(
            id,
            id,
            AudioBuffer::from_channels(vec![channel(0), channel(1)]),
        );
        preview.set_source(id.to_string(), (0..*frames).flat_map(frame).collect());
    }
    let rendered = AudioMixer::new(&composition, &provider)
        .mix_range(case.start_sample, case.frames)
        .unwrap()
        .interleaved_f32();
    (rendered, preview)
}

fn assert_same_mix(actual: &[f32], expected: &[f32], what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}");
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert!(
            (actual - expected).abs() < 1e-6,
            "{what}: sample {index} is {actual}, not {expected}"
        );
    }
}

/// The preview plans the whole timeline once and mixes it from sources held whole, in whatever
/// pieces playback asks for, and the render plans and reads each range it mixes.
#[test]
fn the_preview_mixer_matches_the_render_mixer() {
    for case in mix_fixtures() {
        let (rendered, preview) = both_mixers(&case);
        assert!(
            rendered.iter().any(|sample| *sample != 0.0) || case.name.contains("silent"),
            "{} sounds",
            case.name
        );
        let (start, frames) = (case.start_sample, case.frames);
        assert_same_mix(&preview.mix(start, frames), &rendered, case.name);
        let half = frames / 2;
        let split = preview.mix_pieces(
            &[
                [half as u64, start + half as u64, (frames - half) as u64],
                [0, start, half as u64],
            ],
            frames,
        );
        assert_same_mix(&split, &rendered, &format!("{} in two pieces", case.name));
    }
}

#[test]
fn the_preview_mixer_keeps_an_unchanged_plan_and_silences_a_removed_source() {
    let case = &mix_fixtures()[0];
    let (rendered, mut preview) = both_mixers(case);
    let plan = preview.plan().clone();
    assert!(!preview.set_plan(plan));
    assert_same_mix(
        &preview.mix(case.start_sample, case.frames),
        &rendered,
        case.name,
    );
    preview.remove_source("tone");
    assert!(
        preview
            .mix(case.start_sample, case.frames)
            .iter()
            .all(|sample| *sample == 0.0)
    );
    assert!(preview.set_plan(AudioPlan::default()));
}

/// A preview mixer playing `plan` that holds of each source, by its name and length, only the
/// windows it names, read through `frame`.
fn windowed_mixer(
    plan: AudioPlan,
    sources: &[(&str, usize)],
    frame: impl Fn(&str, usize) -> [f32; 2],
) -> PlanMixer {
    let mut preview = PlanMixer::default();
    preview.set_plan(plan);
    for &(id, frames) in sources {
        preview.open_source(id.to_string(), frames as u64);
        for [start, end] in preview.missing_windows(id) {
            assert!(
                end as usize <= frames,
                "{id} wants [{start}, {end}) past its end"
            );
            let samples = (start as usize..end as usize).flat_map(|at| frame(id, at));
            assert!(preview.add_window(id, start, end, samples.collect()));
        }
        assert!(preview.missing_windows(id).is_empty(), "{id} is held");
    }
    preview
}

#[test]
fn the_preview_mixer_matches_the_render_from_only_the_windows_it_names() {
    for case in mix_fixtures() {
        let (rendered, whole) = both_mixers(&case);
        let sources: Vec<_> = (case.sources.iter())
            .map(|(id, _, frames)| (*id, *frames))
            .collect();
        let preview = windowed_mixer(whole.plan().clone(), &sources, |id, at| {
            let (_, pattern, _) = case.sources.iter().find(|(name, ..)| *name == id).unwrap();
            pattern[at % pattern.len()]
        });
        let mixed = preview.mix(case.start_sample, case.frames);
        assert_same_mix(&mixed, &rendered, case.name);
    }
}

/// A one-second clip from 40 s into a minute-long source holds about a second of it, however
/// the clip reads it, of a long loop too, and mixes as the render does.
#[test]
fn the_preview_holds_only_the_excerpt_a_clip_plays_of_a_long_source() {
    const LONG: usize = 60 * RATE;
    let frame = |at: usize| [(at % 997) as f32 / 2_048.0, -((at % 389) as f32) / 1_024.0];
    let channel = |index: usize| (0..LONG).map(|at| frame(at)[index]).collect();
    let provider = TestProvider::with(&[(
        "long",
        AudioBuffer::from_channels(vec![channel(0), channel(1)]),
    )]);
    let looped = json!({ "range_end_seconds": 59.0, "on_end": "loop" });
    for extra in [
        json!({}),
        json!({ "speed": 1.5 }),
        json!({ "reverse": true }),
        json!({ "reverse": true, "speed": 0.75, "range_end_seconds": 42.0 }),
        with(looped.clone(), json!({ "speed": 1.5 })),
        // Backwards from the end of the loop, whose first tap wraps round to its start.
        with(looped, json!({ "reverse": true, "speed": 0.75 })),
        json!({ "range_end_seconds": 40.3, "on_end": "loop", "speed": 0.5 }),
        json!({ "range_start_seconds": 59.5 }),
    ] {
        let extra = with(json!({ "range_start_seconds": 40.0 }), extra);
        let clip = audio_clip("c", "long", 0.5, 1.0, extra.clone());
        let document = document(30.0, 60, Some(audio(vec![clip])), json!({}), vec![]);
        let composition = composition(&document);
        let [left, right] = mix_stereo(&composition, &provider, 0, 2 * RATE, 2 * RATE);
        let rendered: Vec<f32> = left
            .into_iter()
            .zip(right)
            .flat_map(<[f32; 2]>::from)
            .collect();
        let plan = preview_plan(&composition, None).unwrap();
        let preview = windowed_mixer(plan, &[("long", LONG)], |_, at| frame(at));
        assert!(
            preview.held_frames("long") < 2 * RATE,
            "{extra} holds {} frames",
            preview.held_frames("long")
        );
        assert_same_mix(&preview.mix(0, 2 * RATE), &rendered, &extra.to_string());
    }
}

/// What an earlier plan's windows held plays on until the new plan's windows replace it, so a
/// trim moved again and again, or shortened, holds one window, and a plan that reads none of a
/// source holds nothing of it.
#[test]
fn new_windows_replace_those_they_overlap() {
    let plan = |range_start: f64, seconds: f64| {
        let extra = json!({ "range_start_seconds": range_start });
        let clip = audio_clip("c", "long", 0.0, seconds, extra);
        let document = document(30.0, 30, Some(audio(vec![clip])), json!({}), vec![]);
        preview_plan(&composition(&document), None).unwrap()
    };
    let fill = |preview: &mut PlanMixer| {
        let [[start, end]] = preview.missing_windows("long")[..] else {
            panic!("one window");
        };
        let samples = vec![0.5; 2 * (end - start) as usize];
        assert!(preview.add_window("long", start, end, samples));
        assert!(preview.missing_windows("long").is_empty());
    };
    let mut preview = windowed_mixer(plan(40.0, 1.0), &[("long", 60 * RATE)], |_, _| [0.5, 0.5]);
    let one = preview.held_frames("long");
    for step in 1..=5 {
        assert!(preview.set_plan(plan(40.0 + f64::from(step) * 0.1, 1.0)));
        assert_eq!(preview.held_frames("long"), one, "the last window plays on");
        assert!(
            !preview.add_window("long", 0, 100, vec![0.0; 200]),
            "not read"
        );
        fill(&mut preview);
        assert_eq!(preview.held_frames("long"), one);
    }

    assert!(preview.set_plan(plan(40.2, 0.25)));
    fill(&mut preview);
    assert!(preview.held_frames("long") < one / 2);

    assert!(preview.set_plan(plan(10.0, 1.0)));
    assert_eq!(preview.held_frames("long"), 0);
    assert_eq!(preview.source_frames("long"), Some(60 * RATE as u64));

    assert!(preview.set_plan(plan(70.0, 1.0)));
    assert!(preview.missing_windows("long").is_empty(), "past its end");
}
