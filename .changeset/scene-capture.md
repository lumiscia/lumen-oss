---
"@lumiscia/lumen-bindings": minor
---

Rust hosts can see where `render_3d` nodes place their scenes, and render them through another camera, as an editor's 3D viewport does.

- `GpuCompositionRenderer::set_scene_capture` has each `render_3d` record its objects' world transforms and bounds and every camera its scene holds, by node, which `take_scene_captures` returns as `SceneCapture`s.
- `GpuCompositionRenderer::set_camera_override` renders every `render_3d` through a given `SceneCamera` in place of its scene's own, until it is cleared.

No output is kept from earlier frames while either is on.
