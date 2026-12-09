---
"@lumiscia/lumen-preview": patch
---

Loading a composition takes far less memory: each node now costs what its own kind needs instead of the largest kind's size, so a 2 MiB composition that took 1.2 to 1.5 GB to check now takes about 100 to 220 MB. `lumen-server` runs at most `--max-concurrent-renders` checks of `POST /renders/check` at once, apart from renders; later checks wait for one to end.
