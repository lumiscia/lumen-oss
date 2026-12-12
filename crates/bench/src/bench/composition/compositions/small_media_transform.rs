use lumen_engine::{
    composition::{Composition, CompositionBuilder},
    graph::Graph,
    media::AssetKind,
    node::{
        Deferred, NodeId, NodeKind,
        media_output::MediaOutput,
        processing::{
            exposure::Exposure,
            transform::{Transform, TransformParamsDelegate},
        },
        source::media_in::{MediaIn, MediaInParamsDelegate},
    },
};

use super::{connect, render_1080p, timeline};
use crate::bench::{
    CompositionFixture,
    media::{BenchmarkMediaStore, InMemoryImage},
};

const MEDIA_ID: &str = "small-transform-input";
const MEDIA_WIDTH: u32 = 320;
const MEDIA_HEIGHT: u32 = 180;

pub struct SmallMediaTransform;
pub struct SmallMediaTransformExposure;

impl CompositionFixture for SmallMediaTransform {
    fn name(&self) -> &'static str {
        "small_media_transform"
    }

    fn build(&self) -> Composition {
        build_small_media_transform(false)
    }

    fn media_store(&self) -> BenchmarkMediaStore {
        small_media_store()
    }
}

impl CompositionFixture for SmallMediaTransformExposure {
    fn name(&self) -> &'static str {
        "small_media_transform_exposure"
    }

    fn build(&self) -> Composition {
        build_small_media_transform(true)
    }

    fn media_store(&self) -> BenchmarkMediaStore {
        small_media_store()
    }
}

fn build_small_media_transform(with_exposure: bool) -> Composition {
    let media = NodeId::new(1);
    let transform = NodeId::new(2);
    let exposure = NodeId::new(3);
    let output = NodeId::new(4);
    let mut graph = Graph::new();
    graph.nodes.insert(
        media,
        NodeKind::MediaIn(Box::new(MediaIn {
            id: media,
            params: MediaInParamsDelegate {
                source: Deferred::value(MEDIA_ID.to_string()),
                ..Default::default()
            },
            ..MediaIn::default()
        })),
    );
    graph.nodes.insert(
        transform,
        NodeKind::Transform(Box::new(Transform {
            id: transform,
            params: TransformParamsDelegate {
                translate_x: Deferred::value(800.0),
                translate_y: Deferred::value(450.0),
                ..Default::default()
            },
            ..Transform::default()
        })),
    );
    if with_exposure {
        graph.nodes.insert(
            exposure,
            NodeKind::Exposure(Box::new(Exposure {
                id: exposure,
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
    connect(&mut graph, media, transform, "source");
    let output_source = if with_exposure {
        connect(&mut graph, transform, exposure, "source");
        exposure
    } else {
        transform
    };
    connect(&mut graph, output_source, output, "source");

    let mut builder = CompositionBuilder::new(graph, timeline(30.0, 1_200), render_1080p());
    builder
        .assets
        .insert(MEDIA_ID.to_string(), AssetKind::Image);
    builder.build().expect("valid benchmark composition")
}

fn small_media_store() -> BenchmarkMediaStore {
    BenchmarkMediaStore::Image(InMemoryImage::checkerboard(
        MEDIA_ID,
        MEDIA_WIDTH,
        MEDIA_HEIGHT,
    ))
}

#[cfg(test)]
mod tests {
    use lumen_engine::{
        media::{ImageResolver, resolve_as},
        node::NodeKind,
    };

    use super::*;

    #[test]
    fn fixture_is_small_media_transformed_into_a_1080p_canvas() {
        let fixture = SmallMediaTransform;
        let composition = fixture.build();
        let media = fixture.media_store();

        assert_eq!(composition.render_settings().width, 1920);
        assert_eq!(composition.render_settings().height, 1080);
        let (_, resolver) = resolve_as::<dyn ImageResolver>(&media, MEDIA_ID).unwrap();
        assert_eq!(resolver.metadata().width, MEDIA_WIDTH);
        assert_eq!(resolver.metadata().height, MEDIA_HEIGHT);
        assert!(
            composition
                .graph()
                .nodes
                .values()
                .any(|node| matches!(node, NodeKind::Transform(_)))
        );
        let media_source_matches = composition.graph().nodes.values().any(|node| match node {
            NodeKind::MediaIn(node) => {
                matches!(&node.params.source, Deferred::Value(source) if source == MEDIA_ID)
            }
            _ => false,
        });
        assert!(media_source_matches);
    }

    #[test]
    fn exposure_fixture_adds_exactly_one_downstream_filter() {
        let direct = SmallMediaTransform.build();
        let filtered = SmallMediaTransformExposure.build();

        assert_eq!(
            (
                filtered.render_settings().width,
                filtered.render_settings().height,
            ),
            (
                direct.render_settings().width,
                direct.render_settings().height,
            )
        );
        assert_eq!(filtered.timeline().fps(), direct.timeline().fps());
        assert_eq!(
            filtered.timeline().duration_frames,
            direct.timeline().duration_frames
        );
        assert_eq!(filtered.graph().nodes.len(), direct.graph().nodes.len() + 1);
        assert!(
            !direct
                .graph()
                .nodes
                .values()
                .any(|node| matches!(node, NodeKind::Exposure(_)))
        );
        assert!(
            filtered
                .graph()
                .nodes
                .values()
                .any(|node| matches!(node, NodeKind::Exposure(_)))
        );
        let NodeKind::MediaOutput(direct_output) =
            direct.graph().nodes.get(&NodeId::new(4)).unwrap()
        else {
            panic!("expected direct media output")
        };
        let NodeKind::Exposure(filtered_exposure) =
            filtered.graph().nodes.get(&NodeId::new(3)).unwrap()
        else {
            panic!("expected downstream exposure")
        };
        let NodeKind::MediaOutput(filtered_output) =
            filtered.graph().nodes.get(&NodeId::new(4)).unwrap()
        else {
            panic!("expected filtered media output")
        };
        assert_eq!(direct_output.source, Some(NodeId::new(2).into()));
        assert_eq!(filtered_exposure.source, Some(NodeId::new(2).into()));
        assert_eq!(filtered_output.source, Some(NodeId::new(3).into()));
    }
}
