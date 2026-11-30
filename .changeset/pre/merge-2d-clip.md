---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

`merge_2d` takes an optional `clip` geometry: everything it holds, strokes and shadows included, shows only where a fill of that geometry would cover, measured in the same `render_2d` pass, so a reveal wipe or a window no longer needs a second `render_2d` and a `merge` mask. `clip_invert` cuts the geometry's shape out instead. The clip is laid out in the merge's own pixels, so the merge's transform moves it with the drawings, and clips of nested merges multiply. A moving clip makes the drawing redraw each frame; a still one keeps it static.
