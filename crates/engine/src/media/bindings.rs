//! Files a host binds to the names a composition uses as sources, kept outside the composition.

use std::{collections::HashMap, fmt};

use serde::Deserialize;

use super::asset_id;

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
        for (name, MediaBinding::File(file)) in &names {
            if name.trim().is_empty() {
                return Err(InvalidBindings("a bound name must not be empty".into()));
            }
            if name.starts_with('=') || name.starts_with("lumen:") || asset_id(name).is_some() {
                return Err(InvalidBindings(format!(
                    "`{name}` can't be bound: use a plain source name"
                )));
            }
            if file.is_empty() {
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
        }
    }

    /// The path a host looks up for `source`: the file bound to it, or `source` itself.
    pub fn path<'a>(&'a self, source: &'a str) -> &'a str {
        self.file(source).unwrap_or(source)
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
