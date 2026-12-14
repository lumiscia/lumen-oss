//! Files and assets a host binds to the names a composition uses as sources, kept outside the
//! composition.

use std::{collections::HashMap, fmt};

use serde::Deserialize;

use super::{Asset, AssetKind, AssetResolver, SourceChecker, binding_name_problem};
use crate::error::{MediaError, MediaFailure};

/// Where a host points the names a composition uses as sources and font families, such as
/// `{ "interview": { "file": "clips/a.mp4" } }`. A name it doesn't bind keeps its usual meaning.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "HashMap<String, MediaBinding>")]
pub struct MediaBindings(HashMap<String, MediaBinding>);

/// What one name is bound to.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum MediaBinding {
    /// A file, found and checked as a source that is its path would be.
    File(String),
    /// Media in the host's asset store, by its id, read as the kind it holds, and a video with
    /// sound also as audio. Only a host builds these; JSON can't.
    #[serde(skip_deserializing)]
    Asset(String),
}

/// Bindings with a name [`binding_name_problem`] refuses, or with an empty file path.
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
            if let Some(problem) = binding_name_problem(name) {
                return Err(InvalidBindings(problem));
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

    /// Whether `name` is bound to anything.
    pub fn binds(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    /// The path a host looks up for `source`: the file bound to it, or `source` itself.
    pub fn path<'a>(&'a self, source: &'a str) -> &'a str {
        self.file(source).unwrap_or(source)
    }

    /// Resolves a stored asset by its binding. A video can supply audio if it has sound.
    pub(crate) fn bound_asset(
        &self,
        assets: &dyn AssetResolver,
        name: &str,
        kinds: &[AssetKind],
    ) -> Result<Option<(&str, Asset)>, MediaError> {
        let Some(id) = self.asset(name) else {
            return Ok(None);
        };
        let bound = format!("`{name}` is bound to stored media `{id}`");
        let Some(asset) = assets.resolve(id) else {
            let details = format!("{bound}, which this host doesn't have");
            return Err(MediaFailure::not_found(name, details).wanting(kinds).into());
        };
        let kind = asset.kind();
        let as_sound = kind == AssetKind::Video && kinds.contains(&AssetKind::Audio);
        if !kinds.contains(&kind) && !(as_sound && assets.video_has_audio(id)) {
            let details = if as_sound {
                format!("{bound}, a video without sound")
            } else {
                bound
            };
            return Err(MediaFailure::wrong_kind(name, kinds, Some(kind), details).into());
        }
        Ok(Some((id, asset)))
    }
}

/// Checks sources as a host without a filesystem of its own resolves them: a name `bindings`
/// binds to stored media must be in the asset store, a name `staged` says the host fetches for the
/// render resolves, and any other name is missing.
#[derive(Clone, Copy)]
pub struct BoundSources<'a> {
    pub assets: &'a dyn AssetResolver,
    pub bindings: &'a MediaBindings,
    pub staged: &'a dyn Fn(&str) -> bool,
}

impl SourceChecker for BoundSources<'_> {
    fn check_source(&self, source: &str, kinds: &[AssetKind]) -> Result<(), MediaError> {
        match self.bindings.bound_asset(self.assets, source, kinds)? {
            Some(_) => Ok(()),
            None if (self.staged)(source) => Ok(()),
            None => Err(MediaFailure::not_found(
                source,
                "nothing is bound to it: bind it to uploaded media in `assets`",
            )
            .wanting(kinds)
            .into()),
        }
    }

    fn checks_font(&self, family: &str) -> bool {
        self.bindings.asset(family).is_some()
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
