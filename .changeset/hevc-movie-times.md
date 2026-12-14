---
"@lumiscia/lumen-preview": patch
---

Native renders can open variable-frame-rate HEVC MP4 and MOV files with B-frames, such as phone recordings, without reading every packet, as H.264 files already could. The times come from the track's own sample tables, so unsupported preview codecs and rotations no longer force a scan. Fragmented files and complex edit lists still use the packet reader.
