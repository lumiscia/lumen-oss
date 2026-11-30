---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

A `wgsl_shader` no longer needs a `source`. With none, the shader runs over the composition's canvas, `input0` reads as transparent, and `lumen.resolution` is the canvas size in device pixels, so a procedural background or pattern no longer needs a `background` wired in only to size it:

```json
{ "id": 0, "type": "wgsl_shader", "params": { "shader": "shader:gen", "uniforms": {} } }
```
