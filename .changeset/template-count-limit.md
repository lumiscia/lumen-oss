---
"@lumiscia/lumen-preview": patch
---

A composition may declare at most 1024 templates in `compositions`. A document with more is rejected with `document.invalid` at `/compositions` before its templates are read, so a small document of many empty templates no longer takes over 100 MiB to load.
