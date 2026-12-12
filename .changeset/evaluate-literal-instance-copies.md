---
"@lumiscia/lumen-preview": patch
---

Evaluating a per-copy param of an `instance_2d` or `instance_3d` whose `copies` are listed literally now returns that copy's value, and asking for a copy the node doesn't place fails with a diagnostic that names the copy and the count.
