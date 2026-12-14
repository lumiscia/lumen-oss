---
"@lumiscia/lumen-preview": patch
---

`RenderSession` keeps its GPU device for renders that decode video on hardware or encode with a Vulkan Video encoder such as `h264_vulkan`, and lends it to the next render whose needs it covers, instead of opening a new device every time. NVENC renders still close it. `RenderSession::open_video` and `RenderSession::open_image` open a `VideoRender` or `ImageRender` on the session, so callers keep the encoder name, encode path and `RenderReport`. When no GPU adapter is found, the error now also says what a fresh Vulkan instance reports, such as the driver's own failure.
