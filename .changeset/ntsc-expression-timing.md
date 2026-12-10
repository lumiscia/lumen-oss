---
"@lumiscia/lumen-preview": minor
---

Times in seconds or milliseconds now land on the frame they name at 23.976 fps, as they already did at other rates. At a composition rate of 24000/1001, a `tween` or `progress` timed in seconds or milliseconds, like `tween(0, 1, 0, 1001ms)`, ended one frame late, because the engine kept the frame rate at single precision. It keeps it at double precision now. A video or audio clip inside a template at another frame rate, like a 23.976 fps template on a 24 fps timeline, starts on the frame and sample it names too; a clip reads an NTSC template rate, however it is spelled, as the exact n/1001 rate, as `media_in` already did. For Rust users of `lumen-engine`, `TimelineSettings::fps` and `ExpressionContext::fps` are now `f64` instead of `f32`.
