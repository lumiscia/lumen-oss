---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

The three text nodes now share one rule for out-of-range values. A literal outside a param's range fails when the composition loads, so `lumen check` reports it: a `font_weight` outside 1 to 1000, a negative `font_size`, `max_width` or `line_height`, or a size past 1000000, ranges the generated schema now states too. This is breaking for `text`, which used to accept such literals, including in spans. A value an expression produces at render time is clamped into the range on all three, where `text_2d` and `text_3d` used to fail the render. `font_size` may be as small as 0 everywhere, and `text_2d` and `text` sizes under 1 pixel now draw and measure at their size instead of at 1. A frame whose glyphs do not all fit the glyph atlas now fails with an error naming the node instead of leaving glyphs blank, and `lumen check` reports a `text_width(node(id))` or `text_height(node(id))` whose node is missing or is not a `text` or `text_2d` node.
