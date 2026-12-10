---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-shared": minor
"@lumiscia/lumen-types": minor
---

A `wgsl_shader` source, in a `shader` param, a `shaders` entry or picked by an expression, is limited to 262144 bytes (256 KiB); a longer one fails to load, or to render when an expression picks it, with its size and the limit. `wgslShader()` throws on one. On native builds, a `wgsl_shader`'s source is compiled on a thread with a stack sized for that limit, and an error from the GPU's shader compiler for a `wgsl_shader` is reported as an ordinary render error.
