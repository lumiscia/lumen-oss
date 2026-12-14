---
"@lumiscia/lumen-preview": patch
---

Reduce peak memory when opening 8-bit images in native renders. Concurrent requests for the same image share one decode.
