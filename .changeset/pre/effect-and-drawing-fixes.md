---
"@lumiscia/lumen-preview": patch
---

`channels` keeps a picked alpha between 0 and 1, so a channel brighter than 1 no longer subtracts what lies beneath it. A `lens_blur` with both `depth` and `mask` no longer spreads a blurred foreground over masked pixels. `lens_distortion` undistorts a lens whose slope only touches zero, and `fit: "fill"` zooms the result rather than the source, so undistorting keeps straight lines straight and a strong lens leaves no transparent corners. An opaque float output puts a translucent frame over black. In `render_2d`, a feathered fill no longer hides what lies under its fading edge, and a motion-blurred `shadow_2d` keeps its offset while the drawing it falls from turns, and its offset follows the arc of a turning parent.
