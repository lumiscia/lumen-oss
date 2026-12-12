---
"@lumiscia/lumen-preview": minor
---

Remove `Request` from the media sources the preview accepts, which could never reach its worker: pass a URL, with headers and other request options in `{ kind: "url", url, options: { requestInit } }`. `session.check(composition)` no longer takes a list of font families.
