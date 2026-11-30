---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-shared": minor
---

`instance_2d` takes `data`, named lists of literal numbers, one for each copy, that its per-copy params read with the new `instance_data('name')` expression builtin. A bar chart's heights, or any per-copy value with no formula, no longer need a `keyframes(instance, …)` table: the list is read straight by index, so 146 bars with their own heights bind in about 1.4 times the time of bars all the same height, down from 3.8 times with a keyframes table. `check` fails on a `instance_data('name')` that `data` doesn't list, and on `data` set beside a `copies` list. An expression `count`, evaluated once per frame, now rounds down and clamps to 0..100000 instead of failing the render when it leaves that range, for `instance_2d` and `instance_3d` alike, so copies can enter and leave without scaling hidden ones to zero:

```json
{
  "type": "instance_2d",
  "params": {
    "count": "=min(floor(frame / 2), 146)",
    "data": { "height": [200, 254.2, 163.9] },
    "position": "=vec2(40 + instance * 12, 900)",
    "scale": "=vec2(1, -instance_data('height'))"
  }
}
```
