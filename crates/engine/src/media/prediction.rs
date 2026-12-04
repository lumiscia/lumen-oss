use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::Serialize;

use crate::{
    composition::Composition,
    error::{LumenError, MediaError},
    expr::ExpressionContext,
    node::{NodeId, NodeKind, source::media_in},
    scope::{FrameTime, MAX_GRAPH_DEPTH, Routed, Scope, nests},
};

use super::MediaStore;

/// The images and video frames one frame of the composition reads.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[cfg_attr(feature = "metadata", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FrameRequirements {
    /// The ids of the images, in order and without repeats.
    pub images: Vec<String>,
    pub videos: Vec<VideoFrameRequirement>,
}

/// The frames of one video stream a frame reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "metadata", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VideoFrameRequirement {
    pub stream_id: String,
    /// The frame numbers in the video, ascending.
    pub frames: Vec<u32>,
}

#[derive(Debug, Clone, Default)]
struct RenderRequirements {
    images: BTreeSet<String>,
    videos: BTreeMap<String, BTreeSet<u32>>,
}

impl RenderRequirements {
    fn add_image(&mut self, image_id: impl Into<String>) {
        self.images.insert(image_id.into());
    }

    fn add_video_frame(&mut self, stream_id: impl Into<String>, frame: u32) {
        self.videos
            .entry(stream_id.into())
            .or_default()
            .insert(frame);
    }
}

impl From<RenderRequirements> for FrameRequirements {
    fn from(value: RenderRequirements) -> Self {
        Self {
            images: value.images.into_iter().collect(),
            videos: value
                .videos
                .into_iter()
                .map(|(stream_id, frames)| VideoFrameRequirement {
                    stream_id,
                    frames: frames.into_iter().collect(),
                })
                .collect(),
        }
    }
}

pub fn collect_frame_requirements<M: MediaStore>(
    composition: &Composition,
    media_store: &M,
    frame: u32,
) -> Result<FrameRequirements, LumenError> {
    tracing::trace!(target: "lumen_media", frame, "collect frame requirements");
    let scope = Scope::root(composition);
    let output = scope.output;
    let mut walk = Walk::default();
    let context = RequirementContext {
        scope,
        media_store,
        frame: f64::from(frame).into(),
        instances: Vec::new(),
        sampling: false,
        depth: 0,
    };
    let mut pending = vec![(output, context)];
    while let Some((node_id, context)) = pending.pop() {
        context.collect_node(node_id, &mut walk, &mut pending)?;
    }
    let requirements = FrameRequirements::from(walk.requirements);
    tracing::trace!(
        target: "lumen_media",
        frame,
        images = requirements.images.len(),
        videos = requirements.videos.len(),
        "collected frame requirements"
    );
    Ok(requirements)
}

/// What a traversal has gathered and visited. The time remaps, clips and `motion_blur` samples
/// above a node determine its scope and frame, so reaching a node again by the same path at the
/// same frame requires nothing new.
#[derive(Default)]
struct Walk {
    requirements: RenderRequirements,
    visited: HashSet<(NodeId, Vec<NodeId>, u64)>,
}

struct RequirementContext<'a, M: MediaStore> {
    scope: Scope<'a>,
    media_store: &'a M,
    frame: FrameTime,
    /// The time remaps, clips and sampling `motion_blur`s the node is read through.
    instances: Vec<NodeId>,
    /// Inside a `motion_blur` that samples.
    sampling: bool,
    /// How many nodes that [`nests`] the traversal is inside, which recording limits the same way.
    depth: u32,
}

impl<'a, M: MediaStore> RequirementContext<'a, M> {
    /// Gathers what `node_id` requires itself, and leaves the inputs it reads on `pending`, first
    /// on top.
    fn collect_node(
        &self,
        node_id: NodeId,
        walk: &mut Walk,
        pending: &mut Vec<(NodeId, Self)>,
    ) -> Result<(), LumenError> {
        if !walk.visited.insert((
            node_id,
            self.instances.clone(),
            self.frame.value().to_bits(),
        )) {
            return Ok(());
        }
        let Some(node) = self.scope.node(node_id) else {
            return Ok(());
        };
        let nests = nests(node);
        if nests && self.depth == MAX_GRAPH_DEPTH {
            return Err(self.scope.too_deep(node_id));
        }
        if let NodeKind::MediaIn(media_in_node) = node {
            return self
                .collect_media_in(media_in_node, &mut walk.requirements)
                .map_err(|error| {
                    crate::gpu::frame_graph::locate_media_failure(node, &self.scope, error)
                });
        }
        for Routed {
            input,
            frame,
            scope,
            instance,
        } in crate::scope::route(
            &self.scope,
            node,
            self.frame,
            Some(self.media_store),
            self.sampling,
        )?
        .into_iter()
        .rev()
        {
            let mut instances = self.instances.clone();
            instances.extend(instance);
            let context = RequirementContext {
                scope,
                media_store: self.media_store,
                frame,
                instances,
                sampling: self.sampling
                    || (instance.is_some() && matches!(node, NodeKind::MotionBlur(_))),
                depth: self.depth + u32::from(nests),
            };
            pending.push((input.node, context));
        }
        Ok(())
    }

    fn collect_media_in(
        &self,
        media_in_node: &media_in::MediaIn,
        collector: &mut RenderRequirements,
    ) -> Result<(), LumenError> {
        match media_in_node.resolve(&self.expr_context())? {
            media_in::MediaInKind::Image { image_id } => {
                tracing::trace!(
                    target: "lumen_media",
                    frame = self.frame.value(),
                    image_id = %image_id,
                    "require image"
                );
                collector.add_image(image_id);
            }
            media_in::MediaInKind::Video {
                stream_id,
                range,
                speed,
                loop_mode,
                ..
            } => {
                let (_, resolver) = super::resolve_as::<dyn super::VideoFrameResolver>(
                    self.media_store,
                    &stream_id,
                )?;
                let metadata = resolver.metadata();
                let source_frame = media_in::map_to_source_frame(
                    self.frame,
                    self.scope.scene.timeline.fps,
                    metadata.fps,
                    metadata.frame_count,
                    &range,
                    speed,
                    loop_mode,
                )
                .ok_or_else(|| MediaError::FrameOutOfRange {
                    media_source: stream_id.clone(),
                    frame: self.frame.value() as u32,
                    frame_count: metadata.frame_count,
                })?;
                tracing::trace!(
                    target: "lumen_media",
                    frame = self.frame.value(),
                    stream_id = %stream_id,
                    source_frame,
                    "require video frame"
                );
                collector.add_video_frame(stream_id, source_frame);
            }
        }

        Ok(())
    }

    fn expr_context(&self) -> ExpressionContext<'_> {
        self.scope.expr_context(self.frame, Some(self.media_store))
    }
}

#[cfg(all(test, feature = "metadata"))]
mod tests {
    use crate::{media::AssetKind, node::NodeKind};

    /// Prediction maps frames for `media_in` alone, from the one source its `resolve` reads. A
    /// node that declares another param reading images or videos, or a second such param on
    /// `media_in`, needs its own case in `collect_node`.
    #[test]
    fn media_in_source_is_the_only_param_that_reads_images_or_videos() {
        let readers: Vec<_> = NodeKind::schemas()
            .into_iter()
            .flat_map(|schema| {
                schema
                    .properties
                    .iter()
                    .filter(|property| {
                        property.media.is_some_and(|media| {
                            media.kinds.contains(&AssetKind::Image)
                                || media.kinds.contains(&AssetKind::Video)
                        })
                    })
                    .map(|property| (schema.kind, property.id))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(readers, [("media_in", "source")]);
    }
}
