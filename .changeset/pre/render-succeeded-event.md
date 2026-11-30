---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-sdk": minor
"@lumiscia/lumen-types": minor
---

`render.completed` is now `render.succeeded`: the render socket, `GET /renders/{id}/socket`, names its success event as the webhook and the render's `succeeded` status do. `lumen-server` sends `render.succeeded`, `lumen-server-api`'s `RenderEvent::Completed` is `RenderEvent::Succeeded`, `@lumiscia/lumen-types`' `RenderEvent` and `RenderEventType` say `render.succeeded`, and `waitForRender` in `@lumiscia/lumen-sdk` reads it. An SDK on this release that hears `render.completed` from an older server ignores the event and learns of the success from its next read of the render.
