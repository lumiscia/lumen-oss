# @lumiscia/lumen-preview

## 0.8.3

### Patch Changes

- 61a6da3: Add `POST /media/batch` bulk media creation, SDK batch uploads with higher default concurrency (8) and transient retries, parallel custom WGSL shader compilation, parallel audio mixing and encoding, and open/compile timing fields on `RenderTiming`.
- e0dcf78: Update package metadata and documentation to point to the renamed `lumiscia/lumen` repository.
- Updated dependencies [61a6da3]
  - @lumiscia/lumen-types@0.8.3

## 0.8.2

### Patch Changes

- 5593faa: `lens_blur` with `depth` no longer leaves a faint cut in a small blurred foreground beside a large one: where the large blur stops reaching, the foreground now fades down the levels instead of switching at once.
- 7c39adf: Fix hardware decode of open-GOP H.264 video (for example x264 with `open-gop=1`) when a render seeks past the first GOP or jumps between GOPs. After a seek, the decoder no longer receives the frames shown just before the keyframe it starts from. Those frames reference the GOP before the keyframe, which made VideoToolbox fail the render. Software decode already dropped them, so the frames shown are unchanged.
- c4dea96: Compile built-in GPU shader modules and pipelines in parallel across CPU cores on native builds during composition preparation and first-frame binding, cutting uncached cold pipeline build times without needing a driver cache or pipeline seed.
- 4770a2b: `RenderSession` keeps its GPU device for renders that decode video on hardware or encode with a Vulkan Video encoder such as `h264_vulkan`, and lends it to the next render whose needs it covers, instead of opening a new device every time. NVENC renders still close it. `RenderSession::open_video` and `RenderSession::open_image` open a `VideoRender` or `ImageRender` on the session, so callers keep the encoder name, encode path and `RenderReport`. When no GPU adapter is found, the error now also says what a fresh Vulkan instance reports, such as the driver's own failure.
- 8ded3d7: Reuse a process-wide `wgpu::Instance` per instance setting across renders on native builds, fixing the Linux/NVIDIA failure where opening ~26 renderers sequentially in one process stopped finding a Vulkan driver because the driver library was repeatedly loaded and unloaded.
- 7911df1: A composition may declare at most 1024 templates in `compositions`. A document with more is rejected with `document.invalid` at `/compositions` before its templates are read, so a small document of many empty templates no longer takes over 100 MiB to load.
- @lumiscia/lumen-types@0.8.2

## 0.8.1

### Patch Changes

- 8db44d8: Ship smaller preview WASM files by leaving line comments out of built-in GPU shaders. Custom shaders and native renders keep their original source.
- 2a9cbba: The CLI and server now apply the JPEG decode limit of 1024 pixels per file byte to BMP images too. A valid run-length encoded BMP with large skipped regions can return `media.too_large`.
- c175303: `lumen-server` scans its font directory once instead of twice when it checks or loads a composition, and the CLI and server resolve names bound to uploaded media through one rule.
- 0c02040: Decode only the parts of a movie's AAC sound that its audio clips play in the preview, so a 10-second excerpt of a 50-minute recording holds about 4 MB instead of 1.15 GB. A short clip of a long loop decodes just what it plays, and a clip past the end of the sound decodes nothing. Parts an edit plays anew decode before playback and `whenReady` go on, replace the parts they overlap, and a part that failed is tried again by the next edit. Other movie sound and audio files still decode whole.
- 88f2370: On Windows, `Ctrl-C` or `Ctrl-Break` during `lumen render` stops the render before its next frame and removes the temporary output file, as SIGINT and SIGTERM do on Linux and macOS.
- 82e7cd6: Keep live preview controllers connected to their original WebAssembly instance when synchronous and asynchronous initialization overlap.
- c65f8ed: Share one decoded picture between consecutive video frames that show it, as a variable-frame-rate source or a faster `fps` does, instead of copying it into the preview's frame cache again. Frames share only the very picture they were decoded as, and the cache and its plans count its bytes once. Controllers without `shareVideoFrame` still copy each frame.
- 41ff3d7: Native renders can open variable-frame-rate HEVC MP4 and MOV files with B-frames, such as phone recordings, without reading every packet, as H.264 files already could. The times come from the track's own sample tables, so unsupported preview codecs and rotations no longer force a scan. Fragmented files and complex edit lists still use the packet reader.
- cee6b80: Add `RenderSession` to the Rust render library, which keeps its GPU renderer and built programs between image and software-encoded video renders in one process, so renders after the first skip opening a device.
- 95cbce1: Stop decoding ahead past what the preview's video frame cache can hold, so a small cache no longer decodes upcoming frames that evict each other and have to be decoded again.
- a6b0335: Speed up preview loading for compositions that use media metadata. Once the media arrives, the preview reuses the checked graph and resolves the expressions and audio timing that depend on it.
- bed85e3: Native image and video renders now share GPU setup and cleanup. Server checks build the media store only when timing expressions read uploaded files and scan fonts only when a composition asks for them.
- 11e4f00: Skip fallback encoders unavailable in the local FFmpeg build before allocating GPU devices. If all available encoders fail, report the last failure from an available encoder.
- 9248973: Native renders can open variable-frame-rate H.264 MP4 and MOV files with B-frames without scanning every packet when the movie index matches FFmpeg's selected track.
- 912ba7a: Reuse a built-in shader module across pipelines on the same recorder to speed up preparation of blur-heavy compositions.
- 3d69730: Remove the unused TrueType hinting instructions from the bundled Roboto font, which makes both preview WebAssembly builds about 62 KB smaller (about 23 KB gzip). Text renders the same, since Lumen draws glyph outlines unhinted.
- 87b80c8: Skip decode-ahead planning for compositions that read no images or video. The playhead's frame is still checked, so routing errors report as before.
- 81a0fcc: Preview indexes a movie's sound from the index its pictures already read when both come from the same blob, instead of indexing the file a second time.
- 889fba7: Reduce temporary memory use during preview playback by making room for planned video uploads before they arrive.
- e6f0447: For Rust: `GpuCompositionRenderer::bind_frame` returns a `BoundFrame<'_>` that borrows the renderer until it is submitted, so a stale, repeated or other renderer's frame can't be uploaded or submitted. `upload_frame(&bound)` and `submit_frame(&bound)` become `bound.upload()?` and the returned `UploadedFrame::submit()`, and dropping a frame before it is submitted, or a failed upload or submit, abandons it, frees what it bound and sweeps the textures it left idle; a frame a panic or `mem::forget` left open is abandoned by the next bind. `BoundFrame` is no longer `Clone` or `Default`.
- d25ec7a: Linux CLI and server builds can opt into a trusted Vulkan pipeline seed to reduce shader compilation time in fresh GPU sandboxes.
- e1bc463: Name the codec when a browser cannot decode a video or FFmpeg has no decoder for an audio track.
  Native video open logs also report the logical source and elapsed time for each uncached open.
- 3c3aad4: The engine visits a composition's root and templates through one walk when it validates and reports on them, and reads load expressions and instance node problems through one path each. Diagnostics and their order are unchanged.
- 709e7d1: Play the picture of a WebM file whose sound track the preview can't read, such as Vorbis, compressed or surround Opus sound, instead of failing to open the whole file. Asking for that file's sound reports `media.unsupported` and names the track, as MP4 files already do; a damaged file still fails to open.
- bb6ff66: Read and check a composition once when the preview loads it, instead of again after its media arrives, unless its `media_*` calls read media metadata. Loading template-heavy compositions takes about half the time.
- 65599d6: Reduce GPU work in `multimerge` by drawing separate regions together and updating only the portions of the stack that changed. Overlapping groups keep their rounding boundaries, and downstream effects receive the compact layer bounds.
- b2955d9: Grow a `multimerge` stack's working textures through sizes set by the canvas rather than by where its layers sit, so stacks of moving or scattered layers keep reusing the same textures instead of creating new ones each frame and holding stale ones in GPU memory.
- 74d342b: Reduce peak memory when opening 8-bit images in native renders. Concurrent requests for the same image share one decode.
- 8842faa: The preview worker calls the wasm controller directly instead of through a wrapper that restated each of its methods, and video, file and font sources follow one rule for reading and comparing their inputs. Behaviour is unchanged.
- 42617b1: Reuse stroke outlines across rotated or mirrored `instance_2d` copies with the same measured uniform scale. Paths with fills, offsets, shear or uneven scale keep their existing grouping.
- ac85d46: Give the Rust `MediaStore` one method per media kind (`image`, `video`, `audio`, `font`, and `file` with a `FileKind`), so a store can no longer return another kind than asked for. `resolve`, `resolve_as`, `MediaResolver`, `ResolverKind` and the `ModelFile`, `EnvironmentFile` and `LutFile` markers are removed, and `ResolvedMedia<R>` is now an identity and a boxed resolver. Kinds a store leaves out fail as `media.not_found`.
- @lumiscia/lumen-types@0.8.1

## 0.8.0

### Minor Changes

- 6c0a273: Calculate root timeline and audio durations from bound media, and use `audioClip` timing expressions to drive picture or other animated properties. Probe media before planning output so native and browser renders use the resolved duration.
- fb401df: Bind composition source names and font families to media-root files with --assets in the CLI and the matching assets option in @lumiscia/lumen-cli.
- 8f4090d: Share video frame placement, frame counts and audio sample alignment across media readers in lumen-engine-media.
- eabb3e9: Bind validated uploads by name when checking and rendering with lumen-server. The SDK sends only the selected media IDs.
- 5e3538f: Replace Mediabunny with the Rust packet index, Rust frame planning and browser WebCodecs. The preview supports non-fragmented H.264 MP4 and VP9 WebM with AAC-LC and Opus respectively. Standalone audio uses Web Audio. Preview statistics separate preparation, binding and drawing.
- 538402a: Index H.264/AAC MP4 and VP9/Opus WebM in pure Rust with streaming WebM reads, frame-accurate seeks and batched packet metadata for WebAssembly.
- 91b067c: Register compositions explicitly. `composition({ compositions: [intro, interview] })` and `new Composition({ compositions })` list the definitions a composition places, and `defineComposition({ compositions, assets })` lists the definitions a template places and the assets it reads. The root registers what it lists and what those list in turn, and declares its own assets with those of every registered definition; one asset name with two kinds, two different definitions with one name, and a definition that reaches itself are errors. A clip of a definition the enclosing composition or definition does not list throws where it is added; adding a clip no longer registers its template. A composition exposes `compositions` by name, and a definition its `name`, `props`, `template`, `assets` and `compositions`. A template nothing places is a `composition.unused` warning. Builder keys that describe the composition are the document's: `render_settings`, `blend_space` and `timeline: { fps, duration_frames }` (or `duration_seconds`) on the root and on `defineComposition`, which no longer takes `fps`, `duration` or `size`; `connect` takes `to_port`; and asset references expose `duration_frames` and `duration_seconds`.
- 39d358b: Share node validation constraints with the generated schema and require static media names or declared template asset props.
- c9ac12a: Bind the browser preview's files through `assets` alone. The `media` and `fonts` options of `mountPreview`, `LumenPreviewSession` and the React and Svelte `Player` are removed, with their types `LumenPreviewMedia`, `LumenPreviewFonts` and `LumenPreviewMediaKind`, and an entry no longer takes a `kind`: each name loads as the kind the composition declares it as, fonts included. An entry is a source, or `{ source, fps?, formats?, track? }` (`LumenPreviewAssetEntry`, which replaces `LumenPreviewMediaEntry`). Every declared asset needs a binding, audio included, and the load fails as `media.not_found` without one, and a binding of a name the composition doesn't declare fails the load as `load_failed`. A composition that declares no assets takes no `assets` entries in its type. A font binding whose bytes hold no font face fails the load, as `media.wrong_kind` when they are another kind of file and otherwise as `media.decode`. A WAV, MP3, FLAC or Ogg file, or an MP4 or WebM with sound and no video track, bound where a video is declared fails as `media.wrong_kind` with `found: "audio"`, and a video without sound bound where audio is declared fails as `media.wrong_kind` with `found: "video"`. A `{ kind: "url" }` or `{ kind: "blob" }` source written again with equal `options` no longer loads again.
- 8fc9936: Place a composition's sound with an audio clip, independent of the picture. A `clip` node is silent; an audio clip with `composition` plays that template's audio timeline with the clip node's frame keys (`start_frame`, `duration_frames`, `range_start_frame`, `range_end_frame`, `on_end` of `hide`, `hold` or `loop`), `props`, `gain` and fades. It has no speed, reverse or ping-pong, and placing a template with no audio warns `audio.silent_composition`. Media audio clips take `source`, `start_seconds`, `duration_seconds`, `range_start_seconds`, `range_end_seconds`, `on_end` (`hide` or `loop`), `speed`, `reverse`, `pan`, `gain`, `fade_in_seconds` and `fade_out_seconds`, in fractional seconds rounded once to 48 kHz samples; the millisecond keys, `source_id`, `source_start_ms` and `loop_ms` are gone. Solo is scoped to its own timeline, and a muted track mutes what its clips place. The planner compiles each audio timeline once and places every clip by sample, so frame 31 at 30 fps starts at sample 49,600 and partial renders match the full render. In TypeScript, `addAudio` and `audioClip` take the same snake_case keys plus `crossfade_seconds`; `audioClip` returns `start_frame`, `end_frame`, `duration_frames`, `elapsed_frames`, `progress`, `active`, `source_seconds` and `source_frame`; and `definition.place(options)` returns the clip node in `visual`, the audio clip in `audio`, and the same timing fields, with `clip(options)` equal to `place(options).visual`.
- 75a1a0e: Remove `Request` from the media sources the preview accepts, which could never reach its worker: pass a URL, with headers and other request options in `{ kind: "url", url, options: { requestInit } }`. `check` and `session.check(composition)` no longer take a list of font families: the fonts a page can load are the composition's declared `font` assets, and text in any other family except the bundled one is a `font.fallback` warning. `lumen-engine` drops three public items that nothing used: the `MediaSources` derive, `CompositionAudio::TIMING_PARAMS`, and `impl MediaSourceField for String`.
- c82a247: Add audio speed, reverse, looping and stereo pan to clips in the renderer and preview.
- b256fef: Use plain source names and bind files, URLs or uploaded media outside the composition. Direct `asset:` and `lumen:` references and the SDK's `assetSource` helper are removed. Template asset props are required. Declaring `assets` on a composition gives the SDK and players a list of required names. Batch uploads report progress.
- 9f10ace: Send transparent VP9 to the preview's frame store without building a combined frame first, and reuse the buffers video frames are copied through, so transparent video loads about twice as fast in the browser and opaque video spends less time and memory on each frame.
- 53dcce0: Read media metadata through the `media_duration`, `media_width`, `media_height`, `media_fps` and `media_frames` builtins on every host. They work in any expression, in the root and in templates, in timing values, audio clip durations and gains, node params, template params and the props a placement binds, written directly, through document functions or with an asset prop such as `media_width(prop('film'))`. A composition's metadata reads are found once when it loads, only those assets are read, and each is read as its declared kind, so in the browser a name declared as a video takes its metadata from the video given for it and never from audio. A read of a name that is not a declared asset is `asset.undeclared` at the param, a read of a value its declared kind does not have, such as the frames of an image, is `asset.wrong_kind`, and metadata that is not available, or a value the asset does not have, fails the load naming the asset and the param; no placeholder value is used. `lumen check` and `lumen-server` read the metadata the same way, so a declared file that is missing is an error at the value that reads it; only the browser's `check` and `mediaDependencies`, which run before the page has fetched any media, evaluate no `media_*` call. `ceil` and `floor` now take a number within 1e-9 of a whole number as that whole number in every expression, so `ceil(60.0000000001)` is 60 in the timeline, in timing params and in any other param alike. A media location may now be a `field`, such as `/timeline/duration_frames`, and a `text_width` or `text_height` with a literal family nested anywhere in an expression reads that font.
- dbf0d23: Select a `render_3d` matte by name on `merge` and `lens_blur`. Expose readable node properties and raster output metadata, and reject conflicting instance inputs in typed node constructors.
- d6d0ead: Mix preview and exported audio with the same Rust code and support configurable fade curves and crossfades. The preview runtime no longer includes an audio worker, and the serialized audio plan types are removed. Update self-hosted runtime files together.
- 34a0373: Give `media_in` and `clip` one static playback range: `range_start_frame`, `range_end_frame`, `reverse` and `on_end` (`hide`, `hold`, `loop` or `ping_pong`), with `clip` placed by `start_frame` and `duration_frames`. `reverse` and `on_end` take literals; the other timing params take literals and values known before the first frame, including a template param that reads the media a prop names. Speed moves to `time_remap`, which keeps only `frame` and now also remaps a scene.
- d5fba67: Declare assets in the composition document. A composition's root `assets` maps each media name to its kind (`video`, `audio`, `image`, `font`, `model`, `environment` or `lut`), and every media source it reads must be declared as a kind it can be read as, or check fails with `asset.undeclared` or `asset.wrong_kind`; a declared asset nothing reads is an `asset.unused` warning. `composition({ assets })` and `new Composition({ assets })` write it. `media_in.kind` is removed, as is the media inventory's `dynamic`, and a playback param (`range_start_frame`, `range_end_frame`, `reverse`, `on_end`) on an image `media_in` is an error. Media bound to a declared name must be of its declared kind however it is read, timing expressions included; a still image is never a video; a name both shown and heard needs a video with sound; and an empty source is an error where media must play. A `font_family`, or a literal family `text_width` or `text_height` measures in, that names a declared `font` must resolve on every host, and on the CLI a font family bound with `--assets` must load, `Roboto` included. A clip binds a video asset to an audio asset prop. The CLI resolves a declared name `--assets` doesn't bind as a path under `--media-root`; `lumen-server` and the browser never read media from the filesystem and refuse an unbound name, and `lumen-server` takes `--system-fonts false` to stop looking fonts up among the host's. In TypeScript, `render` and `check` don't require bindings for declared fonts, the preview players do, and `uploadAssets` uploads any subset of the declared assets.
- bad350b: Use container IDs such as `formats: ["mp4", "webm"]` in preview media entries. The preview now exposes its own worker-compatible source options and no longer accepts Mediabunny format objects.

### Patch Changes

- f8808de: Print unused asset, unused composition and silent placement warnings once before `lumen render` starts.
- b072f81: Reduce repeated keyframe seeks during reverse video playback by decoding up to four upcoming frames together when the preview cache has room.
- ad23aa7: Reuse asset discovery during composition checks and dependency listing, and parse browser check documents only once.
- 62672f3: Skip redundant GPU uploads when a frozen or repeated video frame still occupies the same plane textures.
- Updated dependencies [6c0a273]
- Updated dependencies [ccd1c2f]
- Updated dependencies [eabb3e9]
- Updated dependencies [91b067c]
- Updated dependencies [39d358b]
- Updated dependencies [e21f634]
- Updated dependencies [8fc9936]
- Updated dependencies [c82a247]
- Updated dependencies [b256fef]
- Updated dependencies [53dcce0]
- Updated dependencies [dbf0d23]
- Updated dependencies [71b6813]
- Updated dependencies [d6d0ead]
- Updated dependencies [34a0373]
- Updated dependencies [0368ac2]
- Updated dependencies [d5fba67]
  - @lumiscia/lumen-types@0.8.0

## 0.7.1

### Patch Changes

- f142502: Encoding a video's audio track takes less CPU: about half a second less per minute of audio, which is a third of the whole render when the picture is cheap to draw. The encoded audio is unchanged.
- 52fa4da: `channels` now gives the same pixels on a layer smaller than the frame as on one that fills it. With `alpha` set to `one`, the whole frame becomes opaque instead of a box a little larger than the layer, and an `alpha` taken from `other` now covers all of `other` rather than only the part that overlaps `source`'s box.
- 53a8a6d: A render that names no codec is now refused up front when its container can't hold the codec its quality preset, the host's default or the encoder the host pins will write, instead of failing after the render has started.
- 451c7aa: Evaluating a per-copy param of an `instance_2d` or `instance_3d` whose `copies` are listed literally now returns that copy's value, and asking for a copy the node doesn't place fails with a diagnostic that names the copy and the count.
- d16c844: When a browser refuses to start audio, the preview now reports it through `onError` and keeps playing on the video clock instead of stalling. Audio sources that fail to load are now reported through `onError` once each, matching what `whenReady` resolves with.
- 6174186: The browser preview now reads video whose frames sit on a regular grid with some slots skipped, such as a 30 fps recording that drops frames, at the grid's rate when the renderer does, so preview and render show the same source frame for such clips.
- 744fa2c: Renders that show many different images bind much faster: images behind kept layers are checked for changes without looking their files up again each frame, and images no kept layer shows any more are no longer checked at all. A render reads each image file as it was when the render first opened it.
- 346a98c: Nodes reached only through a `merge_3d` whose `visible` is `false` are no longer compiled or prepared, so a broken shader behind a hidden branch no longer fails the render.
- 2a86367: Unloading a composition from the preview now frees the media and fonts it loaded, instead of keeping them until the preview is destroyed. Loading a composition again after an unload sends its media and fonts again.
- 6c54d41: A video's `formats` in the preview's `media` now reach the preview's worker as Mediabunny formats, so the preview reads the video with only those formats. A format the preview can't send fails the load with an error naming the source.
- Updated dependencies [32186e1]
  - @lumiscia/lumen-types@0.7.1

## 0.7.0

### Minor Changes

- 3f60516: Loading a composition, and so `lumen check`, now reports these mistakes that used to fail only when rendering, each at the node and param that holds it. `expression.evaluate` covers a `node(id, 'prop')` read of a node or prop that isn't there, reads that loop back to themselves or nest deeper than 96 levels of evaluation (counting only reads outside `if()` arms and the right of `&&` and `||`, which rendering still checks as it evaluates), `instance`, `instance_count`, `instance_data()` or the glyph globals read where they have no value, and an expression that reads nothing that changes and fails, such as `=1 / 0` or `=vec2(1, 2)` on a number. A clip's prop expressions are checked the same way, against the kind the template declares, and reported at `props.<name>`. `render.too_deeply_nested` covers a graph more than 48 nodes deep. `node.invalid_param` covers a transform pivot set by an expression without `custom_pivot`, a literal clip `speed` of 0 or below, a literal `media_in` `range_end` at or before `range_start`, a literal `time_remap` `frame` above 2^53, a literal `crop` or `resize` value beyond what the GPU takes, and literal `corner_pin` corners that don't form a convex quad. These are reported even in a param the render would skip, such as one of a hidden node. A `media_in` range that starts past its video's last frame now fails rendering with `media.empty_range`, naming the range, instead of saying that a media frame is out of range. Checking a composition with thousands of templates that play each other in a chain is also faster.
- 158448d: Loading a composition takes far less memory: each node now costs what its own kind needs instead of the largest kind's size, so a 2 MiB composition that took 1.2 to 1.5 GB to check now takes about 100 to 220 MB. `lumen-server` runs at most `--max-concurrent-renders` checks of `POST /renders/check` at once, apart from renders, and at most `--max-queued-renders` more wait for one to end; a check past that is refused with `503` and `render_queue_full` before its body is read. For Rust users of the `lumen-engine` crate, a `NodeKind` variant now holds its payload boxed, so build one with `NodeKind::from(background)` rather than `NodeKind::Background(background)`, and `Deferred::Expr` holds a boxed expression.
- 6e35dd2: `lumen check` now finds two mistakes that used to pass it and then fail every render. A `wgsl_shader` whose entry point isn't named `cs_main` now fails to load, with a message saying the entry point must be `@compute @workgroup_size(8, 8, 1) fn cs_main(...)`, at the node's `shader` or the `shaders` entry; the node reference and the SDK's `wgslShader` docs now say so. Other WGSL that doesn't compile is still found only by the render. A media source that is a path to a file missing from the media root, or outside it, is now a `media.not_found` error from `lumen check` at the param that names it; the file is looked up as a render looks it up, but not opened. In the Rust `lumen-engine` crate, the `check` functions take a `SourceChecker` instead of an asset store: pass `&AssetSources(assets)` to check `asset:` references as before, or a `LocalMediaStore` to check paths too.
- ad2e133: On native builds, loading a composition and `check` compile each `wgsl_shader` a frame can reach as the renderer does, and report code that doesn't compile, or a `cs_main` that isn't a compute entry point, at the node's `shader` param (or its `shaders` entry) with the compiler's message and its line and column in the shader. A shader no frame reaches, behind a literal `switch` or in a template no clip plays, isn't compiled at load, as rendering doesn't compile it either. Shaders picked by an expression, and every shader in the browser, still compile only when rendering.
- af5086b: `check` and `render_2d` now agree on more 2D drawings. A `merge_2d` whose `clip` moves under `render_2d`'s `motion_blur` renders, with the clip cutting where it is at the frame, where it used to fail partway through the render. `instance_2d` `count` and `copies` now go up to 16384, the most a drawing can hold, so `check` rejects larger ones that could never render. A literal `count` larger than a `data` list that a per-copy param always reads now fails `check` instead of frame 0. A position, scale, rotation or anchor that is NaN or infinite now fails the render, naming the node, where it used to draw nothing. An open path that ends on its first point now gets caps there instead of a join, a butt-capped dash of length 0 draws nothing, and a `shape_2d` wider or taller than 10000000 draws as 10000000 instead of breaking the picture.
- 2df20b3: Raster effects behave at their edges. A `transform` param that is NaN or infinite now fails the render, naming the node and the param, where it used to wipe the whole frame to transparent, and so does a NaN or infinite `shadow_2d` offset, which used to make the shadow vanish. `corner_pin`'s linear sampling no longer darkens its antialiased edges, which it counted twice. `erode_dilate` with a `radius` of 0 and some `softness`, or a tiny `radius`, no longer turns half-transparent pixels opaque; the softness still fades outward from the edge. `color_correct`, `exposure`, `channels` and `lens_distortion` at neutral settings now pass the raster through, leaving translucent pixels exactly as they were instead of one code off. `chroma_key` now keys and suppresses spill on the premultiplied colour, so the pixels it leaves alone keep their exact colour. A 3-blade `lens_blur` bokeh no longer grows a spike below it and a notch above it on Metal. The docs now say that blurs, shadows, glows and `erode_dilate` stop at the edges of a source smaller than the canvas, and that a `transform` first lets them spread past.
- ae33902: A long run of one operator in an expression, like `a + b + c + …` or the bracketed `((a + b) + c) + …` that the TypeScript builder writes, no longer fails with "expands deeper than 64 levels": a run of eight or more of one operator counts as one level however long it is, so `moves()` with 62 or more steps works. A shorter run counts a level for each operator, as before. Real nesting keeps its limits. An `instance_2d` or `instance_3d` count that evaluates to infinity now clamps to the most copies, and one that evaluates to minus infinity to none, as the docs say, instead of failing. Every parse error, including an unknown variable or function and a stray `&`, `|` or `=`, now names the byte it is at, and in a long expression the error quotes the part around that byte instead of the whole source. For Rust users of `lumen-engine`, `ExprNode` has a new `Chain` variant.
- 13fbdbf: Times in seconds or milliseconds now land on the frame they name at 23.976 fps, as they already did at other rates. At a composition rate of 24000/1001, a `tween` or `progress` timed in seconds or milliseconds, like `tween(0, 1, 0, 1001ms)`, ended one frame late, because the engine kept the frame rate at single precision. It keeps it at double precision now. A video or audio clip inside a template at another frame rate, like a 23.976 fps template on a 24 fps timeline, starts on the frame and sample it names too, including at a clip speed like 0.7 that used to land some frames one early. For Rust users of `lumen-engine`, `TimelineSettings::fps` and `ExpressionContext::fps` are now `f64` instead of `f32`.
- 532734a: A few 3D edge cases now behave as documented. A camera under a mirroring `merge_3d` (a negative scale) no longer draws the scene inside out: single-sided surfaces stay visible, are lit from the right side and show what a projector casts on them. A `render_3d` whose `dof_samples` or `supersample` expression evaluates below 0 now counts it as 1 instead of failing; a literal below 1 fails `check`. In the Rust `lumen-engine` crate, `Render3dParams::supersample` and `dof_samples` are now `i64` instead of `u32`. Reading the `matte` output with an empty `mattes` list returns a transparent raster without drawing the scene. A model using Draco compression from before Draco 1.0 is reported as `media.unsupported` instead of a corrupt file. A `model_3d` with a `texture` wired but no `texture_material`, and face materials such as `top_material` on a `shape_3d` that isn't a box, now fail `check` instead of only the render, and the message names the shape as you write it (`sphere`).
- d3f82d8: Breaking: a boolean param no longer takes a number. `0` and `1` used to load as `false` and `true`, as did any other integer; write `false` and `true` instead. The published JSON schema and the loader now agree on more literals: the schema states the range of each integer param's type (such as 0 to 4294967295 for a width) and the limits of `motion_blur` `samples` and `shutter`, `aperture_blades`, `particles_3d` `count` and `clip` `duration`, and the loader takes a whole number written with a fraction, such as `1.0`, for colour components, node ids, connection ends and audio milliseconds. An audio error now points at the track or clip at fault rather than at `audio`, and a composition file that starts with a UTF-8 byte-order mark loads.
- 7c3ecfa: `POST /renders` on `lumen-server` takes an optional `scale`, as `lumen render --scale` does, and the SDK's `render` passes it on. `scale: 0.5` renders a half-size draft that looks like the full render scaled down. It must be above 0 and defaults to 1. A video encoder needs an even width and height of at least 2, which an odd scale can miss.
- f944e24: A `wgsl_shader` source, in a `shader` param, a `shaders` entry or picked by an expression, is limited to 262144 bytes (256 KiB); a longer one fails to load, or to render when an expression picks it, with its size and the limit. `wgslShader()` throws on one. On native builds, a `wgsl_shader`'s source is compiled on a thread with a stack sized for that limit, and an error from the GPU's shader compiler for a `wgsl_shader` is reported as an ordinary render error.
- d70a8d6: The three text nodes now share one rule for out-of-range values. A literal outside a param's range fails when the composition loads, so `lumen check` reports it: a `font_weight` outside 1 to 1000, a negative `font_size`, `max_width` or `line_height`, or a size past 1000000, ranges the generated schema now states too. This is breaking for `text`, which used to accept such literals, including in spans. A value an expression produces at render time is clamped into the range on all three, where `text_2d` and `text_3d` used to fail the render. `font_size` may be as small as 0 everywhere, and `text_2d` and `text` sizes under 1 pixel now draw and measure at their size instead of at 1. A frame whose glyphs do not all fit the glyph atlas now fails with an error naming the node instead of leaving glyphs blank, and `lumen check` reports a `text_width(node(id))` or `text_height(node(id))` whose node is missing or is not a `text` or `text_2d` node.
- 309f4c8: A time literal such as `0.28s` or `375.375ms` that comes within rounding of a whole frame now lands on that frame wherever it is used, so `frame >= 0.28s` at 25 fps turns true on frame 7 rather than 8. A time that falls between frames, like `0.05s` at 30 fps, keeps its fraction. For Rust users of `lumen-engine`, `expr::UnaryOp` has a new `Frames` variant, which wraps a time literal's frame count, so an exhaustive `match` on it needs an arm for it.
- 200c27c: `camera_3d` has a lens for depth of field. With an `f_stop` above 0, what is nearer or farther than `focus_distance` blurs as through a full-frame camera with the same `fov`, and `aperture_blades` and `aperture_rotation` shape the bokeh. `render_3d` draws the scene from `dof_samples` places across the lens (16 by default, up to 64) and averages them, so a blurred near edge turns see-through and shows what is behind it, and mattes blur with the colour. An `f_stop` of 0, the default, draws as before.

  ```json
  {
    "id": 7,
    "type": "camera_3d",
    "params": { "fov": 16, "f_stop": 1.4, "focus_distance": 6, "aperture_blades": 6 }
  }
  ```

- 693de4b: `material_3d` projects its `texture` from a camera: wire a scene, usually a still `camera_3d`, into its new `projector` input and each point of any object it shades takes the texel that camera sees it at, so a still or a plate lands on rough geometry (shapes, extrusions, text, lathes and `instance_3d` copies) without UVs authored for one view, and the render camera can move around it. Faces turned away from the projector and points outside its view show the material's colour alone, and with `projector_occlusion`, on by default, so do points it can't see behind shadow casters, from a depth map drawn per projector as a light's shadow map is. `model_3d` takes a `projector` too, projecting its `texture` onto the material `texture_material` names.

  ```ts
  const projected = n.material_3d({
    unlit: true,
    texture: n.media_in({ kind: "image", source: "street.jpg" }),
    projector: n.camera_3d({ position: [0, 1.2, 5], look_at: true, target: [0, 1, -1], fov: 50 }),
  });
  n.shape_3d({ size: [1.2, 1.2, 1.2], material: projected });
  ```

- 6c0fa5d: The new `channels` node moves channels between rasters. Each of `red`, `green`, `blue` and `alpha` picks a channel of `source`, a channel of the optional `other` input, the luma of either, `zero` or `one`, and defaults to the same channel of `source`. Colour is taken unpremultiplied and the result is premultiplied by the output alpha. Nothing is encoded or decoded, so depth, normal and matte rasters keep their values. Choosing an `other_*` value with nothing connected to `other` is a check error on that param.

  Connect `source` and `other` as usual:

  ```json
  {
    "id": 3,
    "type": "channels",
    "params": { "alpha": "other_green" }
  }
  ```

- bd3fc4a: New `chroma_key` node removes a green or blue screen from a raster. It measures each pixel's distance from `key_color` in chromaticity, the colour divided by its brightness, so a screen keys evenly from its shadows to its highlights. Pixels within `tolerance` are removed, `softness` feathers the edge back to fully kept, and `spill` pulls the screen's cast out of the pixels that remain. `matte_only` outputs the matte as white over transparent, to feed `merge`'s mask or `channels`.

  ```json
  {
    "nodes": [
      {
        "id": 2,
        "type": "chroma_key",
        "params": {
          "key_color": [0, 177, 64, 255],
          "tolerance": 0.1,
          "softness": 0.1,
          "spill": 0.7
        }
      }
    ],
    "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
  }
  ```

- 58f9222: The new `color_correct` node grades a raster: white balance (`temperature`, `tint`), per-channel `lift`, `gamma`, `gain` and `offset` and `contrast` around a `pivot` in linear light, and tone `curves` (a master curve and one per channel, each up to 16 points joined by a smooth monotone curve) on sRGB-encoded colour. Every param is neutral by default. Params take expressions, and so do the coordinates of a curve's points, but a curve's structure, its channels and how many points each has, is written out literally. The alpha is untouched.

  ```json
  {
    "type": "color_correct",
    "params": {
      "temperature": 0.25,
      "gain": [1.1, 1, 0.95],
      "curves": {
        "master": [
          [0, 0],
          [0.5, 0.62],
          [1, 1]
        ]
      }
    }
  }
  ```

- 791d61e: A composition can define a WGSL shader once in a top-level `shaders` map and use it from any `wgsl_shader` node, in the root or any template, as `shader:<name>`; an expression may pick between names, such as `=if(frame < 120, 'shader:grain', 'shader:halftone')`. Each entry, and each distinct inline source, is checked once when the composition loads, so a broken shader is one error, at `/shaders/<name>` or at the first node holding it, listing every node that uses it. Rendering finds each node's shader by a handle instead of copying and hashing its source every frame, so existing compositions that repeat an inline source get the faster bind too. In the SDK, `wgslShader({ name, shader, uniforms })` makes nodes that emit `shader:<name>` and registers the source in `shaders` once, including through templates.

  ```ts
  const grain = wgslShader({ name: "grain", uniforms: { amount: "f32" }, shader: grainSource });
  composition.addNode(grain.node({ amount: 0.3 })); // params.shader is "shader:grain"
  ```

- 15936cc: New `corner_pin` node pins a raster's four corners to four points of the canvas with perspective, the way to put footage or graphics on a screen, sign or page in a plate. `top_left`, `top_right`, `bottom_right` and `bottom_left` are canvas pixels, running clockwise from the top left. The source is filtered for how far the pin shrinks it at each pixel, so the far end of a steep pin doesn't alias, and the quad's edges are antialiased over transparency. Corners that don't make a convex quad fail the render, naming the corner at fault. `motion_blur` and `sampling` work as on `transform`, with animated corners smearing along their motion.

  ```json
  {
    "nodes": [
      {
        "id": 2,
        "type": "corner_pin",
        "params": {
          "top_left": [412, 210],
          "top_right": [905, 262],
          "bottom_right": [893, 540],
          "bottom_left": [405, 498]
        }
      }
    ],
    "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
  }
  ```

- db4b232: `@lumiscia/lumen-preview/advanced` is no longer exported; nothing outside the package needed it once the bindings moved in.
- 2cd2491: New `erode_dilate` node grows or shrinks the opaque part of a raster by `radius` pixels, so pulling a key's edge in, widening a matte before a blur, or outlining an already-rasterized letter no longer needs a custom shader. A positive radius grows alpha and a negative one shrinks it, with round or square corners (`shape`) and an optional feathered edge (`softness`). Grown pixels take the colour of the nearest opaque pixel, so the result composites without a dark fringe. The cost grows with the logarithm of the radius, not the radius.

  ```ts
  nodes.erode_dilate({ radius: 3, source: matte });
  ```

- 784a824: A new `film_grain` node adds grain to a raster, so an edit no longer needs a custom shader or baked "flecks" for it. The grain is a pattern fixed to the canvas that stays put as the source moves and looks the same at any render scale. `amount` is its strength as a standard deviation in sRGB-encoded units, `size` its grain size in composition pixels, `roughness` mixes in a coarser grain for a paper-like tooth, `response` makes the strength follow the brightness so that 1 leaves black and white clean, and `monochrome` chooses one grain for all channels or one each. A `seed` of `"=frame"` changes the grain every frame.

  ```json
  {
    "type": "film_grain",
    "params": { "amount": 0.12, "size": 1.5, "response": 0.7, "seed": "=frame" }
  }
  ```

- 232a3b5: Gradient paints can move. A gradient's `start`, `end`, `center`, `focal`, `radius` and `angle`, and each stop's `offset` and `color`, now take expressions, in every param that takes a paint (`fill_2d`, `stroke_2d`, `background`, text colours and their decorations). A `radius` expression may give a number, which sets both axes, or a `vec2`. The gradient's `type`, `units`, `spread` and `interpolation` and how many stops it has stay literal, so the paint keeps its shape; offsets are still clamped to 0–1, the focal point is still kept inside the circle, and stops are drawn in order of offset after their expressions are evaluated. A gradient without expressions renders and is kept between frames as before.
- 779c891: Two print looks are now nodes. `halftone` redraws a raster as a grid of round dots or lines in `ink` on `paper`: each cell takes the darkness at its centre and covers that fraction of its area, so a flat colour gives uniform dots, and `angle` rotates the grid. `ordered_dither` quantizes to `levels` with a `bayer2`, `bayer4` or `bayer8` threshold matrix, either as `ink` and `paper` or per colour channel. Both keep the source's alpha and anchor their pattern to the canvas origin, so it holds still when the source moves and when the render scale changes.

  ```json
  {
    "type": "halftone",
    "params": {
      "pitch": 55,
      "angle": -19,
      "ink": [110, 28, 38, 255],
      "paper": [120, 134, 150, 255]
    }
  }
  ```

- 50aad09: `instance_2d` takes `data`, named lists of literal numbers, one for each copy, that its per-copy params read with the new `instance_data('name')` expression builtin. A bar chart's heights, or any per-copy value with no formula, no longer need a `keyframes(instance, …)` table: the list is read straight by index, so 146 bars with their own heights bind in about 1.4 times the time of bars all the same height, down from 3.8 times with a keyframes table. `check` fails on a `instance_data('name')` that `data` doesn't list, and on `data` set beside a `copies` list. An expression `count`, evaluated once per frame, now rounds down and clamps to 0..100000 instead of failing the render when it leaves that range, for `instance_2d` and `instance_3d` alike, so copies can enter and leave without scaling hidden ones to zero:

  ```json
  {
    "type": "instance_2d",
    "params": {
      "count": "=min(floor(frame / 2), 146)",
      "data": { "height": [200, 254.2, 163.9] },
      "position": "=vec2(40 + instance * 12, 900)",
      "scale": "=vec2(1, -instance_data('height'))"
    }
  }
  ```

- 6f4e5c0: New `instance_2d` node draws many copies of a drawing, as `instance_3d` does for scenes. Each copy's `position`, `scale`, `rotation`, `anchor`, `opacity` and `tint` are evaluated per copy and can read `instance` and `instance_count`, or a literal `copies` list places them by hand. Copies that differ only in where they sit share one flattened outline and one drawable, and each adds a small record, so a thousand moving copies of a path cost one drawable and a thousand records. Nested `instance_2d` nodes multiply their counts, up to 8 deep and 16384 drawables in all:

  ```json
  {
    "nodes": [
      {
        "id": 3,
        "type": "instance_2d",
        "params": {
          "count": 50,
          "position": "=vec2((instance % 10) * 40, floor(instance / 10) * 40)"
        }
      }
    ],
    "connections": [{ "from_node": 2, "to_node": 3, "to_port": "drawing" }]
  }
  ```

- 571d0d7: `lens_blur` takes an optional `mask` raster that keeps pieces sharp. Where the mask is 1 a pixel keeps its own colour and doesn't spread over its neighbours, where it is 0 the blur is unchanged, and in between the blur shrinks by that share. `mask_mode` picks the channel read, as `merge`'s does (`alpha`, `luma`, `red`, `green` or `blue`), so a `render_3d` `matte` channel can feed it directly. It costs nothing extra: the mask is read where depth is. This keeps lyric pieces crisp while the rest of the scene defocuses:

  ```ts
  const render = n.render_3d({ scene, mattes: ["lyrics"], depth_near: 3, depth_far: 20 });
  n.lens_blur({
    source: render.out.color,
    depth: render.out.depth,
    mask: render.out.matte,
    mask_mode: "red",
    radius: 16,
    focus: 0.18,
  });
  ```

- 87d094e: New `lens_blur` node blurs like an out-of-focus lens: every point spreads into an evenly lit disc, or a polygon with `blades`, so highlights become bokeh instead of the soft glow of `blur`. With an optional `depth` raster, such as `render_3d`'s `depth` output, it gives depth of field: pixels within `focus_range` of `focus` stay sharp and the rest blur more the further they are, up to `radius`. A blurred foreground spreads over a sharp background, but a blurred background stays behind a sharp foreground's edges, so there are no halos where near and far meet. Any greyscale raster works as depth, so a gradient gives tilt-shift. The cost stays flat as the radius grows.

  ```ts
  n.lens_blur({
    source: render.out.color,
    depth: render.out.depth,
    radius: 16,
    focus: 0.2,
  });
  ```

- ee4c6bf: The new `lens_distortion` node bends a raster the way a lens does, with radial coefficients `k1` and `k2` (positive `k1` is barrel distortion, negative pincushion), an optical `center` as a fraction of the frame, and `chromatic_aberration` that magnifies red and shrinks blue so fringes grow toward the corners. `direction: "undistort"` is the exact inverse of `"distort"`, for matching graphics to footage, and `fit: "fill"` zooms in until no edge is exposed. Distances are measured in half-diagonals of the frame, so it looks the same at any render scale.

  ```json
  {
    "nodes": [
      {
        "id": 2,
        "type": "lens_distortion",
        "params": { "k1": 0.15, "chromatic_aberration": 0.004 }
      }
    ],
    "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
  }
  ```

- ebf1532: `lens_blur`'s `blades` and `rotation` are now `aperture_blades` and `aperture_rotation`, the names `camera_3d` gives them. `lens_distortion`'s `center` is now in canvas pixels, as `radial_blur`'s and `zoom_blur`'s is, and the canvas centre when absent, so `[0.5, 0.5]` becomes `[width / 2, height / 2]`.
- 85de8f3: `material_3d` gets an `alpha_mode` of `mask`, with an `alpha_cutoff`, so a cut-out card can be an `image_plane_3d` instead of a glTF model. A masked surface draws with the opaque objects and writes depth, so planes that cross draw in the right order, discards the texels whose alpha is below the cutoff and shows the rest at full opacity. It casts shadows shaped by the cut-out, as a glTF `MASK` material does, and works on every object that takes a material. `shadow_catcher` can't be masked, and a document that sets both fails `check`.

  ```json
  {
    "id": 3,
    "type": "material_3d",
    "params": { "unlit": true, "double_sided": true, "alpha_mode": "mask" }
  }
  ```

- ba22c38: `text_width(node(id))` and `text_height(node(id))` measure a `text_2d` node as well as a `text` node, so a box or rule can be sized to a `text_2d` by reference. The string forms take the text's `line_height` in pixels as an eighth argument, after `letter_spacing`, where 0 is 1.2 × the font size, so `=text_height('Two lines\nof text', 40, 0, 'Inter', 400, 'normal', 0, 60)` measures lines 60 pixels apart. `textWidth` and `textHeight` in `@lumiscia/lumen-shared` take the same argument.
- 7c97d81: `text_width` and `text_height` take a string's `font_weight`, `font_style` and `letter_spacing` as optional arguments after `font_family`, and measure the face, variation axes and spacing a `text` node with the same params draws, so `=text_width('Sale', 64, 0, 'Inter', 900, 'italic')` measures bold italic Inter instead of the regular face. A `font_style` other than `'normal'`, `'italic'` or `'oblique'` is an error. `textWidth` and `textHeight` in `@lumiscia/lumen-shared` take the same arguments. `text_width(node(id))` still measures a text node with all its params, `font_features` included.
- be3e0b9: `merge_2d` takes an optional `clip` geometry: everything it holds, strokes and shadows included, shows only where a fill of that geometry would cover, measured in the same `render_2d` pass, so a reveal wipe or a window no longer needs a second `render_2d` and a `merge` mask. `clip_invert` cuts the geometry's shape out instead. The clip is laid out in the merge's own pixels, so the merge's transform moves it with the drawings, and clips of nested merges multiply. A moving clip makes the drawing redraw each frame; a still one keeps it static.
- 3243c24: `merge_3d` gets a `visible` param. While it is false the merge and everything wired into it is out of the scene, objects, lights and cameras alike, and nothing reached only through it is evaluated, drawn or decoded. It takes an expression, so one `render_3d` can hold several shots and show each over its own frames.

  ```json
  { "id": 4, "type": "merge_3d", "params": { "visible": "=frame >= 108 && frame < 203" } }
  ```

- fa4b15f: `model_3d` takes a `material_3d` in a new `material` input, as the other 3D objects do. Wired, it shades every primitive in place of the file's materials, so one model can draw unlit, tinted or as a shadow catcher without a second `.glb`. With `material_keep_color` on, the model keeps its own base colours, base colour textures and vertex colours, and takes everything else, such as `unlit`, `opacity` and the shadow flags, from the wired material: the way to draw a model flat without losing its colours. Unwired, the file's materials render as before.

  ```json
  {
    "nodes": [
      {
        "id": 3,
        "type": "model_3d",
        "params": { "source": "chair.glb", "material_keep_color": true }
      }
    ],
    "connections": [{ "from_node": 6, "to_node": 3, "to_port": "material" }]
  }
  ```

- 3874e04: `model_3d` renders glTF `KHR_materials_sheen` (sheen colour, roughness and their maps, with the Charlie distribution and the spec's albedo scaling), so cloth and velvet brighten toward their edges. Materials without sheen cost nothing extra. A new `variant` param picks one of the file's `KHR_materials_variants`; empty shows the default materials, and a name the file lacks shows the defaults with a `scene.model_variant_unknown` warning listing the names it has.

  ```ts
  n.model_3d({ source: "chair.glb", variant: "Peacock Velvet" });
  ```

- 8220888: `raster_multimerge` is now `multimerge`, matching `merge` and the other raster nodes, and the builder's `nodes.raster_multimerge` is `nodes.multimerge`. The old name no longer loads, so `{ "type": "raster_multimerge" }` becomes `{ "type": "multimerge" }`.
- 9ef7811: A node kind can name outputs beside its default `output`, and a connection reads one with `from_port`. `render_3d` names `color`, `depth` and `normal`: one `render_3d` draws every output something reads in one walk of the scene, so colour and depth no longer take two nodes, and a `from_port` the source doesn't have fails with `connection.invalid_from_port`, naming the outputs it has. An omitted `from_port` reads `output` as before. Definitions list each kind's outputs under `x-lumen-outputs`, and `@lumiscia/lumen-types` exports `nodeNamedOutputs`, each kind's outputs beside `output`. In the SDK, a node value or `addNode` reference of a kind that names outputs has an `out` holding each of them, typed so a port takes only an output of the kind it reads; `out` never reaches the composition's JSON:

  ```ts
  const render = n.render_3d({ scene, depth_near: 3, depth_far: 20 });
  n.merge({ base: render.out.color, mask: render.out.depth, mask_mode: "luma" });
  const { normal } = composition.addNode(render).out;
  ```

- 1a09a14: `render_3d` has a `matte` output that selects objects after rendering, so keeping lettering sharp under a blur or grading one object no longer takes a second render and a difference of the two. Scene sources and `merge_3d`, `instance_3d` and `particles_3d` take a `matte` name, the innermost winning, and `render_3d`'s `mattes` lists up to four names, one for each of the output's red, green, blue and alpha channels. A channel holds the visible coverage of its objects, composited like colour: a surface covers by its alpha, and one in front hides what is behind by its own. The matte is drawn in the colour's draw and averaged down with it by `supersample`, so its edges line up with the colour's. `merge` takes `mask_mode` `red`, `green` and `blue` to read one channel:

  ```ts
  const render = n.render_3d({ scene, mattes: ["title"] });
  const { color, matte } = render.out;
  n.merge({
    base: n.blur({ source: color, radius: 12 }),
    overlay: color,
    mask: matte,
    mask_mode: "red",
  });
  ```

- b56828a: The browser preview is one package. `@lumiscia/lumen-bindings` is gone, and `@lumiscia/lumen-preview` now ships the wasm renderer in both builds, its worker, the audio worker and worklet, and the runtime manifests. Each import keeps its subpath, so only the package name changes, and `@lumiscia/lumen-react` and `@lumiscia/lumen-svelte` no longer depend on a second package. With Vite 6 or 7, exclude only `@lumiscia/lumen-preview` from `optimizeDeps`. `@lumiscia/lumen-preview/worker-host` is no longer exported.

  | Before                                                                                                  | After                                               |
  | ------------------------------------------------------------------------------------------------------- | --------------------------------------------------- |
  | `@lumiscia/lumen-bindings`                                                                              | `@lumiscia/lumen-preview/bindings`                  |
  | `@lumiscia/lumen-bindings/node`, `/urls`, `/urls-2d`                                                    | `@lumiscia/lumen-preview/node`, `/urls`, `/urls-2d` |
  | `@lumiscia/lumen-bindings/wasm`, `/wasm-2d`, `/worker`, `/worker-2d`, `/audio-worker`, `/audio-worklet` | the same subpaths of `@lumiscia/lumen-preview`      |

- d8bd61e: The params that only ever took a solid colour now take a plain colour instead of a paint: `shadow`'s `color`, `halftone`'s and `ordered_dither`'s `ink` and `paper`, `chroma_key`'s `key_color`, `glow`'s `tint`, a `shadow_2d` shadow's `color`, `material_3d`'s and `light_3d`'s `color`, `render_3d`'s `fog_color` and `instance_3d`'s `tint`. They accept the same values as before (`[r, g, b]`, `[r, g, b, a]`, `#rrggbb`, `#rrggbbaa` and a colour expression) and render the same. A gradient there is now an invalid type that `check` reports at the param, as for any other colour, where the 2D ones used to pass `check` and fail only when the frame rendered. The schema and the TypeScript types say so: these params are `ExpressionValue<Color>`, not `ExpressionValue<Paint>`. A literal one can also be read by another node's expression with `node(id, "param")`.
- 91c6360: Two looks that needed hand-written shaders are now nodes. `posterize` quantizes each channel to `levels` steps in sRGB, or with `mode: "palette"` gives each pixel the colour of a 2 to 16 colour `colors` list whose brightness band it falls in, with an optional Bayer `dither` that holds still when the source moves. `pixel_sort` sorts runs of pixels along rows or columns by `luma`, `hue` or `saturation`, within a `low` to `high` band, in segments of at most `max_length` pixels (up to 1024) so the cost stays bounded.

  ```json
  {
    "type": "posterize",
    "params": {
      "mode": "palette",
      "colors": [
        [8, 8, 8, 255],
        [191, 20, 20, 255],
        [201, 209, 214, 255]
      ]
    }
  }
  ```

- 67fa768: `LumenPreviewSession` has `check`, `evaluate` and `mediaDependencies`, which run the bindings' functions of the same names in the preview's worker, so a page that already shows a preview doesn't load a second copy of the wasm on the main thread to call them. Each takes a composition as the session's `composition` input does, with the same other arguments as the bindings' function, and resolves with the same result. They work as soon as the worker is ready, need no composition loaded and leave what the preview shows alone; a call still pending when the session is disposed rejects with an `AbortError`. The 2D build's worker answers them too:

  ```ts
  const session = mountPreview(document.body, { preview, composition, runtime });
  const diagnostics = await session.check(draft, ["Inter"]);
  const opacity = await session.evaluate(draft, { node: 4, param: "opacity", frame: 30 });
  const { media } = await session.mediaDependencies(draft);
  ```

- e48fb98: `range: { in, out }` is now `range: { start, end }`: a preview's playback range, and the `range` prop of the React and Svelte players, name their frames `start` and `end`, so the fields no longer use a JavaScript keyword. The meaning is unchanged: frames, with `end` exclusive, so `{ start: 30, end: 90 }` plays frames 30 to 89. The errors and warnings for a range that can't be used name `range.start` and `range.end`.
- 164699b: **Breaking:** the raster `path` and `shape` nodes are removed, with their `repeat` param and its `Repeat` type. A composition that uses them fails `check` with `node.unknown_type`. Draw outlines with the drawing nodes instead: an outline node, a style node for each fill and stroke, and a `render_2d` that rasterizes them in one pass. Every param has a counterpart:

  | `path` / `shape`                                              | Drawing nodes                                                                                                                                                                                                                                                                                    |
  | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
  | `data`; `geometry_kind`, `width`, `height`, `border_radius`   | The same params on `path_2d`; on `shape_2d`                                                                                                                                                                                                                                                      |
  | `position`, `scale`, `rotation`, `anchor`                     | The same params on `path_2d` or `shape_2d`, or on a `merge_2d` to place several drawings together                                                                                                                                                                                                |
  | `fill_enabled`, `fill_paint`                                  | A `fill_2d` of the outline, with `paint`                                                                                                                                                                                                                                                         |
  | `stroke_enabled`, `stroke_paint`, `stroke_width`              | A `stroke_2d` of the outline, with `paint` and `width`                                                                                                                                                                                                                                           |
  | `trim_start`, `trim_end`, `stroke_dash`, `stroke_dash_offset` | `trim_start`, `trim_end`, `dash` and `dash_offset` on `stroke_2d`                                                                                                                                                                                                                                |
  | `offset`                                                      | An `offset_2d` between the outline and its `fill_2d`                                                                                                                                                                                                                                             |
  | `feather`, `edge_antialias`                                   | `feather` and `edge_antialias` on `fill_2d`. Strokes are always antialiased                                                                                                                                                                                                                      |
  | `opacity`                                                     | An `opacity` node after the `render_2d`. `opacity` on each `fill_2d` and `stroke_2d` looks the same only where they don't overlap: where a fill and its stroke overlap, both fade and the overlap shows through more                                                                             |
  | `motion_blur`                                                 | A `motion_blur` node around the `render_2d`                                                                                                                                                                                                                                                      |
  | `repeat`                                                      | An `instance_2d` between the styles and `render_2d`, whose `position`, `scale`, `rotation` and `opacity` read `instance`. Its copies turn and scale about `anchor`, measured from the drawing's origin, so set `anchor` to the outline's `position` plus its `anchor` to turn each copy in place |
  | The node's raster output                                      | The `render_2d`'s output, which goes wherever the node's did                                                                                                                                                                                                                                     |

  A filled and stroked rectangle:

  ```json
  {
    "id": 1,
    "type": "shape",
    "params": {
      "width": 40,
      "height": 24,
      "position": [8, 8],
      "fill_paint": "#ff6a00",
      "stroke_enabled": true,
      "stroke_width": 2,
      "stroke_paint": "#ffffff"
    }
  }
  ```

  is now

  ```json
  {
    "nodes": [
      { "id": 10, "type": "shape_2d", "params": { "width": 40, "height": 24, "position": [8, 8] } },
      { "id": 11, "type": "fill_2d", "params": { "paint": "#ff6a00" } },
      { "id": 12, "type": "stroke_2d", "params": { "paint": "#ffffff", "width": 2 } },
      { "id": 13, "type": "merge_2d" },
      { "id": 1, "type": "render_2d" }
    ],
    "connections": [
      { "from_node": 10, "to_node": 11, "to_port": "geometry" },
      { "from_node": 10, "to_node": 12, "to_port": "geometry" },
      { "from_node": 11, "to_node": 13, "to_port": "drawings" },
      { "from_node": 12, "to_node": 13, "to_port": "drawings" },
      { "from_node": 13, "to_node": 1, "to_port": "drawing" }
    ]
  }
  ```

- 67e6620: `render_2d` takes a `motion_blur` shutter angle in degrees, centred on the frame, and blurs each drawable that moves within the shutter in its one pass, without rendering the drawing again per sample. Only where a drawable is placed blurs: the `position`, `scale`, `rotation` and `anchor` of its geometry node and of the `merge_2d` and `instance_2d` nodes around it. Its outline, paint and opacity are taken at the frame, so an animated path, trim, dash or text content, or a fade, stays sharp; a `motion_blur` node around the `render_2d` blurs those too, and turns the `render_2d`'s own blur off while it samples. A shape's fill and stroke blur together, and a drawing that doesn't move renders as before.

  ```ts
  n.render_2d({ drawing, motion_blur: 180 });
  ```

- 264dd8b: `render_3d` gets `light` and `albedo` outputs beside `color`, `depth`, `normal` and `matte`, and as choices of its `output` param. `light` holds the direct light reaching each surface, in linear light and not tone mapped: each light's colour times its intensity times the cosine to the surface, times what its shadows let through, summed. `albedo` holds each surface's base colour before lighting, with its textures and vertex colours. Both are drawn from the same walk of the scene as the other outputs, cost nothing when nothing reads them, and hold the nearest surface at each pixel's centre as `depth` and `normal` do. A shader can pick a colour by the material and step it by how lit the pixel is, cast shadows included, from one render:

  ```ts
  const render = n.render_3d({ scene });
  n.wgsl_shader({ source: [render.out.albedo, render.out.light], shader: palette });
  ```

- 0b72127: `render.completed` is now `render.succeeded`: the render socket, `GET /renders/{id}/socket`, names its success event as the webhook and the render's `succeeded` status do. `lumen-server` sends `render.succeeded`, `lumen-server-api`'s `RenderEvent::Completed` is `RenderEvent::Succeeded`, `@lumiscia/lumen-types`' `RenderEvent` and `RenderEventType` say `render.succeeded`, and `waitForRender` in `@lumiscia/lumen-sdk` reads it. An SDK on this release that hears `render.completed` from an older server ignores the event and learns of the success from its next read of the render.
- 0b909ab: The Rust render library (`lumen_engine::render`) has a new function, `render_project_to_path`, that renders a composition straight to a file and returns the output's `OutputFormat`, so a long video, a ProRes file or a large image sequence is never held in memory. The file is written beside the destination and renamed onto it once complete, so a failed or cancelled render leaves no file and keeps any earlier one. `render_project` and `RenderedOutput` are unchanged: `render_project` still returns the output's bytes.
- eb1392a: Hosts that build an editor on the Rust engine can ask where each `render_3d` places its scene on a frame, and draw it from a camera of their own without editing the composition. `GpuCompositionRenderer::set_scene_capture` makes every recorded frame report a `SceneCapture` per `render_3d`, with each drawn object's node, world matrix and world bounds, and every camera the scene holds, the first being the one it renders through. `set_camera_override` draws every `render_3d` through a given camera instead, with no recompile. While either is on, no output is kept from earlier frames, so each frame is placed again.

  ```rust
  renderer.set_scene_capture(true);
  renderer.set_camera_override(Some(SceneCamera {
      world: look_at_matrix, // camera to world, 16 floats, column-major
      projection: CameraProjection::Perspective { fov_y_degrees: 50.0, near: 0.1, far: 100.0 },
  }));
  let frame = renderer.render(&composition, 0.0, &media, RenderTarget::Owned)?;
  for capture in renderer.take_scene_captures() {
      for object in capture.objects {
          println!("{:?} spans {:?}..{:?}", object.node, object.bounds.min, object.bounds.max);
      }
  }
  ```

- 168c761: A template in `compositions` can output a 3D scene, so one rig, such as a glyph card or a camera rig, is written once and placed many times with its own props. A template whose `media_output` reads a scene, such as a `merge_3d`, makes every `clip` playing it a scene node for a `merge_3d`'s `objects` or a `render_3d`'s `scene`. Each clip's props and timing apply as they do for an image template, instances share the meshes and textures that come out the same, `matte` names inside the template apply, and a scene capture reports each instance's objects with the template and clips they are in. Wiring a scene template's clip into a raster input, or an image template's into a scene input, fails `check` with an error naming the template and both kinds. In TypeScript, `defineComposition` makes a scene template when `build` returns a scene, and its `clip()` fits scene inputs only.

  ```ts
  const glyphCard = defineComposition({
    name: "glyph_card",
    props: { glyph: prop.string("A"), position: prop.vec3() },
    build: (_, p) =>
      n.merge_3d({
        position: p.position,
        objects: [n.shape_3d(), n.text_3d({ content: p.glyph })],
      }),
  });

  n.render_3d({
    scene: n.merge_3d({
      objects: [
        glyphCard.clip({ props: { glyph: "L", position: [-1.5, 0, 0] } }),
        glyphCard.clip({ props: { glyph: "U", position: [1.5, 0, 0] } }),
      ],
    }),
  });
  ```

- ba62889: New `sharpen` node: an unsharp mask. It adds back `amount` times the difference between each pixel's luminance and that of a copy blurred by `radius`, ignoring contrast under `threshold`. The result is held to the range of the pixel's 3×3 neighbours, so hard edges get no halos, and the change is added equally to red, green and blue, so there are no colour fringes.

  ```ts
  nodes.sharpen({ amount: 1.5, radius: 2, threshold: 0.02, source: photo });
  ```

- 65259e0: `keyframes` has a `smooth` easing: the curve passes through every key with continuous speed, taking each key's slope from its neighbours, so a path through a few keys no longer kinks at each one. It works for numbers, vec2, vec3 and colours, doesn't overshoot between keys, and mixes with other easings. The SDK's `sampledKeys` samples a function every few frames into a `smooth` track instead of one key per frame.

  ```ts
  sampledKeys((f) => [Math.sin(f / 20) * 100, Math.cos(f / 20) * 100], {
    start: 0,
    end: 120,
    step: 5,
  });
  // =keyframes(frame, 'smooth', key(0, vec2(0, 100)), key(5, vec2(24.7404, 96.89124)), ...)
  ```

- 49e4e82: Compositions can blend in sRGB space, as browsers (CSS and canvas), After Effects' default 8- and 16-bit projects and most motion templates do. Set `"blend_space": "srgb"` on the composition and every merge, opacity, blur, shadow, motion blur and antialiased edge mixes sRGB-encoded colour instead of linear light, so a design built elsewhere comes out the same: 50% `#0b0b0b` over `#f2efe8` is code 126 as in CSS, where the default gives 178, and a blur keeps the mean brightness of what it blurs instead of lifting it. `linear` stays the default and renders exactly as before; in it, translucent layers, crossfades and blurs look lighter than in a browser. One space holds for the whole render, templates included. `exposure` and `color_correct` (before its curves) still work on linear light, and `render_3d` still lights in linear light, decoding the rasters it samples and encoding what it draws back. Float outputs are premultiplied linear light in either space. `wgsl_shader` inputs, outputs and colour uniforms are in the composition's space; the prelude's `LUMEN_SRGB_WORKING` says which, and `lumen_working_to_srgb`, `lumen_srgb_to_working`, `lumen_working_to_linear`, `lumen_linear_to_working` and the premultiplied `lumen_premultiplied_working_to_linear` and `lumen_premultiplied_linear_to_working` convert.

  ```json
  {
    "blend_space": "srgb",
    "timeline": { "fps": 30, "duration_frames": 90 },
    "render_settings": { "width": 1920, "height": 1080 },
    "nodes": [
      { "id": 1, "type": "background", "params": { "paint": "#f2efe8" } },
      { "id": 2, "type": "background", "params": { "paint": "#0b0b0b" } },
      { "id": 3, "type": "merge", "params": { "opacity": 0.5 } },
      { "id": 4, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 3, "to_port": "base" },
      { "from_node": 2, "to_node": 3, "to_port": "overlay" },
      { "from_node": 3, "to_node": 4, "to_port": "source" }
    ]
  }
  ```

  ```ts
  import { Composition, nodes as n } from "@lumiscia/lumen-sdk";

  const composition = new Composition({
    blendSpace: "srgb",
    timeline: { durationSeconds: 3 },
  }).addOutput(
    n.merge({
      base: n.background({ paint: "#f2efe8" }),
      overlay: n.background({ paint: "#0b0b0b" }),
      opacity: 0.5,
    }),
  );
  ```

- da68259: `stroke_2d` takes a `cap` (`"round"`, `"butt"` or `"square"`), a `join` (`"round"`, `"miter"` or `"bevel"`) and a `miter_limit`, 4 by default as in SVG. They apply to a path's stroke, text's included: the cap ends open contours, the trim and both ends of every dash, so a 4 px dash with butt caps inks 4 px, and a miter join keeps a corner sharp until the miter would reach past the limit, where it bevels. Round caps and joins stay the default and draw as before. A shape's stroke keeps its round corners, and a stroke of an `offset_2d` outline keeps its round joins.

  ```ts
  n.stroke_2d({ geometry, paint: "#ffffff", width: 12, dash: [4, 36], cap: "butt", join: "miter" });
  ```

- 19a823a: `switch_2d` picks one of several drawings by its `selected_layer` index, as `switch` does for rasters, and draws nothing for an index out of range. Variants of an outline that change every few frames, such as "boiling" line work, can now be switched inside one `render_2d`, beside the fills, shadows and text around them, instead of in a `render_2d` and a raster `switch` per variant. Only the selected drawing is evaluated.
- 161c574: Text can enter the 2D drawing nodes. A new `text_2d` node outputs its glyphs' outlines as `geometry`, shaped as a `text` node with the same font, size and layout shapes them, so one title can feed a `fill_2d`, a `stroke_2d`, an `offset_2d` ring and a `shadow_2d` at once and draw in the same `render_2d` pass as the shapes around it, and `extrude_3d` and `lathe_3d` take it like a `path_2d`. Overlapping contours, as in variable fonts, fill as one, and the text is shaped again only when its text, font or layout change.

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "text_2d",
        "params": {
          "content": "Lumen",
          "font_size": 240,
          "position": [960, 540],
          "alignment_horizontal": "center",
          "alignment_vertical": "middle"
        }
      },
      { "id": 2, "type": "fill_2d", "params": { "paint": "#ffffff" } },
      { "id": 3, "type": "stroke_2d", "params": { "paint": "#ee5b24", "width": 6 } }
    ],
    "connections": [
      { "from_node": 1, "to_node": 2, "to_port": "geometry" },
      { "from_node": 1, "to_node": 3, "to_port": "geometry" }
    ]
  }
  ```

- cdf0fd2: `alignment_horizontal` now aligns text without a `max_width`, and the `text` node places the point its alignment names at `position` as `text_2d` and `text_3d` do. Centered or right-aligned lines with no `max_width` used to start at the same x; they now align within the widest line. A `text` node's `position` was always its box's left edge; with `"center"` or `"right"` it is now the box's centre or right edge, the box being `max_width` wide, or as wide as the widest line when `max_width` is 0. A `text` node that centres or right-aligns within a `max_width` moves its `position` to the centre or right edge of that width to keep its place.
- fbab827: `alignment_vertical` of `text`, `text_2d` and `text_3d` takes `baseline`, which puts the node's `position` on the first line's baseline. Texts in different fonts at the same position now stand on one baseline, where `top` puts it at a different depth for each font's metrics.

  ```json
  {
    "type": "text_2d",
    "params": {
      "content": "Hello",
      "font_family": "Inter",
      "position": [40, 300],
      "alignment_vertical": "baseline"
    }
  }
  ```

- c3eff25: `Mp4Render` is now `VideoRender`: in the `lumen-engine` crate, the type that opens and runs a video render by hand is named for what it renders, an MP4, MOV or WebM. Its methods are unchanged, so replace the name where you import and open it.
- 925df03: A `wgsl_shader` no longer needs a `source`. With none, the shader runs over the composition's canvas, `input0` reads as transparent, and `lumen.resolution` is the canvas size in device pixels, so a procedural background or pattern no longer needs a `background` wired in only to size it:

  ```json
  { "id": 0, "type": "wgsl_shader", "params": { "shader": "shader:gen", "uniforms": {} } }
  ```

- 5278620: A `wgsl_shader` uniform field can be a fixed-size array, `array<vec3<f32>, N>` or `array<vec4<f32>, N>`, so a shader can loop over a list of boxes, bars or markers instead of declaring one field per item. Its value is a list of at most `N` elements, each a list of components, a `#rrggbb` colour or an `=expression`, and elements left out are zero. WGSL's uniform layout gives array elements a 16-byte stride, so only `vec3` and `vec4` elements are accepted; an array of scalars or `vec2` fails with a message to pack them into a `vec4`. In the SDK, `WgslUniformType` takes the array form and `.node()` checks each element against its type:

  ```ts
  const boxes = wgslShader({ uniforms: { boxes: "array<vec4<f32>, 4>" }, shader });
  boxes.node({ boxes: [[1, 0, 0, 1], "#00ff00", [frame.div(30), 0, 1, 1]] });
  ```

### Patch Changes

- 4e28274: Emoji drawn from Apple Color Emoji sat 0.125 em too high, resting on the baseline instead of hanging below it as they did in 0.6.0 and as macOS draws them. They are back in their 0.6.0 place.
- 9d879e4: The `lumen` command now names a sequence's frames the same way whatever range is rendered: `%d` pads to the digits of the composition's last frame, at least four, so `--frames 28..30` of a 12,000-frame composition writes `a_00028.png` where it used to write `a_0028.png`. The server's zipped `png_sequence` and `jpeg_sequence` name their `frame_` files by the same rule. `%0Nd` pads to `N` digits as written, where it used to widen for long ranges. `render()` and `preview()` in `@lumiscia/lumen-cli` now also return `files`, the paths of every file written, one per frame for a sequence. Stills and sequence frames are written under a temporary name and moved into place once whole, as videos were, and Ctrl-C or SIGTERM stops a render and removes its temporary file instead of leaving a hidden `.lumen-*.partial` file behind. A composition larger than the GPU can draw now says so with its size, and the size after `--scale`, instead of blaming its first node. A zipped sequence of tens of thousands of frames no longer slows down as it grows.
- d0e1c57: Packages and crates now ship a NOTICE file with Lumiscia LLC's copyright and the bundled Roboto and Inter font attributions. The `lumen` binary packages also include Inter's font license.
- 715d32c: In `render_2d`, a long ellipse that is feathered or shrunk by `offset_2d` no longer hides what lies beneath it in 16 pixel squares near its ends. Only the part of the ellipse that is fully opaque now hides what it covers.
- f857d02: A JPEG whose header claims far more pixels than its data can hold is now refused as `media.too_large` before it is decoded, both as a `media_in` image read by the CLI or server and as a texture inside a `model_3d` file. Before, a file of a couple of kilobytes claiming 8192 × 8192 pixels was decoded at that size and could take more than a gigabyte. The limit is 1024 pixels for each byte of the file (a model's JPEG, KTX2 and WebP images share it, with room for one 2048 × 2048 texture however small the file), which no real JPEG reaches. The browser preview decodes `media_in` images with the browser's own decoder, which this does not change.
- da5cc30: On Metal, an orthographic `render_3d` camera looking straight along X no longer shows the opposite side of its environment map, and `particles_3d` with `align_to_normal` no longer turns the particles on a surface that faces exactly sideways, such as a box's side, into the surface instead of out of it. Metal took a negative zero in an angle calculation as the opposite side; other backends were already right.
- 5dc5195: A `multimerge` no longer holds every layer in GPU memory at once. It drew all its layers before stacking any of them, so 100 full-frame 1080p layers held about 1.7 GB. Each layer is now drawn just before it is stacked, up to 8 at a time, and its texture is free for reuse once stacked.
- 43aa1a1: The browser preview now settles its promises and reports its errors in a few cases where it used to hang or stay silent, so re-attaching from `onError` after a crash works. A callback that throws no longer leaves `whenReady()` pending or makes `attach()` reject; its error is thrown again on a task of its own. A panic in the engine is reported as a `worker_failed` crash instead of a failed load or frame, after which every call said the controller was busy. An audio worklet or worker that fails is reported as `audio_failed`, and the next play sends the audio to a new worker instead of playing silent. Audio decoded for a replaced worker is no longer answered to the new one, an `onError` that disposes the session while it attaches leaves `whenReady()` resolved, an engine call whose arguments can't be copied to the worker rejects without breaking later attaches, a seek made before a load fails resolves `false`, and the doc comment of `range` names `start` and `end`.
- 17fb0e8: A node read both directly and through a `time_remap` no longer shows another node's pixels on a frame where it changes. When such a frame redrew an output kept from earlier frames, its old texture went back to the pool while the frame still read it, so a sequence, a video or the preview could differ from the same frame rendered alone. The old texture is now freed only after the frame.
- 9cd35db: Variable-frame-rate MP4 and MOV video (phone and screen recordings) now shows each sample at its own time. Such files were read on a grid at their average frame rate, so most frames showed the sample before the right one. They are now read at their base frame rate, as MKV and MPEG-TS files already were, so a file's frame count and `media_in`'s `range_start` and `range_end` count frames of that rate. Constant-rate video is unchanged.
- fabd3f7: Seeking in MPEG-TS and FLV video now finds the right frame. The last frames of such a file failed with `media.frame_out_of_range` whenever a render reached them by a seek, so `speed: -1` and `ping_pong` over a TS or FLV file failed, and hardware decoding of a TS file could stop a render after a seek. Seeks into the middle of these files are also faster. MPEG-PS files and raw H.264 and HEVC streams showed wrong frames or failed to open; they now fail with `media.unsupported` and a hint to remux them. A composition slower than 1 fps no longer plays its video as if it were 1 fps.
- d13fa4e: The package now includes the licenses of the third-party Rust crates and fonts compiled into its WebAssembly, in `licenses/`.
- 035f777: Binding a frame no longer copies every text node's glyph instances into a list that only the engine's own tests read, so frames with a lot of text allocate less: about 1.1 MB less per frame for 200 text nodes of 36 glyphs.
- 1644308: A graph built in Rust whose input reads an output its source node doesn't have now fails validation with `connection.invalid_from_port`, as a JSON connection naming that output does, instead of drawing the node's default output.
- d17eeb0: A literal `pivot_x` or `pivot_y` on a `transform` without `custom_pivot`, a literal `samples` or `shutter` out of range on a `motion_blur`, and malformed literal `path_2d` data now fail when the composition loads, so `lumen check` reports them with their path instead of a render failing partway. `lumen render` and `lumen preview` print a composition's load errors as `lumen check` does, with the code and JSON pointer. A motion-blurred model whose animation starts or ends within the shutter is the same rendered alone as after other frames. Images tagged with an EXIF orientation, such as phone photos, are shown upright. An image a composition already rotates to make up for its tag is now turned twice, so remove that rotation.
- 5e2f0fd: `clamp(x, lo, hi)` no longer fails the render when its bounds cross, even by rounding. It is now `min(max(x, lo), hi)` for every input, so crossed bounds give `hi`.
- 1644308: `COLR` colour glyphs keep their full opacity and colour where a layer covers a pixel completely, and a layer whose outline starts or ends partway into a pixel no longer loses its right or bottom edge.
- ecca44f: `lumen check`, the preview and a nested clip's audio no longer reject a composition that renders because a drawing, 3D scene or material sits at the bottom of a deep chain of nodes: only raster nodes and clips count towards the limit of 48, as in a render.
- ebf1532: `channels` keeps a picked alpha between 0 and 1, so a channel brighter than 1 no longer subtracts what lies beneath it. A `lens_blur` with both `depth` and `mask` no longer spreads a blurred foreground over masked pixels. `lens_distortion` undistorts a lens whose slope only touches zero, and `fit: "fill"` zooms the result rather than the source, so undistorting keeps straight lines straight and a strong lens leaves no transparent corners. An opaque float output puts a translucent frame over black. In `render_2d`, a feathered fill no longer hides what lies under its fading edge, and a motion-blurred `shadow_2d` keeps its offset while the drawing it falls from turns, and its offset follows the arc of a turning parent.
- 05416ac: `new Expr("frame + 1").mul(2)` is `(frame + 1) * 2`: an expression made with the `Expr` constructor is bracketed when it is an operand, as one made with `expr` is. A preview session's awaited `seek()` settles when a subscriber disposes the session during it. `whenReady()` resolves with the retry's outcome when `onError` starts another load, and waits for the replacement worker's first frame after `attach()` is called again.
- 58d242d: **Rust API:** `ModelResolver`, `EnvironmentResolver` and `LutResolver` are replaced by one trait, `FileResolver`, whose `data` returns the file's bytes as a `Cow<'_, [u8]>`. `MediaResolver::Model`, `Environment` and `Lut` each hold a `Box<dyn FileResolver>`. Typed access to a file kind goes through the new markers `ModelFile`, `EnvironmentFile` and `LutFile`, as in `resolve_as::<ModelFile>(store, source)`, and `ResolverKind` names the resolver it returns as `ResolverKind::Resolver`. A resolver that keeps a file's bytes lends them without copying, which the browser preview now does instead of cloning each model, environment map or LUT file when the engine reads it; one that reads the file on each call returns the bytes it read, as before.
- 8124482: Times that land on a frame boundary now land on that frame instead of a hair off it. A `tween` or `progress` timed in seconds or milliseconds ends on the frame it is timed for, a looped clip restarts on its first frame at each cycle boundary, a clip that plays its template to the end stops after the template's last frame at any frame rate, an identity `time_remap` no longer changes a nested clip's frame, and nested clips at related rates like 29.97 and 59.94 fps keep whole frames. The TypeScript builder's `durationSeconds` no longer adds a frame when seconds times fps rounds a hair past a whole frame. The node reference now says that `time_remap`'s `loop_end` is excluded from the loop, as it always was.
- 02a5dda: Uploading new glyphs to the GPU takes less time each frame. Marking a frame's glyph uploads as written now visits only the glyphs placed that frame, instead of every glyph in the atlas.
- 14494e2: Text with more distinct glyphs than the glyph atlas holds renders faster. When the atlas is full, among glyphs last used in the same frame the most recently placed one is evicted first, so a set of glyphs a little larger than the atlas keeps evicting the same few instead of glyphs needed later in the frame. Just past the limit, preparing a frame's text takes a third to a half less time.
- 4ceedd2: A padded gradient now ends on its last stop's colour when its last two stops share an offset, or sit a hair apart, instead of showing the earlier stop's colour past the end. The shadow of an `instance_2d` copy now softens as a `merge_2d` that scales it by the same amount does, instead of blurring too little when the copy is scaled down.
- 6e3ac55: Spend less CPU time per frame on many instanced shapes and on many animated layers. `instance_2d` evaluates its per-copy params for all copies together, one step at a time, which roughly halves its cost per copy. Nodes that are kept while their animated values stay the same now evaluate those values only as far as needed to see that they changed, instead of evaluating every layer under a `raster_multimerge` or `media_output` several times each frame. Output is unchanged.
- ebe14d9: `wgsl_shader` integer uniforms accept numbers a rounding error away from a whole number, such as an expression giving 2.9999999999999996 for a `u32`.
- ec9bd41: A masked material (glTF `alphaMode: MASK`) hides nothing behind the texels it cuts out on every GPU. On Metal, the cut-out fragments still wrote depth, so objects drawn after them, including every blended object such as an `image_plane_3d` behind, were hidden across the whole card. Masked draws now write their depth from the shader, as do depth and normal outputs, and other draws keep their early depth test.
- ecfb26c: A `render_3d` whose `mattes` lists more than four names or a name twice, or a `lens_blur` whose literal `aperture_blades` is not 0 or 3 to 16, now fails when the composition loads rather than when it renders.
- 20c5b8d: Show the right source frame where a speed or frame rate rounds. A video at a decimal `speed`, like 0.7, or at an NTSC rate, like 29.97 fps in a 24 fps composition, showed the frame before on some frames.
- e9f47de: A `text_2d` whose text, font and size stay the same no longer has its outlines binned again on every frame it moves. `render_2d` now keeps them when only the placement changes: the text's own `position`, or a moving `merge_2d` above it. For one line of text, bind time per frame drops from about 0.4 ms to about 0.1 ms, about twice a moving `shape_2d`. A `path_2d` that doesn't read the frame keeps its outline under a moving `merge_2d` in the same way. A path or text that crosses the canvas edge is still binned again on each frame it moves.
- aa9cdb7: `color_grade` with the identity LUT or a `strength` of 0, `levels` at its defaults, and `hue_saturation` at its defaults now pass the raster through unchanged instead of clipping colour brighter than white. A `.cube` file's `DOMAIN_MIN` and `DOMAIN_MAX` now map the colour before it is clamped, so a table covering a range past 1 reads its last entry at the top of it. An inline `lut` is sampled at its own stops, so `nearest` reads a stop rather than a point on a ramp, and `linear` reaches a stop's colour exactly. `channels` has an `other_is_matte` param, which reads `other` as a packed matte such as `render_3d`'s `matte` output: `{ "type": "channels", "params": { "alpha": "other_red", "other_is_matte": true } }`, or `channels({ alpha: "other_red", other_is_matte: true })` in the TypeScript SDK. `boolean`'s `union` and `xor` cover both inputs' areas, `intersect` the area they share and `subtract` the area of `a`, so swapping the inputs of a union no longer changes the result.
- a44f0bb: The browser build is smaller: it links one copy of the font-reading crates instead of two, which takes about 24 KB off each brotli-compressed file (1,900,844 to 1,877,089 bytes for the full build, 1,430,044 to 1,406,406 for the 2D build).
- e456423: Image renders (`-o dir/%d.png` or `.jpg`, stills and server zips included) now read frames back through the same ring of buffers as video renders and encode them on several threads while later frames render, so the GPU keeps working and runs at a higher clock. A 360-frame 2D PNG sequence renders about 2.3× faster, a 300-frame 3D one about 3×, and a JPEG sequence about 5.8×. Output files are byte-identical. `lumen render` now prints the same timing summary for image renders as for video.
- bc11d52: The browser preview works out which video frames to keep cached once per uploaded video frame instead of twice, so `setVideoFrame` and `setVideoFrameYuv` take about half the CPU time they did on a large composition with several videos.
- cdf01af: The browser preview lines up a file's sound with its first picture, as a render does. A late picture no longer holds its first frame, late sound and gaps in sound stay silent, MPEG-TS sound plays, and Matroska video is numbered at its true frame rate.
- 5f6f2bb: `render_2d` draws the copies of an `instance_2d`, and a `merge_2d` that places one drawing at several positions, from one shared drawable and a small record per copy, instead of a full drawable per copy. At 1000 moving copies of a star, binding a frame takes about a third less CPU time and the GPU about a quarter less time. Drawings look exactly as before.
- 1644308: A glTF camera in a template played under a scaled `merge_3d` frames a `projector` and a `wgsl_shader`'s `camera` as it frames `render_3d`, without the merge's scale; they used to see a view stretched by it.
- 7ca3dfb: Some wiring and values that failed only at render now fail when the composition loads: a `wgsl_shader` with more than 16 `source` inputs, a `material_3d` or `model_3d` with a `projector` but no `texture`, a `render_3d` with a literal `supersample` or `dof_samples` of 0 (an expression that evaluates to 0 still counts as 1), an `instance_2d` or `instance_3d` whose `count` reads `instance` or `instance_count`, and a `material_3d` with `alpha_mode` `mask` and `shadow_catcher` written as `1`. The schema and generated types now match what the loader accepts: `count` on `instance_2d` and `instance_3d` has a maximum of 100000, array elements of a shader uniform that are themselves arrays have 3 or 4 components, and a radial gradient's `focal` may be `null`. Each `nodeSpecs` param has an `acceptsExpressions` flag, and `ordered_dither`'s `levels` has a maximum of 65535, above which it saturates.
- f460ae4: `lumen-server` keeps each finished render as a file on disk instead of in memory, and streams it from `GET /renders/{id}/artifact` with the same status codes and headers as before (`content-type`, `content-length`, `content-disposition`). The files live in a `lumen-server-renders-<random>` directory the server creates in the system temporary directory at startup. A render's file is deleted when the render is evicted past `--retained-renders`, and on `SIGTERM` or Ctrl-C the server cancels its running renders and deletes the directory. A 622 MB render took the server's peak memory to about 676 MiB before and about 170 MiB now. In the server crate, `Artifact` holds `file: Arc<ArtifactFile>` in place of `bytes`, `ArtifactFile` is new, `CompletedRender` holds `file: ArtifactFile` in place of `bytes`, and `RenderJob` has a new `destination` field, the path `execute_render_job` writes the render to with `render_project_to_path`.
- e5ea0d5: `render_3d` filters soft shadows once per output pixel instead of once per supersample: the samples of a pixel split its shadow taps between them. Shadowed scenes at the default `supersample: 2` render faster, and shadows look the same. The docs now say which of `supersample` and `shadow_softness` to lower when a shadowed scene is slow.
- 1644308: Rendering a still image, or a few frames of an image sequence, allocates readback buffers and starts encoder threads for those frames only, instead of for a full sequence; an empty frame selection allocates none.
- 1644308: Two templates in one 3D scene whose `instance_3d` nodes share an id each keep their copies' placements on the GPU, instead of uploading one template's again on every redraw.
- ee44b04: A boolean param takes a comparison such as `frame.gte(108)` in the SDK, as it does `"=frame >= 108"` in JSON. `NodeOutputName` and `NodeOutputPortKind` keep the named outputs of every node kind when given a union of kinds, so `"depth"` is a `NodeOutputName`. A template whose `build` returns a bare node id is typed as fitting a raster or a scene input, where it was a raster. A template can name a shader its root registers: the missing-shader check runs when the root is serialised. When an `onError` handler calls `session.attach(host)` after a failed start or a worker crash, the new worker takes engine calls.
- 1644308: A `render_3d` whose `matte` output only a node the `media_output` doesn't reach reads draws its colour alone, without drawing and resolving the mattes beside it.
- 183ad3f: Video frames now show the sample a player shows at that time, so variable-frame-rate video (phone and screen recordings) and AVI with B-frames give the same frame alone, in a range and after a seek, and a sample is never shown before its time or rejected as out of range. Audio read from a video file now starts at the first video frame, so sound is no longer about 21 ms late in MKV and MPEG-TS files with AAC audio, and video that starts after its audio stays in sync when trimmed. Audio from before the first video frame no longer plays. Frame counts come from the video track, so longer audio no longer adds frames to Matroska files and IVF files keep their header's count. `media_in`'s `speed` keeps its full precision, so a 25 fps clip at speed 0.96 plays one source frame per 24 fps frame.
- 2a39ffe: Drop `draco-core`'s `legacy_bitstream_decode` feature from `lumen-engine-3d`, reducing the full browser WebAssembly binary by 32.6 KB raw (~7.1 KB brotli-11). Standard glTF 2.0 `KHR_draco_mesh_compression` 2.2+ models using EdgeBreaker standard (type 0) or valence (type 2) traversal are unaffected; pre-2.2 (pre-2018) Draco bitstreams and EdgeBreaker predictive traversal (type 1, regardless of bitstream version) are no longer decoded.
- 6894dfc: The browser bindings reserve 16 MiB of WebAssembly linear memory at startup instead of 128 MiB, growing on demand up to the existing 2 GiB ceiling. Typical compositions stay at 16 MiB during checks (larger inputs grow on demand), and playback uses less memory up front without slowing down.
- 45686b7: Replace `tracing-subscriber` and `wasm-tracing` in the browser WebAssembly crate with a minimal console subscriber, reducing both browser WebAssembly binaries by 34 KB raw (~10–11 KB brotli-11) while keeping all runtime `setLogLevel` levels (`off`, `error`, `warn`, `info`, `debug`, `trace`). Browser console output now prints plain `[LEVEL target] message key=value` lines without `wasm-tracing`'s collapsible span groups.
- 64b5433: Gate the 13 3D `NodeKind` variants and their `ParamType` / JSON evaluation / scope-check code behind `#[cfg(feature = "3d")]`, reducing the 2D browser WebAssembly binary (`lumen_wasm_2d_bg.wasm`) by 244.8 KB raw (~28.8 KB brotli-11) while keeping `node.unsupported` diagnostics unchanged when a 3D node appears in a 2D composition.
- 11560da: Scale glyph outlines directly with unhinted `skrifa` and rasterize them through one `zeno` instantiation instead of going through `cosmic_text::SwashCache` and `swash`, removing unused font-autohinting, a second `zeno` copy and duplicate scaler code from the browser WebAssembly binaries with no visual or API changes. Against the build before the text rasterizer changed, the full binary is 373 KB smaller raw and 77 KB smaller brotli-11, and the 2D binary 262 KB and 31 KB.
- d075521: Eliminate redundant `core::slice::sort` and `BTreeMap::from_iter` instantiations across `lumen-engine`, `lumen-text`, and `lumen-macros`, reducing the browser WebAssembly binaries by 191 KB raw (~21 KB brotli-11 full, ~19.5 KB brotli-11 2D) with no behavioral changes.
- Updated dependencies [4648d9d]
- Updated dependencies [3f60516]
- Updated dependencies [ad2e133]
- Updated dependencies [af5086b]
- Updated dependencies [2df20b3]
- Updated dependencies [d3f82d8]
- Updated dependencies [7c3ecfa]
- Updated dependencies [f944e24]
- Updated dependencies [d70a8d6]
- Updated dependencies [200c27c]
- Updated dependencies [693de4b]
- Updated dependencies [6c0fa5d]
- Updated dependencies [bd3fc4a]
- Updated dependencies [58f9222]
- Updated dependencies [791d61e]
- Updated dependencies [15936cc]
- Updated dependencies [2cd2491]
- Updated dependencies [784a824]
- Updated dependencies [232a3b5]
- Updated dependencies [779c891]
- Updated dependencies [50aad09]
- Updated dependencies [6f4e5c0]
- Updated dependencies [571d0d7]
- Updated dependencies [87d094e]
- Updated dependencies [ee4c6bf]
- Updated dependencies [ebf1532]
- Updated dependencies [85de8f3]
- Updated dependencies [ba22c38]
- Updated dependencies [7c97d81]
- Updated dependencies [be3e0b9]
- Updated dependencies [3243c24]
- Updated dependencies [fa4b15f]
- Updated dependencies [3874e04]
- Updated dependencies [8220888]
- Updated dependencies [9ef7811]
- Updated dependencies [aa9cdb7]
- Updated dependencies [1a09a14]
- Updated dependencies [d8bd61e]
- Updated dependencies [91c6360]
- Updated dependencies [164699b]
- Updated dependencies [67e6620]
- Updated dependencies [264dd8b]
- Updated dependencies [0b72127]
- Updated dependencies [168c761]
- Updated dependencies [7ca3dfb]
- Updated dependencies [d38dccb]
- Updated dependencies [ba62889]
- Updated dependencies [65259e0]
- Updated dependencies [49e4e82]
- Updated dependencies [da68259]
- Updated dependencies [19a823a]
- Updated dependencies [161c574]
- Updated dependencies [cdf0fd2]
- Updated dependencies [fbab827]
- Updated dependencies [ee44b04]
- Updated dependencies [925df03]
- Updated dependencies [5278620]
  - @lumiscia/lumen-types@0.7.0

## 0.7.0-beta.2

### Minor Changes

- db4b232: `@lumiscia/lumen-preview/advanced` is no longer exported; nothing outside the package needed it once the bindings moved in.
- ebf1532: `lens_blur`'s `blades` and `rotation` are now `aperture_blades` and `aperture_rotation`, the names `camera_3d` gives them. `lens_distortion`'s `center` is now in canvas pixels, as `radial_blur`'s and `zoom_blur`'s is, and the canvas centre when absent, so `[0.5, 0.5]` becomes `[width / 2, height / 2]`.
- 8220888: `raster_multimerge` is now `multimerge`, matching `merge` and the other raster nodes, and the builder's `nodes.raster_multimerge` is `nodes.multimerge`. The old name no longer loads, so `{ "type": "raster_multimerge" }` becomes `{ "type": "multimerge" }`.

### Patch Changes

- 1644308: A graph built in Rust whose input reads an output its source node doesn't have now fails validation with `connection.invalid_from_port`, as a JSON connection naming that output does, instead of drawing the node's default output.
- d17eeb0: A literal `pivot_x` or `pivot_y` on a `transform` without `custom_pivot`, a literal `samples` or `shutter` out of range on a `motion_blur`, and malformed literal `path_2d` data now fail when the composition loads, so `lumen check` reports them with their path instead of a render failing partway. `lumen render` and `lumen preview` print a composition's load errors as `lumen check` does, with the code and JSON pointer. A motion-blurred model whose animation starts or ends within the shutter is the same rendered alone as after other frames. Images tagged with an EXIF orientation, such as phone photos, are shown upright. An image a composition already rotates to make up for its tag is now turned twice, so remove that rotation.
- 1644308: `COLR` colour glyphs keep their full opacity and colour where a layer covers a pixel completely, and a layer whose outline starts or ends partway into a pixel no longer loses its right or bottom edge.
- ecca44f: `lumen check`, the preview and a nested clip's audio no longer reject a composition that renders because a drawing, 3D scene or material sits at the bottom of a deep chain of nodes: only raster nodes and clips count towards the limit of 48, as in a render.
- ebf1532: `channels` keeps a picked alpha between 0 and 1, so a channel brighter than 1 no longer subtracts what lies beneath it. A `lens_blur` with both `depth` and `mask` no longer spreads a blurred foreground over masked pixels. `lens_distortion` undistorts a lens whose slope only touches zero, and `fit: "fill"` zooms the result rather than the source, so undistorting keeps straight lines straight and a strong lens leaves no transparent corners. An opaque float output puts a translucent frame over black. In `render_2d`, a feathered fill no longer hides what lies under its fading edge, and a motion-blurred `shadow_2d` keeps its offset while the drawing it falls from turns, and its offset follows the arc of a turning parent.
- 05416ac: `new Expr("frame + 1").mul(2)` is `(frame + 1) * 2`: an expression made with the `Expr` constructor is bracketed when it is an operand, as one made with `expr` is. A preview session's awaited `seek()` settles when a subscriber disposes the session during it. `whenReady()` resolves with the retry's outcome when `onError` starts another load, and waits for the replacement worker's first frame after `attach()` is called again.
- 8124482: Times that land on a frame boundary now land on that frame instead of a hair off it. A `tween` or `progress` timed in seconds or milliseconds ends on the frame it is timed for, a looped clip restarts on its first frame at each cycle boundary, a clip that plays its template to the end stops after the template's last frame at any frame rate, an identity `time_remap` no longer changes a nested clip's frame, and nested clips at related rates like 29.97 and 59.94 fps keep whole frames. The TypeScript builder's `durationSeconds` no longer adds a frame when seconds times fps rounds a hair past a whole frame. The node reference now says that `time_remap`'s `loop_end` is excluded from the loop, as it always was.
- 4ceedd2: A padded gradient now ends on its last stop's colour when its last two stops share an offset, or sit a hair apart, instead of showing the earlier stop's colour past the end. The shadow of an `instance_2d` copy now softens as a `merge_2d` that scales it by the same amount does, instead of blurring too little when the copy is scaled down.
- ecfb26c: A `render_3d` whose `mattes` lists more than four names or a name twice, or a `lens_blur` whose literal `aperture_blades` is not 0 or 3 to 16, now fails when the composition loads rather than when it renders.
- 20c5b8d: Show the right source frame where a speed or frame rate rounds. A video at a decimal `speed`, like 0.7, or at an NTSC rate, like 29.97 fps in a 24 fps composition, showed the frame before on some frames.
- aa9cdb7: `color_grade` with the identity LUT or a `strength` of 0, `levels` at its defaults, and `hue_saturation` at its defaults now pass the raster through unchanged instead of clipping colour brighter than white. A `.cube` file's `DOMAIN_MIN` and `DOMAIN_MAX` now map the colour before it is clamped, so a table covering a range past 1 reads its last entry at the top of it. An inline `lut` is sampled at its own stops, so `nearest` reads a stop rather than a point on a ramp, and `linear` reaches a stop's colour exactly. `channels` has an `other_is_matte` param, which reads `other` as a packed matte such as `render_3d`'s `matte` output: `{ "type": "channels", "params": { "alpha": "other_red", "other_is_matte": true } }`, or `channels({ alpha: "other_red", other_is_matte: true })` in the TypeScript SDK. `boolean`'s `union` and `xor` cover both inputs' areas, `intersect` the area they share and `subtract` the area of `a`, so swapping the inputs of a union no longer changes the result.
- cdf01af: The browser preview lines up a file's sound with its first picture, as a render does. A late picture no longer holds its first frame, late sound and gaps in sound stay silent, MPEG-TS sound plays, and Matroska video is numbered at its true frame rate.
- 1644308: A glTF camera in a template played under a scaled `merge_3d` frames a `projector` and a `wgsl_shader`'s `camera` as it frames `render_3d`, without the merge's scale; they used to see a view stretched by it.
- 7ca3dfb: Some wiring and values that failed only at render now fail when the composition loads: a `wgsl_shader` with more than 16 `source` inputs, a `material_3d` or `model_3d` with a `projector` but no `texture`, a `render_3d` with a literal `supersample` or `dof_samples` of 0 (an expression that evaluates to 0 still counts as 1), an `instance_2d` or `instance_3d` whose `count` reads `instance` or `instance_count`, and a `material_3d` with `alpha_mode` `mask` and `shadow_catcher` written as `1`. The schema and generated types now match what the loader accepts: `count` on `instance_2d` and `instance_3d` has a maximum of 100000, array elements of a shader uniform that are themselves arrays have 3 or 4 components, and a radial gradient's `focal` may be `null`. Each `nodeSpecs` param has an `acceptsExpressions` flag, and `ordered_dither`'s `levels` has a maximum of 65535, above which it saturates.
- 1644308: Rendering a still image, or a few frames of an image sequence, allocates readback buffers and starts encoder threads for those frames only, instead of for a full sequence; an empty frame selection allocates none.
- 1644308: Two templates in one 3D scene whose `instance_3d` nodes share an id each keep their copies' placements on the GPU, instead of uploading one template's again on every redraw.
- ee44b04: A boolean param takes a comparison such as `frame.gte(108)` in the SDK, as it does `"=frame >= 108"` in JSON. `NodeOutputName` and `NodeOutputPortKind` keep the named outputs of every node kind when given a union of kinds, so `"depth"` is a `NodeOutputName`. A template whose `build` returns a bare node id is typed as fitting a raster or a scene input, where it was a raster. A template can name a shader its root registers: the missing-shader check runs when the root is serialised. When an `onError` handler calls `session.attach(host)` after a failed start or a worker crash, the new worker takes engine calls.
- 1644308: A `render_3d` whose `matte` output only a node the `media_output` doesn't reach reads draws its colour alone, without drawing and resolving the mattes beside it.
- 183ad3f: Video frames now show the sample a player shows at that time, so variable-frame-rate video (phone and screen recordings) and AVI with B-frames give the same frame alone, in a range and after a seek, and a sample is never shown before its time or rejected as out of range. Audio read from a video file now starts at the first video frame, so sound is no longer about 21 ms late in MKV and MPEG-TS files with AAC audio, and video that starts after its audio stays in sync when trimmed. Audio from before the first video frame no longer plays. Frame counts come from the video track, so longer audio no longer adds frames to Matroska files and IVF files keep their header's count. `media_in`'s `speed` keeps its full precision, so a 25 fps clip at speed 0.96 plays one source frame per 24 fps frame.
- Updated dependencies [ebf1532]
- Updated dependencies [8220888]
- Updated dependencies [aa9cdb7]
- Updated dependencies [7ca3dfb]
- Updated dependencies [ee44b04]
  - @lumiscia/lumen-types@0.7.0-beta.2

## 0.7.0-beta.1

### Minor Changes

- 49e4e82: Compositions can blend in sRGB space, as browsers (CSS and canvas), After Effects' default 8- and 16-bit projects and most motion templates do. Set `"blend_space": "srgb"` on the composition and every merge, opacity, blur, shadow, motion blur and antialiased edge mixes sRGB-encoded colour instead of linear light, so a design built elsewhere comes out the same: 50% `#0b0b0b` over `#f2efe8` is code 126 as in CSS, where the default gives 178, and a blur keeps the mean brightness of what it blurs instead of lifting it. `linear` stays the default and renders exactly as before; in it, translucent layers, crossfades and blurs look lighter than in a browser. One space holds for the whole render, templates included. `exposure` and `color_correct` (before its curves) still work on linear light, and `render_3d` still lights in linear light, decoding the rasters it samples and encoding what it draws back. Float outputs are premultiplied linear light in either space. `wgsl_shader` inputs, outputs and colour uniforms are in the composition's space; the prelude's `LUMEN_SRGB_WORKING` says which, and `lumen_working_to_srgb`, `lumen_srgb_to_working`, `lumen_working_to_linear`, `lumen_linear_to_working` and the premultiplied `lumen_premultiplied_working_to_linear` and `lumen_premultiplied_linear_to_working` convert.

  ```json
  {
    "blend_space": "srgb",
    "timeline": { "fps": 30, "duration_frames": 90 },
    "render_settings": { "width": 1920, "height": 1080 },
    "nodes": [
      { "id": 1, "type": "background", "params": { "paint": "#f2efe8" } },
      { "id": 2, "type": "background", "params": { "paint": "#0b0b0b" } },
      { "id": 3, "type": "merge", "params": { "opacity": 0.5 } },
      { "id": 4, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 3, "to_port": "base" },
      { "from_node": 2, "to_node": 3, "to_port": "overlay" },
      { "from_node": 3, "to_node": 4, "to_port": "source" }
    ]
  }
  ```

  ```ts
  import { Composition, nodes as n } from "@lumiscia/lumen-sdk";

  const composition = new Composition({
    blendSpace: "srgb",
    timeline: { durationSeconds: 3 },
  }).addOutput(
    n.merge({
      base: n.background({ paint: "#f2efe8" }),
      overlay: n.background({ paint: "#0b0b0b" }),
      opacity: 0.5,
    }),
  );
  ```

### Patch Changes

- 6e3ac55: Spend less CPU time per frame on many instanced shapes and on many animated layers. `instance_2d` evaluates its per-copy params for all copies together, one step at a time, which roughly halves its cost per copy. Nodes that are kept while their animated values stay the same now evaluate those values only as far as needed to see that they changed, instead of evaluating every layer under a `raster_multimerge` or `media_output` several times each frame. Output is unchanged.
- e456423: Image renders (`-o dir/%d.png` or `.jpg`, stills and server zips included) now read frames back through the same ring of buffers as video renders and encode them on several threads while later frames render, so the GPU keeps working and runs at a higher clock. A 360-frame 2D PNG sequence renders about 2.3× faster, a 300-frame 3D one about 3×, and a JPEG sequence about 5.8×. Output files are byte-identical. `lumen render` now prints the same timing summary for image renders as for video.
- e5ea0d5: `render_3d` filters soft shadows once per output pixel instead of once per supersample: the samples of a pixel split its shadow taps between them. Shadowed scenes at the default `supersample: 2` render faster, and shadows look the same. The docs now say which of `supersample` and `shadow_softness` to lower when a shadowed scene is slow.
- Updated dependencies [49e4e82]
  - @lumiscia/lumen-types@0.7.0-beta.1

## 0.7.0-beta.0

### Minor Changes

- 200c27c: `camera_3d` has a lens for depth of field. With an `f_stop` above 0, what is nearer or farther than `focus_distance` blurs as through a full-frame camera with the same `fov`, and `aperture_blades` and `aperture_rotation` shape the bokeh. `render_3d` draws the scene from `dof_samples` places across the lens (16 by default, up to 64) and averages them, so a blurred near edge turns see-through and shows what is behind it, and mattes blur with the colour. An `f_stop` of 0, the default, draws as before.

  ```json
  {
    "id": 7,
    "type": "camera_3d",
    "params": { "fov": 16, "f_stop": 1.4, "focus_distance": 6, "aperture_blades": 6 }
  }
  ```

- 693de4b: `material_3d` projects its `texture` from a camera: wire a scene, usually a still `camera_3d`, into its new `projector` input and each point of any object it shades takes the texel that camera sees it at, so a still or a plate lands on rough geometry (shapes, extrusions, text, lathes and `instance_3d` copies) without UVs authored for one view, and the render camera can move around it. Faces turned away from the projector and points outside its view show the material's colour alone, and with `projector_occlusion`, on by default, so do points it can't see behind shadow casters, from a depth map drawn per projector as a light's shadow map is. `model_3d` takes a `projector` too, projecting its `texture` onto the material `texture_material` names.

  ```ts
  const projected = n.material_3d({
    unlit: true,
    texture: n.media_in({ kind: "image", source: "street.jpg" }),
    projector: n.camera_3d({ position: [0, 1.2, 5], look_at: true, target: [0, 1, -1], fov: 50 }),
  });
  n.shape_3d({ size: [1.2, 1.2, 1.2], material: projected });
  ```

- 6c0fa5d: The new `channels` node moves channels between rasters. Each of `red`, `green`, `blue` and `alpha` picks a channel of `source`, a channel of the optional `other` input, the luma of either, `zero` or `one`, and defaults to the same channel of `source`. Colour is taken unpremultiplied and the result is premultiplied by the output alpha. Nothing is encoded or decoded, so depth, normal and matte rasters keep their values. Choosing an `other_*` value with nothing connected to `other` is a check error on that param.

  Connect `source` and `other` as usual:

  ```json
  {
    "id": 3,
    "type": "channels",
    "params": { "alpha": "other_green" }
  }
  ```

- bd3fc4a: New `chroma_key` node removes a green or blue screen from a raster. It measures each pixel's distance from `key_color` in chromaticity, the colour divided by its brightness, so a screen keys evenly from its shadows to its highlights. Pixels within `tolerance` are removed, `softness` feathers the edge back to fully kept, and `spill` pulls the screen's cast out of the pixels that remain. `matte_only` outputs the matte as white over transparent, to feed `merge`'s mask or `channels`.

  ```json
  {
    "type": "chroma_key",
    "in": { "source": 1 },
    "params": { "key_color": [0, 177, 64, 255], "tolerance": 0.1, "softness": 0.1, "spill": 0.7 }
  }
  ```

- 58f9222: The new `color_correct` node grades a raster in linear light: white balance (`temperature`, `tint`), per-channel `lift`, `gamma`, `gain` and `offset`, `contrast` around a `pivot`, and tone `curves` (a master curve and one per channel, each up to 16 points joined by a smooth monotone curve). Every param is neutral by default and takes expressions, and the alpha is untouched.

  ```json
  {
    "type": "color_correct",
    "params": {
      "temperature": 0.25,
      "gain": [1.1, 1, 0.95],
      "curves": {
        "master": [
          [0, 0],
          [0.5, 0.62],
          [1, 1]
        ]
      }
    }
  }
  ```

- 791d61e: A composition can define a WGSL shader once in a top-level `shaders` map and use it from any `wgsl_shader` node, in the root or any template, as `shader:<name>`; an expression may pick between names, such as `=if(frame < 120, 'shader:grain', 'shader:halftone')`. Each entry, and each distinct inline source, is checked once when the composition loads, so a broken shader is one error, at `/shaders/<name>` or at the first node holding it, listing every node that uses it. Rendering finds each node's shader by a handle instead of copying and hashing its source every frame, so existing compositions that repeat an inline source get the faster bind too. In the SDK, `wgslShader({ name, shader, uniforms })` makes nodes that emit `shader:<name>` and registers the source in `shaders` once, including through templates.

  ```ts
  const grain = wgslShader({ name: "grain", uniforms: { amount: "f32" }, shader: grainSource });
  composition.addNode(grain.node({ amount: 0.3 })); // params.shader is "shader:grain"
  ```

- 15936cc: New `corner_pin` node pins a raster's four corners to four points of the canvas with perspective, the way to put footage or graphics on a screen, sign or page in a plate. `top_left`, `top_right`, `bottom_right` and `bottom_left` are canvas pixels, running clockwise from the top left. The source is filtered for how far the pin shrinks it at each pixel, so the far end of a steep pin doesn't alias, and the quad's edges are antialiased over transparency. Corners that don't make a convex quad fail the render, naming the corner at fault. `motion_blur` and `sampling` work as on `transform`, with animated corners smearing along their motion.

  ```json
  {
    "type": "corner_pin",
    "in": { "source": 1 },
    "params": {
      "top_left": [412, 210],
      "top_right": [905, 262],
      "bottom_right": [893, 540],
      "bottom_left": [405, 498]
    }
  }
  ```

- 2cd2491: New `erode_dilate` node grows or shrinks the opaque part of a raster by `radius` pixels, so pulling a key's edge in, widening a matte before a blur, or outlining an already-rasterized letter no longer needs a custom shader. A positive radius grows alpha and a negative one shrinks it, with round or square corners (`shape`) and an optional feathered edge (`softness`). Grown pixels take the colour of the nearest opaque pixel, so the result composites without a dark fringe. The cost grows with the logarithm of the radius, not the radius.

  ```ts
  nodes.erode_dilate({ radius: 3, source: matte });
  ```

- 784a824: A new `film_grain` node adds grain to a raster, so an edit no longer needs a custom shader or baked "flecks" for it. The grain is a pattern fixed to the canvas that stays put as the source moves and looks the same at any render scale. `amount` is its strength as a standard deviation in sRGB-encoded units, `size` its grain size in composition pixels, `roughness` mixes in a coarser grain for a paper-like tooth, `response` makes the strength follow the brightness so that 1 leaves black and white clean, and `monochrome` chooses one grain for all channels or one each. A `seed` of `"=frame"` changes the grain every frame.

  ```json
  {
    "type": "film_grain",
    "params": { "amount": 0.12, "size": 1.5, "response": 0.7, "seed": "=frame" }
  }
  ```

- 232a3b5: Gradient paints can move. A gradient's `start`, `end`, `center`, `focal`, `radius` and `angle`, and each stop's `offset` and `color`, now take expressions, in every param that takes a paint (`fill_2d`, `stroke_2d`, `background`, text colours and their decorations). A `radius` expression may give a number, which sets both axes, or a `vec2`. The gradient's `type`, `units`, `spread` and `interpolation` and how many stops it has stay literal, so the paint keeps its shape; offsets are still clamped to 0–1, the focal point is still kept inside the circle, and stops are drawn in order of offset after their expressions are evaluated. A gradient without expressions renders and is kept between frames as before.
- 779c891: Two print looks are now nodes. `halftone` redraws a raster as a grid of round dots or lines in `ink` on `paper`: each cell takes the darkness at its centre and covers that fraction of its area, so a flat colour gives uniform dots, and `angle` rotates the grid. `ordered_dither` quantizes to `levels` with a `bayer2`, `bayer4` or `bayer8` threshold matrix, either as `ink` and `paper` or per colour channel. Both keep the source's alpha and anchor their pattern to the canvas origin, so it holds still when the source moves and when the render scale changes.

  ```json
  {
    "type": "halftone",
    "params": {
      "pitch": 55,
      "angle": -19,
      "ink": [110, 28, 38, 255],
      "paper": [120, 134, 150, 255]
    }
  }
  ```

- 50aad09: `instance_2d` takes `data`, named lists of literal numbers, one for each copy, that its per-copy params read with the new `instance_data('name')` expression builtin. A bar chart's heights, or any per-copy value with no formula, no longer need a `keyframes(instance, …)` table: the list is read straight by index, so 146 bars with their own heights bind in about 1.4 times the time of bars all the same height, down from 3.8 times with a keyframes table. `check` fails on a `instance_data('name')` that `data` doesn't list, and on `data` set beside a `copies` list. An expression `count`, evaluated once per frame, now rounds down and clamps to 0..100000 instead of failing the render when it leaves that range, for `instance_2d` and `instance_3d` alike, so copies can enter and leave without scaling hidden ones to zero:

  ```json
  {
    "type": "instance_2d",
    "params": {
      "count": "=min(floor(frame / 2), 146)",
      "data": { "height": [200, 254.2, 163.9] },
      "position": "=vec2(40 + instance * 12, 900)",
      "scale": "=vec2(1, -instance_data('height'))"
    }
  }
  ```

- 6f4e5c0: New `instance_2d` node draws many copies of a drawing, as `instance_3d` does for scenes. Each copy's `position`, `scale`, `rotation`, `anchor`, `opacity` and `tint` are evaluated per copy and can read `instance` and `instance_count`, or a literal `copies` list places them by hand. Copies that differ only in where they sit share one flattened outline, so a thousand moving copies of a path cost a drawable each. Nested `instance_2d` nodes multiply their counts, up to 8 deep and 16384 drawables in all:

  ```json
  {
    "id": 3,
    "type": "instance_2d",
    "params": { "count": 50, "position": "=vec2((instance % 10) * 40, floor(instance / 10) * 40)" },
    "in": { "drawing": 2 }
  }
  ```

- 571d0d7: `lens_blur` takes an optional `mask` raster that keeps pieces sharp. Where the mask is 1 a pixel keeps its own colour and doesn't spread over its neighbours, where it is 0 the blur is unchanged, and in between the blur shrinks by that share. `mask_mode` picks the channel read, as `merge`'s does (`alpha`, `luma`, `red`, `green` or `blue`), so a `render_3d` `matte` channel can feed it directly. It costs nothing extra: the mask is read where depth is. This keeps lyric pieces crisp while the rest of the scene defocuses:

  ```ts
  const render = n.render_3d({ scene, mattes: ["lyrics"], depth_near: 3, depth_far: 20 });
  n.lens_blur({
    source: render.out.color,
    depth: render.out.depth,
    mask: render.out.matte,
    mask_mode: "red",
    radius: 16,
    focus: 0.18,
  });
  ```

- 87d094e: New `lens_blur` node blurs like an out-of-focus lens: every point spreads into an evenly lit disc, or a polygon with `blades`, so highlights become bokeh instead of the soft glow of `blur`. With an optional `depth` raster, such as `render_3d`'s `depth` output, it gives depth of field: pixels within `focus_range` of `focus` stay sharp and the rest blur more the further they are, up to `radius`. A blurred foreground spreads over a sharp background, but a blurred background stays behind a sharp foreground's edges, so there are no halos where near and far meet. Any greyscale raster works as depth, so a gradient gives tilt-shift. The cost stays flat as the radius grows.

  ```ts
  n.lens_blur({
    source: render.out.color,
    depth: render.out.depth,
    radius: 16,
    focus: 0.2,
  });
  ```

- ee4c6bf: The new `lens_distortion` node bends a raster the way a lens does, with radial coefficients `k1` and `k2` (positive `k1` is barrel distortion, negative pincushion), an optical `center` as a fraction of the frame, and `chromatic_aberration` that magnifies red and shrinks blue so fringes grow toward the corners. `direction: "undistort"` is the exact inverse of `"distort"`, for matching graphics to footage, and `fit: "fill"` zooms in until no edge is exposed. Distances are measured in half-diagonals of the frame, so it looks the same at any render scale.

  ```json
  {
    "id": 2,
    "type": "lens_distortion",
    "params": { "k1": 0.15, "chromatic_aberration": 0.004 },
    "in": { "source": 1 }
  }
  ```

- 85de8f3: `material_3d` gets an `alpha_mode` of `mask`, with an `alpha_cutoff`, so a cut-out card can be an `image_plane_3d` instead of a glTF model. A masked surface draws with the opaque objects and writes depth, so planes that cross draw in the right order, discards the texels whose alpha is below the cutoff and shows the rest at full opacity. It casts shadows shaped by the cut-out, as a glTF `MASK` material does, and works on every object that takes a material. `shadow_catcher` can't be masked, and a document that sets both fails `check`.

  ```json
  {
    "id": 3,
    "type": "material_3d",
    "params": { "unlit": true, "double_sided": true, "alpha_mode": "mask" }
  }
  ```

- ba22c38: `text_width(node(id))` and `text_height(node(id))` measure a `text_2d` node as well as a `text` node, so a box or rule can be sized to a `text_2d` by reference. The string forms take the text's `line_height` in pixels as an eighth argument, after `letter_spacing`, where 0 is 1.2 × the font size, so `=text_height('Two lines\nof text', 40, 0, 'Inter', 400, 'normal', 0, 60)` measures lines 60 pixels apart. `textWidth` and `textHeight` in `@lumiscia/lumen-shared` take the same argument.
- 7c97d81: `text_width` and `text_height` take a string's `font_weight`, `font_style` and `letter_spacing` as optional arguments after `font_family`, and measure the face, variation axes and spacing a `text` node with the same params draws, so `=text_width('Sale', 64, 0, 'Inter', 900, 'italic')` measures bold italic Inter instead of the regular face. A `font_style` other than `'normal'`, `'italic'` or `'oblique'` is an error. `textWidth` and `textHeight` in `@lumiscia/lumen-shared` take the same arguments. `text_width(node(id))` still measures a text node with all its params, `font_features` included.
- be3e0b9: `merge_2d` takes an optional `clip` geometry: everything it holds, strokes and shadows included, shows only where a fill of that geometry would cover, measured in the same `render_2d` pass, so a reveal wipe or a window no longer needs a second `render_2d` and a `merge` mask. `clip_invert` cuts the geometry's shape out instead. The clip is laid out in the merge's own pixels, so the merge's transform moves it with the drawings, and clips of nested merges multiply. A moving clip makes the drawing redraw each frame; a still one keeps it static.
- 3243c24: `merge_3d` gets a `visible` param. While it is false the merge and everything wired into it is out of the scene, objects, lights and cameras alike, and nothing reached only through it is evaluated, drawn or decoded. It takes an expression, so one `render_3d` can hold several shots and show each over its own frames.

  ```json
  { "id": 4, "type": "merge_3d", "params": { "visible": "=frame >= 108 && frame < 203" } }
  ```

- fa4b15f: `model_3d` takes a `material_3d` in a new `material` input, as the other 3D objects do. Wired, it shades every primitive in place of the file's materials, so one model can draw unlit, tinted or as a shadow catcher without a second `.glb`. With `material_keep_color` on, the model keeps its own base colours, base colour textures and vertex colours, and takes everything else, such as `unlit`, `opacity` and the shadow flags, from the wired material: the way to draw a model flat without losing its colours. Unwired, the file's materials render as before.

  ```json
  {
    "id": 3,
    "type": "model_3d",
    "params": { "source": "chair.glb", "material_keep_color": true },
    "in": { "material": 6 }
  }
  ```

- 3874e04: `model_3d` renders glTF `KHR_materials_sheen` (sheen colour, roughness and their maps, with the Charlie distribution and the spec's albedo scaling), so cloth and velvet brighten toward their edges. Materials without sheen cost nothing extra. A new `variant` param picks one of the file's `KHR_materials_variants`; empty shows the default materials, and a name the file lacks shows the defaults with a `scene.model_variant_unknown` warning listing the names it has.

  ```ts
  n.model_3d({ source: "chair.glb", variant: "Peacock Velvet" });
  ```

- 9ef7811: A node kind can name outputs beside its default `output`, and a connection reads one with `from_port`. `render_3d` names `color`, `depth` and `normal`: one `render_3d` draws every output something reads in one walk of the scene, so colour and depth no longer take two nodes, and a `from_port` the source doesn't have fails with `connection.invalid_from_port`, naming the outputs it has. An omitted `from_port` reads `output` as before. Definitions list each kind's outputs under `x-lumen-outputs`, and `@lumiscia/lumen-types` exports `nodeNamedOutputs`, each kind's outputs beside `output`. In the SDK, a node value or `addNode` reference of a kind that names outputs has an `out` holding each of them, typed so a port takes only an output of the kind it reads; `out` never reaches the composition's JSON:

  ```ts
  const render = n.render_3d({ scene, depth_near: 3, depth_far: 20 });
  n.merge({ base: render.out.color, mask: render.out.depth, mask_mode: "luma" });
  const { normal } = composition.addNode(render).out;
  ```

- 1a09a14: `render_3d` has a `matte` output that selects objects after rendering, so keeping lettering sharp under a blur or grading one object no longer takes a second render and a difference of the two. Scene sources and `merge_3d`, `instance_3d` and `particles_3d` take a `matte` name, the innermost winning, and `render_3d`'s `mattes` lists up to four names, one for each of the output's red, green, blue and alpha channels. A channel holds the visible coverage of its objects, composited like colour: a surface covers by its alpha, and one in front hides what is behind by its own. The matte is drawn in the colour's draw and averaged down with it by `supersample`, so its edges line up with the colour's. `merge` takes `mask_mode` `red`, `green` and `blue` to read one channel:

  ```ts
  const render = n.render_3d({ scene, mattes: ["title"] });
  const { color, matte } = render.out;
  n.merge({
    base: n.blur({ source: color, radius: 12 }),
    overlay: color,
    mask: matte,
    mask_mode: "red",
  });
  ```

- b56828a: The browser preview is one package. `@lumiscia/lumen-bindings` is gone, and `@lumiscia/lumen-preview` now ships the wasm renderer in both builds, its worker, the audio worker and worklet, and the runtime manifests. Each import keeps its subpath, so only the package name changes, and `@lumiscia/lumen-react` and `@lumiscia/lumen-svelte` no longer depend on a second package. With Vite 6 or 7, exclude only `@lumiscia/lumen-preview` from `optimizeDeps`. `@lumiscia/lumen-preview/worker-host` is no longer exported.

  | Before                                                                                                  | After                                               |
  | ------------------------------------------------------------------------------------------------------- | --------------------------------------------------- |
  | `@lumiscia/lumen-bindings`                                                                              | `@lumiscia/lumen-preview/bindings`                  |
  | `@lumiscia/lumen-bindings/node`, `/urls`, `/urls-2d`                                                    | `@lumiscia/lumen-preview/node`, `/urls`, `/urls-2d` |
  | `@lumiscia/lumen-bindings/wasm`, `/wasm-2d`, `/worker`, `/worker-2d`, `/audio-worker`, `/audio-worklet` | the same subpaths of `@lumiscia/lumen-preview`      |

- d8bd61e: The params that only ever took a solid colour now take a plain colour instead of a paint: `shadow`'s `color`, `halftone`'s and `ordered_dither`'s `ink` and `paper`, `chroma_key`'s `key_color`, `glow`'s `tint`, a `shadow_2d` shadow's `color`, `material_3d`'s and `light_3d`'s `color`, `render_3d`'s `fog_color` and `instance_3d`'s `tint`. They accept the same values as before (`[r, g, b]`, `[r, g, b, a]`, `#rrggbb`, `#rrggbbaa` and a colour expression) and render the same. A gradient there is now an invalid type that `check` reports at the param, as for any other colour, where the 2D ones used to pass `check` and fail only when the frame rendered. The schema and the TypeScript types say so: these params are `ExpressionValue<Color>`, not `ExpressionValue<Paint>`. A literal one can also be read by another node's expression with `node(id, "param")`.
- 91c6360: Two looks that needed hand-written shaders are now nodes. `posterize` quantizes each channel to `levels` steps in sRGB, or with `mode: "palette"` gives each pixel the colour of a 2 to 16 colour `colors` list whose brightness band it falls in, with an optional Bayer `dither` that holds still when the source moves. `pixel_sort` sorts runs of pixels along rows or columns by `luma`, `hue` or `saturation`, within a `low` to `high` band, in segments of at most `max_length` pixels (up to 1024) so the cost stays bounded.

  ```json
  {
    "type": "posterize",
    "params": {
      "mode": "palette",
      "colors": [
        [8, 8, 8, 255],
        [191, 20, 20, 255],
        [201, 209, 214, 255]
      ]
    }
  }
  ```

- 67fa768: `LumenPreviewSession` has `check`, `evaluate` and `mediaDependencies`, which run the bindings' functions of the same names in the preview's worker, so a page that already shows a preview doesn't load a second copy of the wasm on the main thread to call them. Each takes a composition as the session's `composition` input does, with the same other arguments as the bindings' function, and resolves with the same result. They work as soon as the worker is ready, need no composition loaded and leave what the preview shows alone; a call still pending when the session is disposed rejects with an `AbortError`. The 2D build's worker answers them too:

  ```ts
  const session = mountPreview(document.body, { preview, composition, runtime });
  const diagnostics = await session.check(draft, ["Inter"]);
  const opacity = await session.evaluate(draft, { node: 4, param: "opacity", frame: 30 });
  const { media } = await session.mediaDependencies(draft);
  ```

- e48fb98: `range: { in, out }` is now `range: { start, end }`: a preview's playback range, and the `range` prop of the React and Svelte players, name their frames `start` and `end`, so the fields no longer use a JavaScript keyword. The meaning is unchanged: frames, with `end` exclusive, so `{ start: 30, end: 90 }` plays frames 30 to 89. The errors and warnings for a range that can't be used name `range.start` and `range.end`.
- 164699b: **Breaking:** the raster `path` and `shape` nodes are removed, with their `repeat` param and its `Repeat` type. A composition that uses them fails `check` with `node.unknown_type`. Draw outlines with the drawing nodes instead: an outline node, a style node for each fill and stroke, and a `render_2d` that rasterizes them in one pass. Every param has a counterpart:

  | `path` / `shape`                                              | Drawing nodes                                                                                                                                                                                                                                                                                    |
  | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
  | `data`; `geometry_kind`, `width`, `height`, `border_radius`   | The same params on `path_2d`; on `shape_2d`                                                                                                                                                                                                                                                      |
  | `position`, `scale`, `rotation`, `anchor`                     | The same params on `path_2d` or `shape_2d`, or on a `merge_2d` to place several drawings together                                                                                                                                                                                                |
  | `fill_enabled`, `fill_paint`                                  | A `fill_2d` of the outline, with `paint`                                                                                                                                                                                                                                                         |
  | `stroke_enabled`, `stroke_paint`, `stroke_width`              | A `stroke_2d` of the outline, with `paint` and `width`                                                                                                                                                                                                                                           |
  | `trim_start`, `trim_end`, `stroke_dash`, `stroke_dash_offset` | `trim_start`, `trim_end`, `dash` and `dash_offset` on `stroke_2d`                                                                                                                                                                                                                                |
  | `offset`                                                      | An `offset_2d` between the outline and its `fill_2d`                                                                                                                                                                                                                                             |
  | `feather`, `edge_antialias`                                   | `feather` and `edge_antialias` on `fill_2d`. Strokes are always antialiased                                                                                                                                                                                                                      |
  | `opacity`                                                     | An `opacity` node after the `render_2d`. `opacity` on each `fill_2d` and `stroke_2d` looks the same only where they don't overlap: where a fill and its stroke overlap, both fade and the overlap shows through more                                                                             |
  | `motion_blur`                                                 | A `motion_blur` node around the `render_2d`                                                                                                                                                                                                                                                      |
  | `repeat`                                                      | An `instance_2d` between the styles and `render_2d`, whose `position`, `scale`, `rotation` and `opacity` read `instance`. Its copies turn and scale about `anchor`, measured from the drawing's origin, so set `anchor` to the outline's `position` plus its `anchor` to turn each copy in place |
  | The node's raster output                                      | The `render_2d`'s output, which goes wherever the node's did                                                                                                                                                                                                                                     |

  A filled and stroked rectangle:

  ```json
  {
    "id": 1,
    "type": "shape",
    "params": {
      "width": 40,
      "height": 24,
      "position": [8, 8],
      "fill_paint": "#ff6a00",
      "stroke_enabled": true,
      "stroke_width": 2,
      "stroke_paint": "#ffffff"
    }
  }
  ```

  is now

  ```json
  { "id": 10, "type": "shape_2d", "params": { "width": 40, "height": 24, "position": [8, 8] } },
  { "id": 11, "type": "fill_2d", "params": { "paint": "#ff6a00" }, "in": { "geometry": 10 } },
  { "id": 12, "type": "stroke_2d", "params": { "paint": "#ffffff", "width": 2 }, "in": { "geometry": 10 } },
  { "id": 13, "type": "merge_2d", "in": { "drawings": [11, 12] } },
  { "id": 1, "type": "render_2d", "in": { "drawing": 13 } }
  ```

- 67e6620: `render_2d` takes a `motion_blur` shutter angle in degrees, centred on the frame, and blurs each drawable that moves within the shutter in its one pass, without rendering the drawing again per sample. Only where a drawable is placed blurs: the `position`, `scale`, `rotation` and `anchor` of its geometry node and of the `merge_2d` and `instance_2d` nodes around it. Its outline, paint and opacity are taken at the frame, so an animated path, trim, dash or text content, or a fade, stays sharp; a `motion_blur` node around the `render_2d` blurs those too, and turns the `render_2d`'s own blur off while it samples. A shape's fill and stroke blur together, and a drawing that doesn't move renders as before.

  ```ts
  n.render_2d({ drawing, motion_blur: 180 });
  ```

- 264dd8b: `render_3d` gets `light` and `albedo` outputs beside `color`, `depth`, `normal` and `matte`, and as choices of its `output` param. `light` holds the direct light reaching each surface, in linear light and not tone mapped: each light's colour times its intensity times the cosine to the surface, times what its shadows let through, summed. `albedo` holds each surface's base colour before lighting, with its textures and vertex colours. Both are drawn from the same walk of the scene as the other outputs, cost nothing when nothing reads them, and hold the nearest surface at each pixel's centre as `depth` and `normal` do. A shader can pick a colour by the material and step it by how lit the pixel is, cast shadows included, from one render:

  ```ts
  const render = n.render_3d({ scene });
  n.wgsl_shader({ source: [render.out.albedo, render.out.light], shader: palette });
  ```

- 0b72127: `render.completed` is now `render.succeeded`: the render socket, `GET /renders/{id}/socket`, names its success event as the webhook and the render's `succeeded` status do. `lumen-server` sends `render.succeeded`, `lumen-server-api`'s `RenderEvent::Completed` is `RenderEvent::Succeeded`, `@lumiscia/lumen-types`' `RenderEvent` and `RenderEventType` say `render.succeeded`, and `waitForRender` in `@lumiscia/lumen-sdk` reads it. An SDK on this release that hears `render.completed` from an older server ignores the event and learns of the success from its next read of the render.
- 0b909ab: The Rust render library (`lumen_engine::render`) has a new function, `render_project_to_path`, that renders a composition straight to a file and returns the output's `OutputFormat`, so a long video, a ProRes file or a large image sequence is never held in memory. The file is written beside the destination and renamed onto it once complete, so a failed or cancelled render leaves no file and keeps any earlier one. `render_project` and `RenderedOutput` are unchanged: `render_project` still returns the output's bytes.
- eb1392a: Hosts that build an editor on the Rust engine can ask where each `render_3d` places its scene on a frame, and draw it from a camera of their own without editing the composition. `GpuCompositionRenderer::set_scene_capture` makes every recorded frame report a `SceneCapture` per `render_3d`, with each drawn object's node, world matrix and world bounds, and every camera the scene holds, the first being the one it renders through. `set_camera_override` draws every `render_3d` through a given camera instead, with no recompile. While either is on, no output is kept from earlier frames, so each frame is placed again.

  ```rust
  renderer.set_scene_capture(true);
  renderer.set_camera_override(Some(SceneCamera {
      world: look_at_matrix, // camera to world, 16 floats, column-major
      projection: CameraProjection::Perspective { fov_y_degrees: 50.0, near: 0.1, far: 100.0 },
  }));
  let frame = renderer.render(&composition, 0.0, &media, RenderTarget::Owned)?;
  for capture in renderer.take_scene_captures() {
      for object in capture.objects {
          println!("{:?} spans {:?}..{:?}", object.node, object.bounds.min, object.bounds.max);
      }
  }
  ```

- 168c761: A template in `compositions` can output a 3D scene, so one rig, such as a glyph card or a camera rig, is written once and placed many times with its own props. A template whose `media_output` reads a scene, such as a `merge_3d`, makes every `clip` playing it a scene node for a `merge_3d`'s `objects` or a `render_3d`'s `scene`. Each clip's props and timing apply as they do for an image template, instances share the meshes and textures that come out the same, `matte` names inside the template apply, and a scene capture reports each instance's objects with the template and clips they are in. Wiring a scene template's clip into a raster input, or an image template's into a scene input, fails `check` with an error naming the template and both kinds. In TypeScript, `defineComposition` makes a scene template when `build` returns a scene, and its `clip()` fits scene inputs only.

  ```ts
  const glyphCard = defineComposition({
    name: "glyph_card",
    props: { glyph: prop.string("A"), position: prop.vec3() },
    build: (_, p) =>
      n.merge_3d({
        position: p.position,
        objects: [n.shape_3d(), n.text_3d({ content: p.glyph })],
      }),
  });

  n.render_3d({
    scene: n.merge_3d({
      objects: [
        glyphCard.clip({ props: { glyph: "L", position: [-1.5, 0, 0] } }),
        glyphCard.clip({ props: { glyph: "U", position: [1.5, 0, 0] } }),
      ],
    }),
  });
  ```

- ba62889: New `sharpen` node: an unsharp mask. It adds back `amount` times the difference between each pixel's luminance and that of a copy blurred by `radius`, ignoring contrast under `threshold`. The result is held to the range of the pixel's 3×3 neighbours, so hard edges get no halos, and the change is added equally to red, green and blue, so there are no colour fringes.

  ```ts
  nodes.sharpen({ amount: 1.5, radius: 2, threshold: 0.02, source: photo });
  ```

- 65259e0: `keyframes` has a `smooth` easing: the curve passes through every key with continuous speed, taking each key's slope from its neighbours, so a path through a few keys no longer kinks at each one. It works for numbers, vec2, vec3 and colours, doesn't overshoot between keys, and mixes with other easings. The SDK's `sampledKeys` samples a function every few frames into a `smooth` track instead of one key per frame.

  ```ts
  sampledKeys((f) => [Math.sin(f / 20) * 100, Math.cos(f / 20) * 100], {
    start: 0,
    end: 120,
    step: 5,
  });
  // =keyframes(frame, 'smooth', key(0, vec2(0, 100)), key(5, vec2(24.7404, 96.89124)), ...)
  ```

- da68259: `stroke_2d` takes a `cap` (`"round"`, `"butt"` or `"square"`), a `join` (`"round"`, `"miter"` or `"bevel"`) and a `miter_limit`, 4 by default as in SVG. They apply to a path's stroke, text's included: the cap ends open contours, the trim and both ends of every dash, so a 4 px dash with butt caps inks 4 px, and a miter join keeps a corner sharp until the miter would reach past the limit, where it bevels. Round caps and joins stay the default and draw as before. A shape's stroke keeps its round corners, and a stroke of an `offset_2d` outline keeps its round joins.

  ```ts
  n.stroke_2d({ geometry, paint: "#ffffff", width: 12, dash: [4, 36], cap: "butt", join: "miter" });
  ```

- 19a823a: `switch_2d` picks one of several drawings by its `selected_layer` index, as `switch` does for rasters, and draws nothing for an index out of range. Variants of an outline that change every few frames, such as "boiling" line work, can now be switched inside one `render_2d`, beside the fills, shadows and text around them, instead of in a `render_2d` and a raster `switch` per variant. Only the selected drawing is evaluated.
- 161c574: Text can enter the 2D drawing nodes. A new `text_2d` node outputs its glyphs' outlines as `geometry`, shaped as a `text` node with the same font, size and layout shapes them, so one title can feed a `fill_2d`, a `stroke_2d`, an `offset_2d` ring and a `shadow_2d` at once and draw in the same `render_2d` pass as the shapes around it, and `extrude_3d` and `lathe_3d` take it like a `path_2d`. Overlapping contours, as in variable fonts, fill as one, and the text is shaped again only when its text, font or layout change.

  ```json
  { "id": 1, "type": "text_2d", "params": { "content": "Lumen", "font_size": 240, "position": [960, 540], "alignment_horizontal": "center", "alignment_vertical": "middle" } },
  { "id": 2, "type": "fill_2d", "params": { "paint": "#ffffff" }, "in": { "geometry": 1 } },
  { "id": 3, "type": "stroke_2d", "params": { "paint": "#ee5b24", "width": 6 }, "in": { "geometry": 1 } }
  ```

- cdf0fd2: `alignment_horizontal` now aligns text without a `max_width`, and the `text` node places the point its alignment names at `position` as `text_2d` and `text_3d` do. Centered or right-aligned lines with no `max_width` used to start at the same x; they now align within the widest line. A `text` node's `position` was always its box's left edge; with `"center"` or `"right"` it is now the box's centre or right edge, the box being `max_width` wide, or as wide as the widest line when `max_width` is 0. A `text` node that centres or right-aligns within a `max_width` moves its `position` to the centre or right edge of that width to keep its place.
- fbab827: `alignment_vertical` of `text`, `text_2d` and `text_3d` takes `baseline`, which puts the node's `position` on the first line's baseline. Texts in different fonts at the same position now stand on one baseline, where `top` puts it at a different depth for each font's metrics.

  ```json
  {
    "type": "text_2d",
    "params": {
      "content": "Hello",
      "font_family": "Inter",
      "position": [40, 300],
      "alignment_vertical": "baseline"
    }
  }
  ```

- c3eff25: `Mp4Render` is now `VideoRender`: in the `lumen-engine` crate, the type that opens and runs a video render by hand is named for what it renders, an MP4, MOV or WebM. Its methods are unchanged, so replace the name where you import and open it.
- 925df03: A `wgsl_shader` no longer needs a `source`. With none, the shader runs over the composition's canvas, `input0` reads as transparent, and `lumen.resolution` is the canvas size in device pixels, so a procedural background or pattern no longer needs a `background` wired in only to size it:

  ```json
  { "id": 0, "type": "wgsl_shader", "params": { "shader": "shader:gen", "uniforms": {} } }
  ```

- 5278620: A `wgsl_shader` uniform field can be a fixed-size array, `array<vec3<f32>, N>` or `array<vec4<f32>, N>`, so a shader can loop over a list of boxes, bars or markers instead of declaring one field per item. Its value is a list of at most `N` elements, each a list of components, a `#rrggbb` colour or an `=expression`, and elements left out are zero. WGSL's uniform layout gives array elements a 16-byte stride, so only `vec3` and `vec4` elements are accepted; an array of scalars or `vec2` fails with a message to pack them into a `vec4`. In the SDK, `WgslUniformType` takes the array form and `.node()` checks each element against its type:

  ```ts
  const boxes = wgslShader({ uniforms: { boxes: "array<vec4<f32>, 4>" }, shader });
  boxes.node({ boxes: [[1, 0, 0, 1], "#00ff00", [frame.div(30), 0, 1, 1]] });
  ```

### Patch Changes

- 035f777: Binding a frame no longer copies every text node's glyph instances into a list that only the engine's own tests read, so frames with a lot of text allocate less: about 1.1 MB less per frame for 200 text nodes of 36 glyphs.
- 5e2f0fd: `clamp(x, lo, hi)` no longer fails the render when its bounds cross, even by rounding. It is now `min(max(x, lo), hi)` for every input, so crossed bounds give `hi`.
- 58d242d: **Rust API:** `ModelResolver`, `EnvironmentResolver` and `LutResolver` are replaced by one trait, `FileResolver`, whose `data` returns the file's bytes as a `Cow<'_, [u8]>`. `MediaResolver::Model`, `Environment` and `Lut` each hold a `Box<dyn FileResolver>`. Typed access to a file kind goes through the new markers `ModelFile`, `EnvironmentFile` and `LutFile`, as in `resolve_as::<ModelFile>(store, source)`, and `ResolverKind` names the resolver it returns as `ResolverKind::Resolver`. A resolver that keeps a file's bytes lends them without copying, which the browser preview now does instead of cloning each model, environment map or LUT file when the engine reads it; one that reads the file on each call returns the bytes it read, as before.
- 02a5dda: Uploading new glyphs to the GPU takes less time each frame. Marking a frame's glyph uploads as written now visits only the glyphs placed that frame, instead of every glyph in the atlas.
- 14494e2: Text with more distinct glyphs than the glyph atlas holds renders faster. When the atlas is full, among glyphs last used in the same frame the most recently placed one is evicted first, so a set of glyphs a little larger than the atlas keeps evicting the same few instead of glyphs needed later in the frame. Just past the limit, preparing a frame's text takes a third to a half less time.
- ebe14d9: `wgsl_shader` integer uniforms accept numbers a rounding error away from a whole number, such as an expression giving 2.9999999999999996 for a `u32`.
- ec9bd41: A masked material (glTF `alphaMode: MASK`) hides nothing behind the texels it cuts out on every GPU. On Metal, the cut-out fragments still wrote depth, so objects drawn after them, including every blended object such as an `image_plane_3d` behind, were hidden across the whole card. Masked draws now write their depth from the shader, as do depth and normal outputs, and other draws keep their early depth test.
- e9f47de: A `text_2d` whose text, font and size stay the same no longer has its outlines binned again on every frame it moves. `render_2d` now keeps them when only the placement changes: the text's own `position`, or a moving `merge_2d` above it. For one line of text, bind time per frame drops from about 0.4 ms to about 0.1 ms, about twice a moving `shape_2d`. A `path_2d` that doesn't read the frame keeps its outline under a moving `merge_2d` in the same way. A path or text that crosses the canvas edge is still binned again on each frame it moves.
- a44f0bb: The browser build is smaller: it links one copy of the font-reading crates instead of two, which takes about 24 KB off each brotli-compressed file (1,900,844 to 1,877,089 bytes for the full build, 1,430,044 to 1,406,406 for the 2D build).
- bc11d52: The browser preview works out which video frames to keep cached once per uploaded video frame instead of twice, so `setVideoFrame` and `setVideoFrameYuv` take about half the CPU time they did on a large composition with several videos.
- 5f6f2bb: `render_2d` draws the copies of an `instance_2d`, and a `merge_2d` that places one drawing at several positions, from one shared drawable and a small record per copy, instead of a full drawable per copy. At 1000 moving copies of a star, binding a frame takes about a third less CPU time and the GPU about a quarter less time. Drawings look exactly as before.
- f460ae4: `lumen-server` keeps each finished render as a file on disk instead of in memory, and streams it from `GET /renders/{id}/artifact` with the same status codes and headers as before (`content-type`, `content-length`, `content-disposition`). The files live in a `lumen-server-renders-<random>` directory the server creates in the system temporary directory at startup. A render's file is deleted when the render is evicted past `--retained-renders`, and on `SIGTERM` or Ctrl-C the server cancels its running renders and deletes the directory. A 622 MB render took the server's peak memory to about 676 MiB before and about 170 MiB now. In the server crate, `Artifact` holds `file: Arc<ArtifactFile>` in place of `bytes`, `ArtifactFile` is new, `CompletedRender` holds `file: ArtifactFile` in place of `bytes`, and `RenderJob` has a new `destination` field, the path `execute_render_job` writes the render to with `render_project_to_path`.
- 2a39ffe: Drop `draco-core`'s `legacy_bitstream_decode` feature from `lumen-engine-3d`, reducing the full browser WebAssembly binary by 32.6 KB raw (~7.1 KB brotli-11). Standard glTF 2.0 `KHR_draco_mesh_compression` 2.2+ models using EdgeBreaker standard (type 0) or valence (type 2) traversal are unaffected; pre-2.2 (pre-2018) Draco bitstreams and EdgeBreaker predictive traversal (type 1, regardless of bitstream version) are no longer decoded.
- 6894dfc: The browser bindings reserve 16 MiB of WebAssembly linear memory at startup instead of 128 MiB, growing on demand up to the existing 2 GiB ceiling. Typical compositions stay at 16 MiB during checks (larger inputs grow on demand), and playback uses less memory up front without slowing down.
- 45686b7: Replace `tracing-subscriber` and `wasm-tracing` in the browser WebAssembly crate with a minimal console subscriber, reducing both browser WebAssembly binaries by 34 KB raw (~10–11 KB brotli-11) while keeping all runtime `setLogLevel` levels (`off`, `error`, `warn`, `info`, `debug`, `trace`). Browser console output now prints plain `[LEVEL target] message key=value` lines without `wasm-tracing`'s collapsible span groups.
- 64b5433: Gate the 13 3D `NodeKind` variants and their `ParamType` / JSON evaluation / scope-check code behind `#[cfg(feature = "3d")]`, reducing the 2D browser WebAssembly binary (`lumen_wasm_2d_bg.wasm`) by 244.8 KB raw (~28.8 KB brotli-11) while keeping `node.unsupported` diagnostics unchanged when a 3D node appears in a 2D composition.
- 11560da: Scale glyph outlines directly with unhinted `skrifa` and `zeno` instead of going through `cosmic_text::SwashCache` and `swash`, removing unused font-autohinting and duplicate scaler code from the browser WebAssembly binaries (-240 KB raw / -66 KB brotli-11 full; -129 KB raw / -18 KB brotli-11 2D) with no visual or API changes.
- d075521: Eliminate redundant `core::slice::sort` and `BTreeMap::from_iter` instantiations across `lumen-engine`, `lumen-text`, and `lumen-macros`, reducing the browser WebAssembly binaries by 191 KB raw (~21 KB brotli-11 full, ~19.5 KB brotli-11 2D) with no behavioral changes.
- 287adbd: Share one `zeno` glyph rasterizer instantiation between `lumen-text` and `swash`, reducing the browser WebAssembly binaries by 133 KB raw (~11 KB brotli-11 full, ~12 KB brotli-11 2D) with no visual or API changes.
- Updated dependencies [200c27c]
- Updated dependencies [693de4b]
- Updated dependencies [6c0fa5d]
- Updated dependencies [bd3fc4a]
- Updated dependencies [58f9222]
- Updated dependencies [791d61e]
- Updated dependencies [15936cc]
- Updated dependencies [2cd2491]
- Updated dependencies [784a824]
- Updated dependencies [232a3b5]
- Updated dependencies [779c891]
- Updated dependencies [50aad09]
- Updated dependencies [6f4e5c0]
- Updated dependencies [571d0d7]
- Updated dependencies [87d094e]
- Updated dependencies [ee4c6bf]
- Updated dependencies [85de8f3]
- Updated dependencies [ba22c38]
- Updated dependencies [7c97d81]
- Updated dependencies [be3e0b9]
- Updated dependencies [3243c24]
- Updated dependencies [fa4b15f]
- Updated dependencies [3874e04]
- Updated dependencies [9ef7811]
- Updated dependencies [1a09a14]
- Updated dependencies [d8bd61e]
- Updated dependencies [91c6360]
- Updated dependencies [164699b]
- Updated dependencies [67e6620]
- Updated dependencies [264dd8b]
- Updated dependencies [0b72127]
- Updated dependencies [168c761]
- Updated dependencies [d38dccb]
- Updated dependencies [ba62889]
- Updated dependencies [65259e0]
- Updated dependencies [da68259]
- Updated dependencies [19a823a]
- Updated dependencies [161c574]
- Updated dependencies [cdf0fd2]
- Updated dependencies [fbab827]
- Updated dependencies [925df03]
- Updated dependencies [5278620]
  - @lumiscia/lumen-types@0.7.0-beta.0

## 0.6.0

### Minor Changes

- fe4bf15: Render at a fraction of the composition's size. A render scale above 0 (1 by default, and above 1 too) makes frames `ceil(width * scale)` by `ceil(height * scale)` and look like the full render scaled, with every raster along the way that much smaller, so a preview or a draft render costs less. Lengths in params stay in composition pixels and expressions still see the composition's size: blurs scale their spread, text keeps its line breaks, images are reduced to the scale on load, `render_3d` sizes scale with `supersample` on top, and 3D world units don't change. A `wgsl_shader` sees the scaled size in `lumen.resolution` and the scale in the new `lumen.render_scale`.

  ```sh
  lumen render film.json -o draft.mp4 --scale 0.5
  ```

  In the preview, `renderScale` is a session input and `setRenderScale` changes it without reloading the composition. The canvas follows the scaled size, and the scale is kept across loads. The renderer's `outputWidth` and `outputHeight` give the size of rendered frames.

  ```ts
  session.setRenderScale(0.5);
  ```

- 8ef4ee5: Audio clips fade, volumes animate, and templates carry their own sound.

  - A track's or clip's `volume` takes an `=expression` as well as a number, evaluated in the time of the composition the audio is in: `frame`, `time`, `fps`, `width`, `height` and, inside a template, props. Gains are evaluated every 512 samples and move linearly in between, so they never step. A volume expression that reads a node, a glyph or text, or a prop the template doesn't declare, fails the check with `audio.invalid`; a value below 0 plays as silence.
  - Clips take `fade_in_ms` and `fade_out_ms`, which fade from and to silence at the clip's start and end on an equal-power curve. Fades longer than a short clip multiply where they overlap.
  - A template in `compositions` can have its own `audio`. It plays wherever a `clip` that reaches the output plays the template, at the clip's start, duration, offset, speed and end, as its frames do, through nested clips. Speed resamples, so pitch follows it; past a `hold` window the audio is silent. A `switch` plays only its selected layer's audio, and a `time_remap` plays its source's audio at the remapped time, silent where that time holds or runs backwards.
  - Audio planning is bounded. The root and each template may hold at most 512 audio tracks and 8192 audio clips, and clips that play templates with sound more than 4096 times in all, counting the clips inside the templates they play, fail the check with `audio.invalid`; planning an interval only looks at the clips that overlap it. While rendering or previewing, a 512-sample interval may be inside at most 1024 clips and time remaps (a loop may restart at most 32 times in it) and sound at most 1024 clips, one planning call (the server mixes 30 s at a time) returns at most 500,000 segments, and the preview's plan of the whole timeline covers at most about 3 hours and 200,000 segments; past a limit the render or the preview load fails with the new `audio.limit` code.
  - A prop a clip sets by expression moves a gain smoothly, as the gain's own expression does. Nested audio keeps sounding after a parent loop restarts, including under a `switch` or another loop, and a looping `time_remap` no longer silences the 512 samples around its wrap, whatever its loop bounds.
  - The builder's `addAudio` takes `fadeIn` and `fadeOut` in seconds and `gain` as a number or an `Expr<number>`, `addAudioTrack` takes an `Expr<number>` gain, and `defineComposition` keeps the audio its `build` adds.

  ```json
  {
    "compositions": {
      "whoosh": {
        "timeline": { "fps": 30, "duration_frames": 30 },
        "props": { "level": { "type": "number", "default": 1 } },
        "audio": {
          "tracks": [{ "id": "main" }],
          "clips": [
            {
              "id": "a",
              "source_id": "whoosh.wav",
              "track_id": "main",
              "start_ms": 0,
              "duration_ms": 500,
              "fade_out_ms": 100,
              "volume": "=prop('level')"
            }
          ]
        },
        "nodes": [
          { "id": 1, "type": "background" },
          { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
      }
    },
    "audio": {
      "tracks": [{ "id": "music", "volume": "=if(time >= 2 && time < 6, 0.25, 1)" }],
      "clips": [
        {
          "id": "bed",
          "source_id": "music.mp3",
          "track_id": "music",
          "start_ms": 0,
          "duration_ms": 10000,
          "fade_in_ms": 1000,
          "fade_out_ms": 1000
        }
      ]
    }
  }
  ```

  The browser preview plays the same mix: the engine plans it and the preview's audio worker plays the plan.

  Breaking changes:

  - `audioTimeline()` on the preview's wasm controller (`LumenPreviewControllerBinding` in `@lumiscia/lumen-preview/advanced`) returns the engine's audio plan, `{ voices, segments, durationFrames, fps }`, instead of the parsed tracks and clips. The preview's audio engine is internal and takes the plan itself; only a custom host that reads `audioTimeline()` is affected.
  - The generated `AudioClip` and `AudioTrack` types have `volume: ExpressionValue<number>`, and the root `audio` is the new `AudioTimeline` type.
  - In Rust, `AudioMixer::new` takes the `Composition` instead of its timeline, and `mix_range` takes `&mut self` and fails with a `LumenError`. `AudioTrack::volume` and `AudioClip::volume` are an `AudioGain`, and `CompositionTemplate` has an `audio` field. Use `Composition::has_audio` to ask whether a render has sound.

- 97c7016: **Breaking: `color_grade` has one LUT scale, and its inline LUT is the `lut` param.** `color_grade` also reads 3D `.cube` LUTs from files with the new `lut_source` param.

  - The inline 1D LUT, which was `lut_source`, is now `lut` (`"rgb1d:0,0,0;0.2,0.1,0.3;1,1,1"` or `"identity"`). Rename the param in existing compositions.
  - Its scale is 0 to 1. The engine no longer guesses per value whether a number above 1 was meant as 0–255. A value outside 0..1 or not finite fails the render, naming `lut` and the value. **Migration:** divide a 0–255 LUT by 255 (`rgb1d: 0,0,0; 255,128,0` becomes `rgb1d: 0,0,0; 1,0.5,0`).
  - `lut_source` is now a media source, a path, `media` alias or `asset:<id>`, naming an Adobe/Resolve `.cube` file. It reads `TITLE`, `LUT_3D_SIZE`, `DOMAIN_MIN` and `DOMAIN_MAX`, comments and blank lines, and uploads the table as a 3D texture once per media identity. Lookups are trilinear, with the half-texel offset so the end points land on the first and last entries; `interpolation: "nearest"` takes the nearest entry. `strength` blends the graded colour as it does for `lut`. Table values outside 0..1 are kept.
  - The lookup is in the sRGB-encoded domain on straight colour: the colour is unpremultiplied, encoded, clamped to 0..1, looked up, decoded and premultiplied again, and alpha is untouched.
  - A file is read as untrusted input: `LUT_3D_SIZE` up to 129, files up to 64 MiB, and a missing or wrong entry count, a non-finite or out-of-range number, a missing size line, and any other keyword (`LUT_1D_SIZE`, `LUT_3D_INPUT_RANGE`, ...) are errors that say which. 1D `.cube` tables are not supported.
  - Setting both `lut` and `lut_source` is an error. A literal `lut` that is out of range or malformed, both params set, and an inline LUT written in `lut_source` (as old compositions had it) are `node.invalid_param` diagnostics at the param when the composition is checked; an expression-valued param fails at render with the same message.

  **Rust API:** `AssetKind::Lut`, `Asset::Lut`, `MediaResolver::Lut`, the `LutResolver` trait and `MAX_LUT_BYTES` are new, and `#[media(lut)]` declares a param of that kind. A `MediaStore` that matches on `AssetKind` handles the new variant (a store with no LUTs answers `media.not_found`). `lumen_gpu::LayoutKind::Texture3d` binds a filterable 3D texture.

- 89568da: A node param is declared as a media source in one place, and a composition can list what it needs before it renders.

  A param struct marks a `String` param with `#[media(image, video)]`, `#[media(model)]` or `#[media(environment)]`, and `by = kind` names the enum param that picks among several kinds. `media_in.source`, `model_3d.source`, `render_3d.environment_map` and an audio clip's `source_id` are declared this way. Asset validation, the schema and the browser preview now read the declaration instead of each knowing which nodes take sources.

  `Composition::media_dependencies()` returns the distinct sources a composition's nodes and audio clips name as written, with the kinds each use reads and where it is used (node and param, or audio clip, inside a template too). A source an expression computes is listed as dynamic, and the font families text uses are listed apart from media. The browser bindings expose it as `mediaDependencies(compositionJson)`, typed as `MediaInventory` in `@lumiscia/lumen-types`.

  The generated schema gives each such param `x-lumen-media` (`{ "kinds": ["image", "video"], "selectedBy": "kind" }`), and `@lumiscia/lumen-types` exports the generated `nodeMediaSources` table (node kind → param → kinds) with `MediaSourceParam` and `MediaSourceKind`. The preview reads it to tell what a `media` entry holds.

  **Breaking for Rust:** `PropertyDef` has a `media` field, and the `Node` and `NodeParams` traits have a required `for_each_media_source`; hand-written implementations must add it (the `Node` and `Delegate` derives do). `lumen_engine::media::resolve_asset_of` accepts any of several kinds. `LumenPreviewBindings` has a required `mediaDependencies`, so a bindings object built by hand must add it. Compositions change in one way only: a name in `compositions` may be at most 256 bytes long; a longer one fails with `document.invalid`.

- 6528c7b: The browser preview draws `model_3d`. Pass each model's `.glb` file in `media`, under the name its `source` uses, as you would an image:

  ```ts
  const fox = composition.addNode({
    type: "model_3d",
    params: { source: "fox", animation: "Walk", scale: [0.01, 0.01, 0.01] },
  });
  // ...wire `fox` into a merge_3d or render_3d as usual.

  mountPreview(host, {
    preview,
    composition,
    media: { fox: "/models/fox.glb" },
    wasmUrl,
    workerUrl,
  });
  ```

  A name that a `model_3d` uses is read as a model, and so is a blob of type `model/gltf-binary`; a source that only an expression names needs `{ kind: "model", source }` when neither its name nor its blob's type says. An `asset:<id>` source is a `media` name like any other. A `model_3d` or `media_in` inside a `compositions` template now says what its `media` entry holds just as one at the root does, so an image a template reads no longer needs a `kind` either.

  Models load with the composition, as images do: the preview finishes loading, and draws its first frame, once every model has arrived, and until then keeps showing what it showed before. A model that can't be fetched fails the load with `load_failed`, naming the source. A file that isn't a model Lumen can read fails the load with the `media.*` code a render would give, before anything is drawn. A model left out of `media` is released, along with its GPU copy.

  The preview now parses the composition before it fetches any media, so a composition the engine rejects fails at once instead of after its media has loaded. A preview built without 3D support reports `node.unsupported` for a `model_3d` without fetching its file.

- a37b057: A model's animation clips and materials can be listed, so `animation` and `texture_material` no longer have to be guessed from an error.

  An uploaded model's media object has `kind: "model"` and a `metadata` listing them, read once when the upload completes and returned by `GET /media/:id`:

  ```json
  {
    "kind": "model",
    "metadata": {
      "animations": [
        { "index": 0, "name": "Walk", "duration": 0.7 },
        { "index": 1, "duration": 2 }
      ],
      "materials": [{ "index": 0, "name": "screen", "hasBaseColorTexture": false }],
      "cameras": []
    }
  }
  ```

  In the browser, `modelInfo` on the bindings reads a `.glb` and returns the same lists, throwing on a file a render could not read:

  ```ts
  const { modelInfo } = await createLumenBindings().preview();
  const { animations, materials } = modelInfo(new Uint8Array(await file.arrayBuffer()));
  ```

  `TemporaryMedia` has `kind` and `metadata` (`MediaKind`, `MediaMetadata`), `@lumiscia/lumen-types` has `LumenModelInfo`, and `uploadMedia` knows `.glb` file names. The error for an `animation` or `texture_material` the model lacks now lists at most 20 names, then how many more there are.

- 6487216: `@lumiscia/lumen-preview` exports only what an application embedding a preview needs. The media bridge, the audio engine and the controller plumbing are no longer public, and the bindings contract moves to a new `@lumiscia/lumen-preview/advanced` subpath.

  The root entry now exports:

  - `createLumenPreview`, `LumenPreviewContext`, `mountPreview`, `LumenPreviewSession`
  - the state and error types: `LumenPreviewState`, `LumenPreviewError`, `LumenPreviewErrorCode`, `LumenPreviewListener`, `LumenPreviewMediaState`, `LumenPreviewPatch`, `LumenPreviewTransport`
  - the option and input types: `LumenPreviewSessionOptions`, `LumenPreviewSessionInputs`, `LumenPreviewComposition`, `LumenPreviewMedia`, `LumenPreviewMediaEntry`, `LumenPreviewMediaKind`, `LumenPreviewFonts`, `LumenPreviewRange`, `LumenLogLevel`, `LumenAudioEngineOptions`
  - the callback types: `LumenPreviewStats`, `LumenPreviewStatsCallback`, `LumenPreviewTimeUpdate`, `LumenPreviewTimeUpdateCallback`
  - `MediaFailure`, the type of `LumenPreviewError.media`, re-exported from `@lumiscia/lumen-types`
  - the source types a `media` or `fonts` entry takes: `MediaSourceInput`, `BlobMediaSourceInput`, `BufferMediaSourceInput`, `UrlMediaSourceInput`

  `@lumiscia/lumen-preview/advanced` exports only types, the contract of a custom host built on `@lumiscia/lumen-preview/worker-host`: the bindings it supplies (`LumenBindings`, `LumenPreviewBindings`, `LumenPreviewControllerBinding`, `LumenMediaTarget`) and the types the worker's messages carry (`VideoSourceRegistration`, `PreviewClock`). The worker's `load` message carries `[source, entry]` pairs of the page's `media`, and the worker works out what to load. `@lumiscia/lumen-bindings` implements the bindings. Every type that appears in a signature of the root, `/advanced`, `./preview` or `./worker-host` can be imported from the root or `/advanced`, apart from types of `@lumiscia/lumen-types` and `mediabunny`.

  `LumenPreviewMediaEntry` now lists its `fps`, `formats` and `track` fields itself instead of extending `VideoSourceRegistration`; the shape is the same.

  Removed from the root entry:

  | Removed                                                                                                                                                                                                                                                                                                                                               | Where it went                      |
  | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
  | `LumenAudioEngine`, `defaultAudioWorkerUrl`, `defaultAudioWorkletUrl`, `AudioSourceRegistration`                                                                                                                                                                                                                                                      | Internal                           |
  | `createLumenPreviewRuntime`, `LumenPreviewRuntime`, `LumenPreviewController`, `resolveLumenPreviewBindings`, `LumenPreviewBindingSource` (and the controller's `registerImageSource`, `registerModelSource`, `registerVideoSource`, `registerVideoSourceBytes`, `loadVideoFrame`, `loadFrameRequirements` and `renderNowAsync`, which nothing called) | Removed                            |
  | `ImageSourceRegistration`, `VideoFrameMetadata`, `VideoFramePayload`, `VideoFramePixels`, `DecodedImageFrame`, `FrameRequirementsPayload`, `FrameRequirementsVideoPayload`, `LumenMediaBridgeOptions`, `NativeVideoFrameTarget`, `MediaRegistration`, `RegisteredImageSource`, `RegisteredModelSource`, `RegisteredVideoSource`                       | Internal                           |
  | `VideoSourceRegistration`, `LumenMediaTarget`                                                                                                                                                                                                                                                                                                         | `@lumiscia/lumen-preview/advanced` |
  | `LumenBindings`, `LumenPreviewBindings`, `LumenPreviewControllerBinding`                                                                                                                                                                                                                                                                              | `@lumiscia/lumen-preview/advanced` |

  The `./audio-engine`, `./media` and `./session` subpaths are removed too, and so is everything they exported (`LumenMediaBridge`, `LumenMediaError`, `toUint8Array`, `createVideoTimeline` and the rest of the media bridge). `./preview` and `./worker-host` stay as they were. `@lumiscia/lumen-react` and `@lumiscia/lumen-svelte` no longer re-export the `MediaRegistration` type.

  Migrating:

  | Before                                                                                 | After                                                                                         |
  | -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
  | `import type { LumenBindings } from "@lumiscia/lumen-preview"`                         | `import type { LumenBindings } from "@lumiscia/lumen-preview/advanced"`                       |
  | `import { LumenMediaBridge, … } from "@lumiscia/lumen-preview"` or `…/media`           | No replacement. Pass `media` and `fonts` to `mountPreview` or `Player`.                       |
  | `LumenAudioEngine`, `defaultAudioWorkerUrl()`                                          | No replacement. Pass `audio.workerModuleUrl` to `mountPreview` to serve the worker elsewhere. |
  | `createLumenPreviewRuntime(bindings)` and the controller types                         | No replacement. Mount with `mountPreview`, or host the worker with `…/worker-host`.           |
  | `import … from "@lumiscia/lumen-preview/session"`                                      | `import … from "@lumiscia/lumen-preview"`                                                     |
  | `MediaRegistration` from the root, `@lumiscia/lumen-react` or `@lumiscia/lumen-svelte` | No replacement. Pass the page's `media` entries as they are.                                  |

- 8035fb4: The preview controller takes models, environment maps and LUTs through one set of methods that name the kind, instead of three of each. `setFile`, `removeFile` and `hasFile` replace `setModel`, `setEnvironment`, `setLut`, `removeModelSource`, `removeEnvironmentSource`, `removeLutSource`, `hasModel`, `hasEnvironment` and `hasLut`. The kind is `"model"`, `"environment"` or `"lut"`, and any other kind throws.

  ```ts
  // Before
  controller.setModel("fox", bytes);
  controller.removeModelSource("fox");

  // After
  controller.setFile("model", "fox", bytes);
  controller.removeFile("model", "fox");
  controller.hasFile("model", "fox"); // true or false
  ```

  In `@lumiscia/lumen-preview/advanced`, `LumenMediaTarget` has the same three methods, and all of its members are required. `LumenMediaBridge` registers these files with `registerFile(kind, id, source)` in place of `registerModelSource`, `registerEnvironmentSource` and `registerLutSource`, and `registerVideoSource` takes its options as an object, no longer a bare fps number. `registerVideoSourceBytes` is removed; pass the bytes to `registerVideoSource`.

- 1879afe: Every media source that can't be used fails the same way, for images, videos, audio, fonts, models and environment maps, in the engine, `check`, `lumen-server`, `lumen` and the preview.

  A failure names the source as the composition wrote it, the kinds the place using it reads, the kind it is when that is established (a container such as MP4 or WebM can't be told as video or audio from its header, so it has no `found` until it is opened), where it is used (node and param, audio clip, template), and why, with one of five public codes:

  | Code                | Means                                                                                                                                       |
  | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
  | `media.not_found`   | Nothing is at the source: no file, no URL answer, no asset with that id                                                                     |
  | `media.wrong_kind`  | The source is another kind of media than the use reads, such as a video in an `image` node or a font that is a PNG                          |
  | `media.unsupported` | The engine identifies the data (a container, codec, glTF extension, `.gltf` JSON, WOFF) and doesn't read it                                 |
  | `media.too_large`   | Over a limit (file bytes, pixels, the device's texture size, a model's counts), with the `limit` and the `actual` value when they are known |
  | `media.decode`      | The data is corrupt, truncated, contradicts itself, or is in no format the engine identifies                                                |

  `media.decode` and `media.frame_out_of_range` keep their codes. `check` reports missing and wrong-kind `asset:` references with these codes and the JSON pointer of the param or audio clip, also inside templates. `lumen-server` carries the engine's code through unchanged, and marks a render retryable only for a shortage that can pass (out of memory or file descriptors, `EAGAIN`, a busy device), in the engine's reads, in FFmpeg's open and decode, and while resolving a path. Failures after a source opened name it as the composition wrote it, and the HTTP error message never shows a path on the server. A `.gltf` JSON file is `media.unsupported` in renders and in the upload probe; other text that starts with `{` is `media.decode`. The upload probe's rejection reasons end with the code, such as `(media.too_large)`. `lumen` prints `lumen failed (media.not_found): ...`.

  The thrown error of the WASM bindings carries `code` (the dotted code for a media failure) and `media` (the structured fields). `LumenPreviewError` has a new `media` field with them, typed as `MediaFailure` in `@lumiscia/lumen-types`, and it is `null` for other failures. The preview's own reasons agree with the engine's: an audio-only file registered as video is `media.wrong_kind` (found `audio`), a video the browser can't decode is `media.unsupported`, and a file it can't open or identify is `media.decode`.

  Migrating:

  | Before                                                                         | After                                                                                           |
  | ------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------- |
  | `asset.not_found` (check, render)                                              | `media.not_found`, with the source `asset:<id>`                                                 |
  | `asset.wrong_kind` (check, render)                                             | `media.wrong_kind`                                                                              |
  | `media.not_found` for a missing file, URL, font or model                       | `media.not_found` (unchanged), now with the kinds wanted and where it is used                   |
  | `media.decode` for a file of another kind, an unsupported codec or a size cap  | `media.wrong_kind`, `media.unsupported` or `media.too_large`; corrupt data stays `media.decode` |
  | Rust `MediaError::{SourceNotFound, Decode, AssetNotFound, AssetWrongKind}`     | `MediaError::Failed(MediaFailure)`; build one with `MediaError::source_not_found` or `decode`   |
  | The 3D crate's `ModelError::TooLarge(String)` and `EnvironmentError::TooLarge` | `TooLarge { details, limit, actual }`                                                           |
  | Messages such as ``failed to decode image `a.png`: ...``                       | ``image `a.png` (node 3 `source`) failed to decode: ...``; match the `code`, not the message    |
  | An upload probe's rejection reason                                             | The same reason followed by its code, such as `... (media.decode)`                              |

  ```json
  {
    "severity": "error",
    "code": "media.wrong_kind",
    "path": "/nodes/4/params/source",
    "node": 5,
    "message": "`asset:clip` (node 5 `source`) is a video, not an image"
  }
  ```

- d247928: The preview converts colour as a render does. Images are decoded with their embedded colour profile honoured and converted to sRGB explicitly (`createImageBitmap` with `colorSpaceConversion: "default"`, read back through an sRGB 2D canvas), whatever the display, so a Display P3 photo looks as it does in a render within 8-bit rounding. Video frames handed to the engine as YUV planes now carry the source's tagged primaries and transfer, so BT.2020 and Display P3 video is converted to BT.709 and PQ and HLG video is tone-mapped to SDR as a render does, instead of being read as SDR BT.709. A YUV tag the engine doesn't convert, such as a `linear` transfer or unknown primaries, warns once per source with `media.color_unsupported`, as a render does. Video frames the browser hands over as RGB in other primaries or another transfer are drawn on an sRGB canvas, which converts them; sRGB, BT.709 and BT.601 ones are copied as they are.

  The preview is still not pixel-identical to a render. 16-bit images arrive in the browser at 8 bits, and colour outside sRGB is clipped there. Images pass through an 8-bit canvas that stores colour premultiplied, so straight colour at very low alpha is coarsely rounded, as before. Browsers' decoders and colour management differ, by a code or so.

  `setVideoFrameYuv` on the preview's wasm controller takes two more optional arguments at the end, `primaries` and `transfer`, the source's WebCodecs tags; a host calling it directly that leaves them out gets BT.709 SDR as before.

- d63ba1d: The browser preview loads `.cube` LUTs, and a failed render tells the host the engine's code for it.

  - A `color_grade` with `lut_source` works in the preview. Put the `.cube` file in `media` under the name `lut_source` holds, and it loads like a model or an environment map: `pending`, then `ready` or `failed`, counted in `state.media`, awaited by `whenReady()`, fetched abortably and released when the composition stops naming it. It is read in full when it is registered, so a file that isn't a table the engine can use fails the load with the `media.decode`, `media.unsupported` or `media.too_large` a render would give.
  - `LumenPreviewMediaKind` gains `"lut"`. An entry whose source is a `File` named `*.cube`, or a string, `URL`, `Request` or `{ kind: "url" }` source whose path ends in `.cube`, is read as a LUT without a `kind`.
  - The wasm controller gains `setLut`, `hasLut` and `removeLutSource`, and `LumenMediaTarget` gains them as optional members. `setLut` throws, with `media`, on a file it can't read.
  - **A `render_failed` error now carries the engine's code.** Its `diagnostics` hold one `LumenDiagnostic` with that code (`render.gpu`, `render.limit`, `render.node_evaluation` and the others the engine lists), severity `error`, an empty `path` and the message, so `onError` can tell a composition that needs fixing from a GPU fault. It was always empty for a render failure. A render that failed on a media source keeps `diagnostics` empty and says so in `media`. The `render-failed` worker event gains a required `diagnostics` array.

- 7a87028: The browser preview loads every kind of media one way. What the engine lists the composition reading, joined with the page's `media` and `fonts`, decides what is fetched: images, videos, audio, models, environment maps and fonts each go `pending`, then `ready` or `failed`, and are released when the composition stops naming them.

  - `session.whenReady()` and `preview.whenReady()` resolve once a frame of the current composition is drawn and nothing it needs is pending, with the error that stopped it loading, the `render_failed` error of a first frame that couldn't be drawn, an `audio_failed` error, or `null`. They never reject, so check the value; a composition, `media` or `fonts` change starts them again.
  - A model or environment map is read in full before it counts as ready, so a file that isn't one fails the load with the `media.*` code a render would give. A video is ready once its stream is opened; its frames decode as playback reaches them.
  - `state.media` counts the composition's sources as `{ pending, ready, failed }` (the new `LumenPreviewMediaState` type).
  - While anything is pending the preview holds its last frame, at its size, and playback holds too: the playhead stops and the audio pauses until everything has settled. Playback also waits when the frame it is on has spent 100 ms decoding its video frames, so sound can't run ahead of the picture. A load fails as soon as one source fails, and cancels what was still loading for it.
  - Environment maps (`render_3d.environment_map`, Radiance `.hdr` or OpenEXR `.exr`) load from `media` like models. `LumenPreviewMediaKind` gains `"environment"`.
  - Source names follow `lumen-server`'s rules, checked against a fixture both test suites read. The `@lumiscia/lumen-preview` README has the table.
  - `runtimeUrl` on `mountPreview`, `LumenPreviewSession`, and the React and Svelte `Player` names one directory serving `worker.js`, `lumen_wasm_bg.wasm`, `audio-worker.js` and `audio-worklet.js`, and every runtime URL not passed on its own comes from it, with its query kept on each file. With it, `wasmUrl` and `workerUrl` are optional. Without it nothing changes.
  - The wasm controller gains `setEnvironment`, `hasEnvironment` and `removeEnvironmentSource`, and `LumenMediaTarget` gains them as optional members. `setModel` and `setEnvironment` throw, with `media`, on a file they can't read.

  Breaking changes, each where the old behaviour differed between kinds:

  | Before                                                                                                                                | After                                                                                                                                                                                   | Migrating                                                                    |
  | ------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
  | Every `media` entry was fetched, and one whose kind couldn't be told failed the load with "needs a kind".                             | Only the entries the composition reads load. When an expression computes a source, each entry is also read as the kind it reads, unless the entry's `kind` or blob type says otherwise. | Give entries of other kinds a `kind` when an expression computes a source.   |
  | A `kind` on an entry chose how it was read.                                                                                           | A `kind` the composition doesn't read the source as fails as `media.wrong_kind`.                                                                                                        | Drop the `kind`, or fix it to the kind the node reads.                       |
  | A source written as a URL (`https://…`), with another `scheme://`, empty or with a `..` part loaded if `media` had an entry under it. | It fails as `media.not_found`, as it does on `lumen-server`.                                                                                                                            | Name the source (`intro.mp4`) and pass the URL in `media` under that name.   |
  | Images, videos, models and fonts held the last frame while a composition loaded, but playback ran on and audio loaded on its own.     | Every kind holds the frame, and playback pauses while any source, audio included, is pending.                                                                                           | None needed. Await `whenReady()` before `play()` to start without the pause. |
  | Every `media` and `fonts` entry stayed registered while the page passed it, named by the composition or not.                          | Only what the composition names stays registered; the rest is unregistered and its memory freed. A source the old and new compositions share stays loaded.                              | None needed.                                                                 |
  | `LumenPreviewTransport` had `pause`, `play` and `seek`.                                                                               | It also has `whenReady(): Promise<LumenPreviewError \| null>`.                                                                                                                          | A custom transport passed to `preview.attach()` implements `whenReady`.      |
  | `wasmUrl` and `workerUrl` were required on `LumenPreviewSessionOptions`.                                                              | Both are optional when `runtimeUrl` is set; without either, the session fails to start with `worker_failed`.                                                                            | None needed.                                                                 |

- 1badd98: The preview player can loop, change speed, change volume, play a section and tell you when it ended. `mountPreview`, `session.update()` and the React and Svelte `Player` take these, and apply them live without a remount or a restart:

  - `loop`: plays on from the start of the range at its end, with no gap and no repeated or dropped frame, audio included.
  - `rate`: 0.25 to 4. Audio follows it, with its pitch (it is resampled, not time-stretched). Changing it while playing keeps the current time.
  - `volume` (0 to 1) and `muted`: applied in a gain node over about 50 ms, so they don't click. Un-muting restores the volume.
  - `range: { in, out }`: plays frames `in` to `out - 1` (`out` is exclusive). Seeks land inside it, lookahead decoding stays inside it, and `null` restores the whole timeline. An `out` past the end is cut to it with a console warning.
  - `onEnded`: called once when playback reaches the end of the range without `loop`.
  - `onTimeUpdate({ frame, timeMs })`: called at most once for each frame shown. It costs nothing while unset and doesn't re-render a React or Svelte component.

  A value that can't be used (a `rate` outside 0.25 to 4, a `volume` outside 0 to 1, a malformed `range`, or a non-finite number) is reported through `onError` and the state's `error` with the new code `"invalid_option"`, and the whole update is rejected: the previous inputs and options stay in effect. `session.loop`, `rate`, `volume`, `muted` and `range` read the options in effect.

  ```tsx
  <Player
    preview={preview}
    composition={composition}
    range={{ in: 30, out: 90 }}
    loop
    rate={1.5}
    volume={0.8}
    onEnded={() => setPlaying(false)}
  />
  ```

  **Breaking:** playback no longer loops by default. Before, the preview wrapped round the whole composition forever; now it stops on the last frame and calls `onEnded`, and playing again from there starts over. Pass `loop` to keep the old behaviour. `LumenPreviewErrorCode` gains `"invalid_option"`, so an exhaustive `switch` over it needs a new case.

- 7ee7925: The object from `createLumenPreview()` is read-only for an app. It has `subscribe`, `getSnapshot`, `play`, `pause`, `seek` and `whenReady`; `update()`, `attach()` and `detach()` are gone, and `LumenPreviewPatch` and `LumenPreviewTransport` are no longer exported. Only the session mounted with the preview changes its state.

  `getSnapshot()` returns a read-only `LumenPreviewState`: the same object until the state changes, then a new one. Read it, or pass `preview.subscribe` and `preview.getSnapshot` to `useSyncExternalStore`, instead of changing it.

  ```ts
  // Before
  preview.update({ isLoaded: true }); // set the state by hand

  // After: the state follows the session
  const preview = createLumenPreview();
  mountPreview(host, { preview, composition, runtime });
  preview.getSnapshot().isLoaded;
  ```

- 74a7d18: The preview controller no longer has five operations that nothing used: `validateComposition`, `clearMedia`, `clearVideos`, `clearVideoSource` and `hasFont`.

  To check a composition without loading it, use `check` on the preview bindings, which returns diagnostics instead of throwing:

  ```ts
  const { check } = await loadLumenBindings();
  const diagnostics = check(compositionJson);
  ```

  To drop media, remove the sources one at a time with `removeImageSource`, `removeVideoSource`, `removeFontFamily` and the other `remove…` methods, or call `clear()` to drop everything with the composition.

- 0091154: The browser preview's runtime files (the render worker, the wasm, the audio worker and the audio worklet) now all come from `@lumiscia/lumen-bindings`, which describes each build with one manifest: `runtime` from `@lumiscia/lumen-bindings/urls` and `runtime2d` from `@lumiscia/lumen-bindings/urls-2d`. Each entry is `{ file, url }`: where the file is served by default, and its name in a directory you host yourself.

  `<Player preview={preview} composition={composition} />` in React and Svelte works as before, with no configuration.

  `mountPreview` and `LumenPreviewSession` take the manifest as `runtime`, in place of `wasmUrl` and `workerUrl`:

  ```ts
  // before
  import { wasmUrl, workerUrl } from "@lumiscia/lumen-bindings/urls";
  mountPreview(host, { preview, composition, wasmUrl, workerUrl });

  // after
  import { runtime } from "@lumiscia/lumen-bindings/urls";
  mountPreview(host, { preview, composition, runtime });
  ```

  Self-hosting with `runtimeUrl` now takes every file from one package, and selects the 2D build when given `runtime2d`. Copy the four files the manifest names from `@lumiscia/lumen-bindings` into one directory; `audio-worker.js` and `audio-worklet.js` no longer come from `@lumiscia/lumen-preview`:

  ```ts
  // before: worker.js and lumen_wasm_bg.wasm from lumen-bindings, the audio files from lumen-preview,
  // and the 2D build only by passing wasmUrl and workerUrl as well
  mountPreview(host, { preview, composition, runtimeUrl: "/lumen-runtime/" });

  // after: worker-2d.js, lumen_wasm_2d_bg.wasm, audio-worker.js and audio-worklet.js, all from lumen-bindings
  import { runtime2d } from "@lumiscia/lumen-bindings/urls-2d";
  mountPreview(host, { preview, composition, runtime: runtime2d, runtimeUrl: "/lumen-runtime/" });
  ```

  To serve one file somewhere else, pass a manifest of your own. On `Player`, `runtime` replaces the `wasmUrl` and `workerUrl` props and defaults to the manifest of the entry point it comes from:

  ```tsx
  // before
  <Player preview={preview} composition={composition} wasmUrl={wasmUrl} workerUrl={workerUrl} />;

  // after
  import { runtime } from "@lumiscia/lumen-bindings/urls";
  <Player
    preview={preview}
    composition={composition}
    runtime={{ ...runtime, wasm: { file: "lumen_wasm_bg.wasm", url: wasmUrl } }}
  />;
  ```

  `audio.workerModuleUrl` and `audio.workletModuleUrl` are gone from the session's options (use `runtime.audioWorker` and `runtime.audioWorklet`), and so is `runtimeFileUrl`. The Vite 6 and 7 dev setting now needs only `optimizeDeps: { exclude: ["@lumiscia/lumen-bindings"] }`.

  `@lumiscia/lumen-bindings` has one export path per module or file: `.`, `./node`, `./urls`, `./urls-2d`, `./wasm`, `./wasm-2d`, `./worker`, `./worker-2d`, `./audio-worker` and `./audio-worklet`. Import `@lumiscia/lumen-bindings` instead of `/browser` or `/bundler`, and `@lumiscia/lumen-bindings/worker` instead of `/browser/worker.js`.

  `createLumenBindings(options)` is now `loadLumenBindings(options)`, which returns a promise of the bindings themselves, and the `LumenBindings` type is gone:

  ```ts
  // before
  const { check } = await createLumenBindings().preview();

  // after
  import { loadLumenBindings } from "@lumiscia/lumen-bindings/node";
  const { check } = await loadLumenBindings();
  ```

- 58a05d3: `LumenPreviewSession.update()` is now `setInputs()`. It still replaces every input, so one left out returns to its default, and the name says so: `session.setInputs({ muted: true })` clears the composition, which `update` suggested it wouldn't. Unchanged inputs do nothing. It reads the composition again on every call, so one edited in place is picked up, and it costs a serialization: call it when an input may have changed rather than on every frame.

  ```ts
  // Before
  session.update({ composition, rate: 2 });

  // After
  session.setInputs({ composition, rate: 2 });
  ```

  `Player` in `@lumiscia/lumen-react` and `@lumiscia/lumen-svelte` passes every prop it doesn't use itself on to `setInputs`, so a prop can no longer be missed.

- d3ce7e8: The browser preview ships two builds. The default renders 2D and 3D nodes, and now reads glTF models with Draco meshes and WebP textures as well as meshopt buffers. KTX2 textures stay out of the browser build, because their transcoder would make the wasm about 350 KB larger to download; `lumen` and `lumen-server` still read them.

  A page that only shows 2D compositions can load the 2D-only build instead, which has no 3D and is about a quarter smaller to download (1.23 MB against 1.65 MB, brotli-compressed). It reports each 3D node as a `node.unsupported` error. Import `Player` from the `/2d` entry point:

  ```tsx
  import { Player, createLumenPreview } from "@lumiscia/lumen-react/2d";
  // or, in Svelte: import { Player, createLumenPreview } from "@lumiscia/lumen-svelte/2d";
  ```

  With `mountPreview`, take the 2D manifest from `@lumiscia/lumen-bindings/urls-2d`. The 2D wasm runs only in its own worker, `worker-2d.js`:

  ```ts
  import { mountPreview } from "@lumiscia/lumen-preview";
  import { runtime2d } from "@lumiscia/lumen-bindings/urls-2d";

  mountPreview(host, { preview, composition, runtime: runtime2d });
  ```

  A bundler emits only the build a page imports. With `runtimeUrl`, the `/2d` `Player` loads `worker-2d.js` and `lumen_wasm_2d_bg.wasm` from that directory, and pages that call `mountPreview` themselves pass `runtime: runtime2d` with the same `runtimeUrl`.

- 9e66ebe: Every engine failure that leaves the WASM bindings is now an `Error` with the same fields, and a failure of `audioTimeline` or `frameRequirements` is no longer a string. An error carries `code`, the engine's diagnostic code; `media` when a file is the cause; `diagnostics` when a composition doesn't parse; and `frameNotLoaded: true` for a video frame that isn't loaded yet, which now keeps its real code, `media.frame_out_of_range`, instead of `code: "media_frame_out_of_range"`. Failures from a caller's mistake, such as a buffer of the wrong length, and from the GPU stay plain strings.

  `frameRequirements` and `audioTimeline` return the JSON of the engine's `FrameRequirements` and `AudioPlan`, as typed in `@lumiscia/lumen-types`. `frameRequirements` is unchanged. `audioTimeline` no longer has `durationFrames` and `fps`: read them from `durationFrames()` and `fps()` of the controller.

  ```ts
  // Before
  try {
    controller.audioTimeline();
  } catch (error) {
    console.error(error); // a string, with no code
  }
  // A frame that isn't loaded yet
  if (error.code === "media_frame_out_of_range") {
    /* load it and render again */
  }

  // After
  try {
    controller.audioTimeline();
  } catch (error) {
    console.error((error as Error).message, (error as { code?: string }).code);
  }
  if ((error as { frameNotLoaded?: boolean }).frameNotLoaded) {
    /* load it and render again */
  }
  ```

### Patch Changes

- d09b553: Documentation for 3D. The `lumen-sdk`, `lumen-shared` and `lumen-preview` READMEs link to the new 3D guide, and `lumen-shared`'s shows a scene. The descriptions of a 3D material's `color` and `shadow_catcher` params, which `lumen-types` carries as doc comments and `lumen-bindings` as node metadata, now say that only an image plane has a raster to multiply by `color` or to count in `shadow_catcher`. Nothing about how a composition renders changes.
- f6d486e: The WebGPU preview no longer freezes for seconds on compositions whose frames the GPU can't finish in a frame's time, or that use many intermediate textures.

  - `renderNow`, and so a playing preview, resolves once the GPU has finished the frame instead of as soon as it is submitted. Playback follows the GPU's pace and skips frames when it falls behind, where before the browser queued the work and then blocked. `renderMs` in `onStats` now includes the GPU's time.
  - Intermediate textures are render attachments, so a browser zeroes a new one on the GPU instead of uploading a buffer of zeros for it.
  - The `pooled_textures` budget of `CacheBudgets` counts only the textures the latest frame left unused. It used to count retained outputs and the frame's own textures too, so a composition holding more than the budget in those kept no spares and created its intermediate textures again every frame. The renderer can now hold up to that budget more than before.

- d6018ec: Fixes three preview problems. A composition under 1 fps now plays for its real length instead of being timed as if it ran at 1 fps. A `requestInit.signal` on a whole-file media source now aborts the load, together with the preview's own signal. Render failures no longer print to the browser console when logging is off; set a log level with `setLogLevel` to see them.
- Updated dependencies [fe4bf15]
- Updated dependencies [ec34c26]
- Updated dependencies [d09b553]
- Updated dependencies [4bacce6]
- Updated dependencies [a822c9b]
- Updated dependencies [8ef4ee5]
- Updated dependencies [0b4d4bc]
- Updated dependencies [06e8c8d]
- Updated dependencies [97c7016]
- Updated dependencies [b050d65]
- Updated dependencies [84d1aa7]
- Updated dependencies [dea8cf4]
- Updated dependencies [c4d3140]
- Updated dependencies [c657075]
- Updated dependencies [0ffadaf]
- Updated dependencies [cf41f99]
- Updated dependencies [28eea4f]
- Updated dependencies [cab42d2]
- Updated dependencies [ce70b5c]
- Updated dependencies [c4d3f90]
- Updated dependencies [dc06fed]
- Updated dependencies [af40822]
- Updated dependencies [ceaba3c]
- Updated dependencies [d3e4ce9]
- Updated dependencies [9cb96fe]
- Updated dependencies [fe9ddf6]
- Updated dependencies [89568da]
- Updated dependencies [16aae16]
- Updated dependencies [b9cc4f1]
- Updated dependencies [a37b057]
- Updated dependencies [1879afe]
- Updated dependencies [2a50568]
- Updated dependencies [3a7cd1a]
- Updated dependencies [ef0a093]
- Updated dependencies [f962b09]
- Updated dependencies [c0f96e6]
- Updated dependencies [edc2aa0]
- Updated dependencies [5233133]
- Updated dependencies [fe146b5]
- Updated dependencies [7573c49]
- Updated dependencies [ac4bc51]
- Updated dependencies [4be16fa]
- Updated dependencies [0382574]
- Updated dependencies [f045a94]
- Updated dependencies [ef94bcb]
- Updated dependencies [49b2878]
- Updated dependencies [e1d88ad]
- Updated dependencies [3ab8aa0]
  - @lumiscia/lumen-types@0.6.0

## 0.6.0-beta.5

### Patch Changes

- Updated dependencies [06e8c8d]
- Updated dependencies [84d1aa7]
- Updated dependencies [0ffadaf]
- Updated dependencies [cab42d2]
- Updated dependencies [af40822]
- Updated dependencies [ceaba3c]
- Updated dependencies [9cb96fe]
- Updated dependencies [fe9ddf6]
- Updated dependencies [ef0a093]
- Updated dependencies [f962b09]
- Updated dependencies [4be16fa]
- Updated dependencies [e1d88ad]
  - @lumiscia/lumen-types@0.6.0-beta.5

## 0.6.0-beta.4

### Patch Changes

- f6d486e: The WebGPU preview no longer freezes for seconds on compositions whose frames the GPU can't finish in a frame's time, or that use many intermediate textures.

  - `renderNow`, and so a playing preview, resolves once the GPU has finished the frame instead of as soon as it is submitted. Playback follows the GPU's pace and skips frames when it falls behind, where before the browser queued the work and then blocked. `renderMs` in `onStats` now includes the GPU's time.
  - Intermediate textures are render attachments, so a browser zeroes a new one on the GPU instead of uploading a buffer of zeros for it.
  - The `pooled_textures` budget of `CacheBudgets` counts only the textures the latest frame left unused. It used to count retained outputs and the frame's own textures too, so a composition holding more than the budget in those kept no spares and created its intermediate textures again every frame. The renderer can now hold up to that budget more than before.

- @lumiscia/lumen-types@0.6.0-beta.4

## 0.6.0-beta.3

### Minor Changes

- 8035fb4: The preview controller takes models, environment maps and LUTs through one set of methods that name the kind, instead of three of each. `setFile`, `removeFile` and `hasFile` replace `setModel`, `setEnvironment`, `setLut`, `removeModelSource`, `removeEnvironmentSource`, `removeLutSource`, `hasModel`, `hasEnvironment` and `hasLut`. The kind is `"model"`, `"environment"` or `"lut"`, and any other kind throws.

  ```ts
  // Before
  controller.setModel("fox", bytes);
  controller.removeModelSource("fox");

  // After
  controller.setFile("model", "fox", bytes);
  controller.removeFile("model", "fox");
  controller.hasFile("model", "fox"); // true or false
  ```

  In `@lumiscia/lumen-preview/advanced`, `LumenMediaTarget` has the same three methods, and all of its members are required. `LumenMediaBridge` registers these files with `registerFile(kind, id, source)` in place of `registerModelSource`, `registerEnvironmentSource` and `registerLutSource`, and `registerVideoSource` takes its options as an object, no longer a bare fps number. `registerVideoSourceBytes` is removed; pass the bytes to `registerVideoSource`.

- 7ee7925: The object from `createLumenPreview()` is read-only for an app. It has `subscribe`, `getSnapshot`, `play`, `pause`, `seek` and `whenReady`; `update()`, `attach()` and `detach()` are gone, and `LumenPreviewPatch` and `LumenPreviewTransport` are no longer exported. Only the session mounted with the preview changes its state.

  `getSnapshot()` returns a read-only `LumenPreviewState`: the same object until the state changes, then a new one. Read it, or pass `preview.subscribe` and `preview.getSnapshot` to `useSyncExternalStore`, instead of changing it.

  ```ts
  // Before
  preview.update({ isLoaded: true }); // set the state by hand

  // After: the state follows the session
  const preview = createLumenPreview();
  mountPreview(host, { preview, composition, runtime });
  preview.getSnapshot().isLoaded;
  ```

- 74a7d18: The preview controller no longer has five operations that nothing used: `validateComposition`, `clearMedia`, `clearVideos`, `clearVideoSource` and `hasFont`.

  To check a composition without loading it, use `check` on the preview bindings, which returns diagnostics instead of throwing:

  ```ts
  const { check } = await loadLumenBindings();
  const diagnostics = check(compositionJson);
  ```

  To drop media, remove the sources one at a time with `removeImageSource`, `removeVideoSource`, `removeFontFamily` and the other `remove…` methods, or call `clear()` to drop everything with the composition.

- 0091154: The browser preview's runtime files (the render worker, the wasm, the audio worker and the audio worklet) now all come from `@lumiscia/lumen-bindings`, which describes each build with one manifest: `runtime` from `@lumiscia/lumen-bindings/urls` and `runtime2d` from `@lumiscia/lumen-bindings/urls-2d`. Each entry is `{ file, url }`: where the file is served by default, and its name in a directory you host yourself.

  `<Player preview={preview} composition={composition} />` in React and Svelte works as before, with no configuration.

  `mountPreview` and `LumenPreviewSession` take the manifest as `runtime`, in place of `wasmUrl` and `workerUrl`:

  ```ts
  // before
  import { wasmUrl, workerUrl } from "@lumiscia/lumen-bindings/urls";
  mountPreview(host, { preview, composition, wasmUrl, workerUrl });

  // after
  import { runtime } from "@lumiscia/lumen-bindings/urls";
  mountPreview(host, { preview, composition, runtime });
  ```

  Self-hosting with `runtimeUrl` now takes every file from one package, and selects the 2D build when given `runtime2d`. Copy the four files the manifest names from `@lumiscia/lumen-bindings` into one directory; `audio-worker.js` and `audio-worklet.js` no longer come from `@lumiscia/lumen-preview`:

  ```ts
  // before: worker.js and lumen_wasm_bg.wasm from lumen-bindings, the audio files from lumen-preview,
  // and the 2D build only by passing wasmUrl and workerUrl as well
  mountPreview(host, { preview, composition, runtimeUrl: "/lumen-runtime/" });

  // after: worker-2d.js, lumen_wasm_2d_bg.wasm, audio-worker.js and audio-worklet.js, all from lumen-bindings
  import { runtime2d } from "@lumiscia/lumen-bindings/urls-2d";
  mountPreview(host, { preview, composition, runtime: runtime2d, runtimeUrl: "/lumen-runtime/" });
  ```

  To serve one file somewhere else, pass a manifest of your own. On `Player`, `runtime` replaces the `wasmUrl` and `workerUrl` props and defaults to the manifest of the entry point it comes from:

  ```tsx
  // before
  <Player preview={preview} composition={composition} wasmUrl={wasmUrl} workerUrl={workerUrl} />;

  // after
  import { runtime } from "@lumiscia/lumen-bindings/urls";
  <Player
    preview={preview}
    composition={composition}
    runtime={{ ...runtime, wasm: { file: "lumen_wasm_bg.wasm", url: wasmUrl } }}
  />;
  ```

  `audio.workerModuleUrl` and `audio.workletModuleUrl` are gone from the session's options (use `runtime.audioWorker` and `runtime.audioWorklet`), and so is `runtimeFileUrl`. The Vite 6 and 7 dev setting now needs only `optimizeDeps: { exclude: ["@lumiscia/lumen-bindings"] }`.

  `@lumiscia/lumen-bindings` has one export path per module or file: `.`, `./node`, `./urls`, `./urls-2d`, `./wasm`, `./wasm-2d`, `./worker`, `./worker-2d`, `./audio-worker` and `./audio-worklet`. Import `@lumiscia/lumen-bindings` instead of `/browser` or `/bundler`, and `@lumiscia/lumen-bindings/worker` instead of `/browser/worker.js`.

  `createLumenBindings(options)` is now `loadLumenBindings(options)`, which returns a promise of the bindings themselves, and the `LumenBindings` type is gone:

  ```ts
  // before
  const { check } = await createLumenBindings().preview();

  // after
  import { loadLumenBindings } from "@lumiscia/lumen-bindings/node";
  const { check } = await loadLumenBindings();
  ```

- 58a05d3: `LumenPreviewSession.update()` is now `setInputs()`. It still replaces every input, so one left out returns to its default, and the name says so: `session.setInputs({ muted: true })` clears the composition, which `update` suggested it wouldn't. Unchanged inputs do nothing. It reads the composition again on every call, so one edited in place is picked up, and it costs a serialization: call it when an input may have changed rather than on every frame.

  ```ts
  // Before
  session.update({ composition, rate: 2 });

  // After
  session.setInputs({ composition, rate: 2 });
  ```

  `Player` in `@lumiscia/lumen-react` and `@lumiscia/lumen-svelte` passes every prop it doesn't use itself on to `setInputs`, so a prop can no longer be missed.

- d3ce7e8: The browser preview ships two builds. The default renders 2D and 3D nodes, and now reads glTF models with Draco meshes and WebP textures as well as meshopt buffers. KTX2 textures stay out of the browser build, because their transcoder would make the wasm about 350 KB larger to download; `lumen` and `lumen-server` still read them.

  A page that only shows 2D compositions can load the 2D-only build instead, which has no 3D and is about a quarter smaller to download (1.23 MB against 1.65 MB, brotli-compressed). It reports each 3D node as a `node.unsupported` error. Import `Player` from the `/2d` entry point:

  ```tsx
  import { Player, createLumenPreview } from "@lumiscia/lumen-react/2d";
  // or, in Svelte: import { Player, createLumenPreview } from "@lumiscia/lumen-svelte/2d";
  ```

  With `mountPreview`, take the 2D manifest from `@lumiscia/lumen-bindings/urls-2d`. The 2D wasm runs only in its own worker, `worker-2d.js`:

  ```ts
  import { mountPreview } from "@lumiscia/lumen-preview";
  import { runtime2d } from "@lumiscia/lumen-bindings/urls-2d";

  mountPreview(host, { preview, composition, runtime: runtime2d });
  ```

  A bundler emits only the build a page imports. With `runtimeUrl`, the `/2d` `Player` loads `worker-2d.js` and `lumen_wasm_2d_bg.wasm` from that directory, and pages that call `mountPreview` themselves pass `runtime: runtime2d` with the same `runtimeUrl`.

- 9e66ebe: Every engine failure that leaves the WASM bindings is now an `Error` with the same fields, and a failure of `audioTimeline` or `frameRequirements` is no longer a string. An error carries `code`, the engine's diagnostic code; `media` when a file is the cause; `diagnostics` when a composition doesn't parse; and `frameNotLoaded: true` for a video frame that isn't loaded yet, which now keeps its real code, `media.frame_out_of_range`, instead of `code: "media_frame_out_of_range"`. Failures from a caller's mistake, such as a buffer of the wrong length, and from the GPU stay plain strings.

  `frameRequirements` and `audioTimeline` return the JSON of the engine's `FrameRequirements` and `AudioPlan`, as typed in `@lumiscia/lumen-types`. `frameRequirements` is unchanged. `audioTimeline` no longer has `durationFrames` and `fps`: read them from `durationFrames()` and `fps()` of the controller.

  ```ts
  // Before
  try {
    controller.audioTimeline();
  } catch (error) {
    console.error(error); // a string, with no code
  }
  // A frame that isn't loaded yet
  if (error.code === "media_frame_out_of_range") {
    /* load it and render again */
  }

  // After
  try {
    controller.audioTimeline();
  } catch (error) {
    console.error((error as Error).message, (error as { code?: string }).code);
  }
  if ((error as { frameNotLoaded?: boolean }).frameNotLoaded) {
    /* load it and render again */
  }
  ```

### Patch Changes

- d6018ec: Fixes three preview problems. A composition under 1 fps now plays for its real length instead of being timed as if it ran at 1 fps. A `requestInit.signal` on a whole-file media source now aborts the load, together with the preview's own signal. Render failures no longer print to the browser console when logging is off; set a log level with `setLogLevel` to see them.
- Updated dependencies [a822c9b]
- Updated dependencies [0b4d4bc]
- Updated dependencies [b050d65]
- Updated dependencies [dea8cf4]
- Updated dependencies [cf41f99]
- Updated dependencies [28eea4f]
- Updated dependencies [2a50568]
- Updated dependencies [3a7cd1a]
- Updated dependencies [edc2aa0]
- Updated dependencies [7573c49]
  - @lumiscia/lumen-types@0.6.0-beta.3

## 0.6.0-beta.2

### Patch Changes

- @lumiscia/lumen-types@0.6.0-beta.2

## 0.6.0-beta.1

### Patch Changes

- Updated dependencies [ce70b5c]
  - @lumiscia/lumen-types@0.6.0-beta.1

## 0.6.0-beta.0

### Minor Changes

- 8ef4ee5: Audio clips fade, volumes animate, and templates carry their own sound.

  - A track's or clip's `volume` takes an `=expression` as well as a number, evaluated in the time of the composition the audio is in: `frame`, `time`, `fps`, `width`, `height` and, inside a template, props. Gains are evaluated every 512 samples and move linearly in between, so they never step. A volume expression that reads a node, a glyph or text, or a prop the template doesn't declare, fails the check with `audio.invalid`; a value below 0 plays as silence.
  - Clips take `fade_in_ms` and `fade_out_ms`, which fade from and to silence at the clip's start and end on an equal-power curve. Fades longer than a short clip multiply where they overlap.
  - A template in `compositions` can have its own `audio`. It plays wherever a `clip` that reaches the output plays the template, at the clip's start, duration, offset, speed and end, as its frames do, through nested clips. Speed resamples, so pitch follows it; past a `hold` window the audio is silent. A `switch` plays only its selected layer's audio, and a `time_remap` plays its source's audio at the remapped time, silent where that time holds or runs backwards.
  - Audio planning is bounded. The root and each template may hold at most 512 audio tracks and 8192 audio clips, and clips that play templates with sound more than 4096 times in all, counting the clips inside the templates they play, fail the check with `audio.invalid`; planning an interval only looks at the clips that overlap it. While rendering or previewing, a 512-sample interval may be inside at most 1024 clips and time remaps (a loop may restart at most 32 times in it) and sound at most 1024 clips, one planning call (the server mixes 30 s at a time) returns at most 500,000 segments, and the preview's plan of the whole timeline covers at most about 3 hours and 200,000 segments; past a limit the render or the preview load fails with the new `audio.limit` code.
  - A prop a clip sets by expression moves a gain smoothly, as the gain's own expression does. Nested audio keeps sounding after a parent loop restarts, including under a `switch` or another loop, and a looping `time_remap` no longer silences the 512 samples around its wrap, whatever its loop bounds.
  - The builder's `addAudio` takes `fadeIn` and `fadeOut` in seconds and `gain` as a number or an `Expr<number>`, `addAudioTrack` takes an `Expr<number>` gain, and `defineComposition` keeps the audio its `build` adds.

  ```json
  {
    "compositions": {
      "whoosh": {
        "timeline": { "fps": 30, "duration_frames": 30 },
        "props": { "level": { "type": "number", "default": 1 } },
        "audio": {
          "tracks": [{ "id": "main" }],
          "clips": [
            {
              "id": "a",
              "source_id": "whoosh.wav",
              "track_id": "main",
              "start_ms": 0,
              "duration_ms": 500,
              "fade_out_ms": 100,
              "volume": "=prop('level')"
            }
          ]
        },
        "nodes": [
          { "id": 1, "type": "background" },
          { "id": 2, "type": "media_output" }
        ],
        "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
      }
    },
    "audio": {
      "tracks": [{ "id": "music", "volume": "=if(time >= 2 && time < 6, 0.25, 1)" }],
      "clips": [
        {
          "id": "bed",
          "source_id": "music.mp3",
          "track_id": "music",
          "start_ms": 0,
          "duration_ms": 10000,
          "fade_in_ms": 1000,
          "fade_out_ms": 1000
        }
      ]
    }
  }
  ```

  The browser preview plays the same mix: the engine plans it and the preview's audio worker plays the plan.

  Breaking changes:

  - `audioTimeline()` on the preview's wasm controller (`LumenPreviewControllerBinding` in `@lumiscia/lumen-preview/advanced`) returns the engine's audio plan, `{ voices, segments, durationFrames, fps }`, instead of the parsed tracks and clips. The preview's audio engine is internal and takes the plan itself; only a custom host that reads `audioTimeline()` is affected.
  - The generated `AudioClip` and `AudioTrack` types have `volume: ExpressionValue<number>`, and the root `audio` is the new `AudioTimeline` type.
  - In Rust, `AudioMixer::new` takes the `Composition` instead of its timeline, and `mix_range` takes `&mut self` and fails with a `LumenError`. `AudioTrack::volume` and `AudioClip::volume` are an `AudioGain`, and `CompositionTemplate` has an `audio` field. Use `Composition::has_audio` to ask whether a render has sound.

- 97c7016: **Breaking: `color_grade` has one LUT scale, and its inline LUT is the `lut` param.** `color_grade` also reads 3D `.cube` LUTs from files with the new `lut_source` param.

  - The inline 1D LUT, which was `lut_source`, is now `lut` (`"rgb1d:0,0,0;0.2,0.1,0.3;1,1,1"` or `"identity"`). Rename the param in existing compositions.
  - Its scale is 0 to 1. The engine no longer guesses per value whether a number above 1 was meant as 0–255. A value outside 0..1 or not finite fails the render, naming `lut` and the value. **Migration:** divide a 0–255 LUT by 255 (`rgb1d: 0,0,0; 255,128,0` becomes `rgb1d: 0,0,0; 1,0.5,0`).
  - `lut_source` is now a media source, a path, `media` alias or `asset:<id>`, naming an Adobe/Resolve `.cube` file. It reads `TITLE`, `LUT_3D_SIZE`, `DOMAIN_MIN` and `DOMAIN_MAX`, comments and blank lines, and uploads the table as a 3D texture once per media identity. Lookups are trilinear, with the half-texel offset so the end points land on the first and last entries; `interpolation: "nearest"` takes the nearest entry. `strength` blends the graded colour as it does for `lut`. Table values outside 0..1 are kept.
  - The lookup is in the sRGB-encoded domain on straight colour: the colour is unpremultiplied, encoded, clamped to 0..1, looked up, decoded and premultiplied again, and alpha is untouched.
  - A file is read as untrusted input: `LUT_3D_SIZE` up to 129, files up to 64 MiB, and a missing or wrong entry count, a non-finite or out-of-range number, a missing size line, and any other keyword (`LUT_1D_SIZE`, `LUT_3D_INPUT_RANGE`, ...) are errors that say which. 1D `.cube` tables are not supported.
  - Setting both `lut` and `lut_source` is an error. A literal `lut` that is out of range or malformed, both params set, and an inline LUT written in `lut_source` (as old compositions had it) are `node.invalid_param` diagnostics at the param when the composition is checked; an expression-valued param fails at render with the same message.

  **Rust API:** `AssetKind::Lut`, `Asset::Lut`, `MediaResolver::Lut`, the `LutResolver` trait and `MAX_LUT_BYTES` are new, and `#[media(lut)]` declares a param of that kind. A `MediaStore` that matches on `AssetKind` handles the new variant (a store with no LUTs answers `media.not_found`). `lumen_gpu::LayoutKind::Texture3d` binds a filterable 3D texture.

- 89568da: A node param is declared as a media source in one place, and a composition can list what it needs before it renders.

  A param struct marks a `String` param with `#[media(image, video)]`, `#[media(model)]` or `#[media(environment)]`, and `by = kind` names the enum param that picks among several kinds. `media_in.source`, `model_3d.source`, `render_3d.environment_map` and an audio clip's `source_id` are declared this way. Asset validation, the schema and the browser preview now read the declaration instead of each knowing which nodes take sources.

  `Composition::media_dependencies()` returns the distinct sources a composition's nodes and audio clips name as written, with the kinds each use reads and where it is used (node and param, or audio clip, inside a template too). A source an expression computes is listed as dynamic, and the font families text uses are listed apart from media. The browser bindings expose it as `mediaDependencies(compositionJson)`, typed as `MediaInventory` in `@lumiscia/lumen-types`.

  The generated schema gives each such param `x-lumen-media` (`{ "kinds": ["image", "video"], "selectedBy": "kind" }`), and `@lumiscia/lumen-types` exports the generated `nodeMediaSources` table (node kind → param → kinds) with `MediaSourceParam` and `MediaSourceKind`. The preview reads it to tell what a `media` entry holds.

  **Breaking for Rust:** `PropertyDef` has a `media` field, and the `Node` and `NodeParams` traits have a required `for_each_media_source`; hand-written implementations must add it (the `Node` and `Delegate` derives do). `lumen_engine::media::resolve_asset_of` accepts any of several kinds. `LumenPreviewBindings` has a required `mediaDependencies`, so a bindings object built by hand must add it. Compositions change in one way only: a name in `compositions` may be at most 256 bytes long; a longer one fails with `document.invalid`.

- 6528c7b: The browser preview draws `model_3d`. Pass each model's `.glb` file in `media`, under the name its `source` uses, as you would an image:

  ```ts
  const fox = composition.addNode({
    type: "model_3d",
    params: { source: "fox", animation: "Walk", scale: [0.01, 0.01, 0.01] },
  });
  // ...wire `fox` into a merge_3d or render_3d as usual.

  mountPreview(host, {
    preview,
    composition,
    media: { fox: "/models/fox.glb" },
    wasmUrl,
    workerUrl,
  });
  ```

  A name that a `model_3d` uses is read as a model, and so is a blob of type `model/gltf-binary`; a source that only an expression names needs `{ kind: "model", source }` when neither its name nor its blob's type says. An `asset:<id>` source is a `media` name like any other. A `model_3d` or `media_in` inside a `compositions` template now says what its `media` entry holds just as one at the root does, so an image a template reads no longer needs a `kind` either.

  Models load with the composition, as images do: the preview finishes loading, and draws its first frame, once every model has arrived, and until then keeps showing what it showed before. A model that can't be fetched fails the load with `load_failed`, naming the source. A file that isn't a model Lumen can read fails the load with the `media.*` code a render would give, before anything is drawn. A model left out of `media` is released, along with its GPU copy.

  The preview now parses the composition before it fetches any media, so a composition the engine rejects fails at once instead of after its media has loaded. A preview built without 3D support reports `node.unsupported` for a `model_3d` without fetching its file.

- a37b057: A model's animation clips and materials can be listed, so `animation` and `texture_material` no longer have to be guessed from an error.

  An uploaded model's media object has `kind: "model"` and a `metadata` listing them, read once when the upload completes and returned by `GET /media/:id`:

  ```json
  {
    "kind": "model",
    "metadata": {
      "animations": [
        { "index": 0, "name": "Walk", "duration": 0.7 },
        { "index": 1, "duration": 2 }
      ],
      "materials": [{ "index": 0, "name": "screen", "hasBaseColorTexture": false }],
      "cameras": []
    }
  }
  ```

  In the browser, `modelInfo` on the bindings reads a `.glb` and returns the same lists, throwing on a file a render could not read:

  ```ts
  const { modelInfo } = await createLumenBindings().preview();
  const { animations, materials } = modelInfo(new Uint8Array(await file.arrayBuffer()));
  ```

  `TemporaryMedia` has `kind` and `metadata` (`MediaKind`, `MediaMetadata`), `@lumiscia/lumen-types` has `LumenModelInfo`, and `uploadMedia` knows `.glb` file names. The error for an `animation` or `texture_material` the model lacks now lists at most 20 names, then how many more there are.

- 6487216: `@lumiscia/lumen-preview` exports only what an application embedding a preview needs. The media bridge, the audio engine and the controller plumbing are no longer public, and the bindings contract moves to a new `@lumiscia/lumen-preview/advanced` subpath.

  The root entry now exports:

  - `createLumenPreview`, `LumenPreviewContext`, `mountPreview`, `LumenPreviewSession`
  - the state and error types: `LumenPreviewState`, `LumenPreviewError`, `LumenPreviewErrorCode`, `LumenPreviewListener`, `LumenPreviewMediaState`, `LumenPreviewPatch`, `LumenPreviewTransport`
  - the option and input types: `LumenPreviewSessionOptions`, `LumenPreviewSessionInputs`, `LumenPreviewComposition`, `LumenPreviewMedia`, `LumenPreviewMediaEntry`, `LumenPreviewMediaKind`, `LumenPreviewFonts`, `LumenPreviewRange`, `LumenLogLevel`, `LumenAudioEngineOptions`
  - the callback types: `LumenPreviewStats`, `LumenPreviewStatsCallback`, `LumenPreviewTimeUpdate`, `LumenPreviewTimeUpdateCallback`
  - `MediaFailure`, the type of `LumenPreviewError.media`, re-exported from `@lumiscia/lumen-types`
  - the source types a `media` or `fonts` entry takes: `MediaSourceInput`, `BlobMediaSourceInput`, `BufferMediaSourceInput`, `UrlMediaSourceInput`

  `@lumiscia/lumen-preview/advanced` exports only types, the contract of a custom host built on `@lumiscia/lumen-preview/worker-host`: the bindings it supplies (`LumenBindings`, `LumenPreviewBindings`, `LumenPreviewControllerBinding`, `LumenMediaTarget`) and the types the worker's messages carry (`VideoSourceRegistration`, `PreviewClock`). The worker's `load` message carries `[source, entry]` pairs of the page's `media`, and the worker works out what to load. `@lumiscia/lumen-bindings` implements the bindings. Every type that appears in a signature of the root, `/advanced`, `./preview` or `./worker-host` can be imported from the root or `/advanced`, apart from types of `@lumiscia/lumen-types` and `mediabunny`.

  `LumenPreviewMediaEntry` now lists its `fps`, `formats` and `track` fields itself instead of extending `VideoSourceRegistration`; the shape is the same.

  Removed from the root entry:

  | Removed                                                                                                                                                                                                                                                                                                                                               | Where it went                      |
  | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
  | `LumenAudioEngine`, `defaultAudioWorkerUrl`, `defaultAudioWorkletUrl`, `AudioSourceRegistration`                                                                                                                                                                                                                                                      | Internal                           |
  | `createLumenPreviewRuntime`, `LumenPreviewRuntime`, `LumenPreviewController`, `resolveLumenPreviewBindings`, `LumenPreviewBindingSource` (and the controller's `registerImageSource`, `registerModelSource`, `registerVideoSource`, `registerVideoSourceBytes`, `loadVideoFrame`, `loadFrameRequirements` and `renderNowAsync`, which nothing called) | Removed                            |
  | `ImageSourceRegistration`, `VideoFrameMetadata`, `VideoFramePayload`, `VideoFramePixels`, `DecodedImageFrame`, `FrameRequirementsPayload`, `FrameRequirementsVideoPayload`, `LumenMediaBridgeOptions`, `NativeVideoFrameTarget`, `MediaRegistration`, `RegisteredImageSource`, `RegisteredModelSource`, `RegisteredVideoSource`                       | Internal                           |
  | `VideoSourceRegistration`, `LumenMediaTarget`                                                                                                                                                                                                                                                                                                         | `@lumiscia/lumen-preview/advanced` |
  | `LumenBindings`, `LumenPreviewBindings`, `LumenPreviewControllerBinding`                                                                                                                                                                                                                                                                              | `@lumiscia/lumen-preview/advanced` |

  The `./audio-engine`, `./media` and `./session` subpaths are removed too, and so is everything they exported (`LumenMediaBridge`, `LumenMediaError`, `toUint8Array`, `createVideoTimeline` and the rest of the media bridge). `./preview` and `./worker-host` stay as they were. `@lumiscia/lumen-react` and `@lumiscia/lumen-svelte` no longer re-export the `MediaRegistration` type.

  Migrating:

  | Before                                                                                 | After                                                                                         |
  | -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
  | `import type { LumenBindings } from "@lumiscia/lumen-preview"`                         | `import type { LumenBindings } from "@lumiscia/lumen-preview/advanced"`                       |
  | `import { LumenMediaBridge, … } from "@lumiscia/lumen-preview"` or `…/media`           | No replacement. Pass `media` and `fonts` to `mountPreview` or `Player`.                       |
  | `LumenAudioEngine`, `defaultAudioWorkerUrl()`                                          | No replacement. Pass `audio.workerModuleUrl` to `mountPreview` to serve the worker elsewhere. |
  | `createLumenPreviewRuntime(bindings)` and the controller types                         | No replacement. Mount with `mountPreview`, or host the worker with `…/worker-host`.           |
  | `import … from "@lumiscia/lumen-preview/session"`                                      | `import … from "@lumiscia/lumen-preview"`                                                     |
  | `MediaRegistration` from the root, `@lumiscia/lumen-react` or `@lumiscia/lumen-svelte` | No replacement. Pass the page's `media` entries as they are.                                  |

- 1879afe: Every media source that can't be used fails the same way, for images, videos, audio, fonts, models and environment maps, in the engine, `check`, `lumen-server`, `lumen` and the preview.

  A failure names the source as the composition wrote it, the kinds the place using it reads, the kind it is when that is established (a container such as MP4 or WebM can't be told as video or audio from its header, so it has no `found` until it is opened), where it is used (node and param, audio clip, template), and why, with one of five public codes:

  | Code                | Means                                                                                                                                       |
  | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
  | `media.not_found`   | Nothing is at the source: no file, no URL answer, no asset with that id                                                                     |
  | `media.wrong_kind`  | The source is another kind of media than the use reads, such as a video in an `image` node or a font that is a PNG                          |
  | `media.unsupported` | The engine identifies the data (a container, codec, glTF extension, `.gltf` JSON, WOFF) and doesn't read it                                 |
  | `media.too_large`   | Over a limit (file bytes, pixels, the device's texture size, a model's counts), with the `limit` and the `actual` value when they are known |
  | `media.decode`      | The data is corrupt, truncated, contradicts itself, or is in no format the engine identifies                                                |

  `media.decode` and `media.frame_out_of_range` keep their codes. `check` reports missing and wrong-kind `asset:` references with these codes and the JSON pointer of the param or audio clip, also inside templates. `lumen-server` carries the engine's code through unchanged, and marks a render retryable only for a shortage that can pass (out of memory or file descriptors, `EAGAIN`, a busy device), in the engine's reads, in FFmpeg's open and decode, and while resolving a path. Failures after a source opened name it as the composition wrote it, and the HTTP error message never shows a path on the server. A `.gltf` JSON file is `media.unsupported` in renders and in the upload probe; other text that starts with `{` is `media.decode`. The upload probe's rejection reasons end with the code, such as `(media.too_large)`. `lumen` prints `lumen failed (media.not_found): ...`.

  The thrown error of the WASM bindings carries `code` (the dotted code for a media failure) and `media` (the structured fields). `LumenPreviewError` has a new `media` field with them, typed as `MediaFailure` in `@lumiscia/lumen-types`, and it is `null` for other failures. The preview's own reasons agree with the engine's: an audio-only file registered as video is `media.wrong_kind` (found `audio`), a video the browser can't decode is `media.unsupported`, and a file it can't open or identify is `media.decode`.

  Migrating:

  | Before                                                                         | After                                                                                           |
  | ------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------- |
  | `asset.not_found` (check, render)                                              | `media.not_found`, with the source `asset:<id>`                                                 |
  | `asset.wrong_kind` (check, render)                                             | `media.wrong_kind`                                                                              |
  | `media.not_found` for a missing file, URL, font or model                       | `media.not_found` (unchanged), now with the kinds wanted and where it is used                   |
  | `media.decode` for a file of another kind, an unsupported codec or a size cap  | `media.wrong_kind`, `media.unsupported` or `media.too_large`; corrupt data stays `media.decode` |
  | Rust `MediaError::{SourceNotFound, Decode, AssetNotFound, AssetWrongKind}`     | `MediaError::Failed(MediaFailure)`; build one with `MediaError::source_not_found` or `decode`   |
  | The 3D crate's `ModelError::TooLarge(String)` and `EnvironmentError::TooLarge` | `TooLarge { details, limit, actual }`                                                           |
  | Messages such as ``failed to decode image `a.png`: ...``                       | ``image `a.png` (node 3 `source`) failed to decode: ...``; match the `code`, not the message    |
  | An upload probe's rejection reason                                             | The same reason followed by its code, such as `... (media.decode)`                              |

  ```json
  {
    "severity": "error",
    "code": "media.wrong_kind",
    "path": "/nodes/4/params/source",
    "node": 5,
    "message": "`asset:clip` (node 5 `source`) is a video, not an image"
  }
  ```

- d247928: The preview converts colour as a render does. Images are decoded with their embedded colour profile honoured and converted to sRGB explicitly (`createImageBitmap` with `colorSpaceConversion: "default"`, read back through an sRGB 2D canvas), whatever the display, so a Display P3 photo looks as it does in a render within 8-bit rounding. Video frames handed to the engine as YUV planes now carry the source's tagged primaries and transfer, so BT.2020 and Display P3 video is converted to BT.709 and PQ and HLG video is tone-mapped to SDR as a render does, instead of being read as SDR BT.709. A YUV tag the engine doesn't convert, such as a `linear` transfer or unknown primaries, warns once per source with `media.color_unsupported`, as a render does. Video frames the browser hands over as RGB in other primaries or another transfer are drawn on an sRGB canvas, which converts them; sRGB, BT.709 and BT.601 ones are copied as they are.

  The preview is still not pixel-identical to a render. 16-bit images arrive in the browser at 8 bits, and colour outside sRGB is clipped there. Images pass through an 8-bit canvas that stores colour premultiplied, so straight colour at very low alpha is coarsely rounded, as before. Browsers' decoders and colour management differ, by a code or so.

  `setVideoFrameYuv` on the preview's wasm controller takes two more optional arguments at the end, `primaries` and `transfer`, the source's WebCodecs tags; a host calling it directly that leaves them out gets BT.709 SDR as before.

- d63ba1d: The browser preview loads `.cube` LUTs, and a failed render tells the host the engine's code for it.

  - A `color_grade` with `lut_source` works in the preview. Put the `.cube` file in `media` under the name `lut_source` holds, and it loads like a model or an environment map: `pending`, then `ready` or `failed`, counted in `state.media`, awaited by `whenReady()`, fetched abortably and released when the composition stops naming it. It is read in full when it is registered, so a file that isn't a table the engine can use fails the load with the `media.decode`, `media.unsupported` or `media.too_large` a render would give.
  - `LumenPreviewMediaKind` gains `"lut"`. An entry whose source is a `File` named `*.cube`, or a string, `URL`, `Request` or `{ kind: "url" }` source whose path ends in `.cube`, is read as a LUT without a `kind`.
  - The wasm controller gains `setLut`, `hasLut` and `removeLutSource`, and `LumenMediaTarget` gains them as optional members. `setLut` throws, with `media`, on a file it can't read.
  - **A `render_failed` error now carries the engine's code.** Its `diagnostics` hold one `LumenDiagnostic` with that code (`render.gpu`, `render.limit`, `render.node_evaluation` and the others the engine lists), severity `error`, an empty `path` and the message, so `onError` can tell a composition that needs fixing from a GPU fault. It was always empty for a render failure. A render that failed on a media source keeps `diagnostics` empty and says so in `media`. The `render-failed` worker event gains a required `diagnostics` array.

- 7a87028: The browser preview loads every kind of media one way. What the engine lists the composition reading, joined with the page's `media` and `fonts`, decides what is fetched: images, videos, audio, models, environment maps and fonts each go `pending`, then `ready` or `failed`, and are released when the composition stops naming them.

  - `session.whenReady()` and `preview.whenReady()` resolve once a frame of the current composition is drawn and nothing it needs is pending, with the error that stopped it loading, the `render_failed` error of a first frame that couldn't be drawn, an `audio_failed` error, or `null`. They never reject, so check the value; a composition, `media` or `fonts` change starts them again.
  - A model or environment map is read in full before it counts as ready, so a file that isn't one fails the load with the `media.*` code a render would give. A video is ready once its stream is opened; its frames decode as playback reaches them.
  - `state.media` counts the composition's sources as `{ pending, ready, failed }` (the new `LumenPreviewMediaState` type).
  - While anything is pending the preview holds its last frame, at its size, and playback holds too: the playhead stops and the audio pauses until everything has settled. Playback also waits when the frame it is on has spent 100 ms decoding its video frames, so sound can't run ahead of the picture. A load fails as soon as one source fails, and cancels what was still loading for it.
  - Environment maps (`render_3d.environment_map`, Radiance `.hdr` or OpenEXR `.exr`) load from `media` like models. `LumenPreviewMediaKind` gains `"environment"`.
  - Source names follow `lumen-server`'s rules, checked against a fixture both test suites read. The `@lumiscia/lumen-preview` README has the table.
  - `runtimeUrl` on `mountPreview`, `LumenPreviewSession`, and the React and Svelte `Player` names one directory serving `worker.js`, `lumen_wasm_bg.wasm`, `audio-worker.js` and `audio-worklet.js`, and every runtime URL not passed on its own comes from it, with its query kept on each file. With it, `wasmUrl` and `workerUrl` are optional. Without it nothing changes.
  - The wasm controller gains `setEnvironment`, `hasEnvironment` and `removeEnvironmentSource`, and `LumenMediaTarget` gains them as optional members. `setModel` and `setEnvironment` throw, with `media`, on a file they can't read.

  Breaking changes, each where the old behaviour differed between kinds:

  | Before                                                                                                                                | After                                                                                                                                                                                   | Migrating                                                                    |
  | ------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
  | Every `media` entry was fetched, and one whose kind couldn't be told failed the load with "needs a kind".                             | Only the entries the composition reads load. When an expression computes a source, each entry is also read as the kind it reads, unless the entry's `kind` or blob type says otherwise. | Give entries of other kinds a `kind` when an expression computes a source.   |
  | A `kind` on an entry chose how it was read.                                                                                           | A `kind` the composition doesn't read the source as fails as `media.wrong_kind`.                                                                                                        | Drop the `kind`, or fix it to the kind the node reads.                       |
  | A source written as a URL (`https://…`), with another `scheme://`, empty or with a `..` part loaded if `media` had an entry under it. | It fails as `media.not_found`, as it does on `lumen-server`.                                                                                                                            | Name the source (`intro.mp4`) and pass the URL in `media` under that name.   |
  | Images, videos, models and fonts held the last frame while a composition loaded, but playback ran on and audio loaded on its own.     | Every kind holds the frame, and playback pauses while any source, audio included, is pending.                                                                                           | None needed. Await `whenReady()` before `play()` to start without the pause. |
  | Every `media` and `fonts` entry stayed registered while the page passed it, named by the composition or not.                          | Only what the composition names stays registered; the rest is unregistered and its memory freed. A source the old and new compositions share stays loaded.                              | None needed.                                                                 |
  | `LumenPreviewTransport` had `pause`, `play` and `seek`.                                                                               | It also has `whenReady(): Promise<LumenPreviewError \| null>`.                                                                                                                          | A custom transport passed to `preview.attach()` implements `whenReady`.      |
  | `wasmUrl` and `workerUrl` were required on `LumenPreviewSessionOptions`.                                                              | Both are optional when `runtimeUrl` is set; without either, the session fails to start with `worker_failed`.                                                                            | None needed.                                                                 |

- 1badd98: The preview player can loop, change speed, change volume, play a section and tell you when it ended. `mountPreview`, `session.update()` and the React and Svelte `Player` take these, and apply them live without a remount or a restart:

  - `loop`: plays on from the start of the range at its end, with no gap and no repeated or dropped frame, audio included.
  - `rate`: 0.25 to 4. Audio follows it, with its pitch (it is resampled, not time-stretched). Changing it while playing keeps the current time.
  - `volume` (0 to 1) and `muted`: applied in a gain node over about 50 ms, so they don't click. Un-muting restores the volume.
  - `range: { in, out }`: plays frames `in` to `out - 1` (`out` is exclusive). Seeks land inside it, lookahead decoding stays inside it, and `null` restores the whole timeline. An `out` past the end is cut to it with a console warning.
  - `onEnded`: called once when playback reaches the end of the range without `loop`.
  - `onTimeUpdate({ frame, timeMs })`: called at most once for each frame shown. It costs nothing while unset and doesn't re-render a React or Svelte component.

  A value that can't be used (a `rate` outside 0.25 to 4, a `volume` outside 0 to 1, a malformed `range`, or a non-finite number) is reported through `onError` and the state's `error` with the new code `"invalid_option"`, and the whole update is rejected: the previous inputs and options stay in effect. `session.loop`, `rate`, `volume`, `muted` and `range` read the options in effect.

  ```tsx
  <Player
    preview={preview}
    composition={composition}
    range={{ in: 30, out: 90 }}
    loop
    rate={1.5}
    volume={0.8}
    onEnded={() => setPlaying(false)}
  />
  ```

  **Breaking:** playback no longer loops by default. Before, the preview wrapped round the whole composition forever; now it stops on the last frame and calls `onEnded`, and playing again from there starts over. Pass `loop` to keep the old behaviour. `LumenPreviewErrorCode` gains `"invalid_option"`, so an exhaustive `switch` over it needs a new case.

### Patch Changes

- d09b553: Documentation for 3D. The `lumen-sdk`, `lumen-shared` and `lumen-preview` READMEs link to the new 3D guide, and `lumen-shared`'s shows a scene. The descriptions of a 3D material's `color` and `shadow_catcher` params, which `lumen-types` carries as doc comments and `lumen-bindings` as node metadata, now say that only an image plane has a raster to multiply by `color` or to count in `shadow_catcher`. Nothing about how a composition renders changes.
- Updated dependencies [ec34c26]
- Updated dependencies [d09b553]
- Updated dependencies [4bacce6]
- Updated dependencies [8ef4ee5]
- Updated dependencies [97c7016]
- Updated dependencies [c4d3140]
- Updated dependencies [c657075]
- Updated dependencies [c4d3f90]
- Updated dependencies [dc06fed]
- Updated dependencies [d3e4ce9]
- Updated dependencies [89568da]
- Updated dependencies [16aae16]
- Updated dependencies [b9cc4f1]
- Updated dependencies [a37b057]
- Updated dependencies [1879afe]
- Updated dependencies [c0f96e6]
- Updated dependencies [5233133]
- Updated dependencies [fe146b5]
- Updated dependencies [ac4bc51]
- Updated dependencies [0382574]
- Updated dependencies [f045a94]
- Updated dependencies [ef94bcb]
- Updated dependencies [49b2878]
- Updated dependencies [3ab8aa0]
  - @lumiscia/lumen-types@0.6.0-beta.0

## 0.5.1

### Patch Changes

- Updated dependencies [6285ab0]
- Updated dependencies [87164d8]
  - @lumiscia/lumen-types@0.5.1

## 0.5.0

### Minor Changes

- 4df3509: Diagnostics reach the TypeScript packages. The wasm bindings add `check(json, fonts?)`, which returns what is wrong with a composition without loading it, and a composition `loadComposition` rejects throws with the same `diagnostics`. `LumenError` in the SDK has `diagnostics`, filled when a render is rejected for an invalid composition. The preview and both `Player` components take `onError`, which receives each failure with its diagnostics. `LumenDiagnostic` is exported from `@lumiscia/lumen-types`.
- 29f9e9b: `Player` no longer takes `bindings`: `<Player preview={preview} composition={composition} />` is enough. React and Svelte now depend on `@lumiscia/lumen-bindings` and start its preview worker and wasm from where they're installed, which Vite and plain ESM both resolve. A page that serves them elsewhere passes `workerUrl` and `wasmUrl` to `Player`.

  This is breaking. `mountPreview` and `LumenPreviewSession` take `wasmUrl` and `workerUrl` in place of `bindings`, and `@lumiscia/lumen-bindings/urls` exports the defaults without loading the wasm. `LumenWorkerBindings` is gone, and `createLumenBindings` from `@lumiscia/lumen-bindings` no longer takes `previewWorkerUrl`; it only loads the wasm on the calling thread.

- 8b9b483: Updating a preview's composition now keeps the playback position instead of rewinding to frame 0, and a preview that was playing keeps playing. The worker starts the new composition on the clock it was already following, so frequent updates, such as from a dragged slider, neither hold playback back nor step the frame backwards. A paused position past the new end parks on the last frame, and playback carries on round a shorter loop. Audio with an unchanged timeline plays on undisturbed. A changed audio timeline restarts the mix at the current position. A seek made during an update applies once it loads, clamped to the new length.

### Patch Changes

- 92b28e3: Every package now has a README, so its npm page describes it.
- bc958b9: When audio starts and then stops arriving for good, the preview no longer freezes silently. After 10 seconds of continuous underrun during playback it reports `audio_failed` once and keeps the video playing without audio until the next play, seek or composition load.
- 5260e32: The preview hands video to the engine as the browser's native YUV planes, and the engine converts them with the same matrix as a server render, instead of leaving the conversion to the browser. Untagged video now looks the same in the preview and in a render: below 720 rows it's BT.601, and from 720 rows it's BT.709. Chrome used to pick BT.709 for sizes like 960×540 and 720×576, and Safari for everything, including video tagged BT.601. Video also shows in Safari again, which ignored the RGBA conversion and left frames black. Rotated video is rotated by the engine.
- Updated dependencies [6cddffa]
- Updated dependencies [db420ff]
- Updated dependencies [d21228a]
- Updated dependencies [4df3509]
- Updated dependencies [428e0a7]
- Updated dependencies [8a28aa1]
- Updated dependencies [08a87a7]
- Updated dependencies [3861bfd]
- Updated dependencies [53e1e41]
- Updated dependencies [3665a2c]
- Updated dependencies [b7342d2]
- Updated dependencies [f31d22c]
- Updated dependencies [8857666]
- Updated dependencies [48ad23c]
- Updated dependencies [c491e28]
- Updated dependencies [92b28e3]
- Updated dependencies [1d76f93]
- Updated dependencies [404f117]
- Updated dependencies [ef422d1]
- Updated dependencies [5db9958]
  - @lumiscia/lumen-types@0.5.0

## 0.4.0

### Minor Changes

- b4df9b5: The frame graph is now the only renderer. The compiled plan path and the `LUMEN_FRAME_GRAPH` flag are gone, so every frame is recorded with pooled textures and cached programs.

  Behaviour changes:

  - A shader that writes fewer pixels than it did on the previous frame no longer leaves the old pixels behind. What it doesn't write is transparent.
  - If a source's first output frame shows it twice and only the second import fails, the render fails with the "would change" error instead of moving both uses to CPU decoding.
  - Video jobs can hold more VRAM.
  - Shaders chosen by an expression build at first use. A bad literal shader still fails at compile time when the output can reach it.
  - `compile()` now checks every branch connected to the output, not only what frame 0 shows, even if no frame ever reaches it. A bad literal shader or uniform under a clip that hasn't started, a zero-duration clip, or any layer of an expression switch, including one like `selected_layer: "=0"`, fails at compile. Disconnected nodes, unplayed templates and the unselected layers of a literal switch still aren't checked.
  - `compile()` no longer evaluates uniform expressions, so one giving the wrong component count fails at the frame that uses it. Literal uniforms are still checked at compile, including the length of a vector with expression components.
  - `render_frame_into_external` accepts more targets: a `COPY_DST` texture of the right size and format no longer needs the other usages. A wrong size or format is still refused, with a reworded error.

  For the preview: the WASM `LumenPreviewController` no longer has `setLookaheadCount`, because there is nothing to build ahead. `setLookaheadCount` on the `@lumiscia/lumen-preview` controller and the `lookaheadCount` prop still set how far ahead media loads.

  For Rust: `lumen-engine-gpu` loses `RenderPlan`, `RenderPlanBuilder` and the plan resources, keeping `Recorder`. `GpuCompositionRenderer` loses `compile_with_media`, `precompile_frame*`, `set_plan_cache_budget`, `compiled` and the plan counters. `plan_cache_bytes` is now `held_bytes` and `cached_pass_count` is now `skipped_pass_count`. `RasterHandle` holds the texture itself, and `ExternalTexture` constructors no longer take a domain. `lumen-local`'s summary prints `held_bytes`, `skipped_passes` and `submitted_passes`.

- f5b04fa: Preview errors are readable and precise. `preview.error` is now the message rather than a stack trace, with the stack still logged to the console. Media failures always name their source, through the message and the new `LumenMediaError.sourceId`. Render failures from the WASM bindings are now `Error` objects rather than strings, and a video frame that isn't loaded yet has `code: "media_frame_out_of_range"`. Only that code makes the preview load the frame and render again, so an unrelated error that happens to contain the words "media frame" and "out of range" is no longer retried.
- 4891f45: Preview audio now mixes like export and reads the timeline the engine parsed, stops as soon as a composition or media reload begins, and reports sources that fail to load instead of failing silently. Replaced or removed media is cancelled and can no longer overwrite newer sources. The package no longer ships its tests. Decoded frames and inputs no longer leak, and failed media loads can be retried. Breaking: `timelineMode`, `native-samples`, the `audioTimeline` session option, Mediabunny `Source` inputs and the audio schedule and parsing helpers are gone, and a video with no `fps` and no readable frame rate is now an error.
- 9494d2c: The preview now has one transport and one clock: a session always renders in a worker, on a canvas it creates inside a host element, so remounts and replaced compositions can't fail on a canvas that was already transferred.

  - `Player` renders a `<div>`, and `className`, `class` and `style` apply to it. The canvas fills it and keeps its aspect ratio.
  - `compositionJson` becomes `composition`, an object or anything with `toJSON()`. `mediaSources` and `audioSources` become one `media` map of alias to source, with kinds inferred from the composition. The new `fonts` map registers fonts by family.
  - `session.attach` takes the host element and never rejects. `mountPreview(host, options)` creates and attaches a session. Failures reach `error`, with a typed `errorCode`: `audio_failed`, `load_failed`, `render_failed`, `webgpu_unavailable` or `worker_failed`.
  - A session needs bindings that name a worker, so `bindings` is now `LumenWorkerBindings`. There is no main-thread driver and no fallback to one. `createLumenPreviewRuntime` stays for code that drives a controller directly.
  - `preview.seek` returns a promise: true once the frame is on screen or a newer seek's is, false if a load or failure got in first. `preview.controller` and `preview.reset()` are gone.
  - A failed load isn't retried until an input changes.
  - A composition too slow for its frame rate drops frames and still answers pause and seek.
  - `dispose` stops a worker still starting and settles `attach` at once, and options changed during startup apply once the worker is ready.
  - A playback holds for audio for about a second. If none has played by then, as on a page with no user gesture or with a mixer that sends nothing or sends late, video runs on elapsed time for the rest of that playback, and audio joins at that position when it arrives, without playing anything older. Once audio has played on time, it leads the clock and holds through an underrun, ramping back up when it returns. A source change more than a second into a playback spends the hold, so that change and any later underrun in the playback are silent gaps instead.
  - The wasm `LumenPreviewController` loses `play`, `pause`, `isPlaying`, `tick`, `targetFrameDurationMs` and `targetFrameForTimeMs`, and the runtime controller loses `tickAsync`. `renderNowAsync` and `setFrame` remain, and `prepareFrame` and `renderPrepared` are new.
  - In Svelte, read state from `preview.state`, a single reactive snapshot. `preview.frame`, `preview.isPlaying` and the other mirrored fields are gone. `PlayerProps` and `MediaRegistration` are exported from the root, and declarations are generated.

- cb03d75: Removes preview exports nothing used. `createLumenPreviewRuntime` now returns only `LumenPreviewController`, and `LumenMediaStore`, `LumenRenderer` and `registerFontFamilyBytes` (use `registerFontFamily`) are gone from `@lumiscia/lumen-preview` and `@lumiscia/lumen-bindings`. The controller drops `togglePlay` (use `play` and `pause`), `frameRequirementsWindow`, `snapshot`, `setCompositionSyncMs` and `recordRenderTiming`. The media helpers, such as `LumenMediaBridge`, `fetchBlob` and `normalizeFps`, are imported from `@lumiscia/lumen-preview/media` instead of the package root.
- 37823f6: `@lumiscia/lumen-bindings` ships one wasm build instead of four.

  - `.` is now `/browser`, which works without a bundler and takes optional `previewWasmUrl` and `previewWorkerUrl` overrides. A pre-bundled preview worker ships at `/browser/worker.js`.
  - `/bundler` stays as the Vite entry and needs no configuration. Remove `vite-plugin-wasm`, `vite-plugin-top-level-await` and any `optimizeDeps.exclude` for these packages.
  - `/node` loads the same wasm with `initSync`. It parses compositions; rendering still needs a browser.
  - `/web`, `/nodejs` and `/no-modules` are gone. Use `/browser`, `/node`, or `initSync` from `/browser`.
  - `createLumenBindings` returns a plain object, and the `LumenBindings` class, its `target` field, `LumenBindingsLike` and `LumenPreviewBindingsModule` are gone. Non-URL wasm inputs go through `initSync`.
  - `createLumenPreviewWorkerHost` no longer takes `previewWasmUrl`, because the session sends the worker the URL from its bindings.
  - `preview()` shares one compile across overlapping calls, and an instance already installed stays, including one from `initSync`, so a late init can no longer invalidate live controllers. The one exception: on Chromium's main thread, a wasm over 8 MB installs asynchronously, and it replaces an instance that `initSync` installed from a different, smaller wasm in the meantime.

### Patch Changes

- aeca11d: Rendered output for video inputs changes intentionally: `lumen-local` and `lumen-server` now convert video with its tagged colour matrix and range, where they used to read everything as limited-range BT.601. Untagged video reads as BT.709 from 720 lines up and BT.601 below. Phone video with a rotation flag now renders upright at its display size, native and in the browser preview. Files whose first frame has a non-zero timestamp now show the right frames, and files with several video tracks use the one FFmpeg ranks best. `lumen-local` no longer runs out of memory on long clips, because each video source now caches at most 64 frames or 256 MiB.

  Breaking: a video with no usable frame rate or duration now fails to open with `unable to determine stream frame rate` or `unable to determine stream frame count`, where it used to get an invented frame rate or a one-frame length.

  For Rust: `VideoStreamInfo` gains `rotation`, `frame_rate` and `start_time`, its `width` and `height` are now display dimensions, and `InputContext::duration_us` is new.

- Updated dependencies [c1c57b2]
- Updated dependencies [b6ece6b]
- Updated dependencies [6b3a821]
- Updated dependencies [0003560]
- Updated dependencies [75572c3]
- Updated dependencies [eb354e6]
- Updated dependencies [4f3894f]
- Updated dependencies [93fb454]
- Updated dependencies [5a0939c]
- Updated dependencies [37500c3]
- Updated dependencies [f35c132]
- Updated dependencies [0d47151]
- Updated dependencies [e3d02e6]
- Updated dependencies [ca87eaa]
  - @lumiscia/lumen-types@0.4.0

## 0.3.1

### Patch Changes

- c44cca1: Preview audio now loops with the video. When playback passes the end of the timeline, the audio engine wraps back to 0 at `duration_frames / fps` instead of playing on past the end. Nothing on the audio timeline at or past the end is mixed, and `currentTimeMs()` returns the position within the loop instead of clamping to the duration. With the worker driver, audio and video now jump back to 0 together. With the main-thread driver, video no longer freezes on the last frame while audio carries on. Loop lengths that aren't a whole number of samples, such as at 29.97 fps, stay in phase over repeated loops. A timeline with a zero or invalid duration doesn't wrap.
- b506afc: Play audio clips whose source has no decodable audio, such as a video without an audio track, as silence instead of failing the preview.

## 0.3.0

### Patch Changes

- 482ec57: Update runtime dependencies to their latest releases.
- e030363: Keep preview commands applied while a render is in flight, reuse the GPU device across composition and media changes, and bound the wasm video frame cache by bytes through `frameCacheCapacity`.

## 0.2.2

## 0.2.0

### Minor Changes

- 072169a: Replace legacy node property metadata with typed node params.
- cb6f4dc: Add external GPU frame targets and GPU media import plumbing for lower-copy render and encode paths.

## 0.1.0

### Minor Changes

- 906481a: Prepare the Lumen TypeScript package family for coordinated public releases.
