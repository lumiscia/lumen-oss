---
"@lumiscia/lumen-preview": patch
---

A render that names no codec is now refused up front when its container can't hold the codec its quality preset, the host's default or the encoder the host pins will write, instead of failing after the render has started.
