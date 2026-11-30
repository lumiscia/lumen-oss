---
"@lumiscia/lumen-preview": patch
---

Text with more distinct glyphs than the glyph atlas holds renders faster. When the atlas is full, among glyphs last used in the same frame the most recently placed one is evicted first, so a set of glyphs a little larger than the atlas keeps evicting the same few instead of glyphs needed later in the frame. Just past the limit, preparing a frame's text takes a third to a half less time.
