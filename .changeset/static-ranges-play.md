---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-shared": minor
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-cli": minor
"@lumiscia/lumen-sdk": minor
---

Give `media_in` and `clip` one static playback range: `range_start_frame`, `range_end_frame`, `reverse` and `on_end` (`hide`, `hold`, `loop` or `ping_pong`), with `clip` placed by `start_frame` and `duration_frames`. Timing params take literals and values known before the first frame. Speed moves to `time_remap`, which keeps only `frame` and now also remaps a scene.
