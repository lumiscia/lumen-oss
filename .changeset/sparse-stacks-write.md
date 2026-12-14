---
"@lumiscia/lumen-preview": patch
---

Reduce GPU work in `multimerge` by drawing separate regions together and updating only the portions of the stack that changed. Overlapping groups keep their rounding boundaries, and downstream effects receive the compact layer bounds.
