---
"@lumiscia/lumen-preview": patch
"@lumiscia/lumen-shared": patch
---

Times that land on a frame boundary now land on that frame instead of a hair off it. A `tween` or `progress` timed in seconds or milliseconds ends on the frame it is timed for, a looped clip restarts on its first frame at each cycle boundary, a clip that plays its template to the end stops after the template's last frame at any frame rate, an identity `time_remap` no longer changes a nested clip's frame, and nested clips at related rates like 29.97 and 59.94 fps keep whole frames. The TypeScript builder's `durationSeconds` no longer adds a frame when seconds times fps rounds a hair past a whole frame. The node reference now says that `time_remap`'s `loop_end` is excluded from the loop, as it always was.
