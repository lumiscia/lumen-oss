---
"@lumiscia/lumen-preview": patch
---

Two templates in one 3D scene whose `instance_3d` nodes share an id each keep their copies' placements on the GPU, instead of uploading one template's again on every redraw.
