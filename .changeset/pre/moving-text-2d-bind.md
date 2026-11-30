---
"@lumiscia/lumen-preview": patch
---

A `text_2d` whose text, font and size stay the same no longer has its outlines binned again on every frame it moves. `render_2d` now keeps them when only the placement changes: the text's own `position`, or a moving `merge_2d` above it. For one line of text, bind time per frame drops from about 0.4 ms to about 0.1 ms, about twice a moving `shape_2d`. A `path_2d` that doesn't read the frame keeps its outline under a moving `merge_2d` in the same way. A path or text that crosses the canvas edge is still binned again on each frame it moves.
