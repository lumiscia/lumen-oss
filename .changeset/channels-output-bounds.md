---
"@lumiscia/lumen-preview": patch
---

`channels` now gives the same pixels on a layer smaller than the frame as on one that fills it. With `alpha` set to `one`, the whole frame becomes opaque instead of a box a little larger than the layer, and an `alpha` taken from `other` now covers all of `other` rather than only the part that overlaps `source`'s box.
