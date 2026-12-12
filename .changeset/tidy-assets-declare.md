---
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-shared": minor
"@lumiscia/lumen-sdk": minor
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-react": minor
"@lumiscia/lumen-svelte": minor
"@lumiscia/lumen-cli": minor
---

Declare assets in the composition document. A composition's root `assets` maps each media name to its kind (`video`, `audio`, `image`, `font`, `model`, `environment` or `lut`), and every media source it reads must be declared as a kind it can be read as, or check fails with `asset.undeclared` or `asset.wrong_kind`; a declared asset nothing reads is an `asset.unused` warning. `composition({ assets })` and `new Composition({ assets })` write it. `media_in.kind` is removed, as is the media inventory's `dynamic`, and a playback param (`range_start_frame`, `range_end_frame`, `reverse`, `on_end`) on an image `media_in` is an error. Media bound to a declared name must be of its declared kind however it is read, timing expressions included; a still image is never a video; a name both shown and heard needs a video with sound; and an empty source is an error where media must play. A `font_family`, or a literal family `text_width` or `text_height` measures in, that names a declared `font` must resolve on every host, and on the CLI a font family bound with `--assets` must load, `Roboto` included. A clip binds a video asset to an audio asset prop. The CLI resolves a declared name `--assets` doesn't bind as a path under `--media-root`; `lumen-server` and the browser never read media from the filesystem and refuse an unbound name, and `lumen-server` takes `--system-fonts false` to stop looking fonts up among the host's. In TypeScript, `render` and `check` don't require bindings for declared fonts, the preview players do, and `uploadAssets` uploads any subset of the declared assets.
