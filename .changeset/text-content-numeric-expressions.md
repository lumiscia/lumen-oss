---
"@lumiscia/lumen-types": patch
"@lumiscia/lumen-shared": patch
---

`text_2d` and `text_3d` now accept a numeric expression as their `content` in TypeScript, as `text` already did, so `n.text_2d({ content: frame })` type-checks and shows the frame number.
