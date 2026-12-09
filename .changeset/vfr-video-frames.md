---
"@lumiscia/lumen-preview": patch
---

Variable-frame-rate MP4 and MOV video (phone and screen recordings) now shows each sample at its own time. Such files were read on a grid at their average frame rate, so most frames showed the sample before the right one. They are now read at their base frame rate, as MKV and MPEG-TS files already were, so a file's frame count and `media_in`'s `range_start` and `range_end` count frames of that rate. Constant-rate video is unchanged.
