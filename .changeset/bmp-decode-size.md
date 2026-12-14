---
"@lumiscia/lumen-preview": patch
---

The CLI and server now apply the JPEG decode limit of 1024 pixels per file byte to BMP images too. A valid run-length encoded BMP with large skipped regions can return `media.too_large`.
