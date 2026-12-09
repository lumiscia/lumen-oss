---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-sdk": minor
---

`POST /renders` on `lumen-server` takes an optional `scale`, as `lumen render --scale` does, and the SDK's `render` passes it on. `scale: 0.5` renders a half-size draft that looks like the full render scaled down. It must be above 0 and defaults to 1. A video encoder needs an even width and height of at least 2, which an odd scale can miss.
