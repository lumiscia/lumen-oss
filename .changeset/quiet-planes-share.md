---
"@lumiscia/lumen-preview": minor
---

Send transparent VP9 to the preview's frame store without building a combined frame first, and reuse the buffers video frames are copied through, so transparent video loads about twice as fast in the browser and opaque video spends less time and memory on each frame.
