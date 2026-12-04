---
"@lumiscia/lumen-preview": patch
"@lumiscia/lumen-types": patch
---

Some wiring and values that failed only at render now fail when the composition loads: a `wgsl_shader` with more than 16 `source` inputs, a `material_3d` or `model_3d` with a `projector` but no `texture`, a `render_3d` with a literal `supersample` or `dof_samples` of 0 (an expression that evaluates to 0 still counts as 1), an `instance_2d` or `instance_3d` whose `count` reads `instance` or `instance_count`, and a `material_3d` with `alpha_mode` `mask` and `shadow_catcher` written as `1`. The schema and generated types now match what the loader accepts: `count` on `instance_2d` and `instance_3d` has a maximum of 100000, array elements of a shader uniform that are themselves arrays have 3 or 4 components, and a radial gradient's `focal` may be `null`. Each `nodeSpecs` param has an `acceptsExpressions` flag, and `ordered_dither`'s `levels` has a maximum of 65535, above which it saturates.
