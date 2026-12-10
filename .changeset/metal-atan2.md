---
"@lumiscia/lumen-preview": patch
---

On Metal, an orthographic `render_3d` camera looking straight along X no longer shows the opposite side of its environment map, and `particles_3d` with `align_to_normal` no longer turns the particles on a surface that faces exactly sideways, such as a box's side, into the surface instead of out of it. Metal took a negative zero in an angle calculation as the opposite side; other backends were already right.
