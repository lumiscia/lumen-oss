---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-shared": minor
---

`lumen check` now finds two mistakes that used to pass it and then fail every render. A `wgsl_shader` whose entry point isn't named `cs_main` now fails to load, with a message saying the entry point must be `@compute @workgroup_size(8, 8, 1) fn cs_main(...)`, at the node's `shader` or the `shaders` entry; the node reference and the SDK's `wgslShader` docs now say so. Other WGSL that doesn't compile is still found only by the render. A media source that is a path to a file missing from the media root, or outside it, is now a `media.not_found` error from `lumen check` at the param that names it; the file is looked up as a render looks it up, but not opened. In the Rust `lumen-engine` crate, the `check` functions take a `SourceChecker` instead of an asset store: pass `&AssetSources(assets)` to check `asset:` references as before, or a `LocalMediaStore` to check paths too.
