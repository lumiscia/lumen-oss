---
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-sdk": minor
"@lumiscia/lumen-shared": minor
---

Import authoring helpers from `@lumiscia/lumen-shared`. The `expressions` namespace exposes engine names such as `text_width` and `out_expo`. The SDK now exports only its client APIs and types.

Use typed node properties in expressions and pass text nodes directly to measurement functions. Nested node constructors now require their mandatory input ports. For incremental wiring, pass a raw node to `addNode` and then call `connect`.
