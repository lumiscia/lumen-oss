---
"@lumiscia/lumen-preview": patch
---

When a browser refuses to start audio, the preview now reports it through `onError` and keeps playing on the video clock instead of stalling. Audio sources that fail to load are now reported through `onError` once each, matching what `whenReady` resolves with.
