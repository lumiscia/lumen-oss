---
"@lumiscia/lumen-preview": patch
---

Nodes reached only through a `merge_3d` whose `visible` is `false` are no longer compiled or prepared, so a broken shader behind a hidden branch no longer fails the render.
