---
"@lumiscia/lumen-preview": minor
---

Times in seconds or milliseconds now land on the frame they name at 23.976 fps, as they already did at other rates. At a composition rate of 24000/1001, a `tween` or `progress` timed in seconds or milliseconds, like `tween(0, 1, 0, 1001ms)`, ended one frame late, because the engine kept the frame rate at single precision. It keeps it at double precision now. For Rust users of `lumen-engine`, `TimelineSettings::fps` and `ExpressionContext::fps` are now `f64` instead of `f32`.
