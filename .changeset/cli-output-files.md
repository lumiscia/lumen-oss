---
"@lumiscia/lumen-cli": patch
"@lumiscia/lumen-preview": patch
---

The `lumen` command now names a sequence's frames the same way whatever range is rendered: `%d` pads to the digits of the composition's last frame, at least four, so `--frames 28..30` of a 12,000-frame composition writes `a_00028.png` where it used to write `a_0028.png`. The server's zipped `png_sequence` and `jpeg_sequence` name their `frame_` files by the same rule. `%0Nd` pads to `N` digits as written, where it used to widen for long ranges. `render()` and `preview()` in `@lumiscia/lumen-cli` now also return `files`, the paths of every file written, one per frame for a sequence. Stills and sequence frames are written under a temporary name and moved into place once whole, as videos were, and Ctrl-C or SIGTERM stops a render and removes its temporary file instead of leaving a hidden `.lumen-*.partial` file behind. A composition larger than the GPU can draw now says so with its size, and the size after `--scale`, instead of blaming its first node. A zipped sequence of tens of thousands of frames no longer slows down as it grows.
