#[cfg(test)]
mod asset_prop_tests;
mod assets;
mod expressions;
mod nesting;
mod timing;

pub(crate) use assets::{MetadataRead, MetadataReads, check_assets};
pub(crate) use expressions::MetadataCheck;

use std::{collections::BTreeMap, sync::Arc};

use crate::{
    audio::AudioTimeline,
    error::{At, DocumentError, GraphValidationError, LumenError},
    expr::{BuiltinFn, ExprNode, Expression, ExpressionContext, ExpressionValue},
    graph::{Graph, TemplateOutputs},
    media::{AssetKind, AssetMetadata},
    node::{
        ClipPropValue, MediaValue, Node, NodeId, NodeKind, OutputPort, PortKind,
        compositing::{clip::Clip, switch::selectable_layers},
        processing::wgsl_shader::{
            ShaderSources, ShaderTable, SharedShader, compile_recorded_shaders, resolve_shaders,
        },
    },
};

#[derive(Debug, Clone, lumen_macros::StructuralHash)]
pub struct TimelineSettings {
    fps: f64,
    pub duration_frames: u32,
}

impl TimelineSettings {
    /// A timeline of `duration_frames` frames at the rate `fps` stands for: 29.97 is kept as
    /// 30000/1001, so everything that reads the timeline converts by the rate it plays at.
    pub fn new(fps: f64, duration_frames: u32) -> Self {
        Self {
            fps: lumen_media::frames::exact_rate(fps),
            duration_frames,
        }
    }

    pub fn fps(&self) -> f64 {
        self.fps
    }
}

#[derive(Debug, Clone, lumen_macros::StructuralHash)]
pub struct RenderSettings {
    pub width: u32,
    pub height: u32,
}

/// The space rasters hold colour in between nodes, which every blend, fade, blur and shadow works
/// in. One space holds for a whole render, templates included.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, lumen_macros::StructuralHash,
)]
#[serde(rename_all = "lowercase")]
pub enum BlendSpace {
    /// Linear light, so translucent layers, fades and blurs mix light as it adds physically and
    /// look lighter than the same design in a browser.
    #[default]
    Linear,
    /// sRGB-encoded colour, as browsers and After Effects' default projects composite. `render_3d`
    /// still lights in linear light.
    Srgb,
}

/// A validated composition that can no longer change. It is fingerprinted once when built, so
/// renderers recognize it across frames without reading all of it again. Edit it through
/// [`Composition::into_builder`].
#[derive(Debug)]
pub struct Composition {
    parts: CompositionBuilder,
    fingerprint: u64,
    /// The `media_output` node of the root graph.
    output: NodeId,
    /// Each template's name and `media_output` node, in name order. A template's [`SceneId`] is
    /// its position here.
    templates: Vec<(String, NodeId)>,
    /// The parsed `shaders`, by name.
    shaders: ShaderTable,
    /// The same shaders and the literal inline ones, by source.
    shader_sources: ShaderSources,
}

/// Which scene of a composition a graph belongs to: the root, or one of its templates. The same
/// for every composition built from equal parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SceneId {
    Root,
    /// The template at this position in name order.
    Template(u32),
}

/// A template of a composition with the scene id of its graph and its `media_output` node.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TemplateRef<'a> {
    pub id: SceneId,
    pub template: &'a CompositionTemplate,
    pub output: NodeId,
}

/// What the root and each template are made of: a graph, its timeline and its canvas.
#[derive(Debug, lumen_macros::StructuralHash)]
pub struct Scene {
    pub graph: Graph,
    pub timeline: TimelineSettings,
    pub render_settings: RenderSettings,
}

impl Scene {
    /// The context of an expression evaluated once, rather than at a frame, in this scene, with
    /// `metadata` for the `media_*` calls.
    pub(crate) fn load_context<'a>(
        &self,
        metadata: Option<&'a AssetMetadata>,
    ) -> ExpressionContext<'a> {
        ExpressionContext {
            fps: self.timeline.fps(),
            width: self.render_settings.width,
            height: self.render_settings.height,
            metadata,
            ..ExpressionContext::default()
        }
    }
}

/// The parts of a composition, assembled or edited before [`CompositionBuilder::build`] validates
/// them into a [`Composition`].
#[derive(Debug, lumen_macros::StructuralHash)]
pub struct CompositionBuilder {
    pub scene: Scene,
    /// The assets the root and its templates read, by name.
    pub assets: BTreeMap<String, AssetKind>,
    #[structural_hash(skip)] // Audio is independent of what frames record and of GPU caches.
    pub audio: Option<AudioTimeline>,
    /// Templates that `clip` nodes instantiate, by name.
    pub compositions: BTreeMap<String, CompositionTemplate>,
    /// WGSL sources by name, which `wgsl_shader` nodes of the root and every template use as
    /// `shader:<name>`.
    pub shaders: BTreeMap<String, String>,
    pub blend_space: BlendSpace,
    /// The metadata of the assets the `media_*` builtins read, by name. `None` for a composition
    /// checked without it, which never renders.
    pub metadata: Option<AssetMetadata>,
    /// The root's values that an expression set when the composition loaded:
    /// `timeline.duration_frames` and audio clips' `duration_seconds`. Kept for the assets they read.
    #[structural_hash(skip)] // The values they gave are in the scene and the audio.
    pub(crate) load_expressions: Vec<(crate::json::timing::Target, Expression)>,
}

/// A reusable composition with its own canvas, timeline and props. Its node ids are its own, so
/// they never collide with the root's or another template's.
#[derive(Debug, lumen_macros::StructuralHash)]
pub struct CompositionTemplate {
    pub scene: Scene,
    /// Whether the template sets a timeline of its own, rather than taking the root's, so its
    /// duration is a length a clip can reverse or loop.
    pub has_duration: bool,
    pub props: BTreeMap<String, PropDef>,
    /// Plays wherever an audio clip places the template, in the template's time.
    #[structural_hash(skip)] // Audio is independent of what frames record and of GPU caches.
    pub audio: Option<AudioTimeline>,
}

/// The root or one of the templates of a composition, as [`CompositionBuilder::scenes`] visits
/// them.
#[derive(Clone, Copy)]
struct ScenePart<'a> {
    scene: &'a Scene,
    audio: Option<&'a AudioTimeline>,
    /// The template's name and props, or `None` for the root.
    template: Option<(&'a str, &'a BTreeMap<String, PropDef>)>,
}

impl<'a> ScenePart<'a> {
    /// The template's name, or `None` for the root.
    fn name(&self) -> Option<&'a str> {
        self.template.map(|(name, _)| name)
    }

    /// The props `prop('name')` reads, or `None` at the root, which has none.
    fn props(&self) -> Option<&'a BTreeMap<String, PropDef>> {
        self.template.map(|(_, props)| props)
    }

    /// `error`, located in the template when this is one.
    fn locate(&self, error: LumenError) -> LumenError {
        match self.name() {
            Some(name) => error.in_template(name),
            None => error,
        }
    }
}

/// A prop a template declares, which `prop('name')` reads inside it.
#[derive(Debug, Clone, lumen_macros::StructuralHash)]
pub struct PropDef {
    pub kind: PropKind,
    /// The value an instance that doesn't set the prop gets.
    pub default: ExpressionValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, lumen_macros::StructuralHash)]
pub enum PropKind {
    String,
    Number,
    Color,
    Vec2,
    Vec3,
    /// The name of a media file of this kind, which the template's media sources read with a bare
    /// `=prop('name')`. It has no default: every clip that plays the template binds it.
    Asset(AssetKind),
}

/// The kinds of media an asset prop can hold.
pub const ASSET_PROP_KINDS: [AssetKind; 6] = [
    AssetKind::Image,
    AssetKind::Video,
    AssetKind::Audio,
    AssetKind::Model,
    AssetKind::Environment,
    AssetKind::Lut,
];

impl PropKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Number => "number",
            Self::Color => "color",
            Self::Vec2 => "vec2",
            Self::Vec3 => "vec3",
            Self::Asset(_) => "asset",
        }
    }

    /// The value of this kind a prop without a default holds.
    pub fn zero(self) -> ExpressionValue {
        match self {
            Self::String | Self::Asset(_) => ExpressionValue::String("".into()),
            Self::Number => ExpressionValue::Number(0.0),
            Self::Color => ExpressionValue::Color([0.0; 4]),
            Self::Vec2 => ExpressionValue::Vec2((0.0, 0.0)),
            Self::Vec3 => ExpressionValue::Vec3([0.0; 3]),
        }
    }

    /// `value` when it is of this kind; numbers and vectors never convert to strings.
    pub fn check(self, value: ExpressionValue) -> Result<ExpressionValue, String> {
        let matches = matches!(
            (self, &value),
            (Self::String | Self::Asset(_), ExpressionValue::String(_))
                | (Self::Number, ExpressionValue::Number(_))
                | (Self::Color, ExpressionValue::Color(_))
                | (Self::Vec2, ExpressionValue::Vec2(_))
                | (Self::Vec3, ExpressionValue::Vec3(_))
        );
        if matches {
            Ok(value)
        } else {
            Err(format!(
                "expected a {}, got {}",
                self.name(),
                value.type_name()
            ))
        }
    }

    /// Reads a JSON literal of this kind: a string, a number, a `[r, g, b(, a)]` array or
    /// `#rrggbb(aa)` string, a `[x, y]` or `[x, y, z]` array, or an asset's name, which is not
    /// empty.
    pub fn literal(self, value: &serde_json::Value) -> Result<ExpressionValue, String> {
        let invalid = || format!("expected a {}, got {value}", self.name());
        match self {
            Self::String => value
                .as_str()
                .map(|text| ExpressionValue::String(text.into()))
                .ok_or_else(invalid),
            Self::Asset(kind) => match value.as_str() {
                Some(name) if !name.is_empty() => Ok(ExpressionValue::String(name.into())),
                _ => Err(format!("expected the name of {kind}, got {value}")),
            },
            Self::Number => value
                .as_f64()
                .map(ExpressionValue::Number)
                .ok_or_else(invalid),
            Self::Color => crate::json::parse_color(value)
                .map(ExpressionValue::color_from_u8)
                .ok_or_else(invalid),
            Self::Vec2 => match value.as_array().map(Vec::as_slice) {
                Some([x, y]) => x
                    .as_f64()
                    .zip(y.as_f64())
                    .map(ExpressionValue::Vec2)
                    .ok_or_else(invalid),
                _ => Err(invalid()),
            },
            Self::Vec3 => match value.as_array().map(Vec::as_slice) {
                Some([x, y, z]) => match (x.as_f64(), y.as_f64(), z.as_f64()) {
                    (Some(x), Some(y), Some(z)) => Ok(ExpressionValue::Vec3([x, y, z])),
                    _ => Err(invalid()),
                },
                _ => Err(invalid()),
            },
        }
    }
}

impl PropDef {
    /// Why this declaration can't be used: a default of another kind, or an asset prop with a
    /// default or of a kind no source reads.
    fn problem(&self) -> Option<String> {
        if let PropKind::Asset(kind) = self.kind {
            if !ASSET_PROP_KINDS.contains(&kind) {
                return Some(format!(
                    "an asset prop can't hold {kind}; it holds {}",
                    asset_kind_list(&ASSET_PROP_KINDS)
                ));
            }
            return match &self.default {
                ExpressionValue::String(name) if name.is_empty() => None,
                _ => Some(
                    "an asset prop has no default; each clip that plays the template binds it"
                        .to_string(),
                ),
            };
        }
        self.kind.check(self.default.clone()).err()
    }
}

pub(crate) fn can_read_as(declared: AssetKind, read: AssetKind) -> bool {
    declared == read || (declared == AssetKind::Video && read == AssetKind::Audio)
}

/// The kinds among `reads` that an asset of `kind` is read as: its own, and the sound of a
/// video where audio is read, since a video file can carry an audio stream.
pub(crate) fn asset_reads(kind: AssetKind, reads: &[AssetKind]) -> Vec<AssetKind> {
    reads
        .iter()
        .copied()
        .filter(|&read| can_read_as(kind, read))
        .collect()
}

/// The prop `expression` reads when it is exactly `prop('name')`.
pub(crate) fn bare_prop_read(expression: &crate::expr::Expression) -> Option<&str> {
    match expression.ast() {
        ExprNode::Builtin(BuiltinFn::Prop, args) => match args.as_slice() {
            [ExprNode::Literal(ExpressionValue::String(name))] => Some(name),
            _ => None,
        },
        _ => None,
    }
}

/// `kinds` for messages: `an image or a video`.
fn asset_kind_list(kinds: &[AssetKind]) -> String {
    kinds
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" or ")
}

/// What's wrong with a media param that `expression` sets, in a scene whose template declares
/// `props` (`None` at the root): only a bare `prop('name')` of an asset prop of a kind the param
/// reads names media before frames render. A read of a prop that isn't declared, or outside a
/// template, is left to [`prop_problem`].
pub(crate) fn media_expression_problem(
    expression: &crate::expr::Expression,
    reads: &[AssetKind],
    props: Option<&BTreeMap<String, PropDef>>,
) -> Option<String> {
    let source = &expression.source;
    let Some(name) = bare_prop_read(expression) else {
        let bind = if props.is_some() {
            ", or a bare `=prop('name')` of an asset prop of the template"
        } else {
            ""
        };
        return Some(format!(
            "`={source}` would pick the media as frames render, but media is named before the \
             render starts: write the name{bind}. To change media over time, give each source a \
             node of its own and choose between them with a `switch`"
        ));
    };
    let def = props?.get(name)?;
    let wanted = reads.first().map_or("image", |kind| kind.name());
    match def.kind {
        PropKind::Asset(kind) if !reads.iter().any(|&read| can_read_as(kind, read)) => {
            Some(format!(
                "asset prop `{name}` holds {kind}, and this param reads {}",
                asset_kind_list(reads)
            ))
        }
        PropKind::Asset(_) => None,
        other => Some(format!(
            "`={source}` reads {} prop `{name}`; media is read from an asset prop, declared as \
             `{{ \"type\": \"asset\", \"kind\": \"{wanted}\" }}`",
            other.name()
        )),
    }
}

/// What's wrong with the first media param of `node`, located at the param.
fn media_source_problem(
    node: &NodeKind,
    props: Option<&BTreeMap<String, PropDef>>,
) -> Option<(&'static str, String)> {
    let mut problem = None;
    node.for_each_media_source(&mut |media| {
        if problem.is_some() {
            return;
        }
        if let MediaValue::Expression(expression) = media.value {
            problem = media_expression_problem(expression, &media.kinds, props)
                .map(|details| (media.param, format!("`{}`: {details}", media.param)));
        }
    });
    problem
}

impl Composition {
    pub fn scene(&self) -> &Scene {
        &self.parts.scene
    }

    pub fn graph(&self) -> &Graph {
        &self.parts.scene.graph
    }

    pub fn timeline(&self) -> &TimelineSettings {
        &self.parts.scene.timeline
    }

    pub fn render_settings(&self) -> &RenderSettings {
        &self.parts.scene.render_settings
    }

    pub fn blend_space(&self) -> BlendSpace {
        self.parts.blend_space
    }

    pub fn audio(&self) -> Option<&AudioTimeline> {
        self.parts.audio.as_ref()
    }

    /// The assets the root and its templates read, by name.
    pub fn assets(&self) -> &BTreeMap<String, AssetKind> {
        &self.parts.assets
    }

    /// The metadata the `media_*` builtins read, or `None` for a composition checked without it.
    pub fn metadata(&self) -> Option<&AssetMetadata> {
        self.parts.metadata.as_ref()
    }

    /// The composition's parts.
    pub(crate) fn parts(&self) -> &CompositionBuilder {
        &self.parts
    }

    /// Whether text in `family` must load it rather than fall back, as a family declared as a
    /// `font` asset must.
    pub(crate) fn requires_font(&self, family: &str) -> bool {
        self.parts.assets.get(family) == Some(&AssetKind::Font)
    }

    /// Whether the root's audio plays a media file, or places a composition that does, so a
    /// render may have sound.
    pub fn has_audio(&self) -> bool {
        self.audio()
            .into_iter()
            .flat_map(|audio| &audio.clips)
            .any(|clip| {
                clip.placed_composition()
                    .is_none_or(|name| crate::audio::sounds(name, self.compositions()))
            })
    }

    /// The audio clips that place a composition with no sound, each as the template it is in
    /// (`None` for the root), its index in that timeline's clips and the composition it places.
    pub(crate) fn silent_placements(&self) -> Vec<(Option<&str>, usize, &str)> {
        let mut silent = Vec::new();
        for part in self.parts.scenes() {
            let clips = part.audio.into_iter().flat_map(|audio| &audio.clips);
            for (index, clip) in clips.enumerate() {
                if let Some(placed) = clip.placed_composition()
                    && self.compositions().contains_key(placed)
                    && !crate::audio::sounds(placed, self.compositions())
                {
                    silent.push((part.name(), index, placed));
                }
            }
        }
        silent
    }

    /// Templates that `clip` nodes instantiate, by name.
    pub fn compositions(&self) -> &BTreeMap<String, CompositionTemplate> {
        &self.parts.compositions
    }

    /// The templates in `compositions` that nothing in the root or in any template places, in
    /// name order.
    pub(crate) fn unused_templates(&self) -> Vec<&str> {
        let mut unplaced: std::collections::BTreeSet<&str> =
            self.parts.compositions.keys().map(String::as_str).collect();
        for part in self.parts.scenes() {
            for name in placed_templates(&part.scene.graph, part.audio) {
                unplaced.remove(name);
            }
        }
        unplaced.into_iter().collect()
    }

    /// The root graph's `media_output` node.
    pub(crate) fn output(&self) -> NodeId {
        self.output
    }

    /// The template named `name`.
    pub(crate) fn template(&self, name: &str) -> Option<TemplateRef<'_>> {
        let index = self
            .templates
            .binary_search_by(|(template, _)| template.as_str().cmp(name))
            .ok()?;
        Some(TemplateRef {
            id: SceneId::Template(u32::try_from(index).ok()?),
            template: self.parts.compositions.get(name)?,
            output: self.templates[index].1,
        })
    }

    /// The name of the template `id` is, or `None` for the root.
    pub(crate) fn template_name(&self, id: SceneId) -> Option<&str> {
        match id {
            SceneId::Root => None,
            SceneId::Template(index) => self
                .templates
                .get(usize::try_from(index).ok()?)
                .map(|(name, _)| name.as_str()),
        }
    }

    /// Identifies the composition's content: equal for compositions built from equal parts.
    pub(crate) fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// The composition's parts, to be edited and built again.
    pub fn into_builder(self) -> CompositionBuilder {
        self.parts
    }

    /// The `shaders` entry named `name`.
    pub(crate) fn shader(&self, name: &str) -> Option<&Arc<SharedShader>> {
        self.shaders.get(name)
    }

    /// The checked shader whose source is exactly `source`.
    pub(crate) fn shader_with_source(&self, source: &str) -> Option<&Arc<SharedShader>> {
        self.shader_sources.get(source)
    }

    /// Visits each node a frame may record, with the name of the template it's in, once per scene:
    /// from the output through each node's inputs, into the template each clip plays, into only
    /// the layers a `switch` can select, and not into a `merge_3d` whose `visible` is literally
    /// false.
    pub(crate) fn try_for_each_recorded_node<'a, E>(
        &'a self,
        mut visit: impl FnMut(Option<&'a str>, &'a Graph, &'a NodeKind) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut pending = vec![(SceneId::Root, None, self.graph(), self.output())];
        let mut seen = foldhash::HashSet::default();
        while let Some((scene, template, graph, id)) = pending.pop() {
            if !seen.insert((scene, id)) {
                continue;
            }
            let Some(node) = graph.nodes.get(&id) else {
                continue;
            };
            visit(template, graph, node)?;
            match node {
                NodeKind::Clip(clip) if clip.template_name().is_some() => {
                    let name = clip.template_name();
                    if let Some(template) = name.and_then(|name| self.template(name)) {
                        pending.push((
                            template.id,
                            name,
                            &template.template.scene.graph,
                            template.output,
                        ));
                    }
                }
                NodeKind::Switch(switch) => pending.extend(
                    selectable_layers(&switch.params, &switch.layers)
                        .iter()
                        .map(|layer| (scene, template, graph, layer.node)),
                ),
                NodeKind::Switch2d(switch) => pending.extend(
                    selectable_layers(&switch.params, &switch.drawings)
                        .iter()
                        .map(|drawing| (scene, template, graph, drawing.node)),
                ),
                #[cfg(feature = "3d")]
                NodeKind::Merge3d(merge)
                    if matches!(merge.params.visible, crate::node::Deferred::Value(false)) => {}
                _ => pending.extend(
                    node.input_ports()
                        .into_iter()
                        .flatten()
                        .map(|input| (scene, template, graph, input.node)),
                ),
            }
        }
        Ok(())
    }
}

/// A composition built without the metadata its `media_*` calls read: each load expression that
/// reads it gave 1 and the constant expressions that read it are unchecked, so it never renders.
/// Only [`Self::resolve`] gives the composition.
pub(crate) struct Unresolved {
    placeholder: Composition,
    unchecked: Vec<MetadataCheck>,
}

impl Unresolved {
    /// `placeholder`, as [`CompositionBuilder::build_with_assets`] built it without metadata, with
    /// the constant expressions it left `unchecked`.
    pub(crate) fn new(placeholder: Composition, unchecked: Vec<MetadataCheck>) -> Self {
        Self {
            placeholder,
            unchecked,
        }
    }

    /// The composition, after `set` gives it the metadata and the values its load expressions
    /// give. Only what reads those is checked again: the unchecked constant expressions and the
    /// root's audio, whose clip durations a load may set. The other checks read none of them and
    /// passed when it was built.
    pub(crate) fn resolve(
        self,
        set: impl FnOnce(&mut CompositionBuilder) -> Result<(), Vec<LumenError>>,
    ) -> Result<Composition, Vec<LumenError>> {
        let Self {
            mut placeholder,
            unchecked,
        } = self;
        set(&mut placeholder.parts)?;
        let parts = &placeholder.parts;
        let mut errors: Vec<_> = unchecked
            .iter()
            .filter_map(|check| check.problem(parts))
            .collect();
        if let Some(audio) = &parts.audio {
            errors.extend(audio.problems(None, None, &parts.compositions));
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        placeholder.fingerprint = fingerprint(parts);
        Ok(placeholder)
    }
}

impl CompositionBuilder {
    /// The root, then each template in name order.
    fn scenes(&self) -> impl Iterator<Item = ScenePart<'_>> {
        let root = ScenePart {
            scene: &self.scene,
            audio: self.audio.as_ref(),
            template: None,
        };
        let templates = self.compositions.iter().map(|(name, template)| ScenePart {
            scene: &template.scene,
            audio: template.audio.as_ref(),
            template: Some((name.as_str(), &template.props)),
        });
        std::iter::once(root).chain(templates)
    }

    pub fn new(graph: Graph, timeline: TimelineSettings, render_settings: RenderSettings) -> Self {
        Self {
            scene: Scene {
                graph,
                timeline,
                render_settings,
            },
            assets: BTreeMap::new(),
            audio: None,
            compositions: BTreeMap::new(),
            shaders: BTreeMap::new(),
            blend_space: BlendSpace::default(),
            metadata: Some(AssetMetadata::new()),
            load_expressions: Vec::new(),
        }
    }

    /// Validates the composition: the timeline and canvas of the root and each template, its
    /// graphs, the clips that instantiate templates, the props its expressions read, that no
    /// template instantiates itself, the defaults of template props, its audio timeline, its
    /// shaders, and that the media it reads is declared in `assets`.
    pub fn build(self) -> Result<Composition, Vec<LumenError>> {
        self.build_with_assets(None)
            .map(|(composition, _)| composition)
    }

    /// [`Self::build`] with the asset problems a load found, and the constant expressions it
    /// leaves unchecked because they read metadata the builder lacks.
    pub(crate) fn build_with_assets(
        mut self,
        checked: Option<assets::AssetProblems>,
    ) -> Result<(Composition, Vec<MetadataCheck>), Vec<LumenError>> {
        let validated = self.validate();
        let (shaders, unchecked) = match (validated, resolve_shaders(&mut self)) {
            (Ok(unchecked), Ok(shaders)) => (shaders, unchecked),
            (validated, shaders) => {
                return Err(validated
                    .err()
                    .into_iter()
                    .chain(shaders.err())
                    .flatten()
                    .collect());
            }
        };
        let (shaders, shader_sources) = shaders;
        checked
            .unwrap_or_else(|| check_assets(&self, None, None))
            .finish(&mut self)?;
        self.scene.graph.index_reads();
        for template in self.compositions.values_mut() {
            template.scene.graph.index_reads();
        }
        let composition = Composition {
            shaders,
            shader_sources,
            fingerprint: fingerprint(&self),
            output: self.scene.graph.output(),
            templates: self
                .compositions
                .iter()
                .map(|(name, template)| (name.clone(), template.scene.graph.output()))
                .collect(),
            parts: self,
        };
        compile_recorded_shaders(&composition)?;
        Ok((composition, unchecked))
    }

    /// Every problem a build reports before its shaders and assets, or the constant expressions
    /// left unchecked because they read metadata the builder lacks.
    fn validate(&self) -> Result<Vec<MetadataCheck>, Vec<LumenError>> {
        let mut errors = Vec::new();
        let mut unchecked = Vec::new();
        let root_problems = settings_problems(&self.scene);
        let outputs = self.template_outputs();
        for part in self.scenes() {
            let template = part.name();
            // A template that inherits a bad setting from the root is reported once, at the root.
            let inherited = |field: &str| {
                template.is_some()
                    && root_problems
                        .iter()
                        .any(|(root_field, _)| root_field == field)
                    && setting(part.scene, field) == setting(&self.scene, field)
            };
            let defaults = part
                .props()
                .into_iter()
                .flatten()
                .filter_map(|(prop, def)| {
                    let error = def.problem()?;
                    Some((
                        format!("/props/{}/default", crate::diagnostic::escape(prop)),
                        format!("prop `{prop}` default: {error}"),
                    ))
                });
            errors.extend(
                settings_problems(part.scene)
                    .into_iter()
                    .filter(|(field, _)| !inherited(field))
                    .chain(defaults)
                    .map(|(field, details)| {
                        GraphValidationError::InvalidSettings {
                            at: At::default().in_template(template),
                            field,
                            details,
                        }
                        .into()
                    }),
            );
            if let Err(graph_errors) = part.scene.graph.validate(&outputs, template.is_some()) {
                errors.extend(graph_errors.into_iter().map(|error| part.locate(error)));
            }
        }
        for part in self.scenes() {
            let (template, props, graph) = (part.name(), part.props(), &part.scene.graph);
            let mut clips = graph.nodes.values().filter_map(as_clip).collect::<Vec<_>>();
            clips.sort_unstable_by_key(|clip| clip.id);
            for clip in clips {
                if let Err(details) = self.check_clip(clip, props) {
                    errors.push(
                        GraphValidationError::InvalidClip {
                            at: At::param(clip.id, "").in_template(template),
                            details,
                        }
                        .into(),
                    );
                }
            }
            let mut nodes = graph.nodes.values().collect::<Vec<_>>();
            NodeKind::sort_by_id(&mut nodes);
            for node in nodes {
                if let Some(details) = prop_read_problem(node, props) {
                    errors.push(
                        GraphValidationError::InvalidPropRead {
                            at: At::param(node.id(), "").in_template(template),
                            details,
                        }
                        .into(),
                    );
                }
                let invalid = media_source_problem(node, props)
                    .into_iter()
                    .chain(measured_node_problem(node, graph).map(|details| ("", details)));
                for (param, details) in invalid {
                    errors.push(
                        DocumentError::InvalidParam {
                            at: At::param(node.id(), param).in_template(template),
                            details,
                        }
                        .into(),
                    );
                }
            }
            errors.extend(expressions::expression_problems(
                part,
                &self.compositions,
                self.metadata.as_ref(),
                &mut unchecked,
            ));
        }
        errors.extend(self.timing_problems());
        for part in self.scenes() {
            let Some(audio) = part.audio else {
                continue;
            };
            let (template, props) = (part.name(), part.props());
            errors.extend(audio.problems(template, props, &self.compositions));
            for (index, clip) in audio.clips.iter().enumerate() {
                let crate::audio::AudioContent::Composition(placement) = &clip.content else {
                    continue;
                };
                if placement.composition.is_empty() {
                    continue;
                }
                if let Err(details) =
                    self.check_placement(&placement.composition, &placement.props, props)
                {
                    errors.push(
                        GraphValidationError::InvalidAudio {
                            at: At::default().in_template(template),
                            field: format!("/audio/clips/{index}/composition").into(),
                            details: format!("clip `{}`: {details}", clip.id),
                        }
                        .into(),
                    );
                }
            }
        }
        if let Some(templates) = self.template_cycle() {
            errors.push(GraphValidationError::TemplateCycle { templates }.into());
        } else {
            let placed = crate::audio::audio_placements(self.audio.as_ref(), &self.compositions);
            if placed > crate::audio::MAX_AUDIO_PLACEMENTS {
                let limit = crate::audio::MAX_AUDIO_PLACEMENTS;
                let placed = if placed == u64::MAX {
                    "more times than can be counted".to_string()
                } else {
                    format!("{placed} times")
                };
                errors.push(
                    GraphValidationError::InvalidAudio {
                        at: At::default(),
                        field: "/audio".into(),
                        details: format!(
                            "audio clips place compositions {placed}, counting the placements inside the compositions they place, and at most {limit} are supported. Place a composition with sound fewer times, or put its sound on the root's timeline"
                        ),
                    }
                    .into(),
                );
            }
        }
        if errors.is_empty() {
            errors.extend(nesting::too_deep(self));
        }

        if errors.is_empty() {
            Ok(unchecked)
        } else {
            Err(errors)
        }
    }

    /// Checks a clip against the template it names: the template exists, the clip doesn't also
    /// take a source, and its props bind literal values or forward compatible asset props.
    fn check_clip(
        &self,
        clip: &Clip,
        outer: Option<&BTreeMap<String, PropDef>>,
    ) -> Result<(), String> {
        let Some(name) = clip.template_name() else {
            return match clip.props().0.keys().next() {
                Some(prop) => Err(format!(
                    "prop `{prop}` is set, but the clip plays its `source` rather than a composition"
                )),
                None => Ok(()),
            };
        };
        if clip.source.is_some() && self.compositions.contains_key(name) {
            return Err(
                "a clip plays either a `composition` or its `source` input, not both".to_string(),
            );
        }
        self.check_placement(name, clip.props(), outer)
    }

    /// Checks a placement of template `name` binding `values`: the template exists, and its
    /// props bind literal values or forward compatible asset props of `outer`.
    fn check_placement(
        &self,
        name: &str,
        values: &crate::node::ClipProps,
        outer: Option<&BTreeMap<String, PropDef>>,
    ) -> Result<(), String> {
        let Some(template) = self.compositions.get(name) else {
            let defined = self
                .compositions
                .keys()
                .map(|name| format!("`{name}`"))
                .collect::<Vec<_>>();
            return Err(format!(
                "composition `{name}` is not defined; `compositions` has {}",
                if defined.is_empty() {
                    "none".to_string()
                } else {
                    defined.join(", ")
                }
            ));
        };
        for (prop, value) in &values.0 {
            let Some(def) = template.props.get(prop) else {
                return Err(format!(
                    "composition `{name}` has no prop `{prop}`; {}",
                    declared_props(&template.props)
                ));
            };
            match value {
                ClipPropValue::Literal(value) => {
                    def.kind
                        .literal(value)
                        .map_err(|error| format!("prop `{prop}` of `{name}`: {error}"))?;
                }
                ClipPropValue::Expr(expression) => {
                    if let PropKind::Asset(kind) = def.kind
                        && let Some(error) = forwarded_asset_problem(expression, kind, outer)
                    {
                        return Err(format!("asset prop `{prop}` of `{name}`: {error}"));
                    }
                }
            }
        }
        let unbound = template
            .props
            .iter()
            .find_map(|(prop, def)| match def.kind {
                PropKind::Asset(kind) if !values.0.contains_key(prop) => Some((prop, kind)),
                _ => None,
            });
        if let Some((prop, kind)) = unbound {
            return Err(format!(
                "asset prop `{prop}` of `{name}` is not set; bind it to the name of {kind}"
            ));
        }
        Ok(())
    }

    /// A chain of templates that instantiates itself, ending with the template it returns to.
    /// Each template is searched once, depth first with a stack of its own, so a long chain of
    /// templates can't run out of call stack.
    fn template_cycle(&self) -> Option<Vec<String>> {
        let mut done = std::collections::BTreeSet::new();
        for start in self.compositions.keys() {
            if done.contains(start.as_str()) {
                continue;
            }
            // The templates being searched, each with the templates it uses that are left to search,
            // and where each is on the path.
            let mut path = vec![(start.as_str(), self.used_templates(start))];
            let mut on_path = std::collections::HashMap::from([(start.as_str(), 0)]);
            while let Some((name, used)) = path.last_mut() {
                let name = *name;
                let Some(next) = used.next() else {
                    done.insert(name);
                    on_path.remove(name);
                    path.pop();
                    continue;
                };
                if let Some(&start) = on_path.get(next) {
                    return Some(
                        path[start..]
                            .iter()
                            .map(|(name, _)| *name)
                            .chain([next])
                            .map(str::to_string)
                            .collect(),
                    );
                }
                // An undefined template is reported by `check_clip`.
                if !done.contains(next) && self.compositions.contains_key(next) {
                    on_path.insert(next, path.len());
                    path.push((next, self.used_templates(next)));
                }
            }
        }
        None
    }

    /// The kind each template outputs: that of the node its `media_output` reads, followed
    /// through time remaps and the clips that play other templates. A template without an output
    /// to follow, or that plays itself, outputs a raster; validation reports either.
    fn template_outputs(&self) -> TemplateOutputs {
        let mut outputs = TemplateOutputs::new();
        for start in self.compositions.keys() {
            // The templates whose output is the next one's, until one outputs a node of its own.
            let mut chain = Vec::new();
            let mut visited = std::collections::HashSet::new();
            let mut name = start.as_str();
            let mut source = None;
            let kind = loop {
                if source.is_none()
                    && let Some(&kind) = outputs.get(name)
                {
                    break kind;
                }
                let Some(template) = self.compositions.get(name) else {
                    break PortKind::Raster;
                };
                let graph = &template.scene.graph;
                if source.is_none() {
                    chain.push(name);
                    source = graph
                        .nodes
                        .values()
                        .filter_map(|node| match node {
                            NodeKind::MediaOutput(output) => Some(output),
                            _ => None,
                        })
                        .min_by_key(|output| output.id)
                        .and_then(|output| output.source);
                }
                let Some(read) = source else {
                    break PortKind::Raster;
                };
                let Some(node) = graph.nodes.get(&read.node) else {
                    break PortKind::Raster;
                };
                if !visited.insert((name, read.node)) {
                    break PortKind::Raster;
                }
                match node {
                    NodeKind::Clip(clip) if read.port == OutputPort::DEFAULT => {
                        match clip.template_name() {
                            Some(next) => (name, source) = (next, None),
                            None => break PortKind::Raster,
                        }
                    }
                    NodeKind::TimeRemap(remap) if read.port == OutputPort::DEFAULT => {
                        match remap.source {
                            Some(input) => source = Some(input),
                            None => break PortKind::Raster,
                        }
                    }
                    node => break node.port_kind(read.port).unwrap_or(PortKind::Raster),
                }
            };
            for name in chain {
                outputs.insert(name.to_string(), kind);
            }
        }
        outputs
    }

    /// The templates the clips and audio clips of template `name` place, in order.
    fn used_templates(&self, name: &str) -> std::vec::IntoIter<&str> {
        let template = &self.compositions[name];
        let mut used =
            placed_templates(&template.scene.graph, template.audio.as_ref()).collect::<Vec<_>>();
        used.sort_unstable();
        used.dedup();
        used.into_iter()
    }
}

/// The setting at `field`, one of the pointers [`settings_problems`] reports.
fn setting(scene: &Scene, field: &str) -> Option<f64> {
    match field {
        "/timeline/fps" => Some(scene.timeline.fps()),
        "/timeline/duration_frames" => Some(f64::from(scene.timeline.duration_frames)),
        "/render_settings/width" => Some(f64::from(scene.render_settings.width)),
        "/render_settings/height" => Some(f64::from(scene.render_settings.height)),
        _ => None,
    }
}

/// What stops a timeline and canvas from rendering: a frame rate that isn't positive and finite,
/// and no frames or pixels. Each comes with the JSON pointer of its setting.
fn settings_problems(scene: &Scene) -> Vec<(String, String)> {
    let Scene {
        timeline,
        render_settings: settings,
        ..
    } = scene;
    let mut problems = Vec::new();
    // The range of a positive `f32`, so a frame's time in seconds stays finite.
    if !(timeline.fps() as f32 > 0.0 && timeline.fps() <= f64::from(f32::MAX)) {
        problems.push((
            "/timeline/fps".to_string(),
            format!(
                "`timeline.fps` must be a positive number from 1.4e-45 to 3.4e38, got {}",
                timeline.fps()
            ),
        ));
    }
    let counts = [
        ("timeline.duration_frames", timeline.duration_frames),
        ("render_settings.width", settings.width),
        ("render_settings.height", settings.height),
    ];
    for (name, count) in counts {
        if count == 0 {
            problems.push((
                format!("/{}", name.replace('.', "/")),
                format!("`{name}` must be at least 1"),
            ));
        }
    }
    problems
}

/// Identifies the exact content of a composition and its templates: their canvases, timelines,
/// props, every node's inputs, params, literal values and expression sources, and its shaders.
fn fingerprint(composition: &CompositionBuilder) -> u64 {
    crate::fingerprint::fingerprint(composition)
}

/// The names of the templates a scene places: those its `clip` nodes play and its audio clips
/// place.
fn placed_templates<'a>(
    graph: &'a Graph,
    audio: Option<&'a AudioTimeline>,
) -> impl Iterator<Item = &'a str> {
    graph
        .nodes
        .values()
        .filter_map(|node| as_clip(node)?.template_name())
        .chain(
            audio
                .into_iter()
                .flat_map(|audio| &audio.clips)
                .filter_map(|clip| clip.placed_composition()),
        )
}

fn as_clip(node: &NodeKind) -> Option<&Clip> {
    match node {
        NodeKind::Clip(clip) => Some(clip),
        _ => None,
    }
}

/// What's wrong with the first `prop('name')` in `node` that is outside a template (`props` is
/// `None`), has a name that isn't a string literal, or names a prop the template doesn't declare.
fn prop_read_problem(node: &NodeKind, props: Option<&BTreeMap<String, PropDef>>) -> Option<String> {
    let mut problem = None;
    node.for_each_expression(&mut |expression| {
        if problem.is_none() {
            problem = prop_problem(expression, props);
        }
    });
    problem
}

/// What's wrong with the first `text_width(node(id))` or `text_height(node(id))` in `node` whose
/// `id` is not that of a `text` or `text_2d` node in `graph`.
fn measured_node_problem(node: &NodeKind, graph: &Graph) -> Option<String> {
    let mut problem = None;
    node.for_each_expression(&mut |expression| {
        crate::expr::functions::visit(expression.ast(), &mut |part| {
            let ExprNode::Builtin(builtin @ (BuiltinFn::TextWidth | BuiltinFn::TextHeight), args) =
                part
            else {
                return;
            };
            let [ExprNode::Node(id)] = args.as_slice() else {
                return;
            };
            let found = match graph.nodes.get(id) {
                Some(NodeKind::Text(_) | NodeKind::Text2d(_)) => return,
                Some(other) => format!("a {} node", other.kind_name()),
                None => "no node".to_string(),
            };
            problem.get_or_insert_with(|| {
                format!(
                    "`{}(node({}))` measures {found}; it measures `text` and `text_2d` nodes, in \
                     `={}`",
                    builtin.name(),
                    id.0,
                    expression.source
                )
            });
        });
    });
    problem
}

/// [`prop_read_problem`] for one expression.
pub(crate) fn prop_problem(
    expression: &crate::expr::Expression,
    props: Option<&BTreeMap<String, PropDef>>,
) -> Option<String> {
    let mut problem = None;
    let source = &expression.source;
    crate::expr::functions::visit(expression.ast(), &mut |node| {
        let ExprNode::Builtin(BuiltinFn::Prop, args) = node else {
            return;
        };
        let [ExprNode::Literal(ExpressionValue::String(name))] = args.as_slice() else {
            problem.get_or_insert_with(|| {
                format!("`prop` takes the prop's name as a string literal, in `={source}`")
            });
            return;
        };
        match props {
            None => {
                problem.get_or_insert_with(|| {
                    format!(
                        "`prop('{name}')` is only available inside a composition template, in `={source}`"
                    )
                });
            }
            Some(props) if !props.contains_key(&**name) => {
                problem.get_or_insert_with(|| {
                    format!(
                        "unknown prop `{name}` in `={source}`; {}",
                        declared_props(props)
                    )
                });
            }
            Some(_) => {}
        }
    });
    problem
}

/// What's wrong with `expression` binding an asset prop of `kind`: it must forward an asset prop
/// of the same kind that `outer`, the template the clip is in, declares.
fn forwarded_asset_problem(
    expression: &crate::expr::Expression,
    kind: AssetKind,
    outer: Option<&BTreeMap<String, PropDef>>,
) -> Option<String> {
    let source = &expression.source;
    let Some(name) = bare_prop_read(expression) else {
        return Some(format!(
            "`={source}` would pick the media as frames render; bind the name of {kind}, or forward \
             an asset prop with a bare `=prop('name')`"
        ));
    };
    // A read outside a template, or of an undeclared prop, is reported as a prop read.
    let def = outer?.get(name)?;
    match def.kind {
        PropKind::Asset(outer) if outer == kind => None,
        PropKind::Asset(outer) => Some(format!(
            "it holds {kind}, and `={source}` forwards asset prop `{name}`, which holds {outer}"
        )),
        other => Some(format!(
            "`={source}` forwards {} prop `{name}`; forward an asset prop that holds {kind}",
            other.name()
        )),
    }
}

/// The props a template declares, for error messages.
fn declared_props(props: &BTreeMap<String, PropDef>) -> String {
    if props.is_empty() {
        return "the template declares no props".to_string();
    }
    let names = props
        .keys()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("the template declares {names}")
}

#[cfg(test)]
mod validation_tests {
    use super::*;
    use serde_json::json;

    fn builder() -> CompositionBuilder {
        let nodes = json!([
            { "id": 1, "type": "background" },
            { "id": 2, "type": "media_output" }
        ]);
        let connections = json!([{ "from_node": 1, "to_node": 2, "to_port": "source" }]);
        crate::json::parse_value(&json!({
            "timeline": { "fps": 30, "duration_frames": 10 },
            "render_settings": { "width": 16, "height": 16 },
            "compositions": { "card": {
                "props": { "title": { "type": "string" } },
                "nodes": nodes,
                "connections": connections
            } },
            "nodes": nodes,
            "connections": connections
        }))
        .unwrap()
        .into_builder()
    }

    #[test]
    fn build_checks_the_settings_of_the_root_and_each_template() {
        type Edit = fn(&mut Scene);
        let rows: [(Edit, &str); 6] = [
            (|scene| scene.timeline.fps = 0.0, "`timeline.fps`"),
            (|scene| scene.timeline.fps = -30.0, "`timeline.fps`"),
            (|scene| scene.timeline.fps = f64::NAN, "`timeline.fps`"),
            (
                |scene| scene.timeline.duration_frames = 0,
                "`timeline.duration_frames`",
            ),
            (
                |scene| scene.render_settings.width = 0,
                "`render_settings.width`",
            ),
            (
                |scene| scene.render_settings.height = 0,
                "`render_settings.height`",
            ),
        ];
        for (edit, expected) in rows {
            let mut root = builder();
            edit(&mut root.scene);
            let errors = root.build().unwrap_err();
            assert!(errors[0].to_string().starts_with(expected), "{}", errors[0]);

            let mut template = builder();
            edit(&mut template.compositions.get_mut("card").unwrap().scene);
            let errors = template.build().unwrap_err();
            assert!(
                errors[0]
                    .to_string()
                    .starts_with(&format!("composition `card`: {expected}")),
                "{}",
                errors[0]
            );
        }
    }

    #[test]
    fn build_checks_prop_defaults_against_their_kind() {
        let mut builder = builder();
        let card = builder.compositions.get_mut("card").unwrap();
        card.props.get_mut("title").unwrap().default = ExpressionValue::Number(1.0);
        let errors = builder.build().unwrap_err();
        assert_eq!(
            errors[0].to_string(),
            "composition `card`: prop `title` default: expected a string, got number"
        );
    }

    #[test]
    fn build_stores_the_output_node_of_every_graph() {
        let composition = builder().build().unwrap();
        assert_eq!(composition.output(), NodeId::new(2));
        assert_eq!(composition.template("card").unwrap().output, NodeId::new(2));
    }

    #[test]
    fn templates_are_identified_by_their_position_in_name_order() {
        let nodes = json!([
            { "id": 1, "type": "background" },
            { "id": 2, "type": "media_output" }
        ]);
        let connections = json!([{ "from_node": 1, "to_node": 2, "to_port": "source" }]);
        let composition = crate::json::parse_value(&json!({
            "timeline": { "fps": 30, "duration_frames": 10 },
            "render_settings": { "width": 16, "height": 16 },
            "compositions": {
                "b": { "nodes": nodes, "connections": connections },
                "a": { "nodes": nodes, "connections": connections }
            },
            "nodes": nodes,
            "connections": connections
        }))
        .unwrap();
        assert_eq!(composition.template("a").unwrap().id, SceneId::Template(0));
        assert_eq!(composition.template("b").unwrap().id, SceneId::Template(1));
        assert_eq!(composition.template_name(SceneId::Template(1)), Some("b"));
        assert_eq!(composition.template_name(SceneId::Root), None);
        assert!(composition.template("c").is_none());
    }

    /// A shader that doesn't compile shown on a plane in a `merge_3d` with `visible`, and with
    /// `shared`, the same shader on a second plane outside that merge.
    #[cfg(feature = "3d")]
    fn hidden_shader_scene(visible: serde_json::Value, shared: bool) -> serde_json::Value {
        let mut nodes = vec![
            json!({ "id": 1, "type": "background" }),
            json!({ "id": 2, "type": "wgsl_shader", "params": {
                "shader": "@compute @workgroup_size(8, 8, 1) fn cs_main() { let x = ; }"
            } }),
            json!({ "id": 3, "type": "image_plane_3d" }),
            json!({ "id": 4, "type": "merge_3d", "params": { "visible": visible } }),
            json!({ "id": 5, "type": "render_3d" }),
            json!({ "id": 9, "type": "media_output" }),
        ];
        let mut connections = vec![
            json!({ "from_node": 1, "to_node": 2, "to_port": "source" }),
            json!({ "from_node": 2, "to_node": 3, "to_port": "source" }),
            json!({ "from_node": 3, "to_node": 4, "to_port": "objects" }),
            json!({ "from_node": 5, "to_node": 9, "to_port": "source" }),
        ];
        if shared {
            nodes.push(json!({ "id": 6, "type": "image_plane_3d" }));
            nodes.push(json!({ "id": 7, "type": "merge_3d" }));
            connections.extend([
                json!({ "from_node": 2, "to_node": 6, "to_port": "source" }),
                json!({ "from_node": 4, "to_node": 7, "to_port": "objects" }),
                json!({ "from_node": 6, "to_node": 7, "to_port": "objects" }),
                json!({ "from_node": 7, "to_node": 5, "to_port": "scene" }),
            ]);
        } else {
            connections.push(json!({ "from_node": 4, "to_node": 5, "to_port": "scene" }));
        }
        json!({
            "timeline": { "fps": 30, "duration_frames": 10 },
            "render_settings": { "width": 16, "height": 16 },
            "nodes": nodes,
            "connections": connections
        })
    }

    #[cfg(all(feature = "3d", not(target_arch = "wasm32")))]
    #[test]
    fn only_a_merge_3d_hidden_on_every_frame_keeps_its_shaders_from_compiling() {
        let rows = [
            (json!(false), false, false),
            (json!("=frame > 5"), false, true),
            (json!(false), true, true),
        ];
        for (visible, shared, compiled) in rows {
            let result = crate::json::parse_value(&hidden_shader_scene(visible.clone(), shared));
            let error = result.err().map(|error| error.to_string());
            assert_eq!(
                error
                    .as_ref()
                    .map(|error| error.contains("expected expression")),
                compiled.then_some(true),
                "visible {visible}, shared {shared}: {error:?}"
            );
        }
    }
}

#[cfg(test)]
mod fingerprint_tests {
    use super::*;
    use serde_json::{Value, json};

    fn scene() -> Value {
        let nodes = json!([
            { "id": 1, "type": "text", "params": { "content": [{
                "text": "Hello", "baseline_shift": 2,
                "font_features": { "liga": 1, "tnum": "=frame / 2" },
                "underline": { "style": "solid", "thickness": "=frame / 2" },
                "color": { "type": "linear_gradient", "stops": [
                    { "offset": 0, "color": "#000000" },
                    { "offset": 1, "color": "#ffffff" }
                ] }
            }] } },
            { "id": 2, "type": "background" },
            { "id": 3, "type": "media_output" }
        ]);
        json!({
            "timeline": { "fps": 30, "duration_frames": 90 },
            "render_settings": { "width": 640, "height": 360 },
            "nodes": nodes,
            "connections": [{ "from_node": 1, "to_node": 3, "to_port": "source" }],
            "compositions": {
                "card": {
                    "render_settings": { "width": 640, "height": 360 },
                    "timeline": { "fps": 30, "duration_frames": 90 },
                    "nodes": nodes,
                    "connections": [{ "from_node": 1, "to_node": 3, "to_port": "source" }],
                    "props": { "title": { "type": "string", "default": "Card" } }
                }
            }
        })
    }

    fn parse(value: &Value) -> Composition {
        crate::json::parse_value(value).unwrap()
    }

    #[test]
    fn equal_parts_have_equal_fingerprints_regardless_of_node_map_order() {
        let value = scene();
        let expected = parse(&value).fingerprint();
        assert_eq!(expected, parse(&value).fingerprint());
        let mut builder = parse(&value).into_builder();
        for graph in std::iter::once(&mut builder.scene.graph).chain(
            builder
                .compositions
                .values_mut()
                .map(|template| &mut template.scene.graph),
        ) {
            let mut nodes = graph.nodes.drain().collect::<Vec<_>>();
            nodes.sort_unstable_by_key(|(id, _)| std::cmp::Reverse(*id));
            graph.nodes = std::collections::HashMap::with_capacity(128);
            graph.nodes.extend(nodes);
        }
        assert_eq!(expected, builder.build().unwrap().fingerprint());
    }

    #[test]
    fn rebuilding_rejects_prop_reads_the_edit_left_without_a_declaration() {
        let value = json!({
            "timeline": { "fps": 30, "duration_frames": 90 },
            "render_settings": { "width": 640, "height": 360 },
            "nodes": [
                { "id": 1, "type": "background" },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }],
            "compositions": {
                "card": {
                    "nodes": [
                        { "id": 1, "type": "text", "params": { "opacity": "=prop('alpha')" } },
                        { "id": 2, "type": "media_output" }
                    ],
                    "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }],
                    "props": { "alpha": { "type": "number", "default": 1 } }
                }
            }
        });

        let mut undeclared = parse(&value).into_builder();
        undeclared
            .compositions
            .get_mut("card")
            .unwrap()
            .props
            .clear();
        let errors = undeclared.build().unwrap_err();
        assert_eq!(
            errors[0].to_string(),
            "composition `card`: node 1: unknown prop `alpha` in `=prop('alpha')`; the template declares no props"
        );

        let mut at_root = parse(&value).into_builder();
        let card = at_root.compositions.remove("card").unwrap();
        at_root.scene.graph = card.scene.graph;
        let errors = at_root.build().unwrap_err();
        assert_eq!(
            errors[0].to_string(),
            "node 1: `prop('alpha')` is only available inside a composition template, in `=prop('alpha')`"
        );
    }

    #[test]
    fn nested_text_fields_and_expression_sources_change_the_fingerprint() {
        let value = scene();
        let expected = parse(&value).fingerprint();
        for (field, replacement) in [
            ("baseline_shift", json!(3)),
            ("font_features/tnum", json!("=frame / 3")),
            ("underline/style", json!("wavy")),
            // Same evaluated value, different source text.
            ("underline/thickness", json!("=frame / 2 + 0")),
            ("color/stops/1/offset", json!(0.75)),
        ] {
            let mut changed = value.clone();
            let path = format!("/nodes/0/params/content/0/{field}");
            *changed.pointer_mut(&path).unwrap() = replacement;
            assert_ne!(expected, parse(&changed).fingerprint(), "{path}");
        }
    }

    #[test]
    fn composition_function_bodies_change_the_fingerprint() {
        let mut value = scene();
        value["functions"] = json!({ "thickness()": "frame / 2" });
        *value
            .pointer_mut("/nodes/0/params/content/0/underline/thickness")
            .unwrap() = json!("=thickness()");
        let expected = parse(&value).fingerprint();
        // The call's source is unchanged; only the body it expands to differs.
        value["functions"]["thickness()"] = json!("frame / 3");
        assert_ne!(expected, parse(&value).fingerprint());
    }

    #[test]
    fn composition_shader_sources_change_the_fingerprint() {
        let mut value = scene();
        value["shaders"] =
            json!({ "fill": "@compute @workgroup_size(8, 8, 1) fn cs_main() {} // one" });
        value["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "id": 9, "type": "wgsl_shader", "params": { "shader": "shader:fill" } }));
        value["connections"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "from_node": 2, "to_node": 9, "to_port": "source" }));
        let expected = parse(&value).fingerprint();
        // The node's `shader` is unchanged; only the entry it names differs.
        value["shaders"]["fill"] =
            json!("@compute @workgroup_size(8, 8, 1) fn cs_main() {} // two");
        assert_ne!(expected, parse(&value).fingerprint());
    }

    #[test]
    fn rewiring_an_input_changes_the_fingerprint() {
        let value = scene();
        let expected = parse(&value).fingerprint();
        let mut rewired = value.clone();
        rewired["connections"][0]["from_node"] = json!(2);
        assert_ne!(expected, parse(&rewired).fingerprint());
    }

    #[test]
    fn canvas_timeline_and_template_content_change_the_fingerprint() {
        let value = scene();
        let expected = parse(&value).fingerprint();
        for (path, replacement) in [
            ("/render_settings/width", json!(800)),
            ("/timeline/fps", json!(60)),
            (
                "/compositions/card/render_settings",
                json!({ "width": 800, "height": 360 }),
            ),
            (
                "/compositions/card/timeline",
                json!({ "fps": 60, "duration_frames": 90 }),
            ),
            ("/compositions/card/props/title/default", json!("New title")),
            (
                "/compositions/card/nodes/0/params/content/0/text",
                json!("New text"),
            ),
        ] {
            let mut changed = value.clone();
            *changed.pointer_mut(path).unwrap() = replacement;
            assert_ne!(expected, parse(&changed).fingerprint(), "{path}");
        }
    }
}
