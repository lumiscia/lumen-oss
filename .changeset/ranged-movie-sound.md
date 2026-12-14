---
"@lumiscia/lumen-preview": patch
---

The sound of a URL declared `video` now reads through its picture's index and download in the preview, so it fetches only the packets its audio clips decode, and shares what the picture has already read. A 10-second clip at 40:00 of a 49 MB, 50-minute movie transfers 5 MB instead of 54 MB, or nothing beyond the picture's own reads when the picture shows the same part. A server without ranges is downloaded once for both instead of twice. This needs a strong `ETag`, exposed to cross-origin callers, on every range response. Without one, and for URLs declared `audio`, the sound loads the whole file as before. A range answered with a different `ETag` from the first now fails as a changed source, for the picture too, instead of mixing bytes from two versions of the file.
