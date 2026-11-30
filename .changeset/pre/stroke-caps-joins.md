---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

`stroke_2d` takes a `cap` (`"round"`, `"butt"` or `"square"`), a `join` (`"round"`, `"miter"` or `"bevel"`) and a `miter_limit`, 4 by default as in SVG. They apply to a path's stroke, text's included: the cap ends open contours, the trim and both ends of every dash, so a 4 px dash with butt caps inks 4 px, and a miter join keeps a corner sharp until the miter would reach past the limit, where it bevels. Round caps and joins stay the default and draw as before. A shape's stroke keeps its round corners, and a stroke of an `offset_2d` outline keeps its round joins.

```ts
n.stroke_2d({ geometry, paint: "#ffffff", width: 12, dash: [4, 36], cap: "butt", join: "miter" });
```
