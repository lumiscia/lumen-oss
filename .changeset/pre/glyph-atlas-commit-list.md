---
"@lumiscia/lumen-preview": patch
---

Uploading new glyphs to the GPU takes less time each frame. Marking a frame's glyph uploads as written now visits only the glyphs placed that frame, instead of every glyph in the atlas.
