---
"@lumiscia/lumen-preview": patch
---

`lumen-server` scans its font directory once instead of twice when it checks or loads a composition, and the CLI and server resolve names bound to uploaded media through one rule.
