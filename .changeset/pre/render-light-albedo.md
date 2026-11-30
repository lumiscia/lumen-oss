---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

`render_3d` gets `light` and `albedo` outputs beside `color`, `depth`, `normal` and `matte`, and as choices of its `output` param. `light` holds the direct light reaching each surface, in linear light and not tone mapped: each light's colour times its intensity times the cosine to the surface, times what its shadows let through, summed. `albedo` holds each surface's base colour before lighting, with its textures and vertex colours. Both are drawn from the same walk of the scene as the other outputs, cost nothing when nothing reads them, and hold the nearest surface at each pixel's centre as `depth` and `normal` do. A shader can pick a colour by the material and step it by how lit the pixel is, cast shadows included, from one render:

```ts
const render = n.render_3d({ scene });
n.wgsl_shader({ source: [render.out.albedo, render.out.light], shader: palette });
```
