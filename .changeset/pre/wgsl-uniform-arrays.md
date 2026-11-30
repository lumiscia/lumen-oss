---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-shared": minor
---

A `wgsl_shader` uniform field can be a fixed-size array, `array<vec3<f32>, N>` or `array<vec4<f32>, N>`, so a shader can loop over a list of boxes, bars or markers instead of declaring one field per item. Its value is a list of at most `N` elements, each a list of components, a `#rrggbb` colour or an `=expression`, and elements left out are zero. WGSL's uniform layout gives array elements a 16-byte stride, so only `vec3` and `vec4` elements are accepted; an array of scalars or `vec2` fails with a message to pack them into a `vec4`. In the SDK, `WgslUniformType` takes the array form and `.node()` checks each element against its type:

```ts
const boxes = wgslShader({ uniforms: { boxes: "array<vec4<f32>, 4>" }, shader });
boxes.node({ boxes: [[1, 0, 0, 1], "#00ff00", [frame.div(30), 0, 1, 1]] });
```
