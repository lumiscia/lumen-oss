---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

On native builds, loading a composition and `check` compile each `wgsl_shader`'s code as the renderer does, and report code that doesn't compile at the node's `shader` param (or its `shaders` entry) with the compiler's message and its line and column in the shader. Shaders picked by an expression, and every shader in the browser, still compile only when rendering.
