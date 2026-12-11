---
"@lumiscia/lumen-preview": patch
---

A `multimerge` no longer holds every layer in GPU memory at once. It drew all its layers before stacking any of them, so 100 full-frame 1080p layers held about 1.7 GB. Each layer is now drawn just before it is stacked, up to 8 at a time, and its texture is free for reuse once stacked.
