# @lumiscia/lumen-cli

## 0.8.3

### Patch Changes

- Updated dependencies [61a6da3]
  - @lumiscia/lumen-types@0.8.3

## 0.8.2

### Patch Changes

- @lumiscia/lumen-types@0.8.2

## 0.8.1

### Patch Changes

- @lumiscia/lumen-types@0.8.1

## 0.8.0

### Minor Changes

- 6c0a273: Calculate root timeline and audio durations from bound media, and use `audioClip` timing expressions to drive picture or other animated properties. Probe media before planning output so native and browser renders use the resolved duration.
- fb401df: Bind composition source names and font families to media-root files with --assets in the CLI and the matching assets option in @lumiscia/lumen-cli.
- 8fc9936: Place a composition's sound with an audio clip, independent of the picture. A `clip` node is silent; an audio clip with `composition` plays that template's audio timeline with the clip node's frame keys (`start_frame`, `duration_frames`, `range_start_frame`, `range_end_frame`, `on_end` of `hide`, `hold` or `loop`), `props`, `gain` and fades. It has no speed, reverse or ping-pong, and placing a template with no audio warns `audio.silent_composition`. Media audio clips take `source`, `start_seconds`, `duration_seconds`, `range_start_seconds`, `range_end_seconds`, `on_end` (`hide` or `loop`), `speed`, `reverse`, `pan`, `gain`, `fade_in_seconds` and `fade_out_seconds`, in fractional seconds rounded once to 48 kHz samples; the millisecond keys, `source_id`, `source_start_ms` and `loop_ms` are gone. Solo is scoped to its own timeline, and a muted track mutes what its clips place. The planner compiles each audio timeline once and places every clip by sample, so frame 31 at 30 fps starts at sample 49,600 and partial renders match the full render. In TypeScript, `addAudio` and `audioClip` take the same snake_case keys plus `crossfade_seconds`; `audioClip` returns `start_frame`, `end_frame`, `duration_frames`, `elapsed_frames`, `progress`, `active`, `source_seconds` and `source_frame`; and `definition.place(options)` returns the clip node in `visual`, the audio clip in `audio`, and the same timing fields, with `clip(options)` equal to `place(options).visual`.
- b256fef: Use plain source names and bind files, URLs or uploaded media outside the composition. Direct `asset:` and `lumen:` references and the SDK's `assetSource` helper are removed. Template asset props are required. Declaring `assets` on a composition gives the SDK and players a list of required names. Batch uploads report progress.
- 53dcce0: Read media metadata through the `media_duration`, `media_width`, `media_height`, `media_fps` and `media_frames` builtins on every host. They work in any expression, in the root and in templates, in timing values, audio clip durations and gains, node params, template params and the props a placement binds, written directly, through document functions or with an asset prop such as `media_width(prop('film'))`. A composition's metadata reads are found once when it loads, only those assets are read, and each is read as its declared kind, so in the browser a name declared as a video takes its metadata from the video given for it and never from audio. A read of a name that is not a declared asset is `asset.undeclared` at the param, a read of a value its declared kind does not have, such as the frames of an image, is `asset.wrong_kind`, and metadata that is not available, or a value the asset does not have, fails the load naming the asset and the param; no placeholder value is used. `lumen check` and `lumen-server` read the metadata the same way, so a declared file that is missing is an error at the value that reads it; only the browser's `check` and `mediaDependencies`, which run before the page has fetched any media, evaluate no `media_*` call. `ceil` and `floor` now take a number within 1e-9 of a whole number as that whole number in every expression, so `ceil(60.0000000001)` is 60 in the timeline, in timing params and in any other param alike. A media location may now be a `field`, such as `/timeline/duration_frames`, and a `text_width` or `text_height` with a literal family nested anywhere in an expression reads that font.
- 34a0373: Give `media_in` and `clip` one static playback range: `range_start_frame`, `range_end_frame`, `reverse` and `on_end` (`hide`, `hold`, `loop` or `ping_pong`), with `clip` placed by `start_frame` and `duration_frames`. `reverse` and `on_end` take literals; the other timing params take literals and values known before the first frame, including a template param that reads the media a prop names. Speed moves to `time_remap`, which keeps only `frame` and now also remaps a scene.
- 0368ac2: Share `RenderConfig` between the CLI and SDK. Check scaled video dimensions before rendering and report GPU resource use with `--profile-nodes`.
- d5fba67: Declare assets in the composition document. A composition's root `assets` maps each media name to its kind (`video`, `audio`, `image`, `font`, `model`, `environment` or `lut`), and every media source it reads must be declared as a kind it can be read as, or check fails with `asset.undeclared` or `asset.wrong_kind`; a declared asset nothing reads is an `asset.unused` warning. `composition({ assets })` and `new Composition({ assets })` write it. `media_in.kind` is removed, as is the media inventory's `dynamic`, and a playback param (`range_start_frame`, `range_end_frame`, `reverse`, `on_end`) on an image `media_in` is an error. Media bound to a declared name must be of its declared kind however it is read, timing expressions included; a still image is never a video; a name both shown and heard needs a video with sound; and an empty source is an error where media must play. A `font_family`, or a literal family `text_width` or `text_height` measures in, that names a declared `font` must resolve on every host, and on the CLI a font family bound with `--assets` must load, `Roboto` included. A clip binds a video asset to an audio asset prop. The CLI resolves a declared name `--assets` doesn't bind as a path under `--media-root`; `lumen-server` and the browser never read media from the filesystem and refuse an unbound name, and `lumen-server` takes `--system-fonts false` to stop looking fonts up among the host's. In TypeScript, `render` and `check` don't require bindings for declared fonts, the preview players do, and `uploadAssets` uploads any subset of the declared assets.

### Patch Changes

- f8808de: Print unused asset, unused composition and silent placement warnings once before `lumen render` starts.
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

- Updated dependencies [32186e1]
  - @lumiscia/lumen-types@0.7.1

## 0.7.0

### Minor Changes

- 175f5bf: `render()` takes `scale` and `profileNodes`, the last two `lumen render` flags it couldn't pass. A test now checks that every render flag is reachable from `RenderOptions`.

### Patch Changes

- 4648d9d: The composition builder now throws where it used to build something the engine rejects or that does something other than you meant. A `timeline` with the old `duration_frames` key throws, naming `durationFrames`, instead of making a one-frame composition. `sampledKeys` throws when its keys would make an expression larger than the engine's limit of 10,000 nodes, before sampling a range that could never fit. A `wgsl_shader` array uniform given more elements than its declared length throws. A reference that `addNode` did not return gets an error that shows it and says to pass the node `addNode` returned or its bare id. A run of one operator, such as the sum `moves()` builds, is written without a bracket per step, and `-0` in an expression is written as `-0`, as the engine reads it. `toJSON()` returns a copy of what `JSON.stringify` writes, so changing the result no longer changes the composition. `addNode` now says that a spread copy of a node value has no outputs of its own and that its outputs come from the node `addNode` returns. The `HexColor` type now says it takes only `#rrggbb` or `#rrggbbaa`, and the `@lumiscia/lumen-cli` README lists the `scale` and `profileNodes` options and says `@lumiscia/lumen-sdk` needs Node 22 or later.
- 9d879e4: The `lumen` command now names a sequence's frames the same way whatever range is rendered: `%d` pads to the digits of the composition's last frame, at least four, so `--frames 28..30` of a 12,000-frame composition writes `a_00028.png` where it used to write `a_0028.png`. The server's zipped `png_sequence` and `jpeg_sequence` name their `frame_` files by the same rule. `%0Nd` pads to `N` digits as written, where it used to widen for long ranges. `render()` and `preview()` in `@lumiscia/lumen-cli` now also return `files`, the paths of every file written, one per frame for a sequence. Stills and sequence frames are written under a temporary name and moved into place once whole, as videos were, and Ctrl-C or SIGTERM stops a render and removes its temporary file instead of leaving a hidden `.lumen-*.partial` file behind. A composition larger than the GPU can draw now says so with its size, and the size after `--scale`, instead of blaming its first node. A zipped sequence of tens of thousands of frames no longer slows down as it grows.
- d0e1c57: Packages and crates now ship a NOTICE file with Lumiscia LLC's copyright and the bundled Roboto and Inter font attributions. The `lumen` binary packages also include Inter's font license.
- d17eeb0: A literal `pivot_x` or `pivot_y` on a `transform` without `custom_pivot`, a literal `samples` or `shutter` out of range on a `motion_blur`, and malformed literal `path_2d` data now fail when the composition loads, so `lumen check` reports them with their path instead of a render failing partway. `lumen render` and `lumen preview` print a composition's load errors as `lumen check` does, with the code and JSON pointer. A motion-blurred model whose animation starts or ends within the shutter is the same rendered alone as after other frames. Images tagged with an EXIF orientation, such as phone photos, are shown upright. An image a composition already rotates to make up for its tag is now turned twice, so remove that rotation.
- e456423: Image renders (`-o dir/%d.png` or `.jpg`, stills and server zips included) now read frames back through the same ring of buffers as video renders and encode them on several threads while later frames render, so the GPU keeps working and runs at a higher clock. A 360-frame 2D PNG sequence renders about 2.3× faster, a 300-frame 3D one about 3×, and a JPEG sequence about 5.8×. Output files are byte-identical. `lumen render` now prints the same timing summary for image renders as for video.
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

### Patch Changes

- d17eeb0: A literal `pivot_x` or `pivot_y` on a `transform` without `custom_pivot`, a literal `samples` or `shutter` out of range on a `motion_blur`, and malformed literal `path_2d` data now fail when the composition loads, so `lumen check` reports them with their path instead of a render failing partway. `lumen render` and `lumen preview` print a composition's load errors as `lumen check` does, with the code and JSON pointer. A motion-blurred model whose animation starts or ends within the shutter is the same rendered alone as after other frames. Images tagged with an EXIF orientation, such as phone photos, are shown upright. An image a composition already rotates to make up for its tag is now turned twice, so remove that rotation.
- Updated dependencies [ebf1532]
- Updated dependencies [8220888]
- Updated dependencies [aa9cdb7]
- Updated dependencies [7ca3dfb]
- Updated dependencies [ee44b04]
  - @lumiscia/lumen-types@0.7.0-beta.2

## 0.7.0-beta.1

### Patch Changes

- e456423: Image renders (`-o dir/%d.png` or `.jpg`, stills and server zips included) now read frames back through the same ring of buffers as video renders and encode them on several threads while later frames render, so the GPU keeps working and runs at a higher clock. A 360-frame 2D PNG sequence renders about 2.3× faster, a 300-frame 3D one about 3×, and a JPEG sequence about 5.8×. Output files are byte-identical. `lumen render` now prints the same timing summary for image renders as for video.
- Updated dependencies [49e4e82]
  - @lumiscia/lumen-types@0.7.0-beta.1

## 0.7.0-beta.0

### Minor Changes

- 175f5bf: `render()` takes `scale` and `profileNodes`, the last two `lumen render` flags it couldn't pass. A test now checks that every render flag is reachable from `RenderOptions`.

### Patch Changes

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

- eec0701: **New: `lumen preview` writes a contact sheet of a composition.** It renders frames sampled evenly across the timeline and tiles them into one `.png` or `.jpg`, so a whole composition can be seen at a glance without rendering a video.

  ```bash
  lumen preview composition.json -o sheet.png
  lumen preview composition.json -o sheet.jpg --count 20 --columns 5 --frames 30..300
  ```

  `--count` (default 12) frames are spread from the first frame of `--frames` (default the whole timeline) to its last, `--columns` (default 4) to a row on a sheet `--width` (default 1920) pixels wide, each cell at the composition's aspect ratio over a dark grey background. It also takes `--media-root`, `--font-dir` and `--max-text-glyphs`, as `lumen render` does.

- 29827be: `@lumiscia/lumen-cli` can be imported to check, render and preview a composition from a script, so running the script that builds it is all it takes. It works under Node, Bun and Deno, pipes the composition to the installed `lumen` binary and passes the binary's progress and warnings through:

  ```ts
  import { check, preview, render } from "@lumiscia/lumen-cli";

  await render(composition, { output: "out.mp4", quality: "high" });
  await preview(composition, { output: "sheet.png", count: 20, columns: 5 });
  const { ok, diagnostics } = await check(composition);
  ```

  `composition` is the JSON or anything with `toJSON()`, such as the SDK's `Composition`. A failed run rejects with a `LumenCliError` holding the exit code and stderr, and `quiet` and `signal` hide the output and stop the run. `preview()` needs a `lumen` binary with `lumen preview`.

- 7a3a9e9: `lumen render` and `lumen check` read the composition from stdin when it is `-`, so a script can pipe one in without writing a file:

  ```bash
  node composition.js | lumen render - -o out.mp4
  cat composition.json | lumen check - --format json
  ```

  Messages and the `lumen check` summary call the source `<stdin>`. Media is found under `--media-root`, which defaults to the current directory. Empty input, or stdin that is a terminal, fails with an error instead of waiting. A file named `-` is reached as `./-`.

- b8fef96: **Breaking: `lumen` now has two commands, `render` and `check`, and takes the composition as a positional argument.** The `--composition` and `--check` flags are gone, with no aliases, and `--output` has a short form, `-o`.

  Before:

  ```bash
  lumen --composition composition.json --output out.mp4 --codec hevc
  lumen --composition composition.json --output frame.png --frame 30
  lumen --composition composition.json --check --format json
  ```

  After:

  ```bash
  lumen render composition.json -o out.mp4 --codec hevc
  lumen render composition.json -o frame.png --frame 30
  lumen check composition.json --format json
  ```

  Each command takes only its own flags: `check` has `--format`, `--media-root` and `--font-dir`, and rejects the video, image and `--max-text-glyphs` flags it used to ignore, while `render` has no `--format`. The other flags and the environment variables keep their names and meanings. Bare `lumen` prints the two commands.

  `lumen render -h` and `lumen check -h` now print a line per flag, grouped into general, video and image options, and `--help` a little more. The reference that the help used to print in full (encoder order, which encoders take `--crf`, `--qp` and `--preset`, sequence numbering, environment variables) is in the [CLI README](https://github.com/lumiscia/lumen-oss/tree/main/crates/cli#readme), which the help points to.

- dea8cf4: **A composition no longer holds encoding settings.** `codec`, `quality`, `bit_depth` and `alpha` are gone from `render_settings`, and a document that still has them is rejected as an unknown field. How a video is encoded is decided by the render request, then by the codec the output container holds (`prores` in a `.mov`, `vp9` in a `.webm`), then by the host's defaults. Every surface already took these options, so move them there; `lumen render comp.json -o out.mov` with no flags still picks ProRes.

  Before:

  ```json
  {
    "render_settings": {
      "width": 1920,
      "height": 1080,
      "codec": "hevc",
      "quality": "high",
      "bit_depth": 10
    }
  }
  ```

  After, a composition with only the canvas, and the encoding on the render:

  ```json
  { "render_settings": { "width": 1920, "height": 1080 } }
  ```

  ```bash
  lumen render comp.json -o out.mp4 --codec hevc --quality high --bit-depth 10
  ```

  ```ts
  await lumen.render(composition, { codec: "hevc", quality: "high", bitDepth: 10 });
  await render(composition, { output: "out.mp4", codec: "hevc", quality: "high", bitDepth: 10 });
  ```

  `new Composition({ renderSettings })` takes only `width` and `height`. `VideoCodec` and `VideoBitDepth` stay exported from `@lumiscia/lumen-types`, which the SDK and the `lumen` wrapper now import them from.

  **Rust API:** `lumen_engine::composition::{OutputCodec, OutputSettings, BitDepth}` and `Composition::output_settings()` are removed; use `lumen_ffmpeg::{EncodeCodec, BitDepth}`. The engine's GPU encode targets take `lumen_engine::gpu::BitDepth`, which converts from `lumen_ffmpeg::BitDepth` with `From`. `lumen_server::render::resolve_encoder` reads only the request, the container and the host's config.

- 60b7798: **`lumen-local` is now `lumen`, installed from npm.** `npm install -g @lumiscia/lumen-cli` installs a prebuilt `lumen` binary for Linux on x64 and arm64 (glibc 2.28 or later) and for macOS on Apple silicon. FFmpeg 9 is linked into it with `libx264`, `libx265` (8-bit and 10-bit), `libsvtav1`, `libvpx-vp9`, `libopus` and `libdav1d`, plus the Vulkan and NVENC encoders on Linux, where NVENC takes frames through CUDA, and VideoToolbox on macOS, so nothing else needs installing. Those binaries are distributed under GPL-3.0-or-later because of x264 and x265; the source stays Apache-2.0.

  **Breaking:** the crate moves from `crates/local` to `crates/cli` and is named `lumen-cli`, and its binary is `lumen`, so `cargo run -p lumen-local --` becomes `cargo run -p lumen-cli --`. Flags and environment variables are unchanged. Errors now start with `lumen failed`.

  **AV1 uses NVENC on NVIDIA.** On a Linux host with NVIDIA's encode library, `av1` now tries `av1_nvenc`, then `libsvtav1`, instead of `av1_vulkan`, which writes wrong frames on NVIDIA. Other hosts and codecs keep their order.

  **Fixed:** `hevc_nvenc` failed to open with a `crf` or a built-in preset, because `maxrate` was set as an option of the encoder and is one of the codec context. `lumen-engine-ffmpeg` also builds against FFmpeg 9 now, which removed `AVCodec::sample_fmts`.

- 7573c49: The SDK's API types are the generated ones from `@lumiscia/lumen-types`, and the client gains the three routes it lacked.

  `Render` is a union on `status`. `waitForRender` returns a `SucceededRender`, so its `url` is a `string`, and a `failed` or `cancelled` render has `error`. A render's `progress` is a number, 0 when the API sends none, and `durationMs` and `outputBytes` are new:

  ```ts
  // Before
  const done = await lumen.waitForRender(render);
  await fetch(done.url!);

  // Now
  const done = await lumen.waitForRender(render); // SucceededRender
  await fetch(done.url);
  if (render.status === "failed") console.error(render.error.code); // FailedRender
  ```

  `TemporaryMedia` is now `Media`, and `parseMedia` rejects a body that lacks one of its fields with `invalid_response`. `RenderFailure.retryable` is always set. `MediaKind`, `MediaMetadata`, `MediaStatus`, `MediaSource`, `OutputFormat`, `FrameRange` and `RenderOutput` are the generated types, re-exported. A media source that fails a render or a request is on `LumenError.media`.

  `check`, `getMedia` and `deleteMedia` are new:

  ```ts
  const report = await lumen.check(composition, { media }); // CheckReport: { ok, diagnostics }
  const upload = await lumen.getMedia("asset:m_…"); // the id may carry `asset:`
  await lumen.deleteMedia(upload);
  ```

  `render` and `check` accept a `CompositionSource`: a `LumenComposition`, or any object with `toJSON()`. A `Composition` from another copy of the package works too. `CompositionSource` is exported from `@lumiscia/lumen-types`.

  `CheckResponse` is now `CheckReport`, in the `lumen-server-api` crate and the generated types. `@lumiscia/lumen-cli` exports the generated `CheckReport`, `CompositionSource` and `FrameRange` instead of its own copies.

### Patch Changes

- 7b4ea54: `lumen render --frame` takes a comma-separated list of frames for an output with `%d`, and writes one still per frame from a single load of the composition, fonts and media. Frames render in the order given, each file is named by its own frame number padded as the largest frame is, and a frame listed twice fails. A single value, and an output without `%d`, behave as before.

  ```sh
  lumen render film.json -o shots/frame-%d.png --frame 0,120,348,610
  ```

- 0abbc00: The platform packages of the `lumen` CLI now carry the GPL-3.0 text as `LICENSE` and, in `licenses/`, the notices of every Rust crate in the binary and the license of the built-in Roboto font.
- 590016f: `lumen render --profile-nodes` prints which nodes take the bind (CPU) time. After the summary line it lists the ten slowest nodes by their own time per frame, averaged over the frames rendered, then what all nodes took against the frame's `bind_ms`, so the time outside nodes is visible. A node's own time leaves out the nodes it takes as input, and a node inside a template names the template. Nothing is timed without the flag. It works for videos, images and sequences. In the engine, `Mp4Render` and `ImageRender` take `set_profile_nodes(true)` and report `RenderReport::node_timing`.

  ```sh
  lumen render film.json -o out.mp4 --profile-nodes
  ```

  ```text
  bind by node (ms per frame, top 10)
    12  instance_3d  3.81
     7  text         1.20
     3  path_2d      0.44
    all nodes 5.45 of bind_ms 6.10
  ```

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

- 7b4ea54: `lumen render --frame` takes a comma-separated list of frames for an output with `%d`, and writes one still per frame from a single load of the composition, fonts and media. Frames render in the order given, each file is named by its own frame number padded as the largest frame is, and a frame listed twice fails. A single value, and an output without `%d`, behave as before.

  ```sh
  lumen render film.json -o shots/frame-%d.png --frame 0,120,348,610
  ```

- 590016f: `lumen render --profile-nodes` prints which nodes take the bind (CPU) time. After the summary line it lists the ten slowest nodes by their own time per frame, averaged over the frames rendered, then what all nodes took against the frame's `bind_ms`, so the time outside nodes is visible. A node's own time leaves out the nodes it takes as input, and a node inside a template names the template. Nothing is timed without the flag. It works for videos, images and sequences. In the engine, `Mp4Render` and `ImageRender` take `set_profile_nodes(true)` and report `RenderReport::node_timing`.

  ```sh
  lumen render film.json -o out.mp4 --profile-nodes
  ```

  ```text
  bind by node (ms per frame, top 10)
    12  instance_3d  3.81
     7  text         1.20
     3  path_2d      0.44
    all nodes 5.45 of bind_ms 6.10
  ```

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

- @lumiscia/lumen-types@0.6.0-beta.4

## 0.6.0-beta.3

### Minor Changes

- dea8cf4: **A composition no longer holds encoding settings.** `codec`, `quality`, `bit_depth` and `alpha` are gone from `render_settings`, and a document that still has them is rejected as an unknown field. How a video is encoded is decided by the render request, then by the codec the output container holds (`prores` in a `.mov`, `vp9` in a `.webm`), then by the host's defaults. Every surface already took these options, so move them there; `lumen render comp.json -o out.mov` with no flags still picks ProRes.

  Before:

  ```json
  {
    "render_settings": {
      "width": 1920,
      "height": 1080,
      "codec": "hevc",
      "quality": "high",
      "bit_depth": 10
    }
  }
  ```

  After, a composition with only the canvas, and the encoding on the render:

  ```json
  { "render_settings": { "width": 1920, "height": 1080 } }
  ```

  ```bash
  lumen render comp.json -o out.mp4 --codec hevc --quality high --bit-depth 10
  ```

  ```ts
  await lumen.render(composition, { codec: "hevc", quality: "high", bitDepth: 10 });
  await render(composition, { output: "out.mp4", codec: "hevc", quality: "high", bitDepth: 10 });
  ```

  `new Composition({ renderSettings })` takes only `width` and `height`. `VideoCodec` and `VideoBitDepth` stay exported from `@lumiscia/lumen-types`, which the SDK and the `lumen` wrapper now import them from.

  **Rust API:** `lumen_engine::composition::{OutputCodec, OutputSettings, BitDepth}` and `Composition::output_settings()` are removed; use `lumen_ffmpeg::{EncodeCodec, BitDepth}`. The engine's GPU encode targets take `lumen_engine::gpu::BitDepth`, which converts from `lumen_ffmpeg::BitDepth` with `From`. `lumen_server::render::resolve_encoder` reads only the request, the container and the host's config.

- 7573c49: The SDK's API types are the generated ones from `@lumiscia/lumen-types`, and the client gains the three routes it lacked.

  `Render` is a union on `status`. `waitForRender` returns a `SucceededRender`, so its `url` is a `string`, and a `failed` or `cancelled` render has `error`. A render's `progress` is a number, 0 when the API sends none, and `durationMs` and `outputBytes` are new:

  ```ts
  // Before
  const done = await lumen.waitForRender(render);
  await fetch(done.url!);

  // Now
  const done = await lumen.waitForRender(render); // SucceededRender
  await fetch(done.url);
  if (render.status === "failed") console.error(render.error.code); // FailedRender
  ```

  `TemporaryMedia` is now `Media`, and `parseMedia` rejects a body that lacks one of its fields with `invalid_response`. `RenderFailure.retryable` is always set. `MediaKind`, `MediaMetadata`, `MediaStatus`, `MediaSource`, `OutputFormat`, `FrameRange` and `RenderOutput` are the generated types, re-exported. A media source that fails a render or a request is on `LumenError.media`.

  `check`, `getMedia` and `deleteMedia` are new:

  ```ts
  const report = await lumen.check(composition, { media }); // CheckReport: { ok, diagnostics }
  const upload = await lumen.getMedia("asset:m_…"); // the id may carry `asset:`
  await lumen.deleteMedia(upload);
  ```

  `render` and `check` accept a `CompositionSource`: a `LumenComposition`, or any object with `toJSON()`. A `Composition` from another copy of the package works too. `CompositionSource` is exported from `@lumiscia/lumen-types`.

  `CheckResponse` is now `CheckReport`, in the `lumen-server-api` crate and the generated types. `@lumiscia/lumen-cli` exports the generated `CheckReport`, `CompositionSource` and `FrameRange` instead of its own copies.

### Patch Changes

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

### Minor Changes

- eec0701: **New: `lumen preview` writes a contact sheet of a composition.** It renders frames sampled evenly across the timeline and tiles them into one `.png` or `.jpg`, so a whole composition can be seen at a glance without rendering a video.

  ```bash
  lumen preview composition.json -o sheet.png
  lumen preview composition.json -o sheet.jpg --count 20 --columns 5 --frames 30..300
  ```

  `--count` (default 12) frames are spread from the first frame of `--frames` (default the whole timeline) to its last, `--columns` (default 4) to a row on a sheet `--width` (default 1920) pixels wide, each cell at the composition's aspect ratio over a dark grey background. It also takes `--media-root`, `--font-dir` and `--max-text-glyphs`, as `lumen render` does.

- 29827be: `@lumiscia/lumen-cli` can be imported to check, render and preview a composition from a script, so running the script that builds it is all it takes. It works under Node, Bun and Deno, pipes the composition to the installed `lumen` binary and passes the binary's progress and warnings through:

  ```ts
  import { check, preview, render } from "@lumiscia/lumen-cli";

  await render(composition, { output: "out.mp4", quality: "high" });
  await preview(composition, { output: "sheet.png", count: 20, columns: 5 });
  const { ok, diagnostics } = await check(composition);
  ```

  `composition` is the JSON or anything with `toJSON()`, such as the SDK's `Composition`. A failed run rejects with a `LumenCliError` holding the exit code and stderr, and `quiet` and `signal` hide the output and stop the run. `preview()` needs a `lumen` binary with `lumen preview`.

- 7a3a9e9: `lumen render` and `lumen check` read the composition from stdin when it is `-`, so a script can pipe one in without writing a file:

  ```bash
  node composition.js | lumen render - -o out.mp4
  cat composition.json | lumen check - --format json
  ```

  Messages and the `lumen check` summary call the source `<stdin>`. Media is found under `--media-root`, which defaults to the current directory. Empty input, or stdin that is a terminal, fails with an error instead of waiting. A file named `-` is reached as `./-`.

### Patch Changes

- @lumiscia/lumen-types@0.6.0-beta.2

## 0.6.0-beta.1

### Minor Changes

- b8fef96: **Breaking: `lumen` now has two commands, `render` and `check`, and takes the composition as a positional argument.** The `--composition` and `--check` flags are gone, with no aliases, and `--output` has a short form, `-o`.

  Before:

  ```bash
  lumen --composition composition.json --output out.mp4 --codec hevc
  lumen --composition composition.json --output frame.png --frame 30
  lumen --composition composition.json --check --format json
  ```

  After:

  ```bash
  lumen render composition.json -o out.mp4 --codec hevc
  lumen render composition.json -o frame.png --frame 30
  lumen check composition.json --format json
  ```

  Each command takes only its own flags: `check` has `--format`, `--media-root` and `--font-dir`, and rejects the video, image and `--max-text-glyphs` flags it used to ignore, while `render` has no `--format`. The other flags and the environment variables keep their names and meanings. Bare `lumen` prints the two commands.

  `lumen render -h` and `lumen check -h` now print a line per flag, grouped into general, video and image options, and `--help` a little more. The reference that the help used to print in full (encoder order, which encoders take `--crf`, `--qp` and `--preset`, sequence numbering, environment variables) is in the [CLI README](https://github.com/lumiscia/lumen-oss/tree/main/crates/cli#readme), which the help points to.

## 0.6.0-beta.0

### Minor Changes

- 60b7798: **`lumen-local` is now `lumen`, installed from npm.** `npm install -g @lumiscia/lumen-cli` installs a prebuilt `lumen` binary for Linux on x64 and arm64 (glibc 2.28 or later) and for macOS on Apple silicon. FFmpeg 9 is linked into it with `libx264`, `libx265` (8-bit and 10-bit), `libsvtav1`, `libvpx-vp9`, `libopus` and `libdav1d`, plus the Vulkan and NVENC encoders on Linux, where NVENC takes frames through CUDA, and VideoToolbox on macOS, so nothing else needs installing. Those binaries are distributed under GPL-3.0-or-later because of x264 and x265; the source stays Apache-2.0.

  **Breaking:** the crate moves from `crates/local` to `crates/cli` and is named `lumen-cli`, and its binary is `lumen`, so `cargo run -p lumen-local --` becomes `cargo run -p lumen-cli --`. Flags and environment variables are unchanged. Errors now start with `lumen failed`.

  **AV1 uses NVENC on NVIDIA.** On a Linux host with NVIDIA's encode library, `av1` now tries `av1_nvenc`, then `libsvtav1`, instead of `av1_vulkan`, which writes wrong frames on NVIDIA. Other hosts and codecs keep their order.

  **Fixed:** `hevc_nvenc` failed to open with a `crf` or a built-in preset, because `maxrate` was set as an option of the encoder and is one of the codec context. `lumen-engine-ffmpeg` also builds against FFmpeg 9 now, which removed `AVCodec::sample_fmts`.

### Patch Changes

- 0abbc00: The platform packages of the `lumen` CLI now carry the GPL-3.0 text as `LICENSE` and, in `licenses/`, the notices of every Rust crate in the binary and the license of the built-in Roboto font.
