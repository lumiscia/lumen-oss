---
"@lumiscia/lumen-preview": patch
---

`render_3d` filters soft shadows once per output pixel instead of once per supersample: the samples of a pixel split its shadow taps between them. Shadowed scenes at the default `supersample: 2` render faster, and shadows look the same. The docs now say which of `supersample` and `shadow_softness` to lower when a shadowed scene is slow.
