---
"@lumiscia/lumen-preview": patch
---

`clamp(x, lo, hi)` no longer fails the render when its bounds cross, even by rounding. It is now `min(max(x, lo), hi)` for every input, so crossed bounds give `hi`.
