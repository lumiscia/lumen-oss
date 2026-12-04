---
"@lumiscia/lumen-preview": patch
---

A `render_3d` whose `mattes` lists more than four names or a name twice, or a `lens_blur` whose literal `aperture_blades` is not 0 or 3 to 16, now fails when the composition loads rather than when it renders.
