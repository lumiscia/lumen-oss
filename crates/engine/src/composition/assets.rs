//! The root's `assets`: the names a composition reads media and required fonts by, each with the
//! kind of asset it is.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

use super::{
    Composition, CompositionBuilder, PropDef, PropKind, asset_kind_list, asset_reads,
    bare_prop_read,
};
use crate::{
    error::{At, DocumentError, GraphValidationError, LumenError},
    expr::BuiltinFn,
    graph::Graph,
    media::{
        AssetKind, Found, MediaLocation, binding_name_problem, has_value, source_name_problem,
        walk_media,
    },
    node::{
        Deferred, MediaValue, Node, NodeKind,
        source::media_in::{MediaIn, MediaInSourceKind},
    },
};

const EMPTY_SOURCE: &str = "the source is empty: name a declared asset";

/// Sets what each `media_in` shows from the kind of asset its source is: the declared kind of the
/// name it holds, or the kind of the asset prop it reads.
pub(super) fn assign_media_kinds(builder: &mut CompositionBuilder) {
    let CompositionBuilder {
        scene,
        compositions,
        assets,
        ..
    } = builder;
    assign(&mut scene.graph, assets, None);
    for template in compositions.values_mut() {
        assign(&mut template.scene.graph, assets, Some(&template.props));
    }
}

fn assign(
    graph: &mut Graph,
    assets: &BTreeMap<String, AssetKind>,
    props: Option<&BTreeMap<String, PropDef>>,
) {
    for node in graph.nodes.values_mut() {
        let NodeKind::MediaIn(media) = node else {
            continue;
        };
        media.kind = match source_kind(media, assets, props) {
            Some(AssetKind::Video) => MediaInSourceKind::Video,
            _ => MediaInSourceKind::Image,
        };
    }
}

/// The kind of asset `media` reads: the declared kind of the name it holds, or the kind of the
/// asset prop it reads.
fn source_kind(
    media: &MediaIn,
    assets: &BTreeMap<String, AssetKind>,
    props: Option<&BTreeMap<String, PropDef>>,
) -> Option<AssetKind> {
    match &media.params.source {
        Deferred::Value(source) => assets.get(source).copied(),
        Deferred::Expr(expression) => bare_prop_read(expression)
            .and_then(|name| props?.get(name))
            .and_then(|def| match def.kind {
                PropKind::Asset(kind) => Some(kind),
                _ => None,
            }),
    }
}

/// Whether a declared asset of `declared` can be bound to an asset prop of `prop`: one of its
/// kind, or a video for a prop read as sound.
fn binds_prop(declared: AssetKind, prop: AssetKind) -> bool {
    declared == prop || (declared == AssetKind::Video && prop == AssetKind::Audio)
}

/// An error for each declaration with a name no composition can hold, each literal source or font
/// family with a reserved name, each source that names no declared asset or one of a kind its
/// reader can't read, and each `media_in` showing an image with playback params set.
pub(super) fn asset_problems(composition: &Composition) -> Vec<LumenError> {
    let assets = composition.assets();
    let mut errors: Vec<LumenError> = assets
        .keys()
        .filter_map(|name| {
            let problem = binding_name_problem(name)?;
            Some(
                DocumentError::Invalid {
                    at: At::default(),
                    pointer: format!("/assets/{}", crate::diagnostic::escape(name)),
                    details: format!("`assets`: {problem}"),
                }
                .into(),
            )
        })
        .collect();
    walk_media(composition.parts(), &mut |found| {
        let (name, at, problem) = match found {
            Found::Media {
                source,
                kinds,
                at,
                prop,
            } => (
                Cow::Borrowed(source),
                at,
                media_problem(assets, source, &kinds, prop),
            ),
            Found::Font { family, at } => {
                let problem = match assets.get(&*family) {
                    Some(&kind) if kind != AssetKind::Font => Some(Problem::WrongKind(format!(
                        "`{family}` is declared as {kind}, and a font family names a font"
                    ))),
                    _ => None,
                };
                (family, MediaLocation::Node(at), problem)
            }
            Found::Metadata { name, builtin, at } => {
                let problem = metadata_problem(assets, &name, builtin);
                (name, at, problem)
            }
            Found::BadMetadataRead { at, details } => {
                errors.push(Problem::Invalid(details).error(at));
                return;
            }
        };
        let problem = match source_name_problem(&name) {
            Some(reserved) => Problem::Invalid(reserved),
            None => match problem {
                Some(problem) => problem,
                None => return,
            },
        };
        errors.push(problem.error(at));
    });
    let scenes = std::iter::once((None, &composition.scene().graph, None)).chain(
        (composition.compositions().iter()).map(|(name, template)| {
            (
                Some(name.as_str()),
                &template.scene.graph,
                Some(&template.props),
            )
        }),
    );
    for (template, graph, props) in scenes {
        let reached = graph.reached();
        let mut nodes: Vec<&NodeKind> = graph.nodes.values().collect();
        NodeKind::sort_by_id(&mut nodes);
        for node in nodes {
            if let NodeKind::MediaIn(media) = node
                && matches!(&media.params.source, Deferred::Value(source) if source.is_empty())
                && reached.contains(&node.id())
            {
                errors.push(
                    DocumentError::InvalidParam {
                        at: At::param(node.id(), "source").in_template(template),
                        details: format!("`source`: {EMPTY_SOURCE}"),
                    }
                    .into(),
                );
            }
            if let NodeKind::MediaIn(media) = node
                && source_kind(media, assets, props) == Some(AssetKind::Image)
                && let Some(param) = media.playback_params_set().first()
            {
                errors.push(
                    DocumentError::InvalidParam {
                        at: At::param(node.id(), *param).in_template(template),
                        details: format!(
                            "`{param}` is set, but the source is an image, which has no frames \
                             to play: leave it out, or read a video"
                        ),
                    }
                    .into(),
                );
            }
        }
    }
    errors.extend(empty_clip_sources(composition));
    errors
}

/// An error for each audio clip with an empty source, which has nothing to play.
fn empty_clip_sources(composition: &Composition) -> Vec<LumenError> {
    let timelines = std::iter::once((None, composition.audio())).chain(
        (composition.compositions().iter())
            .map(|(name, template)| (Some(name.as_str()), template.audio.as_ref())),
    );
    let mut errors = Vec::new();
    for (template, audio) in timelines {
        for (index, clip) in audio
            .map_or(&[][..], |audio| &audio.clips)
            .iter()
            .enumerate()
        {
            clip.for_each_media_source(&mut |source| {
                if matches!(source.value, MediaValue::Literal("")) {
                    let at = MediaLocation::AudioClip {
                        template: template.map(str::to_string),
                        track: clip.track_id.clone(),
                        clip: clip.id.clone(),
                        index,
                        prop: None,
                    };
                    errors.push(Problem::Invalid(EMPTY_SOURCE.into()).error(at));
                }
            });
        }
    }
    errors
}

/// The declared assets no node, audio clip, font family or expression reads, in name order.
pub(crate) fn unused_assets(composition: &Composition) -> Vec<&str> {
    let mut unread: BTreeSet<&str> = composition.assets().keys().map(String::as_str).collect();
    walk_media(composition.parts(), &mut |found| match found {
        Found::Media { source, .. } => {
            unread.remove(source);
        }
        Found::Font { family: name, .. } | Found::Metadata { name, .. } => {
            unread.remove(&*name);
        }
        Found::BadMetadataRead { .. } => {}
    });
    unread.into_iter().collect()
}

/// A declared asset the composition's expressions read the metadata of: its declared kind, and
/// each `media_*` builtin that reads it with the first place it does, in the order found.
pub(crate) struct MetadataRead {
    pub kind: AssetKind,
    pub reads: Vec<(BuiltinFn, MediaLocation)>,
}

/// The declared assets whose metadata the `media_*` calls of `parts` read, by name, or an error
/// for each call that names no asset, an undeclared one, or one whose declared kind has no such
/// value. A call reading an asset prop reads what each clip binds the prop to.
pub(crate) fn metadata_reads(
    parts: &CompositionBuilder,
) -> Result<BTreeMap<String, MetadataRead>, Vec<LumenError>> {
    let mut reads = BTreeMap::new();
    let mut errors = Vec::new();
    walk_media(parts, &mut |found| match found {
        Found::Metadata { name, builtin, at } => {
            if let Some(problem) = metadata_problem(&parts.assets, &name, builtin) {
                errors.push(problem.error(at));
            } else {
                let read =
                    (reads.entry(name.into_owned())).or_insert_with_key(|name| MetadataRead {
                        kind: parts.assets[name],
                        reads: Vec::new(),
                    });
                if !read.reads.iter().any(|(read, _)| *read == builtin) {
                    read.reads.push((builtin, at));
                }
            }
        }
        Found::BadMetadataRead { at, details } => errors.push(Problem::Invalid(details).error(at)),
        Found::Media { .. } | Found::Font { .. } => {}
    });
    if errors.is_empty() {
        Ok(reads)
    } else {
        Err(errors)
    }
}

/// What's wrong with `builtin` reading the metadata of `name`.
fn metadata_problem(
    assets: &BTreeMap<String, AssetKind>,
    name: &str,
    builtin: BuiltinFn,
) -> Option<Problem> {
    let call = format!("`{}('{name}')`", builtin.name());
    match assets.get(name) {
        None => Some(Problem::Undeclared(format!(
            "{call} reads `{name}`, which is not a declared asset: declare it in `assets`"
        ))),
        Some(&kind) if !has_value(builtin, kind) => Some(Problem::WrongKind(format!(
            "{call} reads `{name}`, which is declared as {kind} and has no such value"
        ))),
        Some(_) => None,
    }
}

enum Problem {
    Invalid(String),
    Undeclared(String),
    WrongKind(String),
}

impl Problem {
    fn error(self, at: MediaLocation) -> LumenError {
        let (at, field, clip): (At, Box<str>, String) = match at {
            MediaLocation::Node(at) => (at.at(), "".into(), String::new()),
            MediaLocation::Field { template, pointer } => (
                At::default().in_template(template.as_deref()),
                pointer.into(),
                String::new(),
            ),
            ref location @ MediaLocation::AudioClip {
                ref template,
                ref track,
                ref clip,
                ..
            } => (
                At::default().in_template(template.as_deref()),
                location.audio_clip_field().into(),
                format!("audio clip `{clip}` on track `{track}`: "),
            ),
        };
        match self {
            Self::Invalid(details) => match &at.param {
                Some(param) => DocumentError::InvalidParam {
                    details: if param.is_empty() {
                        details
                    } else {
                        format!("`{param}`: {details}")
                    },
                    at,
                }
                .into(),
                None if !field.starts_with("/audio/") => DocumentError::Invalid {
                    details: format!("`{}`: {details}", crate::json::dotted(&field)),
                    pointer: field.into(),
                    at,
                }
                .into(),
                None => GraphValidationError::InvalidAudio {
                    at,
                    field,
                    details: format!("{clip}{details}"),
                }
                .into(),
            },
            Self::Undeclared(details) => GraphValidationError::UndeclaredAsset {
                at,
                field,
                details: format!("{clip}{details}"),
            }
            .into(),
            Self::WrongKind(details) => GraphValidationError::AssetKindMismatch {
                at,
                field,
                details: format!("{clip}{details}"),
            }
            .into(),
        }
    }
}

/// What's wrong with `source` read as `kinds`, or bound to an asset prop of kind `prop`.
fn media_problem(
    assets: &BTreeMap<String, AssetKind>,
    source: &str,
    kinds: &[AssetKind],
    prop: Option<AssetKind>,
) -> Option<Problem> {
    let wanted = prop.or(kinds.first().copied()).unwrap_or(AssetKind::Image);
    let Some(&declared) = assets.get(source) else {
        return Some(Problem::Undeclared(format!(
            "`{source}` is not a declared asset: declare it in `assets`, such as \
             `\"{source}\": \"{}\"`",
            wanted.name()
        )));
    };
    match prop {
        Some(prop) if !binds_prop(declared, prop) => Some(Problem::WrongKind(format!(
            "`{source}` is declared as {declared}, and the asset prop holds {prop}"
        ))),
        None if asset_reads(declared, kinds).is_empty() => Some(Problem::WrongKind(format!(
            "`{source}` is declared as {declared}, and this reads {}",
            asset_kind_list(kinds)
        ))),
        _ => None,
    }
}
