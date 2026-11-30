---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

`render_2d` takes a `motion_blur` shutter angle in degrees, centred on the frame, and blurs each drawable that moves within the shutter in its one pass, without rendering the drawing again per sample. Only where a drawable is placed blurs: the `position`, `scale`, `rotation` and `anchor` of its geometry node and of the `merge_2d` and `instance_2d` nodes around it. Its outline, paint and opacity are taken at the frame, so an animated path, trim, dash or text content, or a fade, stays sharp; a `motion_blur` node around the `render_2d` blurs those too, and turns the `render_2d`'s own blur off while it samples. A shape's fill and stroke blur together, and a drawing that doesn't move renders as before.

```ts
n.render_2d({ drawing, motion_blur: 180 });
```
