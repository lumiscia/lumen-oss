---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-shared": minor
---

Compositions can blend in sRGB space, as browsers (CSS and canvas), After Effects' default 8- and 16-bit projects and most motion templates do. Set `"blend_space": "srgb"` on the composition and every merge, opacity, blur, shadow, motion blur and antialiased edge mixes sRGB-encoded colour instead of linear light, so a design built elsewhere comes out the same: 50% `#0b0b0b` over `#f2efe8` is code 126 as in CSS, where the default gives 178, and a blur keeps the mean brightness of what it blurs instead of lifting it. `linear` stays the default and renders exactly as before; in it, translucent layers, crossfades and blurs look lighter than in a browser. One space holds for the whole render, templates included. `exposure` and `color_correct` (before its curves) still work on linear light, and `render_3d` still lights in linear light, decoding the rasters it samples and encoding what it draws back. Float outputs are premultiplied linear light in either space. `wgsl_shader` inputs, outputs and colour uniforms are in the composition's space; the prelude's `LUMEN_SRGB_WORKING` says which, and `lumen_working_to_srgb`, `lumen_srgb_to_working`, `lumen_working_to_linear`, `lumen_linear_to_working` and the premultiplied `lumen_premultiplied_working_to_linear` and `lumen_premultiplied_linear_to_working` convert.

```json
{
  "blend_space": "srgb",
  "timeline": { "fps": 30, "duration_frames": 90 },
  "render_settings": { "width": 1920, "height": 1080 },
  "nodes": [
    { "id": 1, "type": "background", "params": { "paint": "#f2efe8" } },
    { "id": 2, "type": "background", "params": { "paint": "#0b0b0b" } },
    { "id": 3, "type": "merge", "params": { "opacity": 0.5 } },
    { "id": 4, "type": "media_output" }
  ],
  "connections": [
    { "from_node": 1, "to_node": 3, "to_port": "base" },
    { "from_node": 2, "to_node": 3, "to_port": "overlay" },
    { "from_node": 3, "to_node": 4, "to_port": "source" }
  ]
}
```

```ts
import { Composition, nodes as n } from "@lumiscia/lumen-sdk";

const composition = new Composition({
  blendSpace: "srgb",
  timeline: { durationSeconds: 3 },
}).addOutput(
  n.merge({
    base: n.background({ paint: "#f2efe8" }),
    overlay: n.background({ paint: "#0b0b0b" }),
    opacity: 0.5,
  }),
);
```
