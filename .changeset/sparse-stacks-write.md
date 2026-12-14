---
"@lumiscia/lumen-preview": patch
---

Make `multimerge` composite eight layers per pass and write only the texels a pass changes, as a list of rectangles rather than one box around them. Stacks of scattered or moving layers now do a fraction of the GPU work and hold less memory, with the same output.
