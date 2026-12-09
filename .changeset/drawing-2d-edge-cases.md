---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

`check` and `render_2d` now agree on more 2D drawings. A `merge_2d` whose `clip` moves under `render_2d`'s `motion_blur` renders, with the clip cutting where it is at the frame, where it used to fail partway through the render. `instance_2d` `count` and `copies` now go up to 16384, the most a drawing can hold, so `check` rejects larger ones that could never render. A literal `count` larger than a `data` list that a per-copy param always reads now fails `check` instead of frame 0. A position, scale, rotation or anchor that is NaN or infinite now fails the render, naming the node, where it used to draw nothing. An open path that ends on its first point now gets caps there instead of a join, a butt-capped dash of length 0 draws nothing, and a `shape_2d` wider or taller than 10000000 draws as 10000000 instead of breaking the picture.
