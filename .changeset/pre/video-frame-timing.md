---
"@lumiscia/lumen-preview": patch
---

Video frames now show the sample a player shows at that time, so variable-frame-rate video (phone and screen recordings) and AVI with B-frames give the same frame alone, in a range and after a seek, and a sample is never shown before its time or rejected as out of range. Audio read from a video file now starts at the first video frame, so sound is no longer about 21 ms late in MKV and MPEG-TS files with AAC audio, and video that starts after its audio stays in sync when trimmed. Audio from before the first video frame no longer plays. Frame counts come from the video track, so longer audio no longer adds frames to Matroska files and IVF files keep their header's count. `media_in`'s `speed` keeps its full precision, so a 25 fps clip at speed 0.96 plays one source frame per 24 fps frame.
