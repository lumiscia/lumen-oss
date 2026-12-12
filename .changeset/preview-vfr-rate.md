---
"@lumiscia/lumen-preview": patch
---

The browser preview now reads video whose frames sit on a regular grid with some slots skipped, such as a 30 fps recording that drops frames, at the grid's rate when the renderer does, so preview and render show the same source frame for such clips.
