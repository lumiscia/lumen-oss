---
"@lumiscia/lumen-preview": patch
---

A render that names no codec is now refused up front when its container can't hold the codec its quality preset or the host's default picks, instead of failing after the render has started.
