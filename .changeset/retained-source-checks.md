---
"@lumiscia/lumen-preview": patch
---

Renders that show many different images bind much faster: checking whether the images behind kept layers changed no longer looks each file up again every frame, and images no kept layer shows any more are no longer checked at all.
