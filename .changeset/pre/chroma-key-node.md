---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

New `chroma_key` node removes a green or blue screen from a raster. It measures each pixel's distance from `key_color` in chromaticity, the colour divided by its brightness, so a screen keys evenly from its shadows to its highlights. Pixels within `tolerance` are removed, `softness` feathers the edge back to fully kept, and `spill` pulls the screen's cast out of the pixels that remain. `matte_only` outputs the matte as white over transparent, to feed `merge`'s mask or `channels`.

```json
{
  "nodes": [
    {
      "id": 2,
      "type": "chroma_key",
      "params": { "key_color": [0, 177, 64, 255], "tolerance": 0.1, "softness": 0.1, "spill": 0.7 }
    }
  ],
  "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
}
```
