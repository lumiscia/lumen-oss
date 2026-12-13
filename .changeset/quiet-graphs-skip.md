---
"@lumiscia/lumen-preview": patch
---

Skip decode-ahead planning for compositions that read no images or video. The playhead's frame is still checked, so routing errors report as before.
