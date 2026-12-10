use lumen_engine::node::source::text_content::TextContentDelegate;
use lumen_engine::node::vector::drawable::DrawablePlacementDelegate;
use lumen_engine::{
    composition::{Composition, CompositionBuilder},
    expr::Expression,
    graph::Graph,
    node::{
        Deferred, NodeId, NodeKind,
        compositing::merge::{Merge, MergeParamsDelegate},
        media_output::MediaOutput,
        source::{
            background::{Background, BackgroundParamsDelegate},
            text::{Text, TextDrawParamsDelegate, TextLayoutParamsDelegate, TextParamsDelegate},
        },
        vector::{
            drawing::{
                Fill2dParamsDelegate, Shape2d, Shape2dParamsDelegate, ShapeGeometryKind,
                Stroke2dParamsDelegate, Transform2dDelegate,
            },
            paint::Paint,
        },
    },
};

use super::{connect, insert_drawn, render_720p, timeline};
use crate::bench::CompositionFixture;

pub struct AnimatedShowcase;

impl CompositionFixture for AnimatedShowcase {
    fn name(&self) -> &'static str {
        "animated_showcase"
    }

    fn default_frames(&self, composition: &Composition) -> u32 {
        composition.timeline().duration_frames.min(180)
    }

    fn build(&self) -> Composition {
        let background = NodeId::new(1);
        let glow = NodeId::new(2);
        let card = NodeId::new(3);
        let headline = NodeId::new(4);
        let subhead = NodeId::new(5);
        let merge_bg_glow = NodeId::new(6);
        let merge_card = NodeId::new(7);
        let merge_headline = NodeId::new(8);
        let merge_subhead = NodeId::new(9);
        let output = NodeId::new(10);
        let mut graph = Graph::new();

        graph.nodes.insert(
            background,
            NodeKind::Background(Box::new(Background {
                id: background,
                params: BackgroundParamsDelegate {
                    paint: lumen_engine::node::vector::paint::PaintDelegate::from(
                        lumen_engine::node::vector::paint::Paint::solid([9, 17, 31, 255]),
                    ),
                    width: Deferred::value(1280),
                    height: Deferred::value(720),
                    paint_supersample: Deferred::value(true),
                },
            })),
        );
        let mut next_id = 11;
        let mut id = || {
            next_id += 1;
            NodeId::new(next_id - 1)
        };
        insert_drawn(
            &mut graph,
            glow,
            &mut id,
            |id| {
                NodeKind::Shape2d(Box::new(Shape2d {
                    id,
                    params: Shape2dParamsDelegate {
                        geometry_kind: ShapeGeometryKind::Ellipse.into(),
                        width: Deferred::value(620.0),
                        height: Deferred::value(620.0),
                        transform: Transform2dDelegate {
                            position: Deferred::value((760.0, -140.0)),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                }))
            },
            Fill2dParamsDelegate {
                paint: Paint::solid([37, 99, 235, 68]).into(),
                ..Default::default()
            },
            None,
        );
        insert_drawn(
            &mut graph,
            card,
            &mut id,
            |id| {
                NodeKind::Shape2d(Box::new(Shape2d {
                    id,
                    params: Shape2dParamsDelegate {
                        width: Deferred::value(860.0),
                        height: Deferred::value(310.0),
                        border_radius: Deferred::value(28.0),
                        transform: Transform2dDelegate {
                            position: Deferred::value((210.0, 190.0)),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                }))
            },
            Fill2dParamsDelegate {
                paint: Paint::solid([15, 27, 49, 255]).into(),
                ..Default::default()
            },
            Some(Stroke2dParamsDelegate {
                paint: Paint::solid([71, 85, 105, 255]).into(),
                width: Deferred::value(1.5),
                ..Default::default()
            }),
        );
        graph.nodes.insert(
            headline,
            NodeKind::Text(Box::new(Text {
                id: headline,
                params: TextParamsDelegate {
                    placement: DrawablePlacementDelegate {
                        position: Deferred::value((260.0, 255.0)),
                        ..Default::default()
                    },
                    layout: TextLayoutParamsDelegate {
                        content: TextContentDelegate::Text(Deferred::value(
                            "GPU-native previews.".to_string(),
                        )),
                        font_size: Deferred::value(42.0),
                        font_weight: Deferred::value(700),
                        max_width: Deferred::value(700.0),
                        ..Default::default()
                    },
                    draw: TextDrawParamsDelegate {
                        color: lumen_engine::node::vector::paint::Paint::solid([
                            248, 250, 252, 255,
                        ])
                        .into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            })),
        );
        graph.nodes.insert(
            subhead,
            NodeKind::Text(Box::new(Text {
                id: subhead,
                params: TextParamsDelegate {
                    placement: DrawablePlacementDelegate {
                        position: Deferred::value((260.0, 350.0)),
                        ..Default::default()
                    },
                    layout: TextLayoutParamsDelegate {
                        content: TextContentDelegate::Text(Deferred::value(
                            "Expressions update uniforms per frame.".to_string(),
                        )),
                        font_size: Deferred::value(21.0),
                        font_weight: Deferred::value(500),
                        max_width: Deferred::value(730.0),
                        ..Default::default()
                    },
                    draw: TextDrawParamsDelegate {
                        color: lumen_engine::node::vector::paint::Paint::solid([
                            148, 163, 184, 255,
                        ])
                        .into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            })),
        );

        let fade_in = Expression::parse("smoothstep(0, 24, frame)").unwrap();
        let card_in = Expression::parse("smoothstep(18, 48, frame)").unwrap();
        let headline_in = Expression::parse("smoothstep(22, 54, frame)").unwrap();
        let subhead_in = Expression::parse("smoothstep(30, 60, frame)").unwrap();

        graph.nodes.insert(
            merge_bg_glow,
            NodeKind::Merge(Box::new(Merge {
                id: merge_bg_glow,
                params: MergeParamsDelegate {
                    opacity: Deferred::Expr(Box::new(fade_in)),
                    ..Default::default()
                },
                ..Merge::default()
            })),
        );
        graph.nodes.insert(
            merge_card,
            NodeKind::Merge(Box::new(Merge {
                id: merge_card,
                params: MergeParamsDelegate {
                    opacity: Deferred::Expr(Box::new(card_in)),
                    ..Default::default()
                },
                ..Merge::default()
            })),
        );
        graph.nodes.insert(
            merge_headline,
            NodeKind::Merge(Box::new(Merge {
                id: merge_headline,
                params: MergeParamsDelegate {
                    opacity: Deferred::Expr(Box::new(headline_in)),
                    ..Default::default()
                },
                ..Merge::default()
            })),
        );
        graph.nodes.insert(
            merge_subhead,
            NodeKind::Merge(Box::new(Merge {
                id: merge_subhead,
                params: MergeParamsDelegate {
                    opacity: Deferred::Expr(Box::new(subhead_in)),
                    ..Default::default()
                },
                ..Merge::default()
            })),
        );
        graph.nodes.insert(
            output,
            NodeKind::MediaOutput(Box::new(MediaOutput {
                id: output,
                ..MediaOutput::default()
            })),
        );

        connect(&mut graph, background, merge_bg_glow, "base");
        connect(&mut graph, glow, merge_bg_glow, "overlay");
        connect(&mut graph, merge_bg_glow, merge_card, "base");
        connect(&mut graph, card, merge_card, "overlay");
        connect(&mut graph, merge_card, merge_headline, "base");
        connect(&mut graph, headline, merge_headline, "overlay");
        connect(&mut graph, merge_headline, merge_subhead, "base");
        connect(&mut graph, subhead, merge_subhead, "overlay");
        connect(&mut graph, merge_subhead, output, "source");

        CompositionBuilder::new(graph, timeline(30.0, 180), render_720p())
            .build()
            .expect("valid benchmark composition")
    }
}
