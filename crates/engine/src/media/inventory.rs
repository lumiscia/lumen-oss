//! What a composition needs from its host before it renders: the media its nodes and audio
//! clips name, the assets its expressions read the metadata of, and the font families its text
//! uses.

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
};

use serde::Serialize;

use crate::{
    audio::{AudioContent, AudioGain},
    composition::{
        Composition, CompositionBuilder, CompositionTemplate, PropDef, PropKind, Scene,
        asset_reads, bare_prop_read,
    },
    error::At,
    expr::{BuiltinFn, ExprNode, Expression, ExpressionValue, functions::visit},
    gpu::frame_graph::RecordNode,
    node::{
        ClipPropValue, Deferred, MediaSource, MediaValue, Node, NodeId, NodeKind, PropertyEval,
        PropertyRead,
    },
};

use super::AssetKind;

/// A param of a node, in the root composition or in a template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "metadata", derive(schemars::JsonSchema))]
pub struct NodeParamAt {
    /// The template the node is in, absent for the root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    pub node: NodeId,
    /// The param's path in the node's `params`, such as `source` or `content[1].font_family`,
    /// or empty for an expression nested in a param.
    pub param: String,
}

impl NodeParamAt {
    pub fn at(&self) -> At {
        At::param(self.node, &self.param).in_template(self.template.as_deref())
    }
}

impl fmt::Display for NodeParamAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.at().fmt(f)
    }
}

/// Where a composition names a source or reads its metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "metadata", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum MediaLocation {
    Node(NodeParamAt),
    /// The `source` of a clip of an audio timeline, in the root or in a template, or the asset
    /// prop `prop` a clip placing a composition binds.
    #[serde(rename_all = "camelCase")]
    AudioClip {
        #[serde(skip_serializing_if = "Option::is_none")]
        template: Option<String>,
        track: String,
        clip: String,
        /// The clip's position in the timeline's `clips`.
        index: usize,
        /// The asset prop of the placed composition that the clip binds the media to.
        #[serde(skip_serializing_if = "Option::is_none")]
        prop: Option<String>,
    },
    /// A value outside the nodes, in the root or in a template, such as
    /// `timeline.duration_frames` or an audio clip's `gain`.
    #[serde(rename_all = "camelCase")]
    Field {
        #[serde(skip_serializing_if = "Option::is_none")]
        template: Option<String>,
        /// The value's JSON pointer in its scene, such as `/audio/clips/0/gain`.
        pointer: String,
    },
}

impl MediaLocation {
    /// The JSON pointer from its scene to what it names: an audio clip's `source` or the prop it
    /// binds, or a field itself. Empty for a node.
    pub(crate) fn audio_clip_field(&self) -> String {
        match self {
            Self::Node(_) => String::new(),
            Self::Field { pointer, .. } => pointer.clone(),
            Self::AudioClip {
                index, prop: None, ..
            } => format!("/audio/clips/{index}/source"),
            Self::AudioClip {
                index,
                prop: Some(prop),
                ..
            } => format!(
                "/audio/clips/{index}/props/{}",
                crate::diagnostic::escape(prop)
            ),
        }
    }
}

impl fmt::Display for MediaLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Node(at) => at.fmt(f),
            Self::AudioClip {
                template,
                track,
                clip,
                prop,
                ..
            } => {
                let scene = At::default().in_template(template.as_deref());
                write!(
                    f,
                    "{}audio clip `{clip}` on track `{track}`",
                    scene.prefix()
                )?;
                match prop {
                    Some(prop) => write!(f, " prop `{prop}`"),
                    None => Ok(()),
                }
            }
            Self::Field { template, pointer } => {
                let scene = At::default().in_template(template.as_deref());
                write!(f, "{}`{}`", scene.prefix(), crate::json::dotted(pointer))
            }
        }
    }
}

/// One place a source is used, and the kinds of media it reads there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "metadata", derive(schemars::JsonSchema))]
pub struct MediaUse {
    pub at: MediaLocation,
    pub kinds: Vec<AssetKind>,
}

/// A source the composition names as written (a path, a URL or a name the host binds), with
/// each place it is used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "metadata", derive(schemars::JsonSchema))]
pub struct MediaDependency {
    pub source: String,
    /// The kinds of media the uses read, without repeats, in the order the uses first name them.
    pub kinds: Vec<AssetKind>,
    pub uses: Vec<MediaUse>,
}

/// A font family a text node names as a literal. A family is not a media source: the host
/// resolves it by name, falling back to its own fonts, unless it binds the name to stored media.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "metadata", derive(schemars::JsonSchema))]
pub struct FontDependency {
    pub family: String,
    pub uses: Vec<NodeParamAt>,
}

/// Everything a composition needs before it renders, found without rendering it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "metadata", derive(schemars::JsonSchema))]
pub struct MediaInventory {
    /// Each distinct source, in the order the root's nodes, the templates' nodes and then the
    /// audio first name it.
    pub media: Vec<MediaDependency>,
    pub fonts: Vec<FontDependency>,
}

/// One place the composition names media or a font, as the walk finds it.
pub(crate) enum Found<Name = String> {
    Media {
        source: Name,
        kinds: Vec<AssetKind>,
        at: MediaLocation,
        /// The kind of the asset prop a clip binds `source` to, for a clip's binding.
        prop: Option<AssetKind>,
    },
    Font {
        family: Name,
        at: NodeParamAt,
    },
    /// A `media_*` call reading the metadata of `name`: written as a literal, or bound by a clip
    /// to an asset prop the call reads, where the clip binds it.
    Metadata {
        name: Name,
        builtin: BuiltinFn,
        at: MediaLocation,
    },
    /// A `media_*` call whose argument names no asset, with what is wrong with it.
    BadMetadataRead {
        at: MediaLocation,
        details: String,
    },
}

impl Found<&str> {
    /// Only preflight keeps uses across the move from builder to composition.
    pub(crate) fn into_owned(self) -> Found {
        match self {
            Self::Media {
                source,
                kinds,
                at,
                prop,
            } => Found::Media {
                source: source.to_owned(),
                kinds,
                at,
                prop,
            },
            Self::Font { family, at } => Found::Font {
                family: family.to_owned(),
                at,
            },
            Self::Metadata { name, builtin, at } => Found::Metadata {
                name: name.to_owned(),
                builtin,
                at,
            },
            Self::BadMetadataRead { at, details } => Found::BadMetadataRead { at, details },
        }
    }
}

impl Composition {
    /// The media and font families this composition names, with where each is used. Sources
    /// that are set to the same string appear once, with all their uses. Unset (empty) sources
    /// are left out.
    ///
    /// A template's media sources that read an asset prop are listed where clips bind the prop
    /// to a name, at the clip's `props.<name>`, read as the kinds the template's uses of the
    /// prop read, through the templates it forwards the prop to. Each clip is listed once, not
    /// once for each time the clip is played.
    ///
    /// A use's kinds are those of the place reading it that the source's declared kind can be
    /// read as: its own, or the sound of a video. An expression reading a declared asset's
    /// metadata uses it as its declared kind.
    pub fn media_dependencies(&self) -> MediaInventory {
        let mut inventory = InventoryBuilder::default();
        walk(self.parts(), &mut |found| {
            inventory.record(self.assets(), found)
        });
        inventory.result
    }
}

/// Keep one entry per name as we encounter its uses, in document order.
#[derive(Default)]
pub(crate) struct InventoryBuilder {
    pub result: MediaInventory,
    media: HashMap<String, usize>,
    fonts: HashMap<String, usize>,
}

impl InventoryBuilder {
    // Both preflight and finished compositions supply validated media and metadata names.
    // A font family may resolve through the host without an asset declaration.
    pub fn record(&mut self, assets: &BTreeMap<String, AssetKind>, found: Found<&str>) {
        match found {
            Found::Media {
                source, kinds, at, ..
            } => {
                self.add(source, asset_reads(assets[source], &kinds), at);
            }
            Found::Metadata { name, at, .. } => self.add(name, vec![assets[name]], at),
            Found::Font { family, at } => {
                let fonts = &mut self.result.fonts;
                let index = *self.fonts.entry(family.to_owned()).or_insert_with(|| {
                    fonts.push(FontDependency {
                        family: family.to_owned(),
                        uses: Vec::new(),
                    });
                    fonts.len() - 1
                });
                let uses = &mut fonts[index].uses;
                if !uses.contains(&at) {
                    uses.push(at);
                }
            }
            Found::BadMetadataRead { .. } => {}
        }
    }

    fn add(&mut self, source: &str, kinds: Vec<AssetKind>, at: MediaLocation) {
        let media = &mut self.result.media;
        let index = self.media.get(source).copied().unwrap_or_else(|| {
            let index = media.len();
            self.media.insert(source.to_owned(), index);
            media.push(MediaDependency {
                source: source.to_owned(),
                kinds: Vec::new(),
                uses: Vec::new(),
            });
            index
        });
        let dependency = &mut media[index];
        for kind in &kinds {
            if !dependency.kinds.contains(kind) {
                dependency.kinds.push(*kind);
            }
        }
        let used = MediaUse { at, kinds };
        if !dependency.uses.contains(&used) {
            dependency.uses.push(used);
        }
    }
}

pub(crate) type RecordUse<'a> = dyn FnMut(&BTreeMap<String, AssetKind>, Found<&str>) + 'a;

/// Calls `f` with each place `parts` names media, reads an asset's metadata or names a font: the
/// nodes of the root and then of each template, in id order, with the asset props each clip
/// binds, then the root's load expressions, and then the audio timelines.
pub(crate) fn walk(parts: &CompositionBuilder, f: &mut dyn FnMut(Found<&str>)) {
    let mut reads = AssetPropReads::new(&parts.compositions);
    let templates = parts
        .compositions
        .iter()
        .map(|(name, template)| (Some(name.as_str()), &template.scene, Some(&template.props)));
    for (template, scene, props) in std::iter::once((None, &parts.scene, None)).chain(templates) {
        walk_nodes(template, scene, props, &mut reads, f);
    }
    for (target, expression) in &parts.load_expressions {
        let at = MediaLocation::Field {
            template: None,
            pointer: target.pointer(),
        };
        visit_reads(expression, None, &at, f);
    }
    let timelines = std::iter::once((None, parts.audio.as_ref(), None)).chain(
        (parts.compositions.iter()).map(|(name, template)| {
            (
                Some(name.as_str()),
                template.audio.as_ref(),
                Some(&template.props),
            )
        }),
    );
    for (template, audio, props) in timelines {
        let Some(audio) = audio else {
            continue;
        };
        let field = |pointer: String| MediaLocation::Field {
            template: template.map(str::to_string),
            pointer,
        };
        for (index, track) in audio.tracks.iter().enumerate() {
            if let AudioGain::Expr(expression) = &track.gain {
                let at = field(format!("/audio/tracks/{index}/gain"));
                visit_reads(expression, props, &at, f);
            }
        }
        for (index, clip) in audio.clips.iter().enumerate() {
            let at = |prop: Option<&str>| MediaLocation::AudioClip {
                template: template.map(str::to_string),
                track: clip.track_id.clone(),
                clip: clip.id.clone(),
                index,
                prop: prop.map(str::to_string),
            };
            clip.for_each_media_source(&mut |source| {
                if let MediaValue::Literal(value) = source.value {
                    f(Found::Media {
                        source: value,
                        kinds: source.kinds,
                        at: at(None),
                        prop: None,
                    });
                }
            });
            if let AudioGain::Expr(expression) = &clip.gain {
                let at = field(format!("/audio/clips/{index}/gain"));
                visit_reads(expression, props, &at, f);
            }
            if let AudioContent::Composition(placement) = &clip.content {
                for (key, value) in placement.timing() {
                    if let Some(Deferred::Expr(expression)) = value {
                        let at = field(format!("/audio/clips/{index}/{key}"));
                        visit_reads(expression, props, &at, f);
                    }
                }
                for (prop, value) in &placement.props.0 {
                    if let ClipPropValue::Expr(expression) = value {
                        let prop = crate::diagnostic::escape(prop);
                        let at = field(format!("/audio/clips/{index}/props/{prop}"));
                        visit_reads(expression, props, &at, f);
                    }
                    let ClipPropValue::Literal(serde_json::Value::String(source)) = value else {
                        continue;
                    };
                    let Some(read) = reads.get(&placement.composition, prop, true) else {
                        continue;
                    };
                    read.visit(source, at(Some(prop)), f);
                }
            }
        }
    }
}

fn walk_nodes<'a>(
    template: Option<&str>,
    scene: &'a Scene,
    props: Option<&BTreeMap<String, PropDef>>,
    reads: &mut AssetPropReads<'a>,
    f: &mut dyn FnMut(Found<&str>),
) {
    let mut nodes: Vec<&NodeKind> = scene.graph.nodes.values().collect();
    NodeKind::sort_by_id(&mut nodes);
    let at = |node: NodeId, param: &str| NodeParamAt {
        template: template.map(str::to_string),
        node,
        param: param.to_string(),
    };
    for node in nodes {
        let id = node.id();
        // A source an expression sets reads an asset prop, which the clips binding it list.
        node.for_each_media_source(&mut |MediaSource {
                                             param,
                                             kinds,
                                             value,
                                         }| {
            if let MediaValue::Literal(source) = value
                && !source.is_empty()
            {
                f(Found::Media {
                    source,
                    kinds,
                    at: MediaLocation::Node(at(id, param)),
                    prop: None,
                });
            }
        });
        if let NodeKind::Clip(clip) = node
            && let Some(name) = clip.template_name()
        {
            for (prop, value) in &clip.props().0 {
                let ClipPropValue::Literal(serde_json::Value::String(source)) = value else {
                    continue;
                };
                let Some(read) = reads.get(name, prop, false) else {
                    continue;
                };
                let bound = MediaLocation::Node(at(id, &format!("props.{prop}")));
                read.visit(source, bound, f);
            }
        }
        for (param, family) in node.literal_font_families() {
            if !family.is_empty() {
                f(Found::Font {
                    family,
                    at: at(id, &param),
                });
            }
        }
        // Each expression of a param, or of a clip prop, is located at it, and any other one
        // nested in a param at the node.
        let mut located = Vec::new();
        for param in node.param_ids() {
            if let Some(PropertyRead::Expr(expression)) = node.get_property(param) {
                located.push(expression as *const Expression);
                visit_reads(expression, props, &MediaLocation::Node(at(id, param)), f);
            }
        }
        if let NodeKind::Clip(clip) = node {
            for (prop, value) in &clip.props().0 {
                if let ClipPropValue::Expr(expression) = value {
                    located.push(expression as *const Expression);
                    let param = format!("props.{prop}");
                    visit_reads(expression, props, &MediaLocation::Node(at(id, &param)), f);
                }
            }
        }
        node.for_each_expression(&mut |expression| {
            if !located.contains(&(expression as *const Expression)) {
                visit_reads(expression, props, &MediaLocation::Node(at(id, "")), f);
            }
        });
    }
}

/// Calls `f` with each asset `expression` reads the metadata of as a literal, each `media_*`
/// call whose argument names no asset, and, when `at` is a node's param, each font family a
/// `text_width` or `text_height` call measures in as a literal. A call reading an asset prop of
/// `props`, the template's, is left to the clips that bind it.
fn visit_reads(
    expression: &Expression,
    props: Option<&BTreeMap<String, PropDef>>,
    at: &MediaLocation,
    f: &mut dyn FnMut(Found<&str>),
) {
    visit(expression.ast(), &mut |part| {
        let ExprNode::Builtin(builtin, args) = part else {
            return;
        };
        if builtin.reads_media() {
            match metadata_argument(args) {
                Argument::Name(name) => f(Found::Metadata {
                    name,
                    builtin: *builtin,
                    at: at.clone(),
                }),
                Argument::Prop(prop) if is_asset_prop(props, prop) => {}
                argument => f(Found::BadMetadataRead {
                    at: at.clone(),
                    details: argument.problem(*builtin, props.is_some()),
                }),
            }
        } else if let (BuiltinFn::TextWidth | BuiltinFn::TextHeight, MediaLocation::Node(at)) =
            (builtin, at)
            && let Some(ExprNode::Literal(ExpressionValue::String(family))) = args.get(3)
            && !family.is_empty()
        {
            f(Found::Font {
                family,
                at: at.clone(),
            });
        }
    });
}

/// What a `media_*` call is given to name an asset.
enum Argument<'e> {
    Name(&'e str),
    Prop(&'e str),
    Other,
}

impl Argument<'_> {
    /// Why this argument of a call to `builtin` names no asset, in a template or at the root.
    fn problem(&self, builtin: BuiltinFn, in_template: bool) -> String {
        let name = builtin.name();
        let takes = if in_template {
            format!(
                "it takes the name of a declared asset, such as `{name}('intro')`, or an asset \
                 prop, such as `{name}(prop('film'))`"
            )
        } else {
            format!("it takes the name of a declared asset, such as `{name}('intro')`")
        };
        match self {
            Self::Prop(prop) if in_template => {
                format!("`{name}` reads `prop('{prop}')`, which is not an asset prop; {takes}")
            }
            _ => format!("`{name}` is given something other than an asset's name; {takes}"),
        }
    }
}

fn metadata_argument(args: &[ExprNode]) -> Argument<'_> {
    match args {
        [ExprNode::Literal(ExpressionValue::String(name))] => Argument::Name(name),
        [ExprNode::Builtin(BuiltinFn::Prop, prop)] => match prop.as_slice() {
            [ExprNode::Literal(ExpressionValue::String(prop))] => Argument::Prop(prop),
            _ => Argument::Other,
        },
        _ => Argument::Other,
    }
}

fn is_asset_prop(props: Option<&BTreeMap<String, PropDef>>, prop: &str) -> bool {
    props
        .and_then(|props| props.get(prop))
        .is_some_and(|def| matches!(def.kind, PropKind::Asset(_)))
}

/// The `media_*` calls in `expression` that read the asset prop `prop`.
fn metadata_reads_of_prop(expression: &Expression, prop: &str, reads: &mut Vec<BuiltinFn>) {
    visit(expression.ast(), &mut |part| {
        if let ExprNode::Builtin(builtin, args) = part
            && builtin.reads_media()
            && matches!(metadata_argument(args), Argument::Prop(read) if read == prop)
        {
            reads.push(*builtin);
        }
    });
}

/// What a template's uses of one of its asset props read.
#[derive(Clone)]
struct PropReads {
    /// The kind the prop holds.
    kind: AssetKind,
    /// The kinds the template's media params and audio clips read it as, in the order its nodes
    /// and then its audio first read them, or the prop's own kind when nothing does.
    kinds: Vec<AssetKind>,
    /// The `media_*` calls that read the metadata of what it holds, without repeats.
    metadata: Vec<BuiltinFn>,
}

impl PropReads {
    fn visit(self, source: &str, at: MediaLocation, f: &mut dyn FnMut(Found<&str>)) {
        for builtin in self.metadata {
            f(Found::Metadata {
                name: source,
                builtin,
                at: at.clone(),
            });
        }
        f(Found::Media {
            source,
            kinds: self.kinds,
            at,
            prop: Some(self.kind),
        });
    }
}

/// What each asset prop of a template is read as, found once per template and prop without
/// following the clips that play the template.
struct AssetPropReads<'a> {
    compositions: &'a BTreeMap<String, CompositionTemplate>,
    found: HashMap<(&'a str, &'a str, bool), PropReads>,
}

impl<'a> AssetPropReads<'a> {
    fn new(compositions: &'a BTreeMap<String, CompositionTemplate>) -> Self {
        Self {
            compositions,
            found: HashMap::new(),
        }
    }

    /// What asset prop `prop` of template `template` is read as, through the templates it
    /// forwards the prop to: by the template's audio when `sound`, as an audio clip places it,
    /// and otherwise by its nodes, as a `clip` node places it. `None` when `prop` is not an asset
    /// prop of the template.
    fn get(&mut self, template: &str, prop: &str, sound: bool) -> Option<PropReads> {
        let (template, def) = self.compositions.get_key_value(template)?;
        let (prop, prop_def) = def.props.get_key_value(prop)?;
        let PropKind::Asset(kind) = prop_def.kind else {
            return None;
        };
        let key = (template.as_str(), prop.as_str(), sound);
        if let Some(found) = self.found.get(&key) {
            return Some(found.clone());
        }
        // A template that plays itself is refused by validation; this stops the walk going round.
        let unread = PropReads {
            kind,
            kinds: vec![kind],
            metadata: Vec::new(),
        };
        self.found.insert(key, unread);
        let reads_prop = |expression: &Expression| bare_prop_read(expression) == Some(prop);
        let mut kinds = Vec::new();
        let mut metadata = Vec::new();
        let mut nodes: Vec<&NodeKind> = def.scene.graph.nodes.values().collect();
        NodeKind::sort_by_id(&mut nodes);
        if sound {
            nodes.clear();
        }
        for node in nodes {
            node.for_each_media_source(&mut |source| {
                if let MediaValue::Expression(expression) = source.value
                    && reads_prop(expression)
                {
                    kinds.extend(asset_reads(kind, &source.kinds));
                }
            });
            node.for_each_expression(&mut |expression| {
                metadata_reads_of_prop(expression, prop, &mut metadata);
            });
            if let NodeKind::Clip(clip) = node
                && let Some(name) = clip.template_name()
            {
                for (inner, value) in &clip.props().0 {
                    if let ClipPropValue::Expr(expression) = value
                        && reads_prop(expression)
                        && let Some(forwarded) = self.get(name, inner, false)
                    {
                        kinds.extend(forwarded.kinds);
                        metadata.extend(forwarded.metadata);
                    }
                }
            }
        }
        if let Some(audio) = def.audio.as_ref().filter(|_| sound) {
            for gain in (audio.tracks.iter().map(|track| &track.gain))
                .chain(audio.clips.iter().map(|clip| &clip.gain))
            {
                if let AudioGain::Expr(expression) = gain {
                    metadata_reads_of_prop(expression, prop, &mut metadata);
                }
            }
            for clip in &audio.clips {
                clip.for_each_media_source(&mut |source| {
                    if let MediaValue::Expression(expression) = source.value
                        && reads_prop(expression)
                    {
                        kinds.extend(asset_reads(kind, &source.kinds));
                    }
                });
                if let AudioContent::Composition(placement) = &clip.content {
                    for (_, value) in placement.timing() {
                        if let Some(Deferred::Expr(expression)) = value {
                            metadata_reads_of_prop(expression, prop, &mut metadata);
                        }
                    }
                    for (inner, value) in &placement.props.0 {
                        let ClipPropValue::Expr(expression) = value else {
                            continue;
                        };
                        metadata_reads_of_prop(expression, prop, &mut metadata);
                        if reads_prop(expression)
                            && let Some(forwarded) = self.get(&placement.composition, inner, true)
                        {
                            kinds.extend(forwarded.kinds);
                            metadata.extend(forwarded.metadata);
                        }
                    }
                }
            }
        }
        dedup(&mut kinds);
        dedup(&mut metadata);
        if kinds.is_empty() {
            kinds.push(kind);
        }
        let found = PropReads {
            kind,
            kinds,
            metadata,
        };
        self.found.insert(key, found.clone());
        Some(found)
    }
}

/// `items` without repeats, each where it first appears.
fn dedup<T: PartialEq + Copy>(items: &mut Vec<T>) {
    let mut seen = Vec::new();
    items.retain(|item| {
        let first = !seen.contains(item);
        seen.push(*item);
        first
    });
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::json::parse_value;

    fn composition(nodes: Value, extra: Value) -> Composition {
        let mut nodes = nodes;
        nodes.as_array_mut().unwrap().extend([
            json!({ "id": 100, "type": "media_output" }),
            json!({ "id": 101, "type": "background" }),
        ]);
        let mut document = json!({
            "timeline": { "duration_frames": 1 },
            "render_settings": { "width": 16, "height": 16 },
            "nodes": nodes,
            "connections": [{ "from_node": 101, "to_node": 100, "to_port": "source" }],
        });
        for (key, value) in extra.as_object().into_iter().flatten() {
            document[key] = value.clone();
        }
        parse_value(&document).unwrap_or_else(|error| panic!("{error:#}"))
    }

    fn media_in(id: u64, source: &str) -> Value {
        json!({ "id": id, "type": "media_in", "params": { "source": source } })
    }

    fn at_node(template: Option<&str>, node: u64, param: &str) -> MediaLocation {
        MediaLocation::Node(NodeParamAt {
            template: template.map(str::to_string),
            node: NodeId::new(node),
            param: param.to_string(),
        })
    }

    #[test]
    fn a_source_used_twice_is_listed_once_with_both_uses_as_its_declared_kind() {
        let inventory = composition(
            json!([
                media_in(1, "logo.png"),
                media_in(2, "clip.mp4"),
                media_in(3, "logo.png"),
                media_in(5, ""),
            ]),
            json!({ "assets": { "logo.png": "image", "clip.mp4": "video" } }),
        )
        .media_dependencies();

        let sources: Vec<_> = inventory
            .media
            .iter()
            .map(|dependency| dependency.source.as_str())
            .collect();
        assert_eq!(sources, ["logo.png", "clip.mp4"]);
        let logo = &inventory.media[0];
        assert_eq!(logo.kinds, [AssetKind::Image]);
        assert_eq!(
            logo.uses,
            [
                MediaUse {
                    at: at_node(None, 1, "source"),
                    kinds: vec![AssetKind::Image]
                },
                MediaUse {
                    at: at_node(None, 3, "source"),
                    kinds: vec![AssetKind::Image]
                },
            ]
        );
        assert_eq!(inventory.media[1].kinds, [AssetKind::Video]);
    }

    #[test]
    fn templates_name_their_media_under_the_template() {
        let inventory = composition(
            json!([media_in(1, "logo.png")]),
            json!({
                "assets": { "logo.png": "image" },
                "compositions": {
                    "card": {
                        "nodes": [
                            media_in(1, "logo.png"),
                            { "id": 3, "type": "text", "params": { "font_family": "Display" } },
                            { "id": 4, "type": "media_output" }
                        ],
                        "connections": [{ "from_node": 3, "to_node": 4, "to_port": "source" }]
                    }
                }
            }),
        )
        .media_dependencies();

        assert_eq!(
            inventory.media[0]
                .uses
                .iter()
                .map(|usage| usage.at.clone())
                .collect::<Vec<_>>(),
            [
                at_node(None, 1, "source"),
                at_node(Some("card"), 1, "source")
            ]
        );
        assert_eq!(inventory.fonts.len(), 1);
        assert_eq!(inventory.fonts[0].uses[0].template.as_deref(), Some("card"));
    }

    /// Each clip lists the names it binds once, however often the clip is played, as the kinds
    /// its template reads the prop as, through the templates it forwards the prop to: its nodes
    /// for a `clip` node, and its audio for an audio clip.
    #[test]
    fn asset_props_are_listed_where_clips_bind_them() {
        let clip = |id: u64, props: Value| json!({ "id": id, "type": "clip", "params": { "composition": "card", "props": props } });
        let inventory = composition(
            json!([
                clip(1, json!({ "logo": "logo.png", "film": "film.mp4" })),
                clip(2, json!({ "logo": "logo.png", "film": "other.mp4" })),
            ]),
            json!({
                "assets": { "logo.png": "image", "film.mp4": "video", "other.mp4": "video" },
                "audio": {
                    "tracks": [{ "id": "t" }],
                    "clips": [{ "id": "p", "composition": "card", "track_id": "t",
                                "props": { "logo": "logo.png", "film": "film.mp4" } }]
                },
                "compositions": {
                    "card": {
                        "props": {
                            "logo": { "type": "asset", "kind": "image" },
                            "film": { "type": "asset", "kind": "video" }
                        },
                        "nodes": [
                            media_in(1, "=prop('film')"),
                            { "id": 2, "type": "clip", "params": {
                                "composition": "badge", "props": { "mark": "=prop('logo')" } } },
                            { "id": 3, "type": "media_output" }
                        ],
                        "connections": [{ "from_node": 1, "to_node": 3, "to_port": "source" }],
                        "audio": {
                            "tracks": [{ "id": "t" }],
                            "clips": [{ "id": "a", "source": "=prop('film')", "track_id": "t",
                                        "start_seconds": 0, "duration_seconds": 0.01 }]
                        }
                    },
                    "badge": {
                        "props": { "mark": { "type": "asset", "kind": "image" } },
                        "nodes": [
                            media_in(1, "=prop('mark')"),
                            { "id": 2, "type": "media_output" }
                        ],
                        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
                    }
                }
            }),
        )
        .media_dependencies();

        let placed = |prop: &str| MediaLocation::AudioClip {
            template: None,
            track: "t".to_string(),
            clip: "p".to_string(),
            index: 0,
            prop: Some(prop.to_string()),
        };
        let listed: Vec<_> = inventory
            .media
            .iter()
            .map(|dependency| {
                let uses = dependency.uses.iter().map(|usage| usage.at.clone());
                (
                    dependency.source.as_str(),
                    dependency.kinds.clone(),
                    uses.collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            listed,
            [
                (
                    "film.mp4",
                    vec![AssetKind::Video, AssetKind::Audio],
                    vec![at_node(None, 1, "props.film"), placed("film")]
                ),
                (
                    "logo.png",
                    vec![AssetKind::Image],
                    vec![
                        at_node(None, 1, "props.logo"),
                        at_node(None, 2, "props.logo"),
                        placed("logo")
                    ]
                ),
                (
                    "other.mp4",
                    vec![AssetKind::Video],
                    vec![at_node(None, 2, "props.film")]
                ),
            ]
        );
    }

    #[test]
    fn audio_clips_read_audio_and_the_sound_of_videos() {
        let inventory = composition(
            json!([media_in(1, "film")]),
            json!({
                "assets": { "film": "video", "song": "audio" },
                "audio": {
                    "tracks": [{ "id": "t" }],
                    "clips": [
                        { "id": "a", "source": "film", "track_id": "t", "start_seconds": 0, "duration_seconds": 0.01 },
                        { "id": "b", "source": "song", "track_id": "t", "start_seconds": 0, "duration_seconds": 0.01 }
                    ]
                }
            }),
        )
        .media_dependencies();

        let film = &inventory.media[0];
        assert_eq!(film.kinds, [AssetKind::Video, AssetKind::Audio]);
        assert_eq!(
            film.uses[1],
            MediaUse {
                at: MediaLocation::AudioClip {
                    template: None,
                    track: "t".to_string(),
                    clip: "a".to_string(),
                    index: 0,
                    prop: None,
                },
                kinds: vec![AssetKind::Audio]
            }
        );
        assert_eq!(inventory.media[1].source, "song");
        assert_eq!(inventory.media[1].kinds, [AssetKind::Audio]);
    }

    #[test]
    fn font_families_are_listed_apart_from_media() {
        let inventory = composition(
            json!([{ "id": 1, "type": "text", "params": {
                "font_family": "Display",
                "content": [{ "text": "a", "font_family": "Brand" }, { "text": "b" }]
            } }]),
            json!({ "assets": { "Brand": "font" } }),
        )
        .media_dependencies();

        assert!(inventory.media.is_empty());
        let families: Vec<_> = inventory
            .fonts
            .iter()
            .map(|font| (font.family.as_str(), font.uses[0].param.as_str()))
            .collect();
        assert_eq!(
            families,
            [
                ("Display", "font_family"),
                ("Brand", "content[0].font_family")
            ]
        );
    }

    #[test]
    fn the_inventory_serializes_as_the_bindings_return_it() {
        let inventory = composition(
            json!([media_in(1, "clip.mp4")]),
            json!({
                "assets": { "clip.mp4": "video", "song.mp3": "audio" },
                "audio": {
                    "tracks": [{ "id": "t" }],
                    "clips": [{ "id": "a", "source": "song.mp3", "track_id": "t", "start_seconds": 0, "duration_seconds": 0.01 }]
                }
            }),
        )
        .media_dependencies();

        assert_eq!(
            serde_json::to_value(&inventory).unwrap(),
            json!({
                "media": [
                    {
                        "source": "clip.mp4",
                        "kinds": ["video"],
                        "uses": [{
                            "at": { "type": "node", "node": 1, "param": "source" },
                            "kinds": ["video"]
                        }]
                    },
                    {
                        "source": "song.mp3",
                        "kinds": ["audio"],
                        "uses": [{
                            "at": { "type": "audioClip", "track": "t", "clip": "a", "index": 0 },
                            "kinds": ["audio"]
                        }]
                    }
                ],
                "fonts": []
            })
        );
    }

    #[cfg(feature = "3d")]
    #[test]
    fn models_and_environment_maps_are_media_of_their_own_kinds() {
        let inventory = composition(
            json!([
                { "id": 1, "type": "model_3d", "params": { "source": "robot" } },
                { "id": 2, "type": "render_3d", "params": { "environment_map": "sky.hdr" } },
            ]),
            json!({
                "assets": { "robot": "model", "sky.hdr": "environment" },
                "connections": [
                    { "from_node": 101, "to_node": 100, "to_port": "source" },
                    { "from_node": 1, "to_node": 2, "to_port": "scene" }
                ]
            }),
        )
        .media_dependencies();

        let kinds: Vec<_> = inventory
            .media
            .iter()
            .map(|dependency| (dependency.source.as_str(), dependency.kinds.clone()))
            .collect();
        assert_eq!(
            kinds,
            [
                ("robot", vec![AssetKind::Model]),
                ("sky.hdr", vec![AssetKind::Environment])
            ]
        );
    }

    /// Every node declares the params it reads media from with `#[media(...)]`, so a node
    /// built from JSON reports each one.
    #[cfg(feature = "metadata")]
    #[test]
    fn every_declared_media_param_is_visited() {
        let mut declared = 0;
        for schema in NodeKind::schemas() {
            for property in schema
                .properties
                .iter()
                .filter(|property| property.media.is_some())
            {
                let media = property.media.unwrap();
                assert_eq!(media.param, property.id);
                let mut params = serde_json::Map::new();
                params.insert(property.id.to_string(), json!("a.bin"));
                let node = NodeKind::from_json(schema.kind, NodeId::new(1), Some(&params))
                    .unwrap_or_else(|error| panic!("{}: {error:?}", schema.kind));

                let mut visited = Vec::new();
                node.for_each_media_source(&mut |source| {
                    visited.push((source.param, source.value.clone(), source.kinds.clone()));
                });
                let (_, value, kinds) = visited
                    .iter()
                    .find(|(param, ..)| *param == property.id)
                    .unwrap_or_else(|| panic!("{}.{} is not visited", schema.kind, property.id));
                assert_eq!(*value, MediaValue::Literal("a.bin"));
                assert_eq!(kinds.as_slice(), media.kinds);
                declared += 1;
            }
        }
        assert_eq!(
            declared, 4,
            "media_in.source, model_3d.source, render_3d.environment_map, color_grade.lut_source"
        );
    }

    /// A param that looks like it names a file must declare `#[media(...)]`, or be listed here
    /// with why it doesn't.
    #[cfg(feature = "metadata")]
    #[test]
    fn params_that_look_like_sources_declare_media_or_say_why_not() {
        const NOT_MEDIA: [(&str, &str, &str); 2] = [
            (
                "color_grade",
                "lut",
                "inline LUT stops or `identity`, not a file",
            ),
            (
                "render_3d",
                "environment",
                "the brightness of the environment light",
            ),
        ];
        const NAMES: [&str; 12] = [
            "source",
            "src",
            "url",
            "uri",
            "path",
            "file",
            "environment",
            "model",
            "image",
            "video",
            "audio",
            "lut",
        ];
        const SUFFIXES: [&str; 5] = ["_source", "_src", "_url", "_uri", "_file"];
        for schema in NodeKind::schemas() {
            for property in &schema.properties {
                let looks_like_a_source = NAMES.contains(&property.id)
                    || SUFFIXES.iter().any(|suffix| property.id.ends_with(suffix));
                let excused = NOT_MEDIA
                    .iter()
                    .any(|(kind, id, _)| *kind == schema.kind && *id == property.id);
                assert!(
                    !looks_like_a_source || property.media.is_some() || excused,
                    "`{}.{}` looks like a media source: declare `#[media(...)]` on it, or add it to NOT_MEDIA with the reason it is not one",
                    schema.kind,
                    property.id
                );
                // The schema's `source_id` role and `#[media(...)]` mark the same params.
                assert_eq!(
                    property.constraints.role == Some("source_id"),
                    property.media.is_some(),
                    "`{}.{}` has one of `role = \"source_id\"` and `#[media(...)]` without the other",
                    schema.kind,
                    property.id
                );
            }
        }
    }

    #[test]
    fn a_template_name_too_long_to_repeat_is_rejected() {
        let document = |name: &str| {
            serde_json::json!({
                "timeline": { "duration_frames": 1 },
                "render_settings": { "width": 1, "height": 1 },
                "nodes": [],
                "connections": [],
                "compositions": { name: { "nodes": [], "connections": [] } },
            })
        };
        let error = crate::json::parse_value(&document(&"a".repeat(257)))
            .map(|_| ())
            .unwrap_err()
            .to_string();
        assert!(error.contains("257 bytes long; the most is 256"), "{error}");
    }
}
