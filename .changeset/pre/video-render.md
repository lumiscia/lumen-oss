---
"@lumiscia/lumen-preview": minor
---

`Mp4Render` is now `VideoRender`: in the `lumen-engine` crate, the type that opens and runs a video render by hand is named for what it renders, an MP4, MOV or WebM. Its methods are unchanged, so replace the name where you import and open it.
