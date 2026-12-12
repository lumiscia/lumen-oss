//! Directed graph model, validation, and topological evaluation ordering.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::{
    error::{
        At, DocumentError, FromPort, GraphValidationError, InvalidFromPort, LumenError,
        WrongInputKind,
    },
    gpu::frame_graph::RecordNode,
    node::{
        InputPortDef, Node, NodeId, NodeKind, OutputPort, OutputPortDef, OutputRef, OutputSet,
        PortKind,
    },
};

/// The kind each template outputs, by name, which a `clip` playing it outputs too.
pub(crate) type TemplateOutputs = BTreeMap<String, PortKind>;

/// What an output wired into an input is: its kind, its name unless it is the default output,
/// and the template it plays when it is a clip's.
struct Source<'g> {
    kind: PortKind,
    output: Option<&'static OutputPortDef>,
    template: Option<&'g str>,
}

/// An edge as authors write it. `connect` stores it in the target node's input field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub from_node: NodeId,
    /// The output of `from_node` the edge reads.
    pub from_port: OutputPort,
    pub to_node: NodeId,
    pub to_port: String,
}

/// The nodes of a composition. A node's input fields are the graph's only edges.
#[derive(Default, Debug, lumen_macros::StructuralHash)]
pub struct Graph {
    pub nodes: HashMap<NodeId, NodeKind>,
    /// Each node's index in the document's `nodes`, for a graph read from JSON.
    pub(crate) positions: HashMap<NodeId, usize>,
    /// The outputs the input fields of the nodes the `media_output` reaches read of each node
    /// whose kind names outputs, which [`Graph::index_reads`] notes as a composition is built.
    #[structural_hash(skip)]
    reads: HashMap<NodeId, OutputSet>,
}

impl Graph {
    pub fn new() -> Self {
        Self::default()
    }

    /// The index of node `id` in the document's `nodes`, for a graph read from JSON.
    pub(crate) fn position(&self, id: NodeId) -> Option<usize> {
        self.positions.get(&id).copied()
    }

    /// The outputs of node `id` that the input fields of the nodes the `media_output` reaches
    /// read, when its kind names outputs; none otherwise.
    pub(crate) fn reads(&self, id: NodeId) -> OutputSet {
        self.reads.get(&id).copied().unwrap_or_default()
    }

    /// Notes the outputs the input fields read of each node whose kind names outputs, counting
    /// only the nodes the `media_output` reaches, which are the ones frames record. The graph
    /// must have passed [`Graph::validate`].
    pub(crate) fn index_reads(&mut self) {
        let mut reads: HashMap<NodeId, OutputSet> = HashMap::new();
        for id in self.reached() {
            for read in self.nodes[&id].input_ports().into_iter().flatten() {
                if !self.nodes[&read.node].output_port_defs().is_empty() {
                    reads.entry(read.node).or_default().insert(read.port);
                }
            }
        }
        self.reads = reads;
    }

    /// The nodes the `media_output` reaches, itself included. The graph must have passed
    /// [`Graph::validate`].
    pub(crate) fn reached(&self) -> HashSet<NodeId> {
        let mut reached = HashSet::new();
        let mut pending = vec![self.output()];
        while let Some(id) = pending.pop() {
            if reached.insert(id) {
                pending.extend(
                    self.nodes[&id]
                        .input_ports()
                        .into_iter()
                        .flatten()
                        .map(|read| read.node),
                );
            }
        }
        reached
    }

    /// Wires output `from_port` of `from_node` into the named input of `to_node`. A variadic
    /// input appends; any other input takes one connection.
    pub fn connect(&mut self, connection: Connection) -> crate::Result<()> {
        let Connection {
            from_node,
            from_port,
            to_node,
            to_port,
        } = connection;
        if !self.nodes.contains_key(&from_node) {
            return Err(GraphValidationError::MissingSourceNode {
                at: At::node(from_node),
            }
            .into());
        }
        let target =
            self.nodes
                .get_mut(&to_node)
                .ok_or(GraphValidationError::MissingTargetNode {
                    at: At::node(to_node),
                })?;
        Ok(target.set_input(&to_port, OutputRef::new(from_node, from_port))?)
    }

    /// The kind `source` outputs, and the template it plays when a clip outputs it. A clip
    /// outputs what the template it plays does, and a time remap what its input does. `None`
    /// when `source` isn't a node.
    pub(crate) fn source_kind(
        &self,
        templates: &TemplateOutputs,
        mut source: OutputRef,
    ) -> Option<(PortKind, Option<&str>)> {
        // Time remaps read in a loop are a cycle, which validation reports.
        for _ in 0..=self.nodes.len() {
            let node = self.nodes.get(&source.node)?;
            match node {
                NodeKind::Clip(clip) if source.port == OutputPort::DEFAULT => {
                    let template = clip.template_name();
                    let kind = template.and_then(|name| templates.get(name)).copied();
                    return Some((kind.unwrap_or(PortKind::Raster), template));
                }
                NodeKind::TimeRemap(remap) if source.port == OutputPort::DEFAULT => {
                    match remap.source {
                        Some(input) => source = input,
                        None => return Some((PortKind::Raster, None)),
                    }
                }
                _ => return Some((node.port_kind(source.port)?, None)),
            }
        }
        Some((PortKind::Raster, None))
    }

    /// The `media_output` node of a graph that passed [`Graph::validate`].
    pub(crate) fn output(&self) -> NodeId {
        self.nodes
            .iter()
            .find_map(|(id, node)| matches!(node, NodeKind::MediaOutput(_)).then_some(*id))
            .expect("validation requires one media_output node")
    }

    /// Checks the graph's nodes and edges. `templates` gives the kind of each template, which
    /// the clips playing it output, and `in_template` says whether this is a template's graph,
    /// whose `media_output` may take a scene.
    pub(crate) fn validate(
        &self,
        templates: &TemplateOutputs,
        in_template: bool,
    ) -> Result<(), Vec<LumenError>> {
        let mut errors = Vec::new();

        let media_output_count = self
            .nodes
            .values()
            .filter(|node| matches!(node, NodeKind::MediaOutput(_)))
            .count();
        if media_output_count == 0 {
            errors.push(GraphValidationError::MissingMediaOutput { at: At::default() }.into());
        } else if media_output_count > 1 {
            errors.push(
                GraphValidationError::MultipleMediaOutputs {
                    at: At::default(),
                    count: media_output_count,
                }
                .into(),
            );
        }

        // The sources each node reads, which are the edges of the graph.
        let mut sources: HashMap<NodeId, Vec<NodeId>> = HashMap::with_capacity(self.nodes.len());
        let mut nodes = self.nodes.iter().collect::<Vec<_>>();
        nodes.sort_unstable_by_key(|(key, _)| **key);
        for (key, node) in nodes {
            if node.id() != *key {
                errors.push(
                    GraphValidationError::NodeIdMismatch {
                        at: At::node(*key),
                        node_id: node.id(),
                    }
                    .into(),
                );
            }

            #[cfg(not(feature = "3d"))]
            check_supported(node, &mut errors);
            let template_output = in_template && matches!(node, NodeKind::MediaOutput(_));
            // A time remap takes a scene as well as a raster.
            let takes_scene = template_output || matches!(node, NodeKind::TimeRemap(_));
            check_inputs(
                node,
                |source| {
                    let (kind, template) = self.source_kind(templates, source)?;
                    Some(Source {
                        kind,
                        output: self.nodes.get(&source.node)?.output_port_def(source.port),
                        template,
                    })
                },
                |input, kind| kind == input.kind || (takes_scene && kind == PortKind::Scene),
                &mut errors,
            );
            errors.extend(
                node.unwired_input_param_errors()
                    .into_iter()
                    .map(|(param, details)| {
                        DocumentError::InvalidParam {
                            at: At::param(node.id(), param),
                            details,
                        }
                        .into()
                    }),
            );

            let node_sources = sources.entry(*key).or_default();
            for read in node.input_ports().into_iter().flatten() {
                // A missing source is its own validation error, not part of a cycle.
                let Some(source) = self.nodes.get(&read.node) else {
                    errors.push(
                        GraphValidationError::MissingSourceNode {
                            at: At::node(read.node),
                        }
                        .into(),
                    );
                    continue;
                };
                if let Some(index) = read.port.index()
                    && source.output_port_def(read.port).is_none()
                {
                    errors.push(
                        GraphValidationError::InvalidFromPort(Box::new(InvalidFromPort {
                            at: At::node(*key),
                            index: None,
                            from_node: read.node,
                            port: FromPort::Named(index),
                            outputs: source.output_port_defs(),
                        }))
                        .into(),
                    );
                }
                node_sources.push(read.node);
            }
        }

        if let Err(cycle_error) = find_cycle(&sources) {
            errors.push(cycle_error.into());
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// Each input `node` declares, with the outputs wired into it: one for a single input if
/// connected, any number for a variadic one.
fn wired_inputs(node: &dyn Node) -> Vec<(&'static InputPortDef, Vec<OutputRef>)> {
    let defs = node.input_port_defs();
    let inputs = node.input_ports();
    // A node has at most one variadic input, which holds the entries the single inputs don't.
    let variadic_len = inputs.len() - defs.iter().filter(|input| !input.variadic).count();
    let mut wired = inputs.into_iter();
    defs.iter()
        .map(|input| {
            let sources = if input.variadic {
                wired.by_ref().take(variadic_len).flatten().collect()
            } else {
                wired.next().flatten().into_iter().collect()
            };
            (input, sources)
        })
        .collect()
}

/// Reports a `wgsl_shader` with its `camera` wired in an engine built without 3D. That is the one
/// node such a build has that can take a scene; it has no 3D nodes, and loading reports them by
/// kind.
#[cfg(not(feature = "3d"))]
fn check_supported(node: &NodeKind, errors: &mut Vec<LumenError>) {
    if let NodeKind::WgslShader(shader) = node
        && shader.camera.is_some()
    {
        errors.push(
            GraphValidationError::No3dSupport {
                at: At::node(node.id()),
                kind: node.kind_name(),
            }
            .into(),
        );
    }
}

/// Reports each required input of `node` left unwired, and each output wired into an input that
/// doesn't take its kind, which `takes` says. `source_of` describes an output, or gives `None`
/// for a missing source, which is reported on its own.
fn check_inputs<'g>(
    node: &dyn Node,
    source_of: impl Fn(OutputRef) -> Option<Source<'g>>,
    takes: impl Fn(&InputPortDef, PortKind) -> bool,
    errors: &mut Vec<LumenError>,
) {
    for (input, sources) in wired_inputs(node) {
        if sources.is_empty() && !input.optional {
            errors.push(
                GraphValidationError::MissingRequiredInput {
                    at: At::node(node.id()),
                    port: input.name.to_string(),
                }
                .into(),
            );
        }
        for read in sources {
            if let Some(source) = source_of(read)
                && !takes(input, source.kind)
            {
                errors.push(
                    GraphValidationError::WrongInputKind(Box::new(WrongInputKind {
                        at: At::node(node.id()),
                        port: input.name,
                        source_node: read.node,
                        source_output: source.output,
                        source_template: source.template.map(Box::from),
                        expected: input.kind,
                        actual: source.kind,
                    }))
                    .into(),
                );
            }
        }
    }
}

/// Kahn's algorithm over `sources`, each node's inputs, which reports a cycle if the nodes
/// can't all be ordered after their inputs.
fn find_cycle(sources: &HashMap<NodeId, Vec<NodeId>>) -> Result<(), GraphValidationError> {
    let mut waiting: HashMap<NodeId, usize> = sources
        .iter()
        .map(|(&node, node_sources)| (node, node_sources.len()))
        .collect();
    let mut consumers: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
    for (&node, node_sources) in sources {
        for &source in node_sources {
            consumers.entry(source).or_default().push(node);
        }
    }

    let mut ready: Vec<NodeId> = waiting
        .iter()
        .filter_map(|(&node, &count)| (count == 0).then_some(node))
        .collect();
    let mut ordered = 0_usize;
    while let Some(node) = ready.pop() {
        ordered += 1;
        for consumer in consumers.get(&node).into_iter().flatten() {
            let count = waiting.get_mut(consumer).expect("every consumer is a node");
            *count -= 1;
            if *count == 0 {
                ready.push(*consumer);
            }
        }
    }

    if ordered == sources.len() {
        return Ok(());
    }
    let unordered: HashSet<NodeId> = waiting
        .into_iter()
        .filter_map(|(node, count)| (count > 0).then_some(node))
        .collect();
    Err(GraphValidationError::Cycle {
        at: At::default(),
        path: cycle_path(&unordered, sources),
    })
}

/// A cycle among `unordered`, the nodes a topological sort left over, each of which has an input
/// from another of them. It is found by walking inputs from the lowest id until a node repeats,
/// and runs along the edges, ending with the node it starts at.
fn cycle_path(unordered: &HashSet<NodeId>, sources: &HashMap<NodeId, Vec<NodeId>>) -> Vec<NodeId> {
    let lowest_unordered_source = |node: NodeId| {
        sources[&node]
            .iter()
            .copied()
            .filter(|source| unordered.contains(source))
            .min()
    };
    let Some(mut node) = unordered.iter().min().copied() else {
        return Vec::new();
    };
    let mut walked = vec![node];
    loop {
        node = lowest_unordered_source(node).expect("a leftover node has a leftover input");
        if let Some(start) = walked.iter().position(|&seen| seen == node) {
            let mut path = walked.split_off(start);
            path.push(node);
            path.reverse();
            return path;
        }
        walked.push(node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scene node with an optional variadic scene input, an optional raster input and an
    /// optional material input.
    #[derive(Debug, Default, lumen_macros::Node)]
    #[node(
        kind = "test_scene",
        name = "Test Scene",
        category = "source",
        output = "scene"
    )]
    struct TestScene {
        id: NodeId,
        #[input(scene, optional, variadic)]
        children: Vec<OutputRef>,
        #[input(optional)]
        texture: Option<OutputRef>,
        #[input(material, optional)]
        material: Option<OutputRef>,
    }

    /// A raster node with a required scene input.
    #[derive(Debug, Default, lumen_macros::Node)]
    #[node(kind = "test_render", name = "Test Render", category = "source")]
    struct TestRender {
        id: NodeId,
        #[input(scene)]
        scene: Option<OutputRef>,
    }

    const RASTER: NodeId = NodeId::new(1);
    const SCENE: NodeId = NodeId::new(2);
    const DRAWING: NodeId = NodeId::new(5);
    const MISSING: NodeId = NodeId::new(9);

    fn errors(node: &dyn Node) -> Vec<String> {
        let source_of = |source: OutputRef| {
            let kind = match source.node {
                RASTER => PortKind::Raster,
                SCENE => PortKind::Scene,
                DRAWING => PortKind::Drawing,
                _ => return None,
            };
            Some(Source {
                kind,
                output: None,
                template: None,
            })
        };
        let mut errors = Vec::new();
        check_inputs(
            node,
            source_of,
            |input, kind| kind == input.kind,
            &mut errors,
        );
        errors
            .iter()
            .map(|error| format!("{}: {error}", error.code()))
            .collect()
    }

    #[test]
    fn a_source_of_the_wrong_kind_is_named_with_both_kinds() {
        let render = TestRender {
            id: NodeId::new(3),
            scene: Some(RASTER.into()),
        };
        assert_eq!(
            errors(&render),
            [
                "connection.wrong_kind: node 3: input `scene` takes a scene, but node 1 outputs a raster: show the raster in the scene through an image_plane_3d"
            ]
        );
        let scene = TestScene {
            id: NodeId::new(4),
            texture: Some(SCENE.into()),
            ..TestScene::default()
        };
        assert_eq!(
            errors(&scene),
            [
                "connection.wrong_kind: node 4: input `texture` takes a raster, but node 2 outputs a scene: draw the scene into a raster through a render_3d, and wire that in"
            ]
        );
        let scene = TestScene {
            id: NodeId::new(4),
            texture: Some(DRAWING.into()),
            ..TestScene::default()
        };
        assert_eq!(
            errors(&scene),
            [
                "connection.wrong_kind: node 4: input `texture` takes a raster, but node 5 outputs a drawing: draw the drawing into a raster through a render_2d, and wire that in"
            ]
        );
    }

    #[test]
    fn a_raster_or_scene_wired_into_a_material_input_points_at_material_3d() {
        let hint = "connect a material_3d to the object's `material` input";
        for source in [RASTER, SCENE] {
            let object = TestScene {
                id: NodeId::new(5),
                material: Some(source.into()),
                ..TestScene::default()
            };
            let actual = if source == RASTER {
                "a raster"
            } else {
                "a scene"
            };
            assert_eq!(
                errors(&object),
                [format!(
                    "connection.wrong_kind: node 5: input `material` takes a material, but node {source} outputs {actual}: {hint}"
                )]
            );
        }
    }

    #[cfg(not(feature = "3d"))]
    #[test]
    fn a_wgsl_shader_needs_3d_only_with_a_camera_wired() {
        use crate::node::processing::wgsl_shader::WgslShader;

        let shader = |camera| {
            let node = NodeKind::WgslShader(Box::new(WgslShader {
                camera,
                ..WgslShader::default()
            }));
            let mut errors = Vec::new();
            check_supported(&node, &mut errors);
            errors
                .iter()
                .map(|error| error.code().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(shader(None), Vec::<String>::new());
        assert_eq!(shader(Some(NodeId::new(2).into())), ["node.unsupported"]);
    }

    #[test]
    fn every_source_of_a_variadic_input_is_checked_and_optional_inputs_may_be_unwired() {
        assert_eq!(errors(&TestScene::default()), Vec::<String>::new());
        let scene = TestScene {
            id: NodeId::new(4),
            children: vec![SCENE.into(), RASTER.into(), MISSING.into(), SCENE.into()],
            texture: Some(RASTER.into()),
            material: None,
        };
        assert_eq!(
            errors(&scene),
            [
                "connection.wrong_kind: node 4: input `children` takes a scene, but node 1 outputs a raster: show the raster in the scene through an image_plane_3d"
            ]
        );
        assert_eq!(
            errors(&TestRender::default()),
            ["graph.missing_required_input: node 0 is missing required input `scene`"]
        );
    }
}
