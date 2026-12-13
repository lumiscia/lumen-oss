//! The root's `assets`: the names a composition reads media and required fonts by, each with the
//! kind of asset it is.

use std::collections::BTreeMap;

use super::{CompositionBuilder, PropDef, PropKind, asset_kind_list, bare_prop_read, can_read_as};
use crate::{
    error::{At, DocumentError, GraphValidationError, LumenError},
    expr::BuiltinFn,
    graph::Graph,
    media::{
        AssetKind, Found, MediaLocation, RecordUse, binding_name_problem, has_value,
        source_name_problem, walk_media,
    },
    node::{
        Deferred, NodeKind,
        source::media_in::{MediaIn, MediaInSourceKind},
    },
};

const EMPTY_SOURCE: &str = "the source is empty: name a declared asset";

/// Asset errors reported only once the graphs and settings have passed validation.
pub(crate) struct AssetProblems {
    errors: Vec<LumenError>,
    empty_clips: Vec<LumenError>,
}

impl AssetProblems {
    pub(super) fn finish(
        mut self,
        builder: &mut CompositionBuilder,
    ) -> Result<(), Vec<LumenError>> {
        let assets = &builder.assets;
        assign(
            &mut builder.scene.graph,
            assets,
            None,
            None,
            &mut self.errors,
        );
        for (name, template) in &mut builder.compositions {
            assign(
                &mut template.scene.graph,
                assets,
                Some(name),
                Some(&template.props),
                &mut self.errors,
            );
        }
        self.errors.extend(self.empty_clips);
        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(self.errors)
        }
    }
}

/// Set each media input's kind and check the params that depend on it.
fn assign(
    graph: &mut Graph,
    assets: &BTreeMap<String, AssetKind>,
    template: Option<&str>,
    props: Option<&BTreeMap<String, PropDef>>,
    errors: &mut Vec<LumenError>,
) {
    enum Issue {
        Empty,
        Playback(&'static str),
    }
    let mut problems = Vec::new();
    for node in graph.nodes.values_mut() {
        let NodeKind::MediaIn(media) = node else {
            continue;
        };
        let kind = source_kind(media, assets, props);
        media.kind = match kind {
            Some(AssetKind::Video) => MediaInSourceKind::Video,
            _ => MediaInSourceKind::Image,
        };
        if matches!(&media.params.source, Deferred::Value(source) if source.is_empty()) {
            problems.push((media.id, Issue::Empty));
        }
        if kind == Some(AssetKind::Image)
            && let Some(&param) = media.playback_params_set().first()
        {
            problems.push((media.id, Issue::Playback(param)));
        }
    }
    problems.sort_by_key(|&(id, _)| id);
    let mut reached = None;
    for (id, problem) in problems {
        let (param, details) = match problem {
            Issue::Empty => {
                if !reached.get_or_insert_with(|| graph.reached()).contains(&id) {
                    continue;
                }
                ("source", format!("`source`: {EMPTY_SOURCE}"))
            }
            Issue::Playback(param) => (
                param,
                format!(
                    "`{param}` is set, but the source is an image, which has no frames \
                     to play: leave it out, or read a video"
                ),
            ),
        };
        errors.push(
            DocumentError::InvalidParam {
                at: At::param(id, param).in_template(template),
                details,
            }
            .into(),
        );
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

/// JSON loads need metadata errors before fetching media. A direct builder reports them
/// alongside the other asset problems, in discovery order.
#[derive(Default)]
pub(crate) struct MetadataReads {
    pub reads: BTreeMap<String, MetadataRead>,
    pub errors: Vec<LumenError>,
}

impl MetadataReads {
    fn record(&mut self, name: &str, kind: AssetKind, builtin: BuiltinFn, at: &MediaLocation) {
        let read = self
            .reads
            .entry(name.to_owned())
            .or_insert_with(|| MetadataRead {
                kind,
                reads: Vec::new(),
            });
        if !read.reads.iter().any(|(read, _)| *read == builtin) {
            read.reads.push((builtin, at.clone()));
        }
    }
}

/// Validate each use once. Only preflight needs the individual uses after the walk.
pub(crate) fn check_assets(
    parts: &CompositionBuilder,
    mut metadata: Option<&mut MetadataReads>,
    mut record: Option<&mut RecordUse<'_>>,
) -> AssetProblems {
    let assets = &parts.assets;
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
    let mut empty_clips = Vec::new();
    walk_media(parts, &mut |found| {
        let (name, problem) = match &found {
            Found::Media {
                source: "",
                at: at @ MediaLocation::AudioClip { prop: None, .. },
                ..
            } => {
                empty_clips.push(Problem::Invalid(EMPTY_SOURCE.into()).error(at.clone()));
                return;
            }
            Found::Media {
                source,
                kinds,
                prop,
                ..
            } => (*source, media_problem(assets, source, kinds, *prop)),
            Found::Font { family, .. } => {
                let problem = match assets.get(*family) {
                    Some(&kind) if kind != AssetKind::Font => Some(Problem::WrongKind(format!(
                        "`{family}` is declared as {kind}, and a font family names a font"
                    ))),
                    _ => None,
                };
                (*family, problem)
            }
            Found::Metadata { name, builtin, at } => {
                let problem = metadata_problem(assets, name, *builtin);
                if let Some(metadata) = metadata.as_deref_mut() {
                    if let Some(problem) = problem {
                        metadata.errors.push(problem.error(at.clone()));
                        return;
                    }
                    metadata.record(name, assets[*name], *builtin, at);
                }
                (*name, problem)
            }
            Found::BadMetadataRead { at, details } => {
                let errors = match metadata.as_deref_mut() {
                    Some(metadata) => &mut metadata.errors,
                    None => &mut errors,
                };
                errors.push(Problem::Invalid(details.clone()).error(at.clone()));
                return;
            }
        };
        if let Some(problem) = source_name_problem(name).map(Problem::Invalid).or(problem) {
            let at = match found {
                Found::Font { at, .. } => MediaLocation::Node(at),
                Found::Media { at, .. }
                | Found::Metadata { at, .. }
                | Found::BadMetadataRead { at, .. } => at,
            };
            errors.push(problem.error(at));
        } else if let Some(record) = &mut record {
            record(assets, found);
        }
    });
    AssetProblems {
        errors,
        empty_clips,
    }
}

/// A declared asset the composition's expressions read the metadata of: its declared kind, and
/// each `media_*` builtin that reads it with the first place it does, in the order found.
pub(crate) struct MetadataRead {
    pub kind: AssetKind,
    pub reads: Vec<(BuiltinFn, MediaLocation)>,
}

/// What's wrong with `builtin` reading the metadata of `name`.
fn metadata_problem(
    assets: &BTreeMap<String, AssetKind>,
    name: &str,
    builtin: BuiltinFn,
) -> Option<Problem> {
    let call = || format!("`{}('{name}')`", builtin.name());
    match assets.get(name) {
        None => Some(Problem::Undeclared(format!(
            "{} reads `{name}`, which is not a declared asset: declare it in `assets`",
            call()
        ))),
        Some(&kind) if !has_value(builtin, kind) => Some(Problem::WrongKind(format!(
            "{} reads `{name}`, which is declared as {kind} and has no such value",
            call()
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
        Some(prop) if !can_read_as(declared, prop) => Some(Problem::WrongKind(format!(
            "`{source}` is declared as {declared}, and the asset prop holds {prop}"
        ))),
        None if !kinds.iter().any(|&kind| can_read_as(declared, kind)) => {
            Some(Problem::WrongKind(format!(
                "`{source}` is declared as {declared}, and this reads {}",
                asset_kind_list(kinds)
            )))
        }
        _ => None,
    }
}
