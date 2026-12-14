---
"@lumiscia/lumen-preview": patch
---

Reuse a process-wide `wgpu::Instance` per instance setting across renders on native builds, fixing the Linux/NVIDIA failure where opening ~26 renderers sequentially in one process stopped finding a Vulkan driver because the driver library was repeatedly loaded and unloaded.
