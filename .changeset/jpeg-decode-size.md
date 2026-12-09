---
"@lumiscia/lumen-preview": patch
---

A JPEG whose header claims far more pixels than its data can hold is now refused as `media.too_large` before it is decoded, both as a `media_in` image read by the CLI or server and as a texture inside a `model_3d` file. Before, a file of a couple of kilobytes claiming 8192 × 8192 pixels was decoded at that size and could take more than a gigabyte. The limit is 1024 pixels for each byte of the file (a model's JPEG, KTX2 and WebP images share it, with room for one 2048 × 2048 texture however small the file), which no real JPEG reaches. The browser preview decodes `media_in` images with the browser's own decoder, which this does not change.
