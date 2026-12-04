---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

`lens_blur`'s `blades` and `rotation` are now `aperture_blades` and `aperture_rotation`, the names `camera_3d` gives them. `lens_distortion`'s `center` is now in canvas pixels, as `radial_blur`'s and `zoom_blur`'s is, and the canvas centre when absent, so `[0.5, 0.5]` becomes `[width / 2, height / 2]`.
