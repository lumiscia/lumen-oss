---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

Breaking: a boolean param no longer takes a number. `0` and `1` used to load as `false` and `true`, as did any other integer; write `false` and `true` instead. The published JSON schema and the loader now agree on more literals: the schema states the range of each integer param's type (such as 0 to 4294967295 for a width) and the limits of `motion_blur` `samples` and `shutter`, `aperture_blades`, `particles_3d` `count` and `clip` `duration`, and the loader takes a whole number written with a fraction, such as `1.0`, for colour components, node ids, connection ends and audio milliseconds. An audio error now points at the track or clip at fault rather than at `audio`, and a composition file that starts with a UTF-8 byte-order mark loads.
