---
"@lumiscia/lumen-preview": patch
---

Reduce peak memory when opening 8-bit images in native renders. Concurrent requests for the same image share one decode. Rust hosts can set an optional byte budget for cached images and estimated conversion buffers with `LocalMediaStore::with_image_memory_limit`.
