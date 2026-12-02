---
"@lumiscia/lumen-preview": patch
"@lumiscia/lumen-types": patch
---

`color_grade` with the identity LUT or a `strength` of 0, `levels` at its defaults, and `hue_saturation` at its defaults now pass the raster through unchanged instead of clipping colour brighter than white. A `.cube` file's `DOMAIN_MIN` and `DOMAIN_MAX` now map the colour before it is clamped, so a table covering a range past 1 reads its last entry at the top of it. An inline `lut` is sampled at its own stops, so `nearest` reads a stop rather than a point on a ramp, and `linear` reaches a stop's colour exactly. `channels` has an `other_is_matte` param, which reads `other` as a packed matte such as `render_3d`'s `matte` output: `{ "type": "channels", "params": { "alpha": "other_red", "other_is_matte": true } }`, or `channels({ alpha: "other_red", other_is_matte: true })` in the TypeScript SDK. `boolean`'s `union` and `xor` cover both inputs' areas, `intersect` the area they share and `subtract` the area of `a`, so swapping the inputs of a union no longer changes the result.
