---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-shared": minor
---

`raster_multimerge` is now `multimerge`, matching `merge` and the other raster nodes, and the builder's `nodes.raster_multimerge` is `nodes.multimerge`. The old name no longer loads, so `{ "type": "raster_multimerge" }` becomes `{ "type": "multimerge" }`.
