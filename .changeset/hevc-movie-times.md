---
"@lumiscia/lumen-preview": patch
---

Native renders can open variable-frame-rate HEVC MP4 and MOV files with B-frames, such as phone recordings, without reading every packet, as H.264 files already could. The times come from the track's own sample tables, so edit lists, rotations and codecs that browser preview doesn't play no longer force a packet read.
