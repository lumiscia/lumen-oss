---
"@lumiscia/lumen-cli": patch
"@lumiscia/lumen-preview": patch
---

A literal `pivot_x` or `pivot_y` on a `transform` without `custom_pivot`, a literal `samples` or `shutter` out of range on a `motion_blur`, and malformed literal `path_2d` data now fail when the composition loads, so `lumen check` reports them with their path instead of a render failing partway. `lumen render` and `lumen preview` print a composition's load errors as `lumen check` does, with the code and JSON pointer. A motion-blurred model whose animation starts or ends within the shutter is the same rendered alone as after other frames. Images tagged with an EXIF orientation, such as phone photos, are shown upright. A masked or blended raster shown smaller than it is covers the same pixels in `render_3d`'s depth, normal, light and albedo outputs as in its colour at `supersample` 1, and nearer to them above it.
