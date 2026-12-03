---
"@lumiscia/lumen-preview": patch
---

A masked or blended surface in a `render_3d` is now in the `depth`, `normal`, `light` and `albedo` outputs where it covers at least half of a pixel in `color`, counted over the samples `supersample` takes. Before, one texel at the pixel's centre decided, so a cut-out shown small could be in `color` and missing from the rest, or the other way round. The `albedo` of such a surface is now the average of what `color` shows of it in the pixel. Opaque surfaces are drawn as before.
