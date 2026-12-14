---
"@lumiscia/lumen-preview": patch
---

Decode only the parts of a movie's AAC sound that its audio clips play in the preview, so a 10-second excerpt of a 50-minute recording holds about 4 MB instead of 1.15 GB. A short clip of a long loop decodes just what it plays, and a clip past the end of the sound decodes nothing. Parts an edit plays anew decode before playback and `whenReady` go on, replace the parts they overlap, and a part that failed is tried again by the next edit. Other movie sound and audio files still decode whole.
