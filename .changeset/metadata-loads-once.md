---
"@lumiscia/lumen-preview": patch
---

Read and check a composition whose `media_*` calls read media metadata once when the preview loads it, too: once its media arrives, only the values that read the metadata are evaluated and checked. Loading such a template-heavy composition takes about half the time.
