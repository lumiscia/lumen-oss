---
"@lumiscia/lumen-preview": patch
---

Speed up preview loading for compositions that use media metadata. Once the media arrives, the preview reuses the checked graph and resolves the expressions and audio timing that depend on it.
