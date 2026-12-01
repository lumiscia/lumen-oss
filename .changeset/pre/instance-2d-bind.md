---
"@lumiscia/lumen-preview": patch
---

Spend less CPU time per frame on many instanced shapes and on many animated layers. `instance_2d` evaluates its per-copy params for all copies together, one step at a time, which roughly halves its cost per copy. Nodes that are kept while their animated values stay the same now evaluate those values only as far as needed to see that they changed, instead of evaluating every layer under a `raster_multimerge` or `media_output` several times each frame. Output is unchanged.
