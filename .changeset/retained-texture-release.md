---
"@lumiscia/lumen-preview": patch
---

A node read both directly and through a `time_remap` no longer shows another node's pixels on a frame where it changes. When such a frame redrew an output kept from earlier frames, its old texture went back to the pool while the frame still read it, so a sequence, a video or the preview could differ from the same frame rendered alone. The old texture is now freed only after the frame.
