---
"@lumiscia/lumen-preview": patch
---

Compile built-in GPU shader modules and pipelines in parallel across CPU cores on native builds during composition preparation and first-frame binding, cutting uncached cold pipeline build times without needing a driver cache or pipeline seed.
