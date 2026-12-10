---
"@lumiscia/lumen-preview": minor
---

A time literal such as `0.28s` or `375.375ms` that comes within rounding of a whole frame now lands on that frame wherever it is used, so `frame >= 0.28s` at 25 fps turns true on frame 7 rather than 8. A time that falls between frames, like `0.05s` at 30 fps, keeps its fraction. For Rust users of `lumen-engine`, `expr::UnaryOp` has a new `Frames` variant, which wraps a time literal's frame count, so an exhaustive `match` on it needs an arm for it.
