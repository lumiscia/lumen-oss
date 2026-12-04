---
"@lumiscia/lumen-preview": patch
---

A glTF camera in a template played under a scaled `merge_3d` frames a `projector` and a `wgsl_shader`'s `camera` as it frames `render_3d`, without the merge's scale; they used to see a view stretched by it.
