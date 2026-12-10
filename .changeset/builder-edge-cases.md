---
"@lumiscia/lumen-shared": patch
"@lumiscia/lumen-types": patch
"@lumiscia/lumen-cli": patch
---

The composition builder now throws where it used to build something the engine rejects or that does something other than you meant. A `timeline` with the old `duration_frames` key throws, naming `durationFrames`, instead of making a one-frame composition. `sampledKeys` throws when its keys would make an expression larger than the engine's limit of 10,000 nodes, before sampling a range that could never fit. A `wgsl_shader` array uniform given more elements than its declared length throws. A reference that `addNode` did not return gets an error that shows it and says to pass the node `addNode` returned or its bare id. A run of one operator, such as the sum `moves()` builds, is written without a bracket per step, and `-0` in an expression is written as `-0`, as the engine reads it. `toJSON()` returns a copy of what `JSON.stringify` writes, so changing the result no longer changes the composition. `addNode` now says that a spread copy of a node value has no outputs of its own and that its outputs come from the node `addNode` returns. The `HexColor` type now says it takes only `#rrggbb` or `#rrggbbaa`, and the `@lumiscia/lumen-cli` README lists the `scale` and `profileNodes` options and says `@lumiscia/lumen-sdk` needs Node 22 or later.
