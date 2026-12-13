---
"@lumiscia/lumen-preview": patch
---

For Rust: `GpuCompositionRenderer::bind_frame` returns a `BoundFrame<'_>` that borrows the renderer until it is submitted, so a stale, repeated or other renderer's frame can't be uploaded or submitted. `upload_frame(&bound)` and `submit_frame(&bound)` become `bound.upload()?` and the returned `UploadedFrame::submit()`, and dropping a frame before it is submitted, or a failed upload or submit, abandons it, frees what it bound and sweeps the textures it left idle; a frame a panic or `mem::forget` left open is abandoned by the next bind. `BoundFrame` is no longer `Clone` or `Default`.
