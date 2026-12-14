---
"@lumiscia/lumen-preview": patch
---

Fix hardware decode of open-GOP H.264 video (for example x264 with `open-gop=1`) when a render seeks past the first GOP or jumps between GOPs. After a seek, the decoder no longer receives the frames shown just before the keyframe it starts from. Those frames reference the GOP before the keyframe, which made VideoToolbox fail the render. Software decode already dropped them, so the frames shown are unchanged.
