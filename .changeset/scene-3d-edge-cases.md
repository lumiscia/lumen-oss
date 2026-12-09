---
"@lumiscia/lumen-preview": patch
---

A few 3D edge cases now behave as documented. A camera under a mirroring `merge_3d` (a negative scale) no longer draws the scene inside out: single-sided surfaces stay visible and are lit from the right side. A `render_3d` whose `dof_samples` or `supersample` expression evaluates below 0 now counts it as 1 instead of failing; a literal below 1 fails `check`. Reading the `matte` output with an empty `mattes` list returns a transparent raster without drawing the scene. A model using Draco compression from before Draco 1.0 is reported as `media.unsupported` instead of a corrupt file. A `model_3d` with a `texture` wired but no `texture_material`, and face materials such as `top_material` on a `shape_3d` that isn't a box, now fail `check` instead of only the render, and the message names the shape as you write it (`sphere`).
