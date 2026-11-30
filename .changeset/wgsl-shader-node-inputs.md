---
"@lumiscia/lumen-shared": minor
"@lumiscia/lumen-sdk": minor
---

`wgslShader(...).node()` takes the node's inputs after its uniforms, typed from the `wgsl_shader` node's ports, so a named shader keeps its registration when it reads a source. Spreading its `params` into `n.wgsl_shader` still loses the registration, so pass the inputs here instead:

```ts
const tint = wgslShader({ name: "tint", uniforms: { amount: "f32" }, shader });
composition.addOutput(tint.node({ amount: 0.5 }, { source: n.background({ paint: "#ff0000" }) }));
```
