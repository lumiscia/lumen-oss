---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-react": minor
"@lumiscia/lumen-svelte": minor
---

Bind the browser preview's files through `assets` alone. The `media` and `fonts` options of `mountPreview`, `LumenPreviewSession` and the React and Svelte `Player` are removed, with their types `LumenPreviewMedia`, `LumenPreviewFonts` and `LumenPreviewMediaKind`, and an entry no longer takes a `kind`: each name loads as the kind the composition declares it as, fonts included. An entry is a source, or `{ source, fps?, formats?, track? }` (`LumenPreviewAssetEntry`, which replaces `LumenPreviewMediaEntry`). Every declared asset needs a binding, which fails as `media.not_found` without one, and a binding of a name the composition doesn't declare fails the load as `load_failed`. A WAV, MP3, FLAC or Ogg file, or an MP4 or WebM with sound and no video track, bound where a video is declared fails as `media.wrong_kind` with `found: "audio"`, and a video without sound bound where audio is declared fails as `media.wrong_kind` with `found: "video"`. A `{ kind: "url" }` or `{ kind: "blob" }` source written again with equal `options` no longer loads again.
