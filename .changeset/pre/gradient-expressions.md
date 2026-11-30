---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

Gradient paints can move. A gradient's `start`, `end`, `center`, `focal`, `radius` and `angle`, and each stop's `offset` and `color`, now take expressions, in every param that takes a paint (`fill_2d`, `stroke_2d`, `background`, text colours and their decorations). A `radius` expression may give a number, which sets both axes, or a `vec2`. The gradient's `type`, `units`, `spread` and `interpolation` and how many stops it has stay literal, so the paint keeps its shape; offsets are still clamped to 0–1, the focal point is still kept inside the circle, and stops are drawn in order of offset after their expressions are evaluated. A gradient without expressions renders and is kept between frames as before.
