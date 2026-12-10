---
"@lumiscia/lumen-shared": patch
"@lumiscia/lumen-sdk": patch
---

The composition builder now throws for a timeline the engine would reject, saying what it takes, instead of building a composition that fails to load: an `fps` that is not a positive number up to 3.4e38, a `durationFrames` that is not a whole number from 1 to 4294967295, a `durationSeconds` that comes to no frames, or a key other than `durationFrames`, `durationSeconds` and `fps`. `defineComposition` checks its `duration` and `fps` the same way. `render` in `@lumiscia/lumen-sdk` throws for a `scale` that is not a positive number up to 3.4e38 before sending it, where `NaN` and `Infinity` used to reach the server as no scale and render at full size.
