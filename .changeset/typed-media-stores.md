---
"@lumiscia/lumen-preview": patch
---

Give the Rust `MediaStore` one method per media kind (`image`, `video`, `audio`, `font`, and `file` with a `FileKind`), so a store can no longer return another kind than asked for. `resolve`, `resolve_as`, `MediaResolver`, `ResolverKind` and the `ModelFile`, `EnvironmentFile` and `LutFile` markers are removed, and `ResolvedMedia<R>` is now an identity and a boxed resolver. Kinds a store leaves out fail as `media.not_found`.
