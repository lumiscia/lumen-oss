---
"@lumiscia/lumen-preview": patch
---

Renders that show many different images bind much faster: images behind kept layers are checked for changes without looking their files up again each frame, and images no kept layer shows any more are no longer checked at all. A render reads each image file as it was when the render first opened it.
