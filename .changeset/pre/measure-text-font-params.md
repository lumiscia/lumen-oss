---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-shared": minor
---

`text_width` and `text_height` take a string's `font_weight`, `font_style` and `letter_spacing` as optional arguments after `font_family`, and measure the face, variation axes and spacing a `text` node with the same params draws, so `=text_width('Sale', 64, 0, 'Inter', 900, 'italic')` measures bold italic Inter instead of the regular face. A `font_style` other than `'normal'`, `'italic'` or `'oblique'` is an error. `textWidth` and `textHeight` in `@lumiscia/lumen-shared` take the same arguments. `text_width(node(id))` still measures a text node with all its params, `font_features` included.
