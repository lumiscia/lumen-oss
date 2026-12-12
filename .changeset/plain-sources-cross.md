---
"@lumiscia/lumen-preview": minor
---

Remove `Request` from the media sources the preview accepts, which could never reach its worker: pass a URL, with headers and other request options in `{ kind: "url", url, options: { requestInit } }`. `check` and `session.check(composition)` no longer take a list of font families: the fonts a page can load are the composition's declared `font` assets, and text in any other family except the bundled one is a `font.fallback` warning. `lumen-engine` drops three public items that nothing used: the `MediaSources` derive, `CompositionAudio::TIMING_PARAMS`, and `impl MediaSourceField for String`.
