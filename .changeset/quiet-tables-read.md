---
"@lumiscia/lumen-preview": minor
"@lumiscia/lumen-types": minor
"@lumiscia/lumen-cli": minor
---

Read media metadata through the `media_duration`, `media_width`, `media_height`, `media_fps` and `media_frames` builtins on every host. They work in any expression, in the root and in templates, in timing values, audio clip durations and gains, node params, template params and the props a placement binds, written directly, through document functions or with an asset prop such as `media_width(prop('film'))`. A composition's metadata reads are found once when it loads, only those assets are read, and each is read as its declared kind, so in the browser a name declared as a video takes its metadata from the video given for it and never from audio. A read of a name that is not a declared asset is `asset.undeclared` at the param, a read of a value its declared kind does not have, such as the frames of an image, is `asset.wrong_kind`, and metadata that is not available, or a value the asset does not have, fails the load naming the asset and the param; no placeholder value is used. A media location may now be a `field`, such as `/timeline/duration_frames`, and a `text_width` or `text_height` with a literal family nested anywhere in an expression reads that font.
