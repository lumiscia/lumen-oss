---
"@lumiscia/lumen-preview": patch
---

`lens_blur` with `depth` no longer leaves a faint cut in a small blurred foreground beside a large one: where the large blur stops reaching, the foreground now fades down the levels instead of switching at once.
