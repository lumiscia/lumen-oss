---
"@lumiscia/lumen-shared": minor
"@lumiscia/lumen-sdk": minor
---

`timeline: { duration_frames }` is now `timeline: { durationFrames }` in the builder: `new Composition({ timeline: { durationFrames: 90 } })` takes its length in frames under a camelCase name, beside `durationSeconds`, and `TimelineInput` says so. The composition JSON keeps `timeline.duration_frames`, so `toJSON()` and the `LumenComposition` type are unchanged.
