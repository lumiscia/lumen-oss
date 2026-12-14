---
"@lumiscia/lumen-preview": patch
---

Skip fallback encoders unavailable in the local FFmpeg build before allocating GPU devices. If all available encoders fail, report the last failure from an available encoder.
