---
"@lumiscia/lumen-preview": patch
---

Short AAC clips from URL movies declared as `video` can now reuse the picture's index and cached bytes. On a 50-minute test movie, previewing ten seconds of sound transferred 5 MB instead of 54 MB. Range responses need a consistent final URL, file size and strong `ETag`. Expose `ETag` and `Content-Range` for cross-origin requests. The preview falls back to a full audio download when it cannot verify the ranges.
