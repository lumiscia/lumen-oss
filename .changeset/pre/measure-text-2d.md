---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-shared": minor
---

`text_width(node(id))` and `text_height(node(id))` measure a `text_2d` node as well as a `text` node, so a box or rule can be sized to a `text_2d` by reference. The string forms take the text's `line_height` in pixels as an eighth argument, after `letter_spacing`, where 0 is 1.2 × the font size, so `=text_height('Two lines\nof text', 40, 0, 'Inter', 400, 'normal', 0, 60)` measures lines 60 pixels apart. `textWidth` and `textHeight` in `@lumiscia/lumen-shared` take the same argument.
