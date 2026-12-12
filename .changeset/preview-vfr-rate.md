---
"@lumiscia/lumen-preview": patch
---

The browser preview now reads video with dropped frames, such as a 30 fps recording that skips some frames, at its underlying frame rate, as the renderer does, so preview and render show the same source frame.
