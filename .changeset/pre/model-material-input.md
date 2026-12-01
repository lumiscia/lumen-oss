---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

`model_3d` takes a `material_3d` in a new `material` input, as the other 3D objects do. Wired, it shades every primitive in place of the file's materials, so one model can draw unlit, tinted or as a shadow catcher without a second `.glb`. With `material_keep_color` on, the model keeps its own base colours, base colour textures and vertex colours, and takes everything else, such as `unlit`, `opacity` and the shadow flags, from the wired material: the way to draw a model flat without losing its colours. Unwired, the file's materials render as before.

```json
{
  "nodes": [
    {
      "id": 3,
      "type": "model_3d",
      "params": { "source": "chair.glb", "material_keep_color": true }
    }
  ],
  "connections": [{ "from_node": 6, "to_node": 3, "to_port": "material" }]
}
```
