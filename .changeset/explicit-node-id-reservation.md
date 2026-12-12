---
"@lumiscia/lumen-shared": patch
---

`addNode` no longer gives a nested node value an automatic id that the added node, or another node in the same call, asks for explicitly. `addNode({ id: 0, type: "blur", inputs: { source: nodes.background() } })` now adds the blur as node `0` instead of throwing.
