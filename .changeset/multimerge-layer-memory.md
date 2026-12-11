---
"@lumiscia/lumen-preview": patch
---

A `multimerge` no longer holds every layer in GPU memory at once. It drew all its layers before stacking any of them, so 100 full-frame 1080p layers held about 1.7 GB. Each batch of up to 8 layers is now drawn just before it is stacked, and their textures are free for reuse once stacked.
