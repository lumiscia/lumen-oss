---
"@lumiscia/lumen-preview": patch
---

Share one decoded picture between consecutive video frames that show it, as a variable-frame-rate source or a faster `fps` does, instead of copying it into the preview's frame cache again. Frames share only the very picture they were decoded as, and the cache and its plans count its bytes once. Controllers without `shareVideoFrame` still copy each frame.
