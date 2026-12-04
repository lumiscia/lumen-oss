---
"@lumiscia/lumen-preview": patch
---

A padded gradient now ends on its last stop's colour when its last two stops share an offset, or sit a hair apart, instead of showing the earlier stop's colour past the end. The shadow of an `instance_2d` copy now softens as a `merge_2d` that scales it by the same amount does, instead of blurring too little when the copy is scaled down.
