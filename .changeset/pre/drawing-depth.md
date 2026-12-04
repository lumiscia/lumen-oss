---
"@lumiscia/lumen-preview": patch
---

`lumen check`, the preview and a nested clip's audio no longer reject a composition that renders because a drawing, 3D scene or material sits at the bottom of a deep chain of nodes: only raster nodes and clips count towards the limit of 48, as in a render.
