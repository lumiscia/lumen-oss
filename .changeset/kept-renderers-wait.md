---
"@lumiscia/lumen-preview": patch
---

Add `RenderSession` to the Rust render library, which keeps its GPU renderer and built programs between image and software-encoded video renders in one process, so renders after the first skip opening a device.
