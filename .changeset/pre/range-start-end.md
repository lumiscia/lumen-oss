---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-react": minor
"@lumiscia/lumen-svelte": minor
---

`range: { in, out }` is now `range: { start, end }`: a preview's playback range, and the `range` prop of the React and Svelte players, name their frames `start` and `end`, so the fields no longer use a JavaScript keyword. The meaning is unchanged: frames, with `end` exclusive, so `{ start: 30, end: 90 }` plays frames 30 to 89. The errors and warnings for a range that can't be used name `range.start` and `range.end`.
