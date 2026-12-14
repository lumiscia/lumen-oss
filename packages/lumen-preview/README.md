# @lumiscia/lumen-preview

The framework-independent browser preview for Lumen: playback state, a transport, media decoding and audio. Use it to preview in plain JavaScript, or through `@lumiscia/lumen-react` or `@lumiscia/lumen-svelte`. It ships the renderer compiled to WebAssembly and the worker that runs it, and needs a browser with WebGPU.

The WebAssembly contains third-party Rust crates and the Roboto and Inter fonts. Their licenses are in `licenses/`.

```bash
pnpm add @lumiscia/lumen-preview @lumiscia/lumen-shared
```

```ts
import { createLumenPreview, mountPreview } from "@lumiscia/lumen-preview";
import { runtime } from "@lumiscia/lumen-preview/urls";
import { Composition } from "@lumiscia/lumen-shared";

const composition = new Composition({ timeline: { duration_seconds: 3 } });
const bg = composition.addNode({ type: "background", params: { paint: [24, 28, 36, 255] } });
const title = composition.addNode({
  type: "text",
  params: { content: "Hello, Lumen", font_size: 120, position: [96, 480] },
});
const merged = composition.addNode({ type: "merge", inputs: { base: bg, overlay: title } });
composition.addNode({ type: "media_output", inputs: { source: merged } });

const preview = createLumenPreview();
mountPreview(document.body, { preview, composition, runtime });

// Loading is asynchronous, and play() before it finishes is ignored.
document.querySelector("button")?.addEventListener("click", () => {
  if (preview.getSnapshot().isLoaded) preview.play();
});
```

## Media

Pass `assets` when the composition declares assets. It binds each name the composition declares in its `assets` to a URL, a `Blob` or bytes, read as the declared kind: images, videos, audio, binary glTF (`.glb`) models, Radiance `.hdr` or OpenEXR `.exr` environment maps, `.cube` 3D LUTs and fonts. An entry can also be an object with the `source` and, for a video, `fps`, `formats` and `track`.

```ts
import { composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({
  intro: "video",
  outro: "video",
  logo: "image",
  fox: "model",
  studio: "environment",
  warm: "lut",
  Inter: "font",
});
const film = composition({
  assets,
  timeline: { fps: 30, duration_seconds: 10 },
  root: n.color_grade({
    lut_source: assets.warm,
    source: n.multimerge({
      layers: [
        n.media_in({ source: assets.intro }),
        n.media_in({ source: assets.outro }),
        n.render_3d({
          environment_map: assets.studio,
          scene: n.merge_3d({
            objects: [
              n.model_3d({ source: assets.fox }),
              n.camera_3d({ position: [0, 1, 4], look_at: true }),
            ],
          }),
        }),
        n.media_in({ source: assets.logo }),
        n.text({ content: "Hello", font_family: assets.Inter }),
      ],
    }),
  }),
});

mountPreview(document.body, {
  preview,
  composition: film,
  runtime,
  assets: {
    intro: "/media/intro.mp4",
    outro: { source: "/media/outro.webm", formats: ["webm"] },
    logo: logoBlob,
    fox: "/models/Fox.glb",
    studio: "/env/studio.hdr",
    warm: "/luts/warm.cube",
    Inter: "/fonts/Inter.ttf",
  },
});
```

Every declared asset needs a binding, fonts included, since the browser can't look fonts up: one with no binding fails to load as `media.not_found`. That includes `Roboto` when the composition declares it, though native hosts fall back to the bundled face for it. A binding for a name the composition doesn't declare fails to load as `load_failed`. A `font_family` that names no declared asset renders in the bundled font.

Browser video uses the Rust container index and WebCodecs. A video's optional `formats` list can restrict it to `"mp4"` or `"webm"`. Unknown format IDs fail before fetching. Support also depends on the browser's installed decoders. The index accepts:

| Container                        | Picture                                                                              | Sound                                                    |
| -------------------------------- | ------------------------------------------------------------------------------------ | -------------------------------------------------------- |
| MP4 or QuickTime, not fragmented | H.264 Baseline, Main or High, 8-bit 4:2:0, in the first enabled video track          | AAC-LC, mono or stereo, in the first enabled sound track |
| WebM or Matroska                 | VP9 profile 0 (8-bit 4:2:0), optionally with alpha, in the first enabled video track | Opus, mono or stereo, in the first enabled audio track   |

Sound is optional in both. A sound track in another codec or layout, or a WebM audio track with ContentEncodings, is skipped, so the file still plays as a picture but has no sound; asking for its sound is `media.unsupported`. Video tracks with ContentEncodings, laced video, and MP4 edit lists other than one normal edit at rate 1, optionally after one empty edit, are refused.

Rust plans the playhead and upcoming frames in one call. The browser decodes missing pictures and uploads YUV planes or RGBA pixels. Preview stats separate binding, frame preparation and drawing. Draw time includes time spent waiting on the renderer.

The preview worker keeps decoded audio in JavaScript memory. The Rust mixer reads it in blocks of 4,096 stereo frames. Audio files decode whole, and a minute of 48 kHz stereo takes about 23 MB. AAC movie sound with gapless timestamps decodes only the parts its clips play, and 0.2 s around each that it then drops, so a 10-second excerpt of a long recording holds about 4 MB. Other movie sound decodes whole. Parts an edit plays anew decode before playback and `whenReady` go on, and the parts they replace are freed. A duration that reads an audio file waits for its samples before playback. Other audio can join after the first picture.

Standalone audio uses the browser's `decodeAudioData`. Movie audio uses `AudioDecoder` and the movie's indexed timestamps. Missing codec support fails the load. Native renders retain their own format support.

URL entries can include `requestInit` with credentials and headers. For efficient seeking, serve byte ranges and expose `Content-Range` to cross-origin callers. Without usable range responses the preview downloads the whole file. A WebM index reads through the file once.

For a URL declared as `video`, the preview can use the picture's index to fetch a short AAC excerpt. Each window reads one span of the movie, including any interleaved picture data. It reuses cached bytes at either end. Range responses must have the same final URL, file size and strong `ETag`. For cross-origin requests, expose both `Content-Range` and `ETag`. If the server returns the whole file, the picture and sound can share that download.

When a range loses its version information, the preview drops the shared sound and indexes a fresh whole download for audio. Standalone audio URLs, older controllers and tracks that need whole-track decoding use the usual full download.

The preview loads every declared asset as its declared kind, whether or not the output reaches it, and also each kind a node or audio clip reads a name as, such as a video's sound. To vary the picture over time, use a `switch` between nodes with fixed sources.

Each source is `pending` until it is fetched, read and handed to the renderer, then `ready` or `failed`. An image is decoded and a model, environment map or LUT read in full first, so a file that isn't one fails here, with the code a render would give. A video is ready once its stream is opened and its length and size read; its frames decode as playback reaches them, so a corrupt frame later in a video fails the render that needs it. The state's `media` counts the sources, and `whenReady()` resolves once a frame of the current composition is drawn and nothing it needs is pending:

```ts
const error = await preview.whenReady(); // or session.whenReady()
if (error) console.warn(error.code, error.media?.source, error.message);
const { pending, ready, failed } = preview.getSnapshot().media;
```

`whenReady()` never rejects, so check what it resolves with: the error that stopped the composition loading, the `render_failed` error of a first frame that couldn't be drawn, the `audio_failed` error of an audio source that failed while the picture plays on, or `null`. Changing the composition or `assets` starts again, and a call made before then resolves for the newest composition.

While anything the composition needs is pending, the preview holds the last frame it showed, at its size. A new composition appears once its images, videos, models, environment maps, LUTs and fonts are ready and its first frame is drawn. It fails to load with the media error of the first that failed, as soon as one does, and what was still loading for it is cancelled. Playback holds too: while any source, audio included, is pending, or the frame playback is on has spent 100 ms decoding its video frames, the playhead stops where it is and the audio pauses. Both start again together once nothing is pending and that frame is drawn, so the sound can't run ahead of the picture.

A source the composition stops naming is released: a read still in flight is cancelled, the renderer unregisters it, and its decoded frames, bitmaps and audio are freed. A source the old and new compositions share stays loaded, and a source whose entry changes loads again.

### Source names

A source is found by its exact name in `assets`, whatever the name looks like: `clips/a.mp4`, `file://clips/a.mp4` and `https://example.com/a.mp4` are names like any other, and each loads the entry under that name. A declared name with no entry fails to load as `media.not_found`. The preview never reads a name as a path or URL by itself. The `lumen` CLI reads a name nothing binds as a path under its media root, and `lumen-server` refuses one; the [engine README](https://github.com/lumiscia/lumen-oss/tree/main/crates/engine#assets) compares the hosts.

A composition can't hold a source or font family written `asset:<id>` or starting with `lumen:`: it fails to load with `node.invalid_param`, on every host. Name the media and bind the name in `assets`.

## Runtime files

The preview renders in a worker that loads a wasm module, which also mixes the audio, and plays the audio through an audio worklet. `runtime` names the three files: `runtime` from `@lumiscia/lumen-preview/urls`, or `runtime2d` from `@lumiscia/lumen-preview/urls-2d` for the smaller 2D-only build. Importing a manifest loads none of the files. Each entry is `{ file, url }`. `url` is resolved with `new URL(..., import.meta.url)`, so Vite emits the files as assets without extra plugins, and plain ESM served from a static path or a CDN finds them next to `urls.js`. `file` is the file's name in a directory the page hosts itself.

| Entry          | `file` in `runtime`  | `file` in `runtime2d`   | Export                  |
| -------------- | -------------------- | ----------------------- | ----------------------- |
| `worker`       | `worker.js`          | `worker-2d.js`          | `/worker`, `/worker-2d` |
| `wasm`         | `lumen_wasm_bg.wasm` | `lumen_wasm_2d_bg.wasm` | `/wasm`, `/wasm-2d`     |
| `audioWorklet` | `audio-worklet.js`   | `audio-worklet.js`      | `/audio-worklet`        |

To host the files yourself, with any bundler or CDN and no dev server setting, copy the three files of one manifest into one directory and pass `runtimeUrl` as well. Every file then loads as its `file` in that directory:

```ts
mountPreview(document.body, { preview, composition, runtime, runtimeUrl: "/lumen-runtime/" });
```

`runtimeUrl` names a directory whether or not it ends with `/`: `https://cdn.example/lumen?v=3` serves `https://cdn.example/lumen/worker.js?v=3`, with its query kept on each file and any fragment dropped. The exports in the table name each file for a bundler's asset imports, such as Vite's `?url`, or a copy step. To serve one file somewhere else, pass a manifest of your own, such as `{ ...runtime, wasm: { file: "lumen_wasm_bg.wasm", url: "https://cdn.example/lumen.wasm" } }`. The files can be on another origin that sends CORS headers. A worker on another origin starts from a `blob:` URL that imports it, so a Content Security Policy must allow `blob:` and that origin in `worker-src`.

The package ships two builds, each a wasm and the worker that runs it. The full build, the default, renders 2D and 3D nodes and reads glTF models with Draco, meshopt and WebP compression, but not KTX2. The 2D build has no 3D and is about a quarter smaller to download; it reports each 3D node as a `node.unsupported` error. A page that only shows 2D compositions passes `runtime2d` instead of `runtime`. A wasm runs only in its own build's worker. A page imports only the manifest it names, so a bundler emits only that build. `Player` from `@lumiscia/lumen-react/2d` and `@lumiscia/lumen-svelte/2d` uses the 2D build.

```ts
import { runtime2d } from "@lumiscia/lumen-preview/urls-2d";

mountPreview(document.body, { preview, composition, runtime: runtime2d });
```

With Vite 6 or 7, keep `@lumiscia/lumen-preview` out of the dev server's dependency pre-bundling. It moves the manifest into `node_modules/.vite/deps`, so the files it locates 404. Vite 8 and `vite build` need nothing.

```js
// vite.config.js
export default defineConfig({
  optimizeDeps: { exclude: ["@lumiscia/lumen-preview"] },
});
```

## Errors

`onError` is called with each failure the state's `error` shows. When the engine rejects the composition, its `diagnostics` say what is wrong and where:

```ts
mountPreview(document.body, {
  preview,
  composition,
  runtime,
  onError: ({ code, message, diagnostics }) => {
    for (const { severity, code, path, message } of diagnostics) {
      console.warn(`${severity} ${code} at ${path || "/"}: ${message}`);
    }
  },
});
```

A media source that can't be used (an image, video, audio, font, model, environment map or LUT that is missing, of another kind, unsupported, too large or corrupt) is reported the same way for every kind. A WAV, MP3, FLAC or Ogg file, or an MP4 or WebM with sound and no video track, bound to a name declared `video` is `media.wrong_kind` with `found: "audio"`, and a video without sound bound to a name declared `audio` is `media.wrong_kind` with `found: "video"`. A font binding whose bytes hold no font face is `media.wrong_kind` when they are another kind of file, and `media.decode` otherwise. An image bound to a name declared `video`, or a video bound to one declared `image`, fails as `media.decode`. `media` on the error says which source, what was wanted, why and where the composition uses it, and its `code` is one of `media.not_found`, `media.wrong_kind`, `media.unsupported`, `media.too_large` or `media.decode`. It is `null` for any other failure:

```ts
onError: ({ media }) => {
  if (!media) return;
  const where = media.at?.type === "node" ? `node ${media.at.node} \`${media.at.param}\`` : "the composition";
  switch (media.code) {
    case "media.not_found":
      console.warn(`${media.source} is missing from ${where}`);
      break;
    case "media.too_large":
      console.warn(`${media.source} is ${media.actual ?? "over"} (limit ${media.limit}): ${media.details}`);
      break;
    default:
      console.warn(`${media.code} ${media.source}: ${media.details}`);
  }
},
```

A frame that fails to render is a `render_failed` error whose `diagnostics` hold one entry with the engine's code for it, such as `render.gpu` for a GPU fault, `render.limit` for a limit the composition exceeds or `render.node_evaluation` for a node that failed, with an empty `path`. A render that failed on a media source has no diagnostic; `media` says which:

```ts
onError: ({ code, diagnostics }) => {
  if (code === "render_failed" && diagnostics[0]?.code === "render.gpu") {
    console.warn("the GPU failed; trying again may work");
  }
},
```

Colour in the preview is converted as a render converts it, but it is not pixel-identical:

- Images are decoded by the browser with their embedded colour profile honoured and converted to sRGB, whatever the display, so a Display P3 or Adobe RGB photo looks as it does in a render. The browser hands them over at 8 bits: a 16-bit PNG or TIFF loses the depth a render keeps, and colour outside sRGB is clipped where a render keeps it for effects such as `exposure` to bring back. Each browser's decoder and colour management round differently, so an image can differ from a render, and between browsers, by a code or so.
- Images, and video frames the browser converts, pass through an 8-bit 2D canvas, which stores colour premultiplied: where alpha is low, straight colour comes back coarsely rounded, as it always has.
- Video frames in a YUV layout the engine converts carry the source's tagged primaries and transfer, so BT.2020 and Display P3 video converts to BT.709 and PQ and HLG video is tone-mapped to SDR as in a render, and a tag the engine doesn't convert, such as a `linear` transfer, gets the same `media.color_unsupported` warning. Frames the browser hands over as RGB in other primaries or another transfer are converted to sRGB by the browser, which decides how to show HDR.

A `worker_failed` error means the worker failed to start, or that it or the engine in it crashed. Nothing more happens in that worker, so call `attach` again to start a new one, from `onError` if you like. An `audio_failed` error without `media` means the audio couldn't be played at all, such as when its worklet or worker didn't load or failed; the video plays on, and the next play tries the audio again.

An error a callback (`onError`, `onStats`, `onTimeUpdate`, `onEnded` or a `preview.subscribe` listener) throws is thrown again on a task of its own, so it reaches the page's error handling without stopping the preview.

Diagnostic codes are public API, and new ones can appear in a patch release, so handle codes you don't know by their `severity`. The [engine README](https://github.com/lumiscia/lumen-oss/tree/main/crates/engine#diagnostics) lists them.

## Checking compositions

`check`, `evaluate`, `mediaDependencies` and `modelInfo` read compositions and models without rendering. A page that shows a preview calls the first three on its session, which runs them in the preview's worker, so the page doesn't load a second copy of the wasm. Each takes a composition as the `composition` input does, and resolves with what the function below returns. They don't need a composition loaded and don't change what the preview shows. A call made while the worker is starting waits for it. One still pending when the session is disposed rejects with an `AbortError`, and so does any call made after that. If the worker fails to start or crashes, pending and later calls reject with that error until the session is attached again. A call whose arguments can't be copied to the worker rejects at once with the browser's `DataCloneError`.

```ts
const session = mountPreview(document.body, { preview, composition, runtime });

// A draft with errors resolves with them. Text in a family no declared `font` asset names warns
// with `font.fallback`, since it renders in the bundled font.
const diagnostics = await session.check(draft);
const opacity = await session.evaluate(draft, { node: 4, param: "opacity", frame: 30 });
const { media, fonts } = await session.mediaDependencies(draft);
```

Without a preview, `loadLumenBindings()` loads the full wasm on the calling thread and resolves with all four functions: from `@lumiscia/lumen-preview/bindings` in a browser, which takes `{ previewWasmUrl }` for a page that hosts the wasm itself, or from `@lumiscia/lumen-preview/node` in Node.

`check` returns diagnostics, each with a `severity`, a public `code`, a JSON pointer `path`, the `node` it's about when there is one, and a `message`. It also warns, with `font.fallback`, of text in a family that names no `font` asset the composition declares, which renders in the default font:

```ts
import { loadLumenBindings } from "@lumiscia/lumen-preview/node";

const { check } = await loadLumenBindings();
const diagnostics = check(JSON.stringify(composition));
const ok = diagnostics.every((diagnostic) => diagnostic.severity !== "error");
```

Warnings never stop a composition from loading. A composition `loadComposition` rejects throws an `Error` with the same `diagnostics`.

`mediaDependencies` lists what a composition needs before it renders, as the engine finds it: `{ media, fonts }`. Each `media` entry is a source as written, the kinds its declaration lets it be read as, and where it is used, in a node of the root or of a template or in an audio clip. Text font families are listed in `fonts`. It throws, with `diagnostics`, on a composition the engine rejects. The result is typed as `MediaInventory` in `@lumiscia/lumen-types`:

```ts
const { mediaDependencies } = await loadLumenBindings();
for (const { source, kinds, uses } of mediaDependencies(json).media) {
  console.log(source, kinds, uses.length);
}
```

`evaluate` gives the value of one param of a root node at a frame, as a render would evaluate it and without rendering, so an easing curve, a timing or a `table()` lookup can be read without reading pixels. It takes the composition as JSON text or an object and a request `{ node, param, frame, instance? }`, and returns the value in the JSON that sets the param. A flattened param such as `position` is addressed by its own name, and `instance` picks the copy of an `instance_3d` whose `position`, `rotation` and `scale` are evaluated. It throws, with `diagnostics`, on a composition the engine rejects, a node or param that doesn't exist, a node inside a template, and an expression that fails, which includes one that needs media. Text is measured in the bundled font. The request is typed as `EvaluateRequest` in `@lumiscia/lumen-types`:

```ts
const { evaluate } = await loadLumenBindings();
const position = evaluate(composition, { node: 12, param: "position", frame: 90 });
// [1.5, 0, -3]
```

`evaluate` and `mediaDependencies` on a session reject as these functions throw, with the engine's `message`, `code` and `diagnostics` on the error.

`modelInfo` lists the animation clips, materials and cameras of a binary glTF (`.glb`), which a `model_3d` selects with `animation`, `texture_material` and `camera`. It reads the file as a render would and throws on one it can't read. An unnamed clip, material or camera has no `name`; a clip or camera is then selected by its `index`, as text:

```ts
const { modelInfo } = await loadLumenBindings();
const { animations, materials, cameras } = modelInfo(new Uint8Array(await file.arrayBuffer()));
// animations: [{ index: 0, name: "Walk", duration: 0.7 }]
// materials: [{ index: 0, name: "screen", hasBaseColorTexture: false }]
// cameras: [{ index: 0, name: "Shot" }]
```

## Playback controls

`mountPreview` takes these options, and `session.setInputs()` changes them while it plays, without loading or restarting anything. A frame is a frame of the composition's timeline, as in `preview.seek(frame)`.

| Option         | Default | Effect                                                                                                                                                                                                                                     |
| -------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `loop`         | `false` | Plays on from the start of the range at its end, with no gap and no repeated or dropped frame, audio included. Without it playback stops at the end.                                                                                       |
| `rate`         | `1`     | Playback speed from `0.25` to `4`. Audio follows it, with its pitch: it is resampled, not time-stretched.                                                                                                                                  |
| `volume`       | `1`     | Audio level from `0` to `1`.                                                                                                                                                                                                               |
| `muted`        | `false` | Silences the audio. `volume` stays, so un-muting restores it. Both change over about 50 ms, without clicks.                                                                                                                                |
| `range`        | `null`  | `{ start, end }` plays only frames `start` to `end - 1`; `end` is exclusive. `null` plays the whole composition.                                                                                                                           |
| `onEnded`      | none    | Called once when playback reaches the end of the range without `loop`.                                                                                                                                                                     |
| `onStats`      | none    | Reports load time (`bindMs`), media preparation including decode waits (`prepareMs`), draw submission (`drawMs`), total frame time (`renderMs`) and playback FPS. Times are wall-clock milliseconds. GPU work can finish after submission. |
| `onTimeUpdate` | none    | Called with `{ frame, timeMs }` for each frame shown, at most once per frame. It costs nothing while unset, and doesn't re-render anything by itself.                                                                                      |

```ts
const session = mountPreview(document.body, {
  preview,
  composition,
  runtime,
  range: { start: 30, end: 90 }, // frames 30 to 89
  loop: true,
  rate: 1.5,
  volume: 0.8,
  onTimeUpdate: ({ frame, timeMs }) => scrubber.set(frame, timeMs),
  onEnded: () => console.log("done"),
});

session.setInputs({
  composition,
  range: { start: 30, end: 90 },
  loop: true,
  rate: 1.5,
  muted: true,
});
session.rate; // 1.5: the options in effect are readable as loop, rate, volume, muted and range
```

`setInputs()` replaces every input, so pass the ones that should stay, and it does nothing for inputs that are unchanged, so it is safe to call whenever one may have changed. It reads the composition again each time, so a composition edited in place is picked up, at the cost of serializing it: a UI that renders often should call it only when an input changed. Some details:

- A value that can't be used (a `rate` outside `0.25` to `4`, a `volume` outside `0` to `1`, a `range` that isn't whole frames with `0 <= start < end`, or any of them not finite) is reported through `onError` with the code `"invalid_option"` and the state's `error`. The whole call is rejected: none of its inputs (composition, assets, callbacks or other options) are applied, and the earlier ones stay in effect, also while the worker is still starting. Options that are invalid when the session is created are reported the same way and start from their defaults, with the other inputs used as given.
- A `range` with `end` past the end of the composition is cut to it, with a console warning. A `start` past the end is ignored with a warning, which plays the whole composition. The range is checked again when a different composition loads.
- Seeks land inside the range, whether or not it loops, and a playhead outside a new range moves to its `start`. Clearing the range restores the whole timeline without moving the playhead. Changing `loop` or `range` keeps the position playback had reached, also when a looping playback has already wrapped round and when the audio has stopped arriving.
- Playback that reached the end of the range stops on its last frame and calls `onEnded` once. A pause, a seek or a change of `rate`, `loop` or `range` just before the end doesn't. Playing from the last frame of a range that doesn't loop starts it from `start` again.
- Changing `loop` or `range` while audio plays restarts the audio mix at the current position, which can leave a brief gap in the sound. Changing `rate`, `volume` and `muted` doesn't.
- Lookahead decoding stays inside the range, and wraps round it only when it loops.

## Entry points

`@lumiscia/lumen-preview` exports `createLumenPreview`, `mountPreview`, `LumenPreviewContext`, `LumenPreviewSession` and the types of their state, errors, options and callbacks, including `MediaFailure`, `LumenPreviewMediaState` and `LumenRuntime`. Nothing else is public: media decoding and audio are internal.

The preview object from `createLumenPreview()` is read-only for an app: it has `subscribe`, `getSnapshot`, `play`, `pause`, `seek` and `whenReady`, and only the session mounted with it changes its state. `getSnapshot()` returns the same object until the state changes, then a new one, so it works as a `useSyncExternalStore` snapshot.

`/bindings` and `/node` load the wasm, as [Checking compositions](#checking-compositions) shows, and `/urls` and `/urls-2d` name the [runtime files](#runtime-files), which the remaining entry points export. The root entry and `/preview` never load the wasm.

The preview draws the 3D scene nodes too. The [3D guide](https://github.com/lumiscia/lumen-oss/blob/main/docs/3d.md) covers them.

See the [Lumen repository](https://github.com/lumiscia/lumen-oss#readme) for the full quickstart and `examples/`.
