# lumen-engine

`lumen-engine` is the core composition and render orchestration crate. It defines the composition model, node system, media abstractions, JSON support, and the high-level GPU renderer used by the native server, local tools, and WASM bindings.

This crate is experimental. Public APIs, node definitions, schema shapes, and render behavior may change.

## Platform Notes

The main renderer paths require a GPU through `lumen-engine-gpu`/`wgpu`.

Supported native render targets today are:

- Linux with Vulkan, plus optional CUDA/NVENC interop when built with `vulkan,cuda,ffmpeg`.
- macOS with Metal, plus VideoToolbox-oriented media paths when built with `metal,ffmpeg`.

Browser/WASM preview paths are separate and use WebGPU-facing code.

JSON composition parsing is always available. In JSON params, a string starting with `=` is an expression (`"=frame * 2"`); a leading `==` escapes a literal string starting with `=` (`"==wow"` is the text `=wow`).

## Document format

A composition may declare `"lumenSchemaVersion": "0.8"`. It equals the Lumen `major.minor` the
document was written for, and an engine reads only its own line: `lumen_engine::SCHEMA_VERSION`
is that value, and a full `major.minor.patch` of the same line is read too. A document from
another line fails with `document.schema_version`, naming both versions. 0.x minor releases are
breaking, so there is no migration between lines. Absent means the engine's own version.

## Colour

Every raster is `Rgba16Float` (`gpu::WORKING_COLOR_FORMAT`): linear light with BT.709 primaries
and premultiplied alpha, where 1.0 is SDR white and colour may go past it. JSON colours, images
and video are sRGB-encoded, and decode to linear light on the way in; `media_output` encodes back
to sRGB once, quantising 8-bit targets with an ordered dither that keeps the mean of flat areas
(`GpuCompositionRenderer::set_output_dither`); a value within a tenth of a code of one keeps it.
So an 8-bit image passed straight through comes out unchanged, and 50% white over black is code
188, half the light, not 128. Float outputs take premultiplied linear light.

The composition's `blend_space` can make the working space sRGB-encoded instead, as browsers and
After Effects' default 8- and 16-bit projects composite. With `"blend_space": "srgb"` rasters hold
premultiplied sRGB-encoded colour, so every merge, opacity, blur, shadow, motion blur and
antialiased edge mixes encoded values: 50% `#0b0b0b` over `#f2efe8` is code 126, as in CSS, where
`linear` gives 178, and a blur keeps the mean code of what it blurs, where `linear` lifts it. Each
conversion between sRGB and the working space goes through `color.wgsl`'s helpers, which read the
`LUMEN_SRGB_WORKING` pipeline override the recorder builds programs with, and `BlendSpace` on the
CPU. `exposure` and `color_correct` before its curves still work on linear light, and `render_3d`
decodes the rasters it samples to linear light, lights in it, and encodes what it draws back. One
space holds per render: templates follow the root.

- Normal merges, opacity, masks, transform and resize sampling, blurs, glow, shadows, motion blur,
  text and shape antialiasing work in the working space. A luma matte is its BT.709 luminance;
  the glow threshold compares sRGB-encoded luminance, so 0.5 is half way up the visible range,
  and `halftone` and `ordered_dither` measure darkness the same way, then mix their colours in
  the working space.
- Every other blend mode, `levels`, `hue_saturation`, the `color_grade` LUT, `exposure`'s
  contrast and offset, `color_correct`'s curves, `posterize`, `displacement_map` (byte 128 is neutral) and
  `fractal_noise` work on sRGB-encoded values, as design tools do.
- Gradients blend their stops encoded (`srgb`, the default) or in linear light (`linear_srgb`).
- Video follows its colour tags. SDR transfers (BT.709, BT.601, BT.2020 SDR, sRGB) decode with
  the sRGB curve. BT.2020 and Display P3 (SMPTE 432) primaries, and DCI-P3 (SMPTE 431) adapted
  to D65, convert to BT.709 in linear light, with colour outside BT.709 clipped at zero. PQ and
  HLG are tone-mapped to SDR as they come in: HLG goes through its OOTF for a 1000-nit display
  (system gamma 1.2), 203 nits is SDR white (1.0), and the ITU-R BT.2390 EETF rolls light off
  from about 88 nits so a 1000-nit peak lands on 1.0, scaling all three channels by the gain it
  gives `max(R, G, B)` so hue is kept. HDR reference white shows at 0.78, sRGB code 229; light
  over 1000 nits clips. BT.2020 constant-luminance video is `media.unsupported`; other
  transfers and primaries read as SDR BT.709 with a `media.color_unsupported` warning.
- Images follow their embedded ICC profile (PNG `iCCP`, JPEG `APP2`, WebP `ICCP`, TIFF and GIF),
  read with `moxcms`; one without a profile is sRGB, and PNG `sRGB`, `gAMA` and `cHRM` chunks
  are not read. Matrix/TRC RGB profiles (sRGB, Display P3, Adobe RGB, ProPhoto, Rec. 2020) and
  grey profiles convert to BT.709 in linear light, colour outside BT.709 clipped at zero and
  kept above 1. An 8-bit image whose profile matches sRGB (every 8-bit code within half a code)
  is read as untagged; one with the sRGB curve in other primaries, such as Display P3, keeps its
  8-bit texture and converts on the GPU. 16-bit PNG and TIFF, float TIFF (read as encoded with
  the image's curve, values above 1 kept, negative ones clipped, non-numbers black), and 8-bit
  images with another curve are converted on the CPU to linear half floats, 8 bytes a pixel,
  within the 512 MiB one image may take to decode and convert. Profiles with A2B lookup tables
  (even beside a matrix), CMYK, mismatched, implausible (a matrix element to BT.709 past 8),
  oversized (past 1 MiB) or malformed profiles read as sRGB with a `media.color_unsupported`
  warning.
- `wgsl_shader` inputs are premultiplied in the working space, its output is `rgba16float`, and
  its prelude has `LUMEN_SRGB_WORKING`, `lumen_working_to_srgb`, `lumen_srgb_to_working`,
  `lumen_working_to_linear`, `lumen_linear_to_working`, their premultiplied
  `lumen_premultiplied_working_to_linear` and `lumen_premultiplied_linear_to_working`,
  `lumen_srgb_to_linear` and `lumen_linear_to_srgb`. Its colour uniforms arrive in the working
  space.

## Assets

A composition declares the media it reads at its root, as `"assets": { "<name>": "<kind>" }`. The
kinds are `video`, `audio`, `image`, `font`, `model`, `environment` and `lut`. The registry is one
flat map: templates under `compositions` read the root's names, or the asset props a clip binds.

```json
{
  "assets": { "interview": "video", "Inter": "font" },
  "nodes": [
    { "id": 1, "type": "media_in", "params": { "source": "interview" } },
    { "id": 2, "type": "text", "params": { "content": "Hello", "font_family": "Inter" } }
  ]
}
```

Every media source a composition reads must be declared: `media_in`'s `source`, `model_3d`'s
`source`, `render_3d`'s `environment_map`, `color_grade`'s `lut_source`, an audio clip's `source`,
a media metadata expression, and a template asset prop a clip binds. Checking reports
`asset.undeclared` at the place that reads a name `assets` doesn't declare, and `asset.wrong_kind`
where a declared asset is read as a kind it can't give, such as an image in an audio clip; a video
can be read for its sound. A declared asset nothing reads is an `asset.unused` warning at
`/assets/<name>`. A name can't be empty, an expression, or start with `asset:` or `lumen:`
(`document.invalid`). `media_in` takes its kind from the declaration. On a `media_in` of an image,
a playback param (`range_start_frame`, `range_end_frame`, `reverse` or `on_end`) set to anything but
its default is `node.invalid_param`.

A `font_family` stays a plain string. One that names a declared `font` is required: a family the
host can't resolve fails the render with `media.not_found` on every host, and so does a literal
family that `text_width` or `text_height` measures in. A family that names nothing declared is
looked up as usual, and one that isn't found renders in the bundled font with a `font.fallback`
warning.

The bindings stay outside the composition, so the same document renders on every host. Each host
resolves a declared name its own way:

| Host            | Bound name                                                                       | Name nothing binds                                                                                                                  |
| --------------- | -------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `lumen` CLI     | the file `--assets` binds it to, under `--media-root`                            | a path under `--media-root`; a URL, an empty path or a `..` part is `media.not_found`                                               |
| `lumen-server`  | the upload `assets` binds it to by id, or the file its `media` URL map downloads | `422` with `media.not_found` when the render is requested, if the composition reads it, except a font, which is looked up by family |
| Browser preview | the URL, `Blob` or bytes its `assets` option binds it to                         | `media.not_found` when the composition loads, for every declared name, read or not                                                  |

Bound media must be the declared kind however it is read. On native hosts a still image, GIF or
APNG bound to a name declared `video` is `media.wrong_kind`, as is a video bound to a declared
`image`; the browser refuses them as `media.decode`. A name that is both shown and heard needs a
video with sound.

A host gives the engine its store as an `AssetResolver`, and binds names to it with
`MediaBinding::Asset(id)`:

```rust
pub trait AssetResolver: Send + Sync + Debug {
    fn resolve(&self, id: &str) -> Option<Asset>;
    fn video_has_audio(&self, id: &str) -> bool; // defaults to false
}

pub enum Asset {
    Image(PathBuf),
    Video(PathBuf),
    Audio(PathBuf),
    Font(Vec<PathBuf>), // one family; weight and style choose among its faces
    Model(PathBuf),
    Environment(PathBuf),
    Lut(PathBuf),
}
```

A bound name must resolve to media of a kind its use reads, or to a video with sound where audio
is read; otherwise it fails as `media.not_found` or `media.wrong_kind`, naming the name. A text
family bound to stored media never falls back to another font.

Fonts load into the text session of the job's store, under the name the composition uses, such
as a bound name or a `media` alias. Faces that don't carry that name answer to it in place of
their own, so a bound font or a renamed file shapes as asked, and can't be picked by its internal
family name instead of another font of that name.

## Media metadata

The expression builtins `media_duration`, `media_width`, `media_height`, `media_fps` and
`media_frames` read a declared asset's metadata, by name or through an asset prop, as
`media_width(prop('shot'))`. They work in any expression: the root's `timeline.duration_frames`,
node params, template params, the props a clip binds, and audio durations and gains. Each call is
found once when the composition loads, after document `functions` are expanded, and only the
assets they read are read, each as its declared kind.

```json
{
  "assets": { "interview": "video" },
  "timeline": { "fps": 30, "duration_frames": "=ceil(media_duration('interview') * fps)" }
}
```

A read of a name that isn't declared is `asset.undeclared`, and a value the declared kind doesn't
have, such as the frames of an image, is `asset.wrong_kind`. Metadata that isn't available fails
the load naming the asset and the param: there is no placeholder value. `json::parse_value` fails
any such read; a host that has media loads with `json::parse_value_with_store(root, &store)` or
`json::parse_value_with_metadata`. The browser's `check` and `mediaDependencies`, which run before
the page has fetched anything, evaluate no metadata call.

`ceil` and `floor` take a number within 1e-9 of a whole number as that number, in every
expression, so `ceil(media_duration('interview') * fps)` gives the same frame count in the
timeline, a timing param or any other param. Only the root's timeline can be an expression; a
template's timeline is a number.

## Playback ranges

`media_in` and `clip` share one playback model:

| Param                                  | `media_in`                                               | `clip`                                             |
| -------------------------------------- | -------------------------------------------------------- | -------------------------------------------------- |
| `source`                               | a declared `image` or `video` asset, or an asset prop    | the `source` input, when `composition` is empty    |
| `composition`, `props`                 | no                                                       | a template from `compositions` and its prop values |
| `range_start_frame`, `range_end_frame` | source frames                                            | content frames                                     |
| `reverse`                              | boolean                                                  | boolean                                            |
| `start_frame`, `duration_frames`       | no                                                       | parent frames                                      |
| `on_end`                               | `hide`, `hold`, `loop` or `ping_pong`; `hold` by default | the same; `hide` by default                        |
| `alpha`                                | yes                                                      | no                                                 |

- The range is half-open, `[range_start_frame, range_end_frame)`. Without `range_end_frame` it
  runs to the video's end, or the template's.
- `on_end` says what fills the time once the range runs out. A clip shows only from `start_frame`
  for `duration_frames` (-1, the default, is to the end of the parent): outside that, nothing
  shows, whatever `on_end` is. `media_in` has no such window, so `on_end` applies whenever time is
  past the range.
- `reverse` shows the frames forward play shows, last first: over `[30, 35)` at matching rates,
  34, 33, 32, 31 and 30.
- `reverse`, `loop` and `ping_pong` need the content's length: `range_end_frame`, or else the
  video's frame count or the template's own `timeline` duration. A clip of its `source` input, or
  of a template without a timeline, has none, which is `timing.unknown_length` until
  `range_end_frame` is set.
- `source` is a literal name or a bare read of an asset prop, such as `=prop('shot')`. Any other
  expression there is `node.invalid_param`, since media is named before the render starts.
- Timing is static. The range params, `start_frame` and `duration_frames` take literals
  and values known before the first frame: `fps`, `width`, `height`, media metadata, template
  props bound to such values, and arithmetic on them. A read of `frame`, `time` or a node's
  properties there is `timing.not_static` at the param, and so is an animated value bound to a
  prop a template's timing reads. `reverse` and `on_end` take literals only.
- There is no `speed`. `time_remap` shows its input, a raster or a scene, at the frame its `frame`
  expression gives, so `"=frame * 2"` plays twice as fast. A loop is a range with
  `on_end: "loop"`, or a `mod()` in `frame`.

```json
{
  "nodes": [
    {
      "id": 1,
      "type": "media_in",
      "params": {
        "source": "interview",
        "range_start_frame": 30,
        "range_end_frame": 90,
        "on_end": "ping_pong"
      }
    },
    { "id": 2, "type": "time_remap", "params": { "frame": "=frame * 2" } },
    {
      "id": 3,
      "type": "clip",
      "params": {
        "composition": "card",
        "start_frame": 30,
        "duration_frames": 60,
        "range_end_frame": 15,
        "on_end": "loop"
      }
    }
  ]
}
```

Content advances `s` content frames per frame of the timeline playing it: the video's rate over
the timeline's for `media_in`, and the template's over the parent's for a clip. With `u` the time
since the range started, in content frames, and `L` the range's length:

- A pass plays the range once. Forward play shows `range_start + w`, where `w = u` while `u < L`,
  and `w = u mod L` for `loop`.
- Reverse shows the samples of the same pass in the opposite order. With `phase = w mod s` and
  `last = phase + (ceil((L - phase) / s) - 1) × s`, it shows `range_start + phase + last - w`. It
  never shows a frame forward play doesn't, and never the excluded end.
- Ping-pong is forward play while `u < L`, then the pass's samples back and forth, showing the
  first and last once a turn. With `reverse` the reverse leg comes first. A pass of one sample
  shows it throughout.
- `hold` shows the pass's last sample (its first when reversed), and `hide` nothing once `u ≥ L`.

For example, a 60 fps video on a 30 fps timeline has `s = 2`. Over `[30, 35)`, `L = 5`, forward
play shows 30, 32 and 34. Reversed, it shows 34, 32 and 30, not 33, 31 and 29, which stepping back
from the end would give. `ping_pong` shows 30, 32, 34, 32, 30, 32 and so on.

Times stay exact fractions, and a whole frame is taken only where a video frame is read. Where a
float enters, at the frame a `time_remap` evaluates or a rate conversion that can't be exact, a
value within 1e-9 of a whole frame is that frame. A timeline `fps` within 1.5 millionths of an
NTSC rate, such as 29.97 or 23.976, is the exact `n/1001` rate everywhere it is read.

## Precompositions

`compositions` maps names to templates. A template is a graph with its own `nodes` and
`connections`, and optionally its own `timeline`, `render_settings`, `props` and `audio`. Without
`render_settings` it takes the root's size, and without `timeline` the root's timeline. A `clip`
node places a template's picture, and an audio clip with `composition` places its sound:

```json
{
  "compositions": {
    "card": {
      "timeline": { "duration_frames": 30 },
      "props": { "title": { "type": "string", "default": "Untitled" } },
      "nodes": [
        { "id": 0, "type": "text", "params": { "content": "=prop('title')", "font_size": 96 } },
        { "id": 1, "type": "media_output" }
      ],
      "connections": [{ "from_node": 0, "to_node": 1, "to_port": "source" }]
    }
  },
  "nodes": [
    {
      "id": 0,
      "type": "clip",
      "params": { "composition": "card", "start_frame": 30, "props": { "title": "Second" } }
    }
  ]
}
```

A clip of a name `compositions` doesn't have is `clip.invalid`, and templates that place
themselves are `composition.cycle`. A template that no clip or audio clip in the root or another
template places is a `composition.unused` warning at `/compositions/<name>`. A template whose
`media_output` reads a scene makes its clips output that scene. A template's `props` are values or
`asset` props of a kind; an asset prop has no default, so every clip binds it to a declared asset
or forwards an asset prop of its own.

## Shaders

The top-level `shaders` maps names to WGSL source. A `wgsl_shader` in the root or any template
uses an entry by setting `shader` to `shader:<name>`, so a shader used by many nodes is written
once. Names are letters, digits and `_`, not starting with a digit. An expression may pick an
entry or an inline source: `=if(frame < 120, 'shader:grain', 'shader:halftone')`.

```json
{
  "shaders": { "grain": "@compute @workgroup_size(8, 8, 1) fn cs_main(...) { ... }" },
  "nodes": [
    {
      "id": 2,
      "type": "wgsl_shader",
      "params": { "shader": "shader:grain", "uniforms": { "amount": 0.3 } }
    }
  ]
}
```

Every shader's entry point must be `@compute @workgroup_size(8, 8, 1) fn cs_main(...)`. Building a
composition checks each entry, and each distinct inline source, once: its bindings, uniform struct,
workgroup size and entry point. WGSL that doesn't compile is found only by rendering. A broken entry
is one error at `/shaders/<name>` that lists the nodes using it, and a broken inline source is one
error at the first node holding it that lists the others. A literal `shader:<name>` naming no
entry fails the check; an expression picking one fails the frame that picks it. Rendering finds
each node's shader without reading its source again.

## Supplying media

A host gives a render its media through `MediaStore`, one method for each kind a use reads a
source as: `image`, `video`, `audio`, `font`, and `file` with a `FileKind` for a model,
environment map or LUT. `source` is what the composition wrote (a path, a bound name or a font
family). The store answers with a `ResolvedMedia`: an identity and the kind's resolver
(`ImageResolver`, `VideoFrameResolver`, `AudioResolver` or `FontResolver`; a file's is a
`FileResolver`, which returns its bytes). A store implements the kinds it serves; the others fail
as `media.not_found`.
Video decode settings, such as hardware decode, are the store's own, set when it is made.

The `MediaIdentity` names the bytes. The engine treats equal identities, from any store in the
process, as the same bytes: it decodes, uploads and shapes each identity once and keeps the result
across frames and renders, within its cache budgets. A host must give a source a new identity
when its bytes change, or renders keep showing the old ones. Build it from what the host has:

| Media                                                         | Identity                                                          |
| ------------------------------------------------------------- | ----------------------------------------------------------------- |
| A file, or several (a font's faces)                           | `MediaIdentity::of_file`, `of_files`: a metadata heuristic, below |
| Content a key always names (a hash, an immutable upload's id) | `MediaIdentity::of_key`                                           |
| Bytes handed over in memory                                   | `MediaIdentity::unique()`, taken again each time they are set     |

`of_file` doesn't read the file. It names it by its canonical path, length, modification time
and, on Unix, its device and inode, so replacing the file (as saving through a rename does) or a
write that changes its length or modification time gives a new identity. A write in place that
keeps both, such as one within the file system's timestamp resolution or with the time set back,
keeps the old identity, and renders keep the old bytes. A host that knows when its bytes change,
from immutable uploads, content hashes or version counters, should use `of_key` instead;
lumen-server names bound uploads by their id this way.

An image is decoded and uploaded once per identity and size. A `media_in` raster covers its
image's size at the render scale, and most nodes read a raster's texels as its pixels, so an
image they read is decoded at that size. `resize`, `transform` and `image_plane_3d` sample their
source at its density instead, so an image whose every `media_in` is read only by them can be
decoded at fewer texels on each axis while covering the same pixels. Such an image is reduced to
fit the device's texture limit, or `GpuCompositionRenderer::set_max_image_side`, with a
`media.image_reduced` warning for each node that shows it. When the root composition shows it at
under half its size it is kept at twice the size it is shown. That needs each reader to be a
`resize` with a literal `width`, `height` and `mode` or a `transform` with a literal scale, and
what follows each reader to the output may only scale by a literal `transform` scale or keep
pixels as they are (merges, colour and alpha nodes, crops, blurs, glows and shadows). Any other
reader, such as a shader, a blur or a merge reading the image itself, or the graph's output,
keeps the image at its own size: past `set_max_image_side` it is shown unreduced, and past the
device's limit it fails as `media.too_large`. A source picked by an expression counts as read by
the readers of every `media_in` that picks one, and is never reduced to the size it is shown.
A reduced copy is averaged over each pixel's footprint in linear light on the
CPU, before upload. `ImageFileResolver` decodes a file at its full size first, so a file whose
decode needs more than the 512 MiB the decoder allows one image still fails as
`media.too_large` before any reduction, as does a JPEG or BMP declaring more than 1024 pixels per
byte of its file. This limit can reject a valid run-length encoded BMP with large skipped regions.

Concurrent requests for the same resolved path and media kind share one open in a
`LocalMediaStore`. A failed open can be retried. The store keeps decoded images for its lifetime.

Rust hosts can set `LocalMediaStore::with_image_memory_limit(bytes)` to budget cached image
samples together with estimated file, decode, orientation and conversion buffers for concurrent
opens. An open that would exceed the budget fails with `media.too_large`. Changing the budget
preserves cached images and their charges. Decoder scratch space, color profiles and GPU textures
are outside this accounting. The aggregate budget is off by default.

The engine asks again on each frame that uses a source, to see whether its identity changed, so a
store should resolve an opened source cheaply and let font, model and environment resolvers read
their bytes only when asked. A source the store doesn't have fails as `media.not_found`, which for
a font family that isn't an asset reference makes its text fall back to other fonts. A store that
has a source but can't serve it as the kind asked for fails as `media.wrong_kind`. If images and fonts
share a namespace, override `font()` to distinguish an image name from a missing family.
The [in-memory store example](examples/media_store.rs) shows both cases.

## Caches and memory

A `GpuCompositionRenderer` keeps media and what it derives from them on the GPU between frames,
so later frames and renders skip decoding, uploading and drawing again. Each cache has a byte
budget, one field of `CacheBudgets`, set with `set_cache_budgets` and read with `cache_budgets`.
Past its budget a cache frees entries, least recently used first, until it is back within it or
only protected entries are left: what the latest frame uses, and for 3D caches what a kept output
was drawn from. `image_textures` and `pooled_textures` count just idle entries. The others count
the cache's total, protected entries included, so a large entry in use can free every idle one: a
100 MiB table in use frees an idle 40 MiB one under the 128 MiB `luts` budget.

| What it holds                                                                              | Field              | Counts                                  | Default |
| ------------------------------------------------------------------------------------------ | ------------------ | --------------------------------------- | ------- |
| Image textures, by identity and decoded size                                               | `image_textures`   | only those no frame binds               | 256 MiB |
| Pooled textures; spares are freed by size bucket, not strictly LRU                         | `pooled_textures`  | only those the latest frame didn't use  | 384 MiB |
| Outputs of nodes that don't change with the frame (also dropped after 600 frames unread)   | `retained_outputs` | total; those the latest frame read stay | 1 GiB   |
| `.cube` lookup tables                                                                      | `luts`             | total; those the latest frame used stay | 128 MiB |
| Mip chains of sources shown smaller than their size (also dropped after 600 frames unused) | `mip_chains`       | total; those the latest frame used stay | 256 MiB |
| 3D models: GPU buffers and textures, plus the CPU bounds kept beside them                  | `models`           | total; drawn or kept-output models stay | 256 MiB |
| 3D environment maps' textures                                                              | `environments`     | total; as models                        | 256 MiB |
| Extruded `text_3d`, `extrude_3d` and `lathe_3d` meshes' GPU buffers (at most 256 of each)  | `text_meshes`      | total; as models                        | 64 MiB  |

```rust
use lumen_engine::gpu::{CacheBudgets, GpuCompositionRenderer};

let mut renderer = GpuCompositionRenderer::new().await?;
renderer.set_cache_budgets(CacheBudgets {
    image_textures: 64 << 20,
    retained_outputs: 256 << 20,
    ..CacheBudgets::default()
});
let stats = renderer.cache_stats(); // bytes each cache holds now
```

`cache_stats` reports the bytes each cache holds, what frames use included, and the 64 MiB glyph
atlas once text is drawn. Its `pooled_textures` count every pooled texture, retained outputs
too, as those are pooled textures. `release_resources` frees everything but the
atlas, and `release_text_atlas` that too.

Not every cache has a byte budget. The atlas, the bundled font faces, built-in 3D shapes and the
8 KiB environment lighting table (not in `environments`) have fixed sizes. Runtime programs and
shader sources are bounded by count, and samplers by the finite set of sampler settings. GPU video frame imports and bind groups are freed
only when unused for 600 frames or when what they bind goes, and uniform and storage arenas keep
the capacity of the largest frame. Audio keeps 64 mixed blocks and a resolver per source for the
mixer's lifetime. Text shaping keeps fonts until reset, and glyph extents, cleared once 16,384
are cached. A process-wide map shares font files while any text session holds them, with no
limit on how many, and one fallback text session lives for the process. Video decoders and their decoded frames, and decoded images on the CPU, belong to the
media store and its resolvers: `FfmpegVideoResolver` keeps up to 64 frames or 256 MiB per source.

## Audio

The root composition and each template can hold an `audio` timeline of tracks and clips. A
`clip` node is silent: a template's audio plays only where an audio clip with `composition` places
it, with the `start_frame`, `duration_frames`, `range_start_frame`, `range_end_frame`, `on_end`
and `props` a `clip` node takes, in frames, through nested placements. `hide` and `hold` are
silence once the range runs out, and `loop` repeats it, which needs the template's length. Such a
clip has no speed, reverse or ping-pong. Clips of media files take `source`, `start_seconds`,
`duration_seconds`, `range_start_seconds`, `range_end_seconds` and `on_end` (`hide` or `loop`) in
fractional seconds, each rounded once to a 48 kHz sample. A template's solo tracks silence only its
own tracks, and a muted track silences what its clips place. Placing a template that has no audio
plays silence and warns `audio.silent_composition`.

A track's or clip's `gain` is a number or an `=expression` of the time of the composition it is
in, such as `"=if(time >= 2 && time < 6, 0.25, 1)"` to duck music under a voice-over, or
`"=prop('level')"` in a template. Expressions can't read nodes, glyphs or text. Values below 0 are
silence. Clip `fade_in_seconds` and `fade_out_seconds` fade from and to silence at the clip's start and end
on an equal-power curve, `sin(π/2 · t)`, so a fade-out overlapping a fade-in keeps the loudness of
the two clips steady; on a clip shorter than both, the two multiply. Every clip also ramps over its
first and last 384 samples, and where a window cuts it, so it never clicks.

A media clip's `speed` (1 by default) is the source time it plays per second, resampling so pitch
follows. `on_end: "loop"` repeats the range from `range_start_seconds` to `range_end_seconds` until
the clip ends, reading from the range's end on into its start. `reverse` plays the range backwards,
or without `range_end_seconds` the `duration_seconds × speed` the clip covers. Fades stay in the clip's own time.
`pan`, from -1 to 1, pans as the Web Audio stereo panner pans a stereo source: towards one side,
that side's channel takes in the other on an equal-power curve, so a centred clip is unchanged.

`audio::plan` compiles each audio timeline once, places clips by sample, and evaluates only
animated gains every 512 samples, moving linearly in between, into segments that
`audio::AudioMixer` plays. The browser preview plays the same plan, so
both mix alike. A prop a clip sets by expression is evaluated at each of those points, in the time
of the composition the clip is in, so a gain that reads it moves smoothly too.

Planning is bounded. The root and each template may hold at most 512 audio tracks and 8192 audio
clips, and audio clips with `composition` place templates at most 4096 times in all, counting the
placements inside the templates they place; more fails `check` with `audio.invalid`. An interval looks up only the clips
that overlap it, so clips elsewhere on the timeline cost nothing. While planning, a 512-sample
interval may be inside at most 1024 placements of templates at once (each restart of a looping
placement in the interval counts, and a loop may restart at most 32 times in it) and may sound at
most 1024 clips of media files;
past either, planning fails with `audio.limit`. One call of `audio::plan` returns at most 500,000
segments (the server plans 30 s at a time, so about 178 clips with animated gains sounding
throughout); past that it fails with `audio.limit`. The preview's plan of the whole timeline covers at
most about 3 hours (1,048,576 intervals) and holds at most 200,000 segments, which an animated
gain adds one of every 512 samples to; past either, loading the preview fails with
`audio.limit`.

## 3D depth and normals

The [3D guide](../../docs/3d.md) covers the scene nodes; this section covers what `render_3d` can output besides colour.

`render_3d`'s `output` picks what its raster holds: `color`, the lit scene (the default), `depth`
or `normal`. A node has one output, so a composition that wants colour and depth draws the same
scene with two `render_3d` nodes. The second shares what the first loaded and uploaded: models,
meshes, and the rasters image planes show, which are recorded once a frame. It adds a draw for
each batch of objects and one pass that stores what it drew, and skips lighting, shadows, the
environment and mipmaps.

- `depth` is the distance from the camera along its view (not from its eye, so a plane facing the
  camera is one value), mapped from 0 at `depth_near` to 1 at `depth_far` and clamped, as opaque
  grey. Either one at 0 uses the camera's `near` or `far`. Where nothing is drawn it is 1.
- `normal` is the normal each surface is lit by, after morph targets, skinning, flat shading and
  normal maps, and reversed on the back of a double-sided surface, in the camera's space: +X right,
  +Y up, +Z towards the camera. Each component `n` is stored as `n * 0.5 + 0.5`, opaque; where
  nothing is drawn it is transparent.

Both are data rather than colour: values go into the working space as they are, with no transfer
function, so a node reading the raster, such as `merge`'s luma mask or a `wgsl_shader`, reads the
value itself. An 8-bit output encodes them as it does light, so a depth of 0.5 is code 188.
Opaque surfaces, `text_3d` and instances included, draw into them everywhere, masked ones where
they reach their cutoff, and blended ones, such as image planes, where their alpha reaches half,
the same rule that decides where they block shadows. Shadow catchers draw too, since they hide
what is behind them. Each pixel holds the nearest surface at its centre: `supersample` is ignored,
so an edge is never averaged into a value no surface has.

Rasters hold half floats, so depth steps by 1/2048 between 0.5 and 1, and more finely below. Set
`depth_near` and `depth_far` around the part of the scene an effect needs, not to the camera's
default 0.05 to 1000.

Fog, with existing nodes, fades the scene into a colour by its depth:

```json
{ "id": 10, "type": "render_3d" },
{ "id": 11, "type": "render_3d", "params": { "output": "depth", "depth_near": 3, "depth_far": 14 } },
{ "id": 12, "type": "background", "params": { "paint": [205, 215, 228, 255] } },
{ "id": 13, "type": "merge", "params": { "mask_mode": "luma" } }
```

with the scene wired to both `render_3d` nodes, and `10` to `base`, `12` to `overlay` and `11` to
`mask` of the merge. A `levels` node between the depth and the mask shapes how the fog thickens.

## Diagnostics

`json::check` reads a composition the way a render would, without rendering it, and returns every
problem it finds as a `Diagnostic`:

```rust
pub struct Diagnostic {
    pub severity: Severity,   // Error or Warning
    pub code: &'static str,   // stable, listed below
    pub path: String,         // JSON pointer, such as /nodes/3/params/opacity; empty for the document
    pub node: Option<NodeId>, // the node, in the graph `path` points into
    pub message: String,      // free-form; don't match on it
}
```

```rust
let fonts = |family: &str| my_fonts.contains(family);
let sources = lumen_engine::media::BoundSources {
    assets: &my_assets,
    bindings: &my_bindings,
    staged: &|_| false,
};
for diagnostic in lumen_engine::json::check(&json, Some(&fonts), Some(&sources)) {
    eprintln!("{} at {}: {}", diagnostic.code, diagnostic.path, diagnostic.message);
}
```

`json::parse` fails with the same errors, in a `ParseError` whose `diagnostics()` lists them.
Checking runs in phases: the document's shape, its `functions`, every graph's nodes, every graph's
connections, then the graphs, clips, props, settings, audio and shaders. Each phase reports all it finds,
and a phase with errors ends the check, since later ones would mostly repeat them. At most 50
diagnostics are reported.

Passing a `known_font` lookup also checks fonts: each family a `text` or `text_3d` node names as a literal
that the host can't resolve, other than the bundled `Roboto`, is a `font.fallback` warning when it
names no declared `font`, and a `media.not_found` error when it does. Renderers
raise the same warning when shaping falls back, which
`GpuCompositionRenderer::take_diagnostics` returns once per node and family. A warning a render
raises points at its node, such as `/nodes/3` or `/compositions/card/nodes/0`, not the param, and
a render raises at most 32 warnings per composition.

### Compatibility

- Codes are public API. Messages are not, and may change in any release.
- Warnings never fail a render.
- Clients must accept codes they don't know, treating an unknown error as an error and an unknown
  warning as a warning.
- So a new warning is a patch release. A new error that rejects a composition which renders today
  is a breaking change.

### What a composition needs

`Composition::media_dependencies()` lists what a parsed composition needs from its host before it
renders, without rendering it: every distinct declared source its nodes and audio clips name, the
kinds of media each use reads, and where it is used,
in the root or in a template, and the font families text nodes name as literals under `fonts`.

Every source is named before the render starts: a media param or audio clip `source` holds a
name, or, in a template, a bare `=prop('name')` of an asset prop the template declares as
`{ "type": "asset", "kind": "image" }`. An expression that would pick media per frame is
rejected; a `switch` between nodes that each name one source does that instead. Asset props have
no default, so every clip that plays the template binds each one to a name or forwards an asset
prop of the same kind. The inventory lists a bound name at the clip, at `props.<name>`, read as
the kinds the template's uses read it, and lists each clip once however often it plays. A
`video` prop can also be an audio clip's source, read as audio.

```rust
let composition = lumen_engine::json::parse(&json)?;
for dependency in &composition.media_dependencies().media {
    println!("{} ({:?}): {} uses", dependency.source, dependency.kinds, dependency.uses.len());
}
```

A node param is a media source when its param struct declares it with `#[media(image, video)]`,
`#[media(model)]` or `#[media(environment)]`; `by = kind` names the enum param whose options pick
one of the kinds. The declaration also gives the param's schema an `x-lumen-media` and the
TypeScript package its `nodeMediaSources` table. In the browser bindings it is
`mediaDependencies(json)`.

### What only rendering finds

`check` covers what can be told from the composition alone. These fail, or warn, only while
rendering:

- media that fails to decode, and media that is missing unless the host checks its sources;
- a `media_in` range that starts past its video's last frame (`media.empty_range`);
- expressions that fail on some frames only, such as a division that is only invalid at frame 0;
- `wgsl_shader` code that doesn't compile, in the browser or when an expression picks the shader. A
  native `check` compiles every other shader a frame can reach as the renderer does, and reports the
  line and column; a shader no frame reaches, behind a literal `switch` or in a template no clip
  plays, isn't compiled. The browser `check` reads only the bindings, uniform struct, workgroup
  size and `cs_main` entry point;
- encoders that won't open;
- fonts that fall back at shaping time, including families set by expressions.

`check` reports an expression that fails on every frame as `expression.evaluate` at its param, or
at `props.<name>` for a clip prop: a `node(id, 'prop')` read of a missing node or prop, reads that
go round in a loop or nest past 96 levels of evaluation, a global the param has no value for (such
as `instance` outside an instance node's per-copy params, or `glyph` outside a text node's glyph
params), and an expression that reads nothing that changes and fails, such as `=1/0`, or a clip
prop of another kind than the template declares. Loops and depth count only the reads every
evaluation makes, outside the arms of `if()` and the right of `&&` and `||`; rendering finds a loop
through those as it evaluates. A missing node or prop, and a misplaced global, are reported
wherever they are written. A graph nested more than 48 nodes deep is
`render.too_deeply_nested` at the first node past the limit, as rendering reports it.

Passing a `SourceChecker` also checks each source a source field holds as a literal, without
opening it. `BoundSources` checks each name the host binds to stored media against its asset
store: one the store doesn't have is `media.not_found`, and one of another kind is
`media.wrong_kind`. `LocalMediaStore` checks those and also finds each path under its media root as a render does, so
a missing file, or a path outside the root, is `media.not_found`. Rendering raises the same
errors.

### Media failures

Every way a media source can be unusable is a `MediaFailure`, whatever the kind (image, video,
audio, font, model or environment map) and whichever host renders:

```rust
match error.media_failure() {
    Some(failure) => match &failure.reason {
        MediaReason::NotFound { .. } => upload(&failure.source),
        MediaReason::WrongKind { .. } => println!("{} is {:?}", failure.source, failure.found),
        MediaReason::TooLarge { limit, actual, .. } => shrink(&failure.source, *limit, *actual),
        MediaReason::Unsupported { .. } | MediaReason::Decode { .. } => reject(failure),
    },
    None => {}
}
```

A failure has the `source` as the composition wrote it, the kinds the place using it `wanted`, the
kind it `found` only when that is established, where it is used (`at`: a node param, or an audio clip, in the root or
a template), and a `reason` with its public code. Diagnostics from `check` carry the JSON pointer
of that place.

A failure's `reason` is `media.not_found`, `media.wrong_kind`, `media.unsupported`, `media.too_large` or `media.decode`; [Codes](#codes) says what each means.

`media.decode` and `media.unsupported` differ by what the engine knows: it says `unsupported` when
it identified the data (a container, a codec, a glTF extension, a font format, a `.gltf` JSON
document) and doesn't read it, and `decode` when the data is corrupt, truncated, contradicts itself,
or is in no format it can identify. A file that only starts like JSON is `decode`; a glTF JSON
document is recognised by a top-level `asset` object with a `version` within the first 64 KiB, and
is `unsupported`.

`found` is set only when it is established: by a format that holds one kind of media only (PNG,
glTF, a font, WAV), or by opening a container and finding which streams it has. A header can't tell
audio from video in MP4, Matroska/WebM or Ogg, so a file of one of these used where an image, model
or font is wanted is `media.wrong_kind` without a `found`; a container opened as video or audio has
`found` set from its streams. An unknown `found` is correct; a wrong one is not.

A failure that is a shortage which can pass (out of memory, file descriptors or a device in use, in
the engine's own reads and in FFmpeg's, while opening and while decoding) is a `media.decode` with
`transient` set, which hosts may retry.

### Codes

<!-- generated:diagnostic-codes:start -->

| Code                                 | Severity | Found by      | Meaning                                                                                                                                                                                                                                                                                                                                      |
| ------------------------------------ | -------- | ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `document.syntax`                    | error    | check         | The text is not JSON.                                                                                                                                                                                                                                                                                                                        |
| `document.schema_version`            | error    | check         | `lumenSchemaVersion` is not a string, or names a version outside this engine's Lumen line.                                                                                                                                                                                                                                                   |
| `document.invalid`                   | error    | check         | A key or value outside node params has the wrong shape, is missing or is unknown.                                                                                                                                                                                                                                                            |
| `expression.function`                | error    | check         | A function in `functions` doesn't parse, or is defined twice or recursively.                                                                                                                                                                                                                                                                 |
| `node.unknown_type`                  | error    | check         | A node's `type` is not a node type.                                                                                                                                                                                                                                                                                                          |
| `node.invalid_params`                | error    | check         | A node's `params` is not an object.                                                                                                                                                                                                                                                                                                          |
| `node.unknown_param`                 | error    | check         | A node has a param its type doesn't.                                                                                                                                                                                                                                                                                                         |
| `node.invalid_param`                 | error    | check         | A param's value is wrong for it, including expressions that don't parse.                                                                                                                                                                                                                                                                     |
| `node.unsupported`                   | error    | check         | A node needs what this build of the engine was built without: any 3D node, without the `3d` feature.                                                                                                                                                                                                                                         |
| `graph.duplicate_node_id`            | error    | check         | Two nodes of one graph share an id.                                                                                                                                                                                                                                                                                                          |
| `connection.invalid_from_port`       | error    | check         | A connection's `from_port` names a port its source node doesn't have.                                                                                                                                                                                                                                                                        |
| `connection.invalid_matte`           | error    | check         | A connection's `matte` names a matte its source's `mattes` doesn't list, reads something other than a `render_3d`'s `matte` output, feeds an input other than the `mask` of a node with a `mask_mode`, or meets a `mask_mode` set to another channel.                                                                                        |
| `connection.missing_source_node`     | error    | check         | A connection or input reads a node that doesn't exist.                                                                                                                                                                                                                                                                                       |
| `connection.missing_target_node`     | error    | check         | A connection writes to a node that doesn't exist.                                                                                                                                                                                                                                                                                            |
| `connection.unknown_port`            | error    | check         | A connection writes to an input its node doesn't have.                                                                                                                                                                                                                                                                                       |
| `connection.input_already_connected` | error    | check         | A single input is connected twice.                                                                                                                                                                                                                                                                                                           |
| `connection.wrong_kind`              | error    | check         | A connection wires a node into an input of another kind: a scene into an input that takes a raster, a raster into one that takes a scene, or a material anywhere but a `material` input.                                                                                                                                                     |
| `graph.node_id_mismatch`             | error    | check         | A node is stored under another id. Only builders made in Rust can do this.                                                                                                                                                                                                                                                                   |
| `graph.missing_required_input`       | error    | check         | A required input is not connected.                                                                                                                                                                                                                                                                                                           |
| `graph.missing_media_output`         | error    | check         | A graph has no `media_output` node.                                                                                                                                                                                                                                                                                                          |
| `graph.multiple_media_outputs`       | error    | check         | A graph has more than one `media_output` node.                                                                                                                                                                                                                                                                                               |
| `graph.cycle`                        | error    | check         | Nodes read each other in a cycle.                                                                                                                                                                                                                                                                                                            |
| `clip.invalid`                       | error    | check         | A clip names a composition that doesn't exist, sets props it doesn't declare or of the wrong kind, plays a composition and a `source` together, or has a negative `duration_frames` other than -1.                                                                                                                                           |
| `timing.not_static`                  | error    | check         | A `media_in` or `clip` timing param, or a clip prop a template's timing param reads, depends on the frame, the time or a node's properties. Timing takes literals, `fps`, `width`, `height`, media metadata, props bound to such values, and arithmetic on them.                                                                             |
| `timing.unknown_length`              | error    | check         | A clip reverses, loops or ping-pongs content of unknown length: its `source` input, or a template without a timeline of its own. Set `range_end_frame`.                                                                                                                                                                                      |
| `expression.invalid_prop_read`       | error    | check         | `prop()` is used outside a template, names an undeclared prop, or doesn't name it with a string literal.                                                                                                                                                                                                                                     |
| `settings.invalid`                   | error    | check         | A timeline, canvas or prop default can't render, such as an `fps` of 0.                                                                                                                                                                                                                                                                      |
| `audio.invalid`                      | error    | check         | Audio tracks or clips are duplicated, unknown, too many in one composition, or have invalid timing or gain, or a gain expression reads a node, a glyph, text or an undeclared prop.                                                                                                                                                          |
| `composition.cycle`                  | error    | check         | Templates instantiate themselves.                                                                                                                                                                                                                                                                                                            |
| `asset.undeclared`                   | error    | check         | A media param, an audio clip, a clip's asset prop or a media metadata expression names something `assets` doesn't declare.                                                                                                                                                                                                                   |
| `asset.wrong_kind`                   | error    | check         | A declared asset is read as a kind it can't be read as, such as an image in an audio clip, or is bound to an asset prop of another kind. A video can be read for its sound.                                                                                                                                                                  |
| `asset.unused`                       | warning  | check         | `assets` declares an asset nothing reads.                                                                                                                                                                                                                                                                                                    |
| `composition.unused`                 | warning  | check         | `compositions` holds a template nothing places.                                                                                                                                                                                                                                                                                              |
| `audio.silent_composition`           | warning  | check         | An audio clip places a composition whose audio, and the audio of what it places, plays no media, so the clip plays silence.                                                                                                                                                                                                                  |
| `font.fallback`                      | warning  | check, render | A `text` or `text_3d` node's font family resolved to no font, so it renders in a fallback.                                                                                                                                                                                                                                                   |
| `font.no_outlines`                   | warning  | render        | A `text_2d` or `text_3d` node's glyphs have no outlines, such as colour emoji, so they are left out.                                                                                                                                                                                                                                         |
| `scene.shadow_limit`                 | warning  | render        | A `render_3d` scene has more than 8 lights casting shadows, so those past the first 8 cast none.                                                                                                                                                                                                                                             |
| `scene.matte_unused`                 | warning  | render        | A `render_3d`'s `mattes` lists a name no object of its scene takes, so that channel of its `matte` output is 0.                                                                                                                                                                                                                              |
| `scene.model_primitives_skipped`     | warning  | render        | A `model_3d`'s model has points, lines, or triangle strips or fans, which aren't drawn.                                                                                                                                                                                                                                                      |
| `scene.model_variant_unknown`        | warning  | render        | A `model_3d`'s `variant` names a material variant its model lacks, so it shows its default materials.                                                                                                                                                                                                                                        |
| `media.color_unsupported`            | warning  | render        | A video's colour tags name a transfer or primaries the engine doesn't convert, so it renders as SDR or BT.709 in their place, or an image's ICC profile can't be honoured, so it renders as sRGB.                                                                                                                                            |
| `media.image_reduced`                | warning  | render        | An image read only by `resize`, `transform` and `image_plane_3d` nodes is larger on a side than the device's texture limit, or the host's `set_max_image_side`, so it is shown from a copy reduced to fit.                                                                                                                                   |
| `property.invalid_type`              | error    | render        | An expression gave a param a value of the wrong type.                                                                                                                                                                                                                                                                                        |
| `expression.parse`                   | error    | render        | An expression built at render time doesn't parse.                                                                                                                                                                                                                                                                                            |
| `expression.evaluate`                | error    | check, render | An expression failed to evaluate. A check finds the failures every frame has: a read of a missing node or prop, reads outside `if()` arms and the right-hand side of a logical operator that go round in a loop or nest too deep, a global the param has no value for, and an expression or clip prop that reads nothing changing and fails. |
| `media.not_found`                    | error    | check, render | A media source isn't there: a path or name the host doesn't have, or a name bound to stored media the host doesn't have.                                                                                                                                                                                                                     |
| `media.wrong_kind`                   | error    | check, render | A media source is another kind than the place using it reads, such as a name bound to an image used as a model, or a video file given where an image is read.                                                                                                                                                                                |
| `media.unsupported`                  | error    | render        | A media source is the right kind but in a format or with a feature the engine doesn't read: an unknown container or codec, BT.2020 constant-luminance video, a glTF using a required extension, a `.gltf` JSON file, a WOFF font.                                                                                                            |
| `media.too_large`                    | error    | render        | A media source is over a limit, in bytes, pixels or counts, or is bigger than the device can hold. The limit and, when known, the actual value are in the failure.                                                                                                                                                                           |
| `media.decode`                       | error    | render        | A media source is meant to be what the place reads but can't be read: it is corrupt, truncated or in no format the engine can identify.                                                                                                                                                                                                      |
| `media.frame_out_of_range`           | error    | render        | A video frame past the end of its source was asked for.                                                                                                                                                                                                                                                                                      |
| `media.empty_range`                  | error    | render        | A `media_in` range holds none of its video's frames.                                                                                                                                                                                                                                                                                         |
| `audio.unknown_track`                | error    | render        | An audio clip names a track that doesn't exist.                                                                                                                                                                                                                                                                                              |
| `audio.limit`                        | error    | render        | Audio is more than the plan can hold: too many clips playing sound at once, a loop restarting too often, too many segments in one plan, or a preview timeline too long.                                                                                                                                                                      |
| `render.frame_out_of_range`          | error    | render        | A frame past the composition's end was asked for.                                                                                                                                                                                                                                                                                            |
| `render.node_evaluation`             | error    | render        | A node failed to render, such as text with too many glyphs or a `wgsl_shader` that doesn't compile. A native check compiles each shader a frame can reach, unless an expression picks it; the browser check doesn't compile shaders.                                                                                                         |
| `render.missing_node`                | error    | render        | A node read while rendering, or one whose param is evaluated by itself, doesn't exist.                                                                                                                                                                                                                                                       |
| `render.template_node`               | error    | render        | A node of a template was asked for by itself, such as to evaluate one of its params. Only nodes of the root can be.                                                                                                                                                                                                                          |
| `render.node_not_evaluated`          | error    | render        | A node's param was asked for at a frame at which no clip or switch leading to the node shows it.                                                                                                                                                                                                                                             |
| `render.ambiguous_node_frame`        | error    | render        | A node's param was asked for at a frame at which the node is evaluated at several frames of its own, through clips with different timing, a time remap or a motion blur.                                                                                                                                                                     |
| `render.invalid_output_type`         | error    | render        | A node's output had the wrong type for its reader.                                                                                                                                                                                                                                                                                           |
| `render.gpu`                         | error    | render        | The GPU failed: the device, its queue or a driver. Nothing the composition says causes it, so trying again may succeed.                                                                                                                                                                                                                      |
| `render.limit`                       | error    | render        | The composition needs more than the device or engine allows, such as a frame whose data is too large for the device's buffers or a video frame larger than its texture limit.                                                                                                                                                                |
| `render.internal`                    | error    | render        | The engine, or a host's resolver or render target, broke a contract the render relies on, such as a poisoned lock or a stale recorded frame uploaded. Not the composition's fault. Trying again helps only for fonts that kept loading, which stay loaded for the next render.                                                               |
| `render.too_deeply_nested`           | error    | check, render | A node is more than 48 nodes deep, counting through clips. Flatten the chain: put many layers in one `multimerge` instead of chaining `merge`s, and combine consecutive transforms or adjustments.                                                                                                                                           |

<!-- generated:diagnostic-codes:end -->

## Render library

The `render` feature adds `lumen_engine::render`: a composition to an MP4, MOV or WebM, a still or an image sequence on a GPU with FFmpeg, with media read from a directory on disk (`LocalMediaStore`) and fonts from a font directory and the system (`FontCatalog`). The `lumen` CLI and `lumen-server` render with it.

```toml
lumen-engine = { version = "0.8", features = ["render", "vulkan"] }
```

The library reads no environment variables. A `RenderConfig` holds what renders take from the host, and `lumen` and `lumen-server` build it from their flags and environment: `font_dir` from `--font-dir` or `LUMEN_FONT_DIR`, `hardware_decode` from `LUMEN_HARDWARE_DECODE`, `gpu` (a `GpuSettings`) from `GpuSettings::from_env()`, which reads `WGPU_BACKEND`, `WGPU_POWER_PREF`, `LUMEN_GPU_FORCE_FALLBACK_ADAPTER` and the other wgpu variables, and `temp_dir`, where `render_project` keeps its output while encoding, from `std::env::temp_dir()`. Its default has no font directory, decodes video on the CPU, picks the high-performance adapter on any backend and leaves the temporary directory to the system, which reads `TMPDIR`. `RenderOptions::media_root` defaults to the current directory.

Without `RenderOptions::encoder`, a render resolves the built-in quality presets. `lumen` and `lumen-server` also let `LUMEN_VIDEO_ENCODER` pin an encoder, through `QualityRequest::with_env_encoder()` in `lumen-ffmpeg`; embedders pin one by passing `RenderOptions::encoder` themselves.

```rust
use lumen_engine::render::{ErrorCode, RenderConfig, RenderOptions, render_project};

let options = RenderOptions {
    config: RenderConfig {
        font_dir: Some("/srv/fonts".into()),
        hardware_decode: true,
        ..RenderConfig::default()
    },
    media_root: Some(job_dir),
    ..RenderOptions::default()
};
match render_project(&composition, &options, &mut |_| {}) {
    Ok(output) => store(output.bytes, output.format.content_type()),
    Err(error) if error.code() == ErrorCode::Engine("media.not_found") => missing_media(error),
    Err(error) if error.retryable() => retry_later(),
    Err(error) => fail(error.code().as_str(), error),
}
```

To stop a render, give it a `CancelToken` and call `cancel()` on a clone of it from anywhere. The render checks it while it waits for GPU device room, before each frame, between the audio chunks and drained frames after the last frame, and before it finishes the encoder, so it stops within a frame, closes its encoder, removes its temporary output, releases its media, and ends with `ErrorCode::Cancelled`. `VideoRender::open` takes the token for a render opened by hand. A cancel that arrives once the output is complete is too late and the render succeeds.

```rust
use lumen_engine::render::{CancelToken, RenderOptions};

let cancel = CancelToken::new();
let options = RenderOptions { cancel: cancel.clone(), ..RenderOptions::default() };
let watcher = std::thread::spawn(move || {
    // ... when the job is withdrawn:
    cancel.cancel();
});
```

### Output

`RenderOptions::output` is a `RenderOutput`: a `format` and the `frames` it covers. The default is an MP4 of the whole timeline, so options without one render as before. `render_project` returns a `RenderedOutput`: the file's `bytes` and its `format`, whose `content_type()` and `extension()` name the file. `render_project_to_path` takes a destination path as well and writes the file there instead of returning its bytes, so a long video or a large sequence is never held in memory. It returns the `format`. The file is written beside the destination and renamed onto it once complete, so a render that fails or is cancelled leaves no file and keeps any earlier one.

```rust
use lumen_engine::render::render_project_to_path;

let format = render_project_to_path(&composition, &options, Path::new("out/film.mp4"), &mut |_| {})?;
```

| `OutputFormat` | Artifact                                                                                                                                                  |
| -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Mp4`          | `video/mp4`, `.mp4`: the frames with the composition's audio cut to the same span.                                                                        |
| `Mov`          | `video/quicktime`, `.mov`: the same, in ProRes 4444 with AAC audio, with alpha when asked for.                                                            |
| `Webm`         | `video/webm`, `.webm`: the same, in VP9 with Opus audio, with alpha when asked for.                                                                       |
| `Png`          | `image/png`, `.png`: one frame. Transparency is kept: the image is straight (not premultiplied) RGBA.                                                     |
| `Jpeg`         | `image/jpeg`, `.jpg`: one frame, opaque. Transparent pixels are composited onto black, as they are in a video. `jpeg_quality` is 1 to 100, 90 when unset. |
| `PngSequence`  | `application/zip`, `.zip`: a `frame_0000.png` per frame, stored (not deflated) in frame order.                                                            |
| `JpegSequence` | `application/zip`, `.zip`: a `frame_0000.jpg` per frame, with `jpeg_quality`.                                                                             |

`frames` is `start..end` with `end` not included, like the preview player's `range: { start, end }`. `start` defaults to 0 and `end` to the end of the timeline, except for a still, which is the frame at `start` (`end` defaults to `start + 1`). Frame numbers are the composition's: frames 30 to 60 of a ranged render are what a full render draws there, and a sequence names its files with those numbers, padded to at least four digits or as many as the timeline's last frame needs, whatever range is rendered. A video starts at time 0, and its audio is the mix from the first frame's time to the last frame's end, so it lasts as long as the video and there is no silence before it.

```rust
use lumen_engine::render::{FrameRange, OutputFormat, RenderOptions, RenderOutput};

let options = RenderOptions {
    output: RenderOutput {
        format: OutputFormat::PngSequence,
        frames: FrameRange { start: Some(30), end: Some(60) },
        ..RenderOutput::default()
    },
    ..RenderOptions::default()
};
```

Quality presets and encoders (`RenderOptions::encoder`) apply to videos only. A sequence is bounded by `RenderOptions::sequence_limits`, a `SequenceLimits { max_frames, max_bytes }` whose default is what a ZIP holds (65535 frames, 3 GiB of images). A range that is empty or reaches past the timeline, a still of several frames, a JPEG quality outside 1 to 100 or on another format, and a sequence longer than `max_frames` all fail before any GPU work, with `invalid_output` or `output_too_large`. Frames are rendered, encoded and written to the archive one at a time, so memory holds one frame and then the archive. A sequence over `max_bytes`, or a cancelled one, ends with the temporary archive removed. `ImageRender` and `VideoRender` take a `RenderOutput` too, for renders opened by hand: `ImageRender::run` hands each encoded frame to a callback, which is how `lumen` writes numbered files.

On the CPU upload path, frames are read back through a ring of three buffers while the next ones render, so memory stays at three frames and frames reach the encoder in order.

`LocalMediaStore::new(root, &config)` and `check_composition(payload, staged, assets, &config)` take the same config.

`plan(&composition, &request, &quality_config, limits)` is what `lumen` and `lumen-server` do before a render starts: it checks a `RenderRequest` (the output, and for a video its `QualityRequest`) against the timeline, refuses video settings on an image output with `invalid_output`, and resolves the encoders. `check_composition` answers with a `CheckReport { diagnostics, ok }`.

### Error codes

A failed render is a `render::Error`. `code()` is an `ErrorCode` to match on, `as_str()` gives the string `lumen-server` returns, `Display` is a message, and `source()` is the error that caused it. A failure in the engine has the engine's diagnostic code, such as `media.not_found`, `media.decode` or `render.gpu`, from the [codes](#codes) above, and `engine_error()` returns the engine error itself. Of them, `render.gpu` is retryable, and so is a media failure that was a shortage that can pass (out of memory or file descriptors), which is a `media.decode`. The other codes are failures of the render library:

| Code                      | Meaning                                                                                                                                                                                                                   |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `invalid_project_payload` | The payload is not a composition. The source is the engine's `ParseError` with its diagnostics.                                                                                                                           |
| `invalid_quality`         | The quality preset, codec, bit depth or alpha resolves to no encoder.                                                                                                                                                     |
| `invalid_output`          | The output can't be rendered: an empty range, a range past the timeline, a still of several frames, a JPEG quality outside 1 to 100 or on a format that isn't JPEG, or a video format that can't hold the codec or alpha. |
| `output_too_large`        | An image sequence has more frames, or adds up to more bytes, than its limits allow.                                                                                                                                       |
| `invalid_render_profile`  | An encoder that doesn't exist, or a frame rate the encoder can't take.                                                                                                                                                    |
| `invalid_config`          | The config or options name something that isn't there: a media root or font directory.                                                                                                                                    |
| `render_failed`           | The GPU work around the engine failed, such as reading a frame back. Retryable.                                                                                                                                           |
| `encode_failed`           | The encoder failed to open, encode or finish. Retryable when it ran out of memory, file descriptors or hardware encoder sessions, not when its options or the encoder are wrong.                                          |
| `output_io`               | The output file couldn't be created, written or read back. Retryable when the host ran out of memory or file descriptors.                                                                                                 |
| `render_cancelled`        | The render's `CancelToken` was cancelled. Not a failure, and not retryable.                                                                                                                                               |

These codes replace the ones earlier versions returned:

| Removed code          | Now                                                                                   |
| --------------------- | ------------------------------------------------------------------------------------- |
| `audio_render_failed` | The engine's code when mixing the audio failed, `encode_failed` when encoding it did. |
| `invalid_fps`         | `invalid_render_profile`.                                                             |
| `media_root_error`    | `invalid_config`.                                                                     |
| `font_dir_error`      | `invalid_config`.                                                                     |

A render that failed in the engine used to be `render_failed`, retryable, whatever the cause. It now has the engine's code, so a missing or corrupt source is `media.not_found` or `media.decode` and isn't retryable.

## Features

- `ffmpeg`: enable FFmpeg-backed media handling through `lumen-engine-ffmpeg`.
- `image`: enable image decoding helpers.
- `metal`: enable Metal support through `lumen-engine-gpu` and optional FFmpeg interop.
- `vulkan`: enable Vulkan support through `lumen-engine-gpu` and optional FFmpeg interop.
- `cuda`: enable CUDA support through optional FFmpeg interop.
- `render`: the render library, `lumen_engine::render`, with FFmpeg, image decoding and 3D.
- `3d`: render the 3D scene nodes through `lumen-engine-3d`. Without it, a composition with any of
  them fails `check` with `node.unsupported`.

## Development

```bash
cargo check -p lumen-engine
cargo test -p lumen-engine
cargo check -p lumen-engine --features ffmpeg,image
cargo test -p lumen-engine --features render --lib render
```
