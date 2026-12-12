---
"@lumiscia/lumen-preview": patch
---

Unloading a composition from the preview now frees the media and fonts it loaded, instead of keeping them until the preview is destroyed. Loading a composition again after an unload sends its media and fonts again.
