//! Composition checks and dependency discovery without rendering.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{
    AssetKind, Found, Loaded, MediaInventory, MediaLocation, MediaMetadata, Metadata, ParseError,
    SourceChecker, load, no_metadata, read_document, read_metadata, set_load_values,
};
use crate::{
    composition::{Composition, MetadataCheck, MetadataRead, can_read_as},
    diagnostic::{Diagnostic, MAX_DIAGNOSTICS},
    error::{At, LumenError, MediaError, MediaFailure, Warning, WarningKind},
    media::{InventoryBuilder, walk_media},
};

/// What a composition needs from its host before it loads, found without reading any media.
#[derive(Debug, Clone)]
pub struct Dependencies {
    pub inventory: MediaInventory,
    /// The declared assets whose metadata its `media_*` calls read, each with its declared kind.
    pub metadata: BTreeMap<String, AssetKind>,
    /// The kind each asset is declared as.
    pub assets: BTreeMap<String, AssetKind>,
}

/// List the media a host needs to fetch before loading `root`.
/// Reports errors that [`super::parse_value_with_metadata`] would find regardless of the
/// supplied metadata. No `media_*` call is evaluated.
pub fn dependencies(root: &Value) -> Result<Dependencies, ParseError> {
    prepare(root).map(|(dependencies, _)| dependencies)
}

fn prepare(root: &Value) -> Result<(Dependencies, Loaded), ParseError> {
    let mut inventory = InventoryBuilder::default();
    let loaded = load(
        root,
        Metadata::Unchecked,
        Some(&mut |assets, found| inventory.record(assets, found)),
    )
    .map_err(|errors| ParseError::new(root, errors))?;
    let dependencies = Dependencies {
        inventory: inventory.result,
        metadata: (loaded.reads.iter())
            .map(|(name, read)| (name.clone(), read.kind))
            .collect(),
        assets: loaded.composition.assets().clone(),
    };
    Ok((dependencies, loaded))
}

impl Dependencies {
    /// [`dependencies`], with the composition prepared to load once the host has its media, so
    /// the host loads it without reading `root` again.
    pub fn with_composition(root: Value) -> Result<(Self, PreparedComposition), ParseError> {
        let (
            dependencies,
            Loaded {
                composition,
                reads,
                unchecked,
            },
        ) = prepare(&root)?;
        let metadata = (!reads.is_empty()).then_some(PendingMetadata {
            root,
            reads,
            unchecked,
        });
        Ok((
            dependencies,
            PreparedComposition {
                composition,
                metadata,
            },
        ))
    }
}

/// A composition read and checked before its media loads, by [`Dependencies::with_composition`].
pub struct PreparedComposition {
    /// Built without metadata when [`Self::metadata`] is pending: each load expression that
    /// reads it gave 1, and it never renders as it is.
    composition: Composition,
    metadata: Option<PendingMetadata>,
}

/// What loading a prepared composition that reads metadata needs.
struct PendingMetadata {
    /// The document, which errors are located in.
    root: Value,
    reads: BTreeMap<String, MetadataRead>,
    unchecked: Vec<MetadataCheck>,
}

impl PreparedComposition {
    /// The composition [`super::parse_value_with_metadata`] gives with `metadata`, or its errors.
    /// `metadata` is asked once for each asset the `media_*` calls read and for no other. Only
    /// what reads the metadata is evaluated and checked again.
    pub fn load(
        self,
        metadata: &mut dyn FnMut(&str, AssetKind) -> Result<MediaMetadata, MediaError>,
    ) -> Result<Composition, ParseError> {
        let Some(pending) = self.metadata else {
            return Ok(self.composition);
        };
        read_metadata(&pending.reads, metadata)
            .and_then(|table| {
                self.composition.resolve(&pending.unchecked, |parts| {
                    parts.metadata = Some(table);
                    set_load_values(parts)
                })
            })
            .map_err(|errors| ParseError::new(&pending.root, errors))
    }
}

/// Report parse errors or, if parsing succeeds, warnings found without rendering.
///
/// `known_font` checks whether the host can resolve a font family. `sources` checks literal
/// sources and bound fonts, for example through [`crate::media::BoundSources`]. Omitting
/// either skips the corresponding check. Expression results are checked at render time.
///
/// A `media_*` call fails as in [`super::parse_value`]. Hosts with media can use
/// [`super::parse_value_with_store`] followed by [`check_composition`].
pub fn check(
    json: &str,
    known_font: Option<&dyn Fn(&str) -> bool>,
    sources: Option<&dyn SourceChecker>,
) -> Vec<Diagnostic> {
    match read_document(json) {
        Ok(root) => check_value(&root, known_font, sources),
        Err(error) => error.into_diagnostics(),
    }
}

/// [`check`] for a [`serde_json::Value`].
pub fn check_value(
    root: &Value,
    known_font: Option<&dyn Fn(&str) -> bool>,
    sources: Option<&dyn SourceChecker>,
) -> Vec<Diagnostic> {
    check_loaded(
        root,
        Metadata::Read(&mut no_metadata),
        Fonts::Host(known_font),
        sources,
    )
}

/// [`check`], for a host that fetches its media only after the check, such as a browser, without
/// sources. No `media_*` call is evaluated: a timing value that reads one is taken as 1 so the
/// rest of the document is checked, and the composition is never rendered.
pub fn check_before_media(
    json: &str,
    known_font: Option<&dyn Fn(&str) -> bool>,
) -> Vec<Diagnostic> {
    before_media(json, Fonts::Host(known_font))
}

/// [`check_before_media`] for a host that loads only declared fonts and the bundled family.
pub fn check_with_declared_fonts(json: &str) -> Vec<Diagnostic> {
    before_media(json, Fonts::Declared)
}

enum Fonts<'a> {
    Host(Option<&'a dyn Fn(&str) -> bool>),
    Declared,
}

fn before_media(json: &str, fonts: Fonts<'_>) -> Vec<Diagnostic> {
    match read_document(json) {
        Ok(root) => check_loaded(&root, Metadata::Unchecked, fonts, None),
        Err(error) => error.into_diagnostics(),
    }
}

fn check_loaded(
    root: &Value,
    metadata: Metadata<'_>,
    fonts: Fonts<'_>,
    sources: Option<&dyn SourceChecker>,
) -> Vec<Diagnostic> {
    let mut uses = Vec::new();
    match load(
        root,
        metadata,
        Some(&mut |_, found| uses.push(found.into_owned())),
    ) {
        Ok(Loaded { composition, .. }) => diagnostics(&composition, root, &uses, fonts, sources),
        Err(errors) => ParseError::new(root, errors).into_diagnostics(),
    }
}

/// [`check_value`] for a composition already parsed from `root`.
pub fn check_composition(
    composition: &Composition,
    root: &Value,
    known_font: Option<&dyn Fn(&str) -> bool>,
    sources: Option<&dyn SourceChecker>,
) -> Vec<Diagnostic> {
    let mut uses = Vec::new();
    walk_media(composition.parts(), &mut |found| {
        uses.push(found.into_owned())
    });
    diagnostics(composition, root, &uses, Fonts::Host(known_font), sources)
}

fn diagnostics(
    composition: &Composition,
    root: &Value,
    uses: &[Found],
    fonts: Fonts<'_>,
    sources: Option<&dyn SourceChecker>,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let mut unused: BTreeSet<&str> = composition.assets().keys().map(String::as_str).collect();
    for found in uses {
        let name = match found {
            Found::Media { source, .. } => source,
            Found::Font { family, .. } => family,
            Found::Metadata { name, .. } => name,
            Found::BadMetadataRead { .. } => continue,
        };
        unused.remove(name.as_str());
        if let Some(sources) = sources
            && let Some(error) = source_error(composition, found, sources)
        {
            diagnostics.push(Diagnostic::from_error(&error, root));
        }
    }
    let declared = |family: &str| composition.requires_font(family);
    let known_font: Option<&dyn Fn(&str) -> bool> = match fonts {
        Fonts::Host(known) => known,
        Fonts::Declared => Some(&declared),
    };
    if let Some(known_font) = known_font {
        diagnostics.extend(font_fallbacks(composition, root, uses, &|family| {
            sources.is_some_and(|sources| sources.checks_font(family)) || known_font(family)
        }));
    }
    diagnostics.extend(unused.into_iter().map(|name| {
        let warning = Warning {
            at: At::default(),
            kind: WarningKind::AssetUnused {
                name: name.to_string(),
            },
        };
        let path = format!("/assets/{}", crate::diagnostic::escape(name));
        Diagnostic::from_warning(&warning, path)
    }));
    diagnostics.extend(composition.unused_templates().into_iter().map(|name| {
        let warning = Warning {
            at: At::default(),
            kind: WarningKind::CompositionUnused {
                name: name.to_string(),
            },
        };
        let path = format!("/compositions/{}", crate::diagnostic::escape(name));
        Diagnostic::from_warning(&warning, path)
    }));
    diagnostics.extend(composition.silent_placements().into_iter().map(
        |(template, index, name)| {
            let warning = Warning {
                at: At::default().in_template(template),
                kind: WarningKind::SilentComposition {
                    name: name.to_string(),
                },
            };
            let scene = template.map_or_else(String::new, |template| {
                format!("/compositions/{}", crate::diagnostic::escape(template))
            });
            Diagnostic::from_warning(&warning, format!("{scene}/audio/clips/{index}"))
        },
    ));
    diagnostics.truncate(MAX_DIAGNOSTICS);
    diagnostics
}

/// Check the declared kind first, then any other stream the use requires (a video's sound).
fn source_error(
    composition: &Composition,
    found: &Found,
    sources: &dyn SourceChecker,
) -> Option<LumenError> {
    let check = |name: &str, kind: AssetKind, at: &MediaLocation| {
        sources
            .check_source(name, &[kind])
            .err()
            .map(|error| LumenError::from(error).media_used_as(&[kind], || at.clone()))
    };
    match found {
        Found::Media {
            source, kinds, at, ..
        } => {
            // A built composition has a declaration for every media source.
            let declared = composition.assets()[source];
            check(source, declared, at).or_else(|| {
                kinds
                    .iter()
                    .copied()
                    .filter(|&kind| kind != declared && can_read_as(declared, kind))
                    .find_map(|kind| check(source, kind, at))
            })
        }
        Found::Font { family, at } if sources.checks_font(family) => {
            check(family, AssetKind::Font, &MediaLocation::Node(at.clone()))
        }
        _ => None,
    }
}

/// A diagnostic for each family a text node names as a literal that `known_font` can't resolve:
/// an error for a family declared as a `font` asset, which must resolve, and a warning for any
/// other. The bundled family always resolves.
fn font_fallbacks(
    composition: &Composition,
    root: &Value,
    uses: &[Found],
    known_font: &dyn Fn(&str) -> bool,
) -> Vec<Diagnostic> {
    let mut warnings = Vec::new();
    for found in uses {
        let Found::Font { family, at } = found else {
            continue;
        };
        if family == lumen_text::DEFAULT_FONT_FAMILY || known_font(family) {
            continue;
        }
        if composition.requires_font(family) {
            let error = LumenError::from(MediaError::from(MediaFailure::not_found(
                family,
                "no font has this family name",
            )))
            .media_used_as(&[AssetKind::Font], || MediaLocation::Node(at.clone()));
            warnings.push(Diagnostic::from_error(&error, root));
            continue;
        }
        let warning = Warning {
            at: at.at(),
            kind: WarningKind::FontFallback {
                family: family.to_string(),
            },
        };
        let path = crate::diagnostic::document_pointer(root, &warning.at, "");
        warnings.push(Diagnostic::from_warning(&warning, path));
    }
    warnings
}
