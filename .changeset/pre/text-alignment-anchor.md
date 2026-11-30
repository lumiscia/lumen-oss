---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

`alignment_horizontal` now aligns text without a `max_width`, and the `text` node places the point its alignment names at `position` as `text_2d` and `text_3d` do. Centered or right-aligned lines with no `max_width` used to start at the same x; they now align within the widest line. A `text` node's `position` was always its box's left edge; with `"center"` or `"right"` it is now the box's centre or right edge, the box being `max_width` wide, or as wide as the widest line when `max_width` is 0. A `text` node that centres or right-aligns within a `max_width` moves its `position` to the centre or right edge of that width to keep its place.
