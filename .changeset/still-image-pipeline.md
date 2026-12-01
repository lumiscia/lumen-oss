---
"@lumiscia/lumen-preview": patch
---

Rendering a still image, or a few frames of an image sequence, allocates readback buffers and starts encoder threads for those frames only, instead of for a full sequence; an empty frame selection allocates none.
