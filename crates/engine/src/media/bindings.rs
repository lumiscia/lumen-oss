//! Files and assets a host binds to the names a composition uses as sources, kept outside the
//! composition.

use std::{collections::HashMap, fmt};

use serde::Deserialize;

use super::{ASSET_SCHEME, Asset, AssetKind, AssetResolver, AssetSources, SourceChecker, asset_id};
use crate::error::{MediaError, MediaFailure};

/// Where a host points the names a composition uses as sources and font families, such as
/// `{ "interview": { "file": "clips/a.mp4" } }`. A name it doesn't bind keeps its usual meaning,
/// and `asset:<id>` sources can't be bound.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "HashMap<String, MediaBinding>")]
pub struct MediaBindings(HashMap<String, MediaBinding>);

/// What one name is bound to.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum MediaBinding {
    /// A file, found and checked as a source that is its path would be.
    File(String),
    /// An asset in the host's store, by its id, read as an `asset:` reference to it would be,
    /// except that a video with sound also reads as audio. Only a host builds these; JSON can't.
    #[serde(skip_deserializing)]
    Asset(String),
}

/// Bindings that name nothing, or that bind an `asset:` reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidBindings(String);

impl fmt::Display for InvalidBindings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InvalidBindings {}

impl TryFrom<HashMap<String, MediaBinding>> for MediaBindings {
    type Error = InvalidBindings;

    fn try_from(names: HashMap<String, MediaBinding>) -> Result<Self, Self::Error> {
        for (name, binding) in &names {
            if name.trim().is_empty() {
                return Err(InvalidBindings("a bound name must not be empty".into()));
            }
            if name.starts_with('=') || name.starts_with("lumen:") || asset_id(name).is_some() {
                return Err(InvalidBindings(format!(
                    "`{name}` can't be bound: use a plain source name"
                )));
            }
            if matches!(binding, MediaBinding::File(file) if file.is_empty()) {
                return Err(InvalidBindings(format!(
                    "`{name}` is bound to an empty file path"
                )));
            }
        }
        Ok(Self(names))
    }
}

impl MediaBindings {
    /// The bindings a JSON object holds.
    pub fn from_json(raw: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(raw)
    }

    /// The file `name` is bound to, if any.
    pub fn file(&self, name: &str) -> Option<&str> {
        match self.0.get(name)? {
            MediaBinding::File(file) => Some(file),
            MediaBinding::Asset(_) => None,
        }
    }

    /// The id of the asset `name` is bound to, if any.
    pub fn asset(&self, name: &str) -> Option<&str> {
        match self.0.get(name)? {
            MediaBinding::Asset(id) => Some(id),
            MediaBinding::File(_) => None,
        }
    }

    /// The path a host looks up for `source`: the file bound to it, or `source` itself.
    pub fn path<'a>(&'a self, source: &'a str) -> &'a str {
        self.file(source).unwrap_or(source)
    }
}

/// The asset `id` that `name` is bound to, which must be of one of `kinds`, or a video with sound
/// when audio is one of them. Failures name `name`.
pub(crate) fn resolve_bound_asset(
    assets: &dyn AssetResolver,
    name: &str,
    id: &str,
    kinds: &[AssetKind],
) -> Result<Asset, MediaError> {
    let bound = format!("`{name}` is bound to `{ASSET_SCHEME}{id}`");
    let Some(asset) = assets.resolve(id) else {
        let details = format!("{bound}, which this host doesn't have");
        return Err(MediaFailure::not_found(name, details).wanting(kinds).into());
    };
    let kind = asset.kind();
    if kinds.contains(&kind) {
        return Ok(asset);
    }
    if kind == AssetKind::Video && kinds.contains(&AssetKind::Audio) {
        if assets.video_has_audio(id) {
            return Ok(asset);
        }
        let details = format!("{bound}, a video without sound");
        return Err(MediaFailure::wrong_kind(name, kinds, Some(kind), details).into());
    }
    Err(MediaFailure::wrong_kind(name, kinds, Some(kind), bound).into())
}

/// Checks `asset:` references, and names `bindings` binds to assets, against an asset store, and
/// no other source.
#[derive(Debug, Clone, Copy)]
pub struct BoundSources<'a> {
    pub assets: &'a dyn AssetResolver,
    pub bindings: &'a MediaBindings,
}

impl SourceChecker for BoundSources<'_> {
    fn check_source(&self, source: &str, kinds: &[AssetKind]) -> Result<(), MediaError> {
        match self.bindings.asset(source) {
            Some(id) => resolve_bound_asset(self.assets, source, id, kinds).map(drop),
            None => AssetSources(self.assets).check_source(source, kinds),
        }
    }

    fn checks_font(&self, family: &str) -> bool {
        asset_id(family).is_some() || self.bindings.asset(family).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_bind_to_files_and_others_stay_as_written() {
        let bindings = MediaBindings::from_json(
            r#"{ "interview": { "file": "clips/a.mp4" }, "Brand": { "file": "brand.ttf" } }"#,
        )
        .unwrap();
        assert_eq!(bindings.path("interview"), "clips/a.mp4");
        assert_eq!(bindings.file("Brand"), Some("brand.ttf"));
        assert_eq!(bindings.path("clips/b.mp4"), "clips/b.mp4");
        assert_eq!(bindings.path("asset:abc"), "asset:abc");
        assert_eq!(MediaBindings::default().file("interview"), None);
    }

    #[test]
    fn bindings_that_could_not_be_followed_fail_to_load() {
        for (raw, message) in [
            (r#"{ "": { "file": "a.mp4" } }"#, "must not be empty"),
            (r#"{ "asset:abc": { "file": "a.mp4" } }"#, "can't be bound"),
            (r#"{ "lumen:abc": { "file": "a.mp4" } }"#, "can't be bound"),
            (r#"{ "=frame": { "file": "a.mp4" } }"#, "can't be bound"),
            (r#"{ "a": { "file": "" } }"#, "empty file path"),
            (r#"{ "a": { "asset": "abc" } }"#, "unknown variant `asset`"),
            (r#"{ "a": { "file": "a.mp4", "asset": "abc" } }"#, ""),
            (r#"{ "a": "a.mp4" }"#, ""),
            (r#"[]"#, ""),
        ] {
            let error = MediaBindings::from_json(raw).unwrap_err().to_string();
            assert!(error.contains(message), "{raw}: {error}");
        }
    }
}
