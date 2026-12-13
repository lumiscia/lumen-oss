---
"@lumiscia/lumen-shared": patch
---

Template placements now return `undefined` for unsupported audio and for timing fields that need an explicit duration. Reading or spreading a placement is safe, and TypeScript reflects which fields are available.
