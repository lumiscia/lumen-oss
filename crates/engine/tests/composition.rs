//! What needs no GPU device: the graphs a composition refuses to build from, and the media it
//! predicts a frame needs.

use lumen_engine::expr::{Expression, ExpressionContext, ExpressionValue};
use lumen_engine::{
    composition::{Composition, CompositionBuilder, RenderSettings, TimelineSettings},
    error::{GraphValidationError, LumenError},
    graph::{Connection, Graph},
    media::{
        AssetKind, CpuMediaFrame, ImageMetadata, ImageResolver, MediaFrame, MediaIdentity,
        MediaResolver, MediaStore, ResolvedMedia, VideoFrameResolver, VideoMetadata,
        collect_frame_requirements,
    },
    node::{
        Deferred, Node, NodeId, NodeKind, OutputPort,
        compositing::{merge::Merge, multimerge::Multimerge},
        media_output::MediaOutput,
        processing::{blur::Blur, exposure::Exposure, opacity::Opacity, time_remap::TimeRemap},
        source::background::Background,
        source::media_in::{MediaIn, MediaInParamsDelegate},
    },
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

/// A one-frame scene of `nodes` on a `width` by `height` canvas. A node's `in` maps each input
/// port to a node id, or to an array of them for a variadic port, and the last node feeds the
/// output.
fn scene((width, height): (u32, u32), nodes: Value) -> Composition {
    let Value::Array(mut nodes) = nodes else {
        panic!("scene nodes must be an array");
    };
    let mut connections = Vec::new();
    for node in &mut nodes {
        let id = node["id"].clone();
        let Some(inputs) = node.as_object_mut().and_then(|node| node.remove("in")) else {
            continue;
        };
        for (port, from) in inputs.as_object().expect("`in` must map ports to node ids") {
            let sources = from
                .as_array()
                .map_or(std::slice::from_ref(from), Vec::as_slice);
            for source in sources {
                connections.push(json!({ "from_node": source, "to_node": id, "to_port": port }));
            }
        }
    }
    let last = nodes.last().expect("scene needs a node")["id"].clone();
    nodes.push(json!({ "id": 9999, "type": "media_output" }));
    connections.push(json!({ "from_node": last, "to_node": 9999, "to_port": "source" }));
    lumen_engine::json::parse_value(&json!({
        "timeline": { "fps": 24, "duration_frames": 12 },
        "render_settings": { "width": width, "height": height },
        "nodes": nodes,
        "connections": connections,
    }))
    .unwrap_or_else(|error| panic!("scene does not parse: {error:#}"))
}

fn solid(id: u64, color: [u8; 4]) -> Value {
    json!({ "id": id, "type": "background", "params": {
        "paint": color, "width": 8, "height": 4
    } })
}

/// Uniform buffers bound by the passes compiled for `node`, whose labels carry its id.
#[derive(Debug, Clone)]
struct TestMediaStore {
    id: String,
    frame: Arc<CpuMediaFrame>,
}

impl TestMediaStore {
    fn image(id: &str, width: u32, height: u32) -> Self {
        Self {
            id: id.to_string(),
            frame: Arc::new(CpuMediaFrame {
                rgba: Arc::new(vec![255; width as usize * height as usize * 4]),
                width,
                height,
                row_bytes: width as usize * 4,
            }),
        }
    }
}

impl MediaStore for TestMediaStore {
    fn resolve(
        &self,
        source: &str,
        _: AssetKind,
    ) -> Result<ResolvedMedia, lumen_engine::error::MediaError> {
        (source == self.id)
            .then(|| {
                ResolvedMedia::new(
                    MediaIdentity::of_key(&self.id),
                    MediaResolver::Image(Box::new(self.clone())),
                )
            })
            .ok_or_else(|| {
                lumen_engine::error::MediaError::source_not_found(source, "not the test image")
            })
    }
}

impl ImageResolver for TestMediaStore {
    fn metadata(&self) -> ImageMetadata {
        ImageMetadata {
            width: self.frame.width,
            height: self.frame.height,
        }
    }

    fn frame(&self) -> Result<MediaFrame, lumen_engine::error::MediaError> {
        Ok(MediaFrame::CpuRgba(Arc::clone(&self.frame)))
    }
}

/// `video` as the source `clip`.
fn clip(video: impl VideoFrameResolver + 'static) -> ResolvedMedia {
    ResolvedMedia::new(
        MediaIdentity::of_key("clip"),
        MediaResolver::Video(Box::new(video)),
    )
}

fn build(graph: Graph) -> Result<Composition, Vec<LumenError>> {
    CompositionBuilder::new(
        graph,
        TimelineSettings {
            fps: 30.0,
            duration_frames: 1,
        },
        RenderSettings {
            width: 100,
            height: 100,
        },
    )
    .build()
}

fn build_errors(graph: Graph) -> Vec<LumenError> {
    build(graph).expect_err("invalid graph must be rejected before compilation")
}

fn assert_cycle_rejected_at_build(graph: Graph) {
    assert!(matches!(
        build_errors(graph).as_slice(),
        [LumenError::GraphValidation(
            GraphValidationError::Cycle { .. }
        )]
    ));
}

#[test]
fn a_cycle_error_prints_the_cycle_and_not_the_nodes_it_feeds() {
    let blur = |id, source| {
        NodeKind::Blur(Box::new(Blur {
            id: NodeId::new(id),
            params: Default::default(),
            source: Some(NodeId::new(source).into()),
        }))
    };
    let mut graph = Graph::new();
    for node in [blur(1, 3), blur(3, 1), blur(4, 3)] {
        graph.nodes.insert(node.id(), node);
    }
    let errors = build_errors(graph);
    assert!(
        errors
            .iter()
            .any(|error| error.to_string() == "graph contains a cycle: 1 -> 3 -> 1"),
        "{errors:?}"
    );
}

#[test]
fn a_missing_input_node_is_not_reported_as_a_cycle() {
    let mut graph = Graph::new();
    let output = NodeId::new(1);
    graph.nodes.insert(
        output,
        NodeKind::MediaOutput(Box::new(MediaOutput {
            id: output,
            source: Some(NodeId::new(999).into()),
        })),
    );
    assert!(matches!(
        build_errors(graph).as_slice(),
        [LumenError::GraphValidation(
            GraphValidationError::MissingSourceNode { at }
        )] if at.node == Some(NodeId::new(999))
    ));
}

#[test]
fn cycles_are_rejected_at_build() {
    let first = NodeId::new(1);
    let second = NodeId::new(2);
    let output = NodeId::new(3);
    let connection = |from, to| Connection {
        from_node: from,
        from_port: OutputPort::DEFAULT,
        to_node: to,
        to_port: "source".to_string(),
    };
    let exposure = |id, source: NodeId| {
        NodeKind::Exposure(Box::new(Exposure {
            id,
            source: Some(source.into()),
            ..Exposure::default()
        }))
    };
    let media_output = || {
        NodeKind::MediaOutput(Box::new(MediaOutput {
            id: output,
            source: Some(first.into()),
        }))
    };

    // Connections written into the inputs.
    let mut graph = Graph::new();
    for id in [first, second] {
        graph.nodes.insert(
            id,
            NodeKind::Exposure(Box::new(Exposure {
                id,
                ..Exposure::default()
            })),
        );
    }
    graph.nodes.insert(
        output,
        NodeKind::MediaOutput(Box::new(MediaOutput {
            id: output,
            ..MediaOutput::default()
        })),
    );
    for edge in [
        connection(first, second),
        connection(second, first),
        connection(first, output),
    ] {
        graph.connect(edge).unwrap();
    }
    assert_cycle_rejected_at_build(graph);

    // Nodes built directly carry their inputs.
    let mut graph = Graph::new();
    graph.nodes.insert(first, exposure(first, second));
    graph.nodes.insert(second, exposure(second, first));
    graph.nodes.insert(output, media_output());
    assert_cycle_rejected_at_build(graph);

    let mut graph = Graph::new();
    graph.nodes.insert(
        first,
        NodeKind::TimeRemap(Box::new(TimeRemap {
            id: first,
            source: Some(first.into()),
            ..TimeRemap::default()
        })),
    );
    graph.nodes.insert(output, media_output());
    assert_cycle_rejected_at_build(graph);

    // A node stored under another node's id would hide a cycle from the edges.
    let mut graph = Graph::new();
    graph.nodes.insert(
        first,
        NodeKind::TimeRemap(Box::new(TimeRemap {
            id: second,
            source: Some(first.into()),
            ..TimeRemap::default()
        })),
    );
    graph.nodes.insert(output, media_output());
    assert!(build_errors(graph).iter().any(|error| matches!(
        error,
        LumenError::GraphValidation(GraphValidationError::NodeIdMismatch { .. })
    )));
}

#[test]
fn a_missing_required_input_is_named() {
    let output = NodeId::new(1);
    let mut graph = Graph::new();
    graph.nodes.insert(
        output,
        NodeKind::MediaOutput(Box::new(MediaOutput {
            id: output,
            ..MediaOutput::default()
        })),
    );
    let errors = build_errors(graph);
    assert!(
        errors
            .iter()
            .any(|error| error.to_string() == "node 1 is missing required input `source`"),
        "{errors:?}"
    );
}

#[test]
fn a_second_connection_to_a_single_input_is_rejected_and_a_variadic_input_appends() {
    let (first, second, merge) = (NodeId::new(1), NodeId::new(2), NodeId::new(3));
    let connect = |graph: &mut Graph, from_node, to_port: &str| {
        graph.connect(Connection {
            from_node,
            from_port: OutputPort::DEFAULT,
            to_node: merge,
            to_port: to_port.to_string(),
        })
    };
    let mut graph = Graph::new();
    for id in [first, second] {
        graph.nodes.insert(
            id,
            NodeKind::Background(Box::new(Background {
                id,
                ..Background::default()
            })),
        );
    }
    graph.nodes.insert(
        merge,
        NodeKind::Merge(Box::new(Merge {
            id: merge,
            ..Merge::default()
        })),
    );
    connect(&mut graph, first, "base").unwrap();
    let error = connect(&mut graph, second, "base").unwrap_err();
    assert_eq!(
        error.to_string(),
        "input `base` of node 3 is already connected"
    );

    let multi = NodeId::new(4);
    graph.nodes.insert(
        multi,
        NodeKind::Multimerge(Box::new(Multimerge {
            id: multi,
            ..Multimerge::default()
        })),
    );
    for from_node in [first, second] {
        graph
            .connect(Connection {
                from_node,
                from_port: OutputPort::DEFAULT,
                to_node: multi,
                to_port: "layers".to_string(),
            })
            .unwrap();
    }
}

#[test]
fn media_prediction_follows_direct_ports() {
    let (media, opacity, output) = (NodeId::new(1), NodeId::new(2), NodeId::new(3));
    let mut graph = Graph::new();
    graph.nodes.insert(
        media,
        NodeKind::MediaIn(Box::new(MediaIn {
            id: media,
            params: MediaInParamsDelegate {
                source: Deferred::value("plate".to_string()),
                ..Default::default()
            },
        })),
    );
    graph.nodes.insert(
        opacity,
        NodeKind::Opacity(Box::new(Opacity {
            id: opacity,
            source: Some(NodeId::new(1).into()),
            ..Opacity::default()
        })),
    );
    graph.nodes.insert(
        output,
        NodeKind::MediaOutput(Box::new(MediaOutput {
            id: output,
            source: Some(NodeId::new(2).into()),
        })),
    );
    let composition = build(graph).unwrap_or_else(|errors| panic!("{errors:?}"));

    let requirements =
        collect_frame_requirements(&composition, &TestMediaStore::image("plate", 8, 4), 0).unwrap();

    assert_eq!(requirements.images, vec!["plate"]);
    assert!(requirements.videos.is_empty());
}

#[test]
fn media_prediction_visits_shared_inputs_once() {
    #[derive(Debug, Default)]
    struct CountingStore(AtomicUsize);
    impl MediaStore for CountingStore {
        fn resolve(
            &self,
            _: &str,
            _: AssetKind,
        ) -> Result<ResolvedMedia, lumen_engine::error::MediaError> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(clip(OneFrameVideo))
        }
    }
    struct OneFrameVideo;
    impl VideoFrameResolver for OneFrameVideo {
        fn metadata(&self) -> VideoMetadata {
            VideoMetadata {
                width: 8,
                height: 4,
                frame_count: 1,
                fps: 24.0,
            }
        }
        fn frame(&self, _: u32) -> Result<MediaFrame, lumen_engine::error::MediaError> {
            unreachable!("prediction reads no frames")
        }
    }

    // Each merge reads the one below it twice, so a walk without memory reaches the clip 16 times.
    let mut nodes = vec![
        json!({ "id": 1, "type": "media_in", "params": { "kind": "video", "source": "clip" } }),
    ];
    for level in 1..=4u64 {
        nodes.push(json!({
            "id": level + 1, "type": "merge", "in": { "base": level, "overlay": level }
        }));
    }
    let store = CountingStore::default();

    collect_frame_requirements(&scene((8, 4), json!(nodes)), &store, 0).unwrap();

    assert_eq!(store.0.load(Ordering::Relaxed), 1);
}

#[test]
fn media_prediction_follows_a_videos_range_and_on_end() {
    #[derive(Debug)]
    struct TenFrameStore;
    impl MediaStore for TenFrameStore {
        fn resolve(
            &self,
            _: &str,
            _: AssetKind,
        ) -> Result<ResolvedMedia, lumen_engine::error::MediaError> {
            Ok(clip(TenFrameVideo))
        }
    }
    struct TenFrameVideo;
    impl VideoFrameResolver for TenFrameVideo {
        fn metadata(&self) -> VideoMetadata {
            VideoMetadata {
                width: 8,
                height: 4,
                frame_count: 10,
                fps: 24.0,
            }
        }
        fn frame(&self, _: u32) -> Result<MediaFrame, lumen_engine::error::MediaError> {
            unreachable!("prediction reads no frames")
        }
    }

    let predicted = |params: Value, frame: u32| {
        let mut params = params.as_object().unwrap().clone();
        params.insert("kind".into(), json!("video"));
        params.insert("source".into(), json!("clip"));
        let composition = scene(
            (8, 4),
            json!([{ "id": 1, "type": "media_in", "params": params }]),
        );
        collect_frame_requirements(&composition, &TenFrameStore, frame).map(|requirements| {
            requirements
                .videos
                .into_iter()
                .flat_map(|video| video.frames)
                .collect::<Vec<_>>()
        })
    };

    // The end is the first frame past the range, and a start alone plays to the source's end.
    let range =
        |start: u32, end: u32| json!({ "range_start_frame": start, "range_end_frame": end });
    let with = |mut params: Value, key: &str, value: Value| {
        params[key] = value;
        params
    };
    for (params, frame, expected) in [
        (with(range(4, 7), "on_end", json!("loop")), 3, vec![4]),
        (range(4, 7), 9, vec![6]),
        (json!({ "range_start_frame": 4 }), 9, vec![9]),
        (with(range(0, 3), "on_end", json!("ping_pong")), 3, vec![1]),
        (with(range(4, 7), "reverse", json!(true)), 0, vec![6]),
        (with(range(4, 7), "on_end", json!("hide")), 3, vec![]),
        (json!({ "on_end": "=2" }), 12, vec![2]),
    ] {
        assert_eq!(
            predicted(params.clone(), frame).unwrap(),
            expected,
            "{params} at {frame}"
        );
    }

    let error = predicted(json!({ "range_start_frame": 12 }), 0).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("media_in range 12.. holds none of the 10 frames of clip"),
        "{error}"
    );
}

#[test]
fn a_video_in_a_template_at_another_rate_keeps_its_frames() {
    #[derive(Debug)]
    struct Store;
    impl MediaStore for Store {
        fn resolve(
            &self,
            _: &str,
            _: AssetKind,
        ) -> Result<ResolvedMedia, lumen_engine::error::MediaError> {
            Ok(clip(Video))
        }
    }
    struct Video;
    impl VideoFrameResolver for Video {
        fn metadata(&self) -> VideoMetadata {
            VideoMetadata {
                width: 8,
                height: 4,
                frame_count: 1000,
                fps: 24.0,
            }
        }
        fn frame(&self, _: u32) -> Result<MediaFrame, lumen_engine::error::MediaError> {
            unreachable!("prediction reads no frames")
        }
    }

    // A 24 fps video in a film-rate template, played on a 24 fps timeline.
    for template_fps in [24_000.0 / 1001.0, 23.976] {
        let composition = lumen_engine::json::parse_value(&json!({
            "timeline": { "fps": 24, "duration_frames": 1000 },
            "render_settings": { "width": 8, "height": 4 },
            "compositions": { "card": {
                "timeline": { "fps": template_fps, "duration_frames": 1000 },
                "nodes": [
                    { "id": 1, "type": "media_in", "params": { "kind": "video", "source": "clip" } },
                    { "id": 2, "type": "media_output" }
                ],
                "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
            }},
            "nodes": [
                { "id": 1, "type": "clip", "params": { "composition": "card" } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        }))
        .unwrap();
        for frame in 0..240 {
            let requirements = collect_frame_requirements(&composition, &Store, frame).unwrap();
            assert_eq!(
                requirements.videos[0].frames,
                [frame],
                "{template_fps} fps template, frame {frame}"
            );
        }
    }
}

#[test]
fn a_time_remap_maps_whole_frames_of_an_ntsc_video_exactly() {
    #[derive(Debug)]
    struct Store;
    impl MediaStore for Store {
        fn resolve(
            &self,
            _: &str,
            _: AssetKind,
        ) -> Result<ResolvedMedia, lumen_engine::error::MediaError> {
            Ok(clip(Video))
        }
    }
    struct Video;
    impl VideoFrameResolver for Video {
        fn metadata(&self) -> VideoMetadata {
            VideoMetadata {
                width: 8,
                height: 4,
                frame_count: 10_000,
                fps: 30_000.0 / 1001.0,
            }
        }
        fn frame(&self, _: u32) -> Result<MediaFrame, lumen_engine::error::MediaError> {
            unreachable!("prediction reads no frames")
        }
    }

    // A 29.97 fps video on a 24 fps timeline is 1250 of its frames per 1001 of the timeline's.
    let remapped = |frame: &str| {
        let composition = lumen_engine::json::parse_value(&json!({
            "timeline": { "fps": 24, "duration_frames": 2000 },
            "render_settings": { "width": 8, "height": 4 },
            "nodes": [
                { "id": 1, "type": "media_in", "params": { "kind": "video", "source": "clip" } },
                { "id": 2, "type": "time_remap", "params": { "frame": frame } },
                { "id": 3, "type": "media_output" }
            ],
            "connections": [
                { "from_node": 1, "to_node": 2, "to_port": "source" },
                { "from_node": 2, "to_node": 3, "to_port": "source" }
            ]
        }))
        .unwrap();
        move |frame: u32| {
            let requirements = collect_frame_requirements(&composition, &Store, frame).unwrap();
            requirements.videos[0].frames[0]
        }
    };
    let double = remapped("=frame * 2");
    let half = remapped("=frame / 2");
    let decimal = remapped("=frame * 0.7");
    for frame in 0..2000 {
        let exact = |num: u64, den: u64| (u64::from(frame) * num * 1250 / (den * 1001)) as u32;
        assert_eq!(double(frame), exact(2, 1), "frame * 2 at {frame}");
        assert_eq!(half(frame), exact(1, 2), "frame / 2 at {frame}");
        assert_eq!(decimal(frame), exact(7, 10), "frame * 0.7 at {frame}");
    }
}

#[cfg(feature = "3d")]
#[test]
fn media_prediction_sees_a_video_shown_on_an_image_plane() {
    #[derive(Debug)]
    struct Store;
    impl MediaStore for Store {
        fn resolve(
            &self,
            _: &str,
            _: AssetKind,
        ) -> Result<ResolvedMedia, lumen_engine::error::MediaError> {
            Ok(clip(Video))
        }
    }
    struct Video;
    impl VideoFrameResolver for Video {
        fn metadata(&self) -> VideoMetadata {
            VideoMetadata {
                width: 8,
                height: 4,
                frame_count: 10,
                fps: 24.0,
            }
        }
        fn frame(&self, _: u32) -> Result<MediaFrame, lumen_engine::error::MediaError> {
            unreachable!("prediction reads no frames")
        }
    }

    let composition = scene(
        (8, 4),
        json!([
            { "id": 1, "type": "media_in", "params": { "kind": "video", "source": "clip" } },
            { "id": 2, "type": "image_plane_3d", "in": { "source": 1 } },
            { "id": 3, "type": "merge_3d", "in": { "objects": [2] } },
            { "id": 4, "type": "render_3d", "in": { "scene": 3 } },
        ]),
    );

    let requirements = collect_frame_requirements(&composition, &Store, 5).unwrap();

    assert_eq!(requirements.videos.len(), 1);
    assert_eq!(requirements.videos[0].frames, [5]);
}

#[test]
fn color_grade_interpolation_is_a_sampling_name() {
    let load = |value: Value| {
        lumen_engine::json::parse_value(&json!({
            "timeline": { "fps": 24, "duration_frames": 12 },
            "render_settings": { "width": 8, "height": 4 },
            "nodes": [
                solid(1, [255, 0, 0, 255]),
                { "id": 2, "type": "color_grade", "params": { "interpolation": value } },
                { "id": 3, "type": "media_output" },
            ],
            "connections": [
                { "from_node": 1, "to_node": 2, "to_port": "source" },
                { "from_node": 2, "to_node": 3, "to_port": "source" },
            ],
        }))
    };
    load(json!("nearest")).unwrap();
    for value in [json!(0), json!("cubic")] {
        assert!(load(value.clone()).is_err(), "{value}");
    }
}

#[test]
fn a_vector_written_as_a_literal_keeps_its_components_exactly() {
    let composition = lumen_engine::json::parse(
        r#"{
            "timeline": { "fps": 24, "duration_frames": 12 },
            "render_settings": { "width": 8, "height": 4 },
            "nodes": [
                { "id": 1, "type": "shape_2d", "params": { "position": [0.9999999999999999, 0] } },
                { "id": 3, "type": "fill_2d" },
                { "id": 4, "type": "render_2d" },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [
                { "from_node": 1, "to_node": 3, "to_port": "geometry" },
                { "from_node": 3, "to_node": 4, "to_port": "drawing" },
                { "from_node": 4, "to_node": 2, "to_port": "source" }
            ]
        }"#,
    )
    .unwrap();
    let ctx = ExpressionContext {
        fps: composition.timeline().fps,
        graph: Some(composition.graph()),
        ..Default::default()
    };
    let equal = Expression::parse("if(node(1, 'position') == vec2(0.9999999999999999, 0), 1, 0)")
        .unwrap()
        .evaluate(&ctx)
        .unwrap();
    assert_eq!(equal, ExpressionValue::Number(1.0));
}
