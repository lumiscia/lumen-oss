//! How deep recording a frame nests, found from the graphs alone.

use std::collections::{HashMap, VecDeque};

use crate::{
    composition::CompositionBuilder,
    error::{At, LumenError, RenderError},
    graph::Graph,
    node::{Node, NodeId, NodeKind, PortKind},
    scope::MAX_GRAPH_DEPTH,
};

/// A node of the root (`None`) or of the template it names.
type Key<'a> = (Option<&'a str>, NodeId);

/// The error for a node more than [`MAX_GRAPH_DEPTH`] counted nodes deep along every path from the
/// output through inputs, clips and the templates they play, counting the nodes recording recurses
/// into: every raster node and every clip. A render records each node once a frame, where it first
/// reaches it, so the shortest path is as shallow as it can be recorded. A render that records it
/// at all fails the same way.
pub(super) fn too_deep(composition: &CompositionBuilder) -> Option<LumenError> {
    let nesting = Nesting { composition };
    let output = (None, output(&composition.scene.graph)?);
    let mut depths: HashMap<Key<'_>, u32> = HashMap::from([(output, nesting.counts(output))]);
    let mut queue = VecDeque::from([output]);
    while let Some(key) = queue.pop_front() {
        let depth = depths[&key];
        for child in nesting.children(key) {
            let counts = nesting.counts(child);
            let child_depth = depth + counts;
            if depths
                .get(&child)
                .is_some_and(|&known| known <= child_depth)
            {
                continue;
            }
            depths.insert(child, child_depth);
            if counts == 0 {
                queue.push_front(child);
            } else {
                queue.push_back(child);
            }
        }
    }
    let (template, id) = depths
        .into_iter()
        .filter(|&(_, depth)| depth == MAX_GRAPH_DEPTH + 1)
        .map(|(key, _)| key)
        .min()?;
    Some(
        RenderError::TooDeeplyNested {
            at: At::node(id).in_template(template),
            limit: MAX_GRAPH_DEPTH,
        }
        .into(),
    )
}

struct Nesting<'a> {
    composition: &'a CompositionBuilder,
}

impl<'a> Nesting<'a> {
    fn graph(&self, template: Option<&str>) -> Option<&'a Graph> {
        match template {
            None => Some(&self.composition.scene.graph),
            Some(name) => self
                .composition
                .compositions
                .get(name)
                .map(|template| &template.scene.graph),
        }
    }

    fn node(&self, (template, id): Key<'a>) -> Option<&'a NodeKind> {
        self.graph(template)?.nodes.get(&id)
    }

    fn counts(&self, key: Key<'a>) -> u32 {
        match self.node(key) {
            Some(NodeKind::Clip(_)) => 1,
            Some(node) => u32::from(node.output_kind() == PortKind::Raster),
            None => 0,
        }
    }

    /// The nodes recording `key` may record inside it: its inputs, and what the template a clip
    /// plays outputs.
    fn children(&self, key: Key<'a>) -> Vec<Key<'a>> {
        let Some(node) = self.node(key) else {
            return Vec::new();
        };
        let mut children: Vec<Key<'a>> = node
            .input_ports()
            .into_iter()
            .flatten()
            .map(|input| (key.0, input.node))
            .collect();
        if let NodeKind::Clip(clip) = node
            && let Some(name) = clip.template_name()
            && let Some((name, template)) = self.composition.compositions.get_key_value(name)
            && let Some(id) = output(&template.scene.graph)
            && let Some(NodeKind::MediaOutput(output)) = template.scene.graph.nodes.get(&id)
            && let Some(source) = output.source
        {
            children.push((Some(name.as_str()), source.node));
        }
        children
    }
}

/// The `media_output` of `graph` with the lowest id.
fn output(graph: &Graph) -> Option<NodeId> {
    graph
        .nodes
        .values()
        .filter_map(|node| match node {
            NodeKind::MediaOutput(output) => Some(output.id),
            _ => None,
        })
        .min()
}
