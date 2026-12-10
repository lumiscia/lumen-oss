---
"@lumiscia/lumen-preview": patch
---

Seeking in MPEG-TS and FLV video now finds the right frame. The last frames of such a file failed with `media.frame_out_of_range` whenever a render reached them by a seek, so `speed: -1` and `ping_pong` over a TS or FLV file failed, and hardware decoding of a TS file could stop a render after a seek. Seeks into the middle of these files are also faster. MPEG-PS files and raw H.264 and HEVC streams showed wrong frames or failed to open; they now fail with `media.unsupported` and a hint to remux them. A composition slower than 1 fps no longer plays its video as if it were 1 fps.
