---
"@lumiscia/lumen-preview": patch
---

The preview worker calls the wasm controller directly instead of through a wrapper that restated each of its methods, and video, file and font sources follow one rule for reading and comparing their inputs. Behaviour is unchanged.
