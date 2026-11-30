---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
---

`model_3d` renders glTF `KHR_materials_sheen` (sheen colour, roughness and their maps, with the Charlie distribution and the spec's albedo scaling), so cloth and velvet brighten toward their edges. Materials without sheen cost nothing extra. A new `variant` param picks one of the file's `KHR_materials_variants`; empty shows the default materials, and a name the file lacks shows the defaults with a `scene.model_variant_unknown` warning listing the names it has.

```ts
n.model_3d({ source: "chair.glb", variant: "Peacock Velvet" });
```
