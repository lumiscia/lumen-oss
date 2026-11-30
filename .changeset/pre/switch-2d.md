---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

`switch_2d` picks one of several drawings by its `selected_layer` index, as `switch` does for rasters, and draws nothing for an index out of range. Variants of an outline that change every few frames, such as "boiling" line work, can now be switched inside one `render_2d`, beside the fills, shadows and text around them, instead of in a `render_2d` and a raster `switch` per variant. Only the selected drawing is evaluated.
