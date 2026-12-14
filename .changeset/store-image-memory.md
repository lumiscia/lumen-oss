---
"@lumiscia/lumen-preview": patch
---

Native renders open 8-bit images with less memory: a 12-megapixel JPEG peaks at about 60 MB instead of 96 MB. A media store now opens an image file once when several threads ask for it at the same time. Rust hosts can limit what all of a `LocalMediaStore`'s images take together with `with_image_memory_limit`.
