---
"@lumiscia/lumen-preview": patch
---

Read and check a composition once when the preview loads it, instead of again after its media arrives, unless its `media_*` calls read media metadata. Loading template-heavy compositions takes about half the time.
