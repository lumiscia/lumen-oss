---
"@lumiscia/lumen-preview": patch
---

In `render_2d`, a long ellipse that is feathered or shrunk by `offset_2d` no longer hides what lies beneath it in 16 pixel squares near its ends. Only the part of the ellipse that is fully opaque now hides what it covers.
