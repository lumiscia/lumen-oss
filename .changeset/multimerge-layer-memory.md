---
"@lumiscia/lumen-preview": patch
---

A `multimerge` no longer holds every layer in GPU memory at once. It drew all its layers before stacking any of them, so 100 full-frame 1080p layers held about 1.7 GB. Each layer is now drawn just before it is stacked and freed once stacked, so a stack holds at most the eight layers of one pass at a time, however many it has.
