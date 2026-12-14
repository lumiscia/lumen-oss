---
"@lumiscia/lumen-preview": patch
---

Play the picture of a WebM file whose sound track the preview can't read, such as Vorbis, compressed or surround Opus sound, instead of failing to open the whole file. Asking for that file's sound reports `media.unsupported` and names the track, as MP4 files already do; a damaged file still fails to open.
