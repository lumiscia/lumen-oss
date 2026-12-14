---
"@lumiscia/lumen-preview": patch
---

Remove the unused TrueType hinting instructions from the bundled Roboto font, which makes both preview WebAssembly builds about 62 KB smaller (about 23 KB gzip). Text renders the same, since Lumen draws glyph outlines unhinted.
