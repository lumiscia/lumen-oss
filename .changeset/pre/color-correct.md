---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

The new `color_correct` node grades a raster: white balance (`temperature`, `tint`), per-channel `lift`, `gamma`, `gain` and `offset` and `contrast` around a `pivot` in linear light, and tone `curves` (a master curve and one per channel, each up to 16 points joined by a smooth monotone curve) on sRGB-encoded colour. Every param is neutral by default. Params take expressions, and so do the coordinates of a curve's points, but a curve's structure, its channels and how many points each has, is written out literally. The alpha is untouched.

```json
{
  "type": "color_correct",
  "params": {
    "temperature": 0.25,
    "gain": [1.1, 1, 0.95],
    "curves": {
      "master": [
        [0, 0],
        [0.5, 0.62],
        [1, 1]
      ]
    }
  }
}
```
