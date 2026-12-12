---
"@lumiscia/lumen-preview": patch
---

A video's `formats` in the preview's `media` now reach the preview's worker as Mediabunny formats, so the preview reads the video with only those formats. A format the preview can't send fails the load with an error naming the source.
