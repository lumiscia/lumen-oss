---
"@lumiscia/lumen-preview": patch
---

Grow a `multimerge` stack's working textures through sizes set by the canvas rather than by where its layers sit, so stacks of moving or scattered layers keep reusing the same textures instead of creating new ones each frame and holding stale ones in GPU memory.
