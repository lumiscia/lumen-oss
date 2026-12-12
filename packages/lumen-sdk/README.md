# @lumiscia/lumen-sdk

TypeScript client for the hosted [Lumiscia](https://lumiscia.com) API. Upload media, render a composition, wait for the result and download it. Build the composition with [`@lumiscia/lumen-shared`](https://www.npmjs.com/package/@lumiscia/lumen-shared).

```bash
pnpm add @lumiscia/lumen-shared @lumiscia/lumen-sdk
```

```ts
import { Composition } from "@lumiscia/lumen-shared";
import { Lumen } from "@lumiscia/lumen-sdk";

const composition = new Composition({ timeline: { duration_seconds: 3 } });
const bg = composition.addNode({ type: "background", params: { paint: [24, 28, 36, 255] } });
const title = composition.addNode({
  type: "text",
  params: { content: "Hello, Lumen", font_size: 120, position: [96, 480] },
});
const merged = composition.addNode({ type: "merge", inputs: { base: bg, overlay: title } });
composition.addNode({ type: "media_output", inputs: { source: merged } });

const lumen = new Lumen({ apiKey: process.env.LUMISCIA_API_KEY! });
const render = await lumen.render(composition);
console.log((await lumen.waitForRender(render)).url);
```

The graph can also be written as nested node values, with the same node names and ports and the same JSON. `nodes` has one function per node kind; `addOutput` adds the tree and its `media_output`:

```ts
import { Composition, nodes as n } from "@lumiscia/lumen-shared";

const composition = new Composition({ timeline: { duration_seconds: 3 } }).addOutput(
  n.merge({
    base: n.background({ paint: [24, 28, 36, 255] }),
    overlay: n.text({ content: "Hello, Lumen", font_size: 120, position: [96, 480] }),
  }),
);
```

`render` takes `quality`, a preset name (`draft`, `standard`, `high` or `lossless` on every host), `codec`, `h264`, `hevc` or `av1` in an `mp4`, `prores` in a `mov` or `vp9` in a `webm`, and `bitDepth`, 8 (the default) or 10 for `hevc` and `av1` (ProRes is always 10). A composition holds none of them, and a host that can't serve them rejects the render:

```ts
await lumen.render(composition, { quality: "lossless", codec: "h264" });
await lumen.render(composition, { codec: "hevc", bitDepth: 10 });
```

These settings and `scale` are a `RenderConfig`, which `@lumiscia/lumen-cli`'s `render` takes too, so one config renders alike through the API and on a local GPU:

```ts
import type { RenderConfig } from "@lumiscia/lumen-sdk";

const master = { quality: "high", codec: "hevc", bitDepth: 10 } satisfies RenderConfig;
await lumen.render(composition, master);
// await render(composition, { ...master, output: "master.mp4" }); // @lumiscia/lumen-cli
```

A video with an alpha channel is a `mov` in ProRes 4444 or a `webm` in VP9 (with Opus audio), asked for with `alpha: true`. The colour is straight (not premultiplied) and alpha is full range. An MP4, or an encoder that can't write alpha, is rejected rather than rendered opaque:

```ts
await lumen.render(composition, { alpha: true, output: { format: "mov" } }); // prores_ks, 10-bit 4:4:4
await lumen.render(composition, { alpha: true, output: { format: "webm" } }); // libvpx-vp9, 8-bit 4:2:0
```

`output` picks what is rendered: an `mp4` (the default), a `mov` or `webm`, a `png` or `jpeg` still, or a `png_sequence` or `jpeg_sequence`. `frames` is `start..end` of the timeline with `end` not included, like the player's `range: { start, end }`; a video or sequence starts at time 0 and a video's audio is cut to the same span. A still is the frame at `start` (0 by default). A PNG keeps transparency, a JPEG is opaque and takes `jpegQuality` from 1 to 100 (default 90), and a sequence downloads as one ZIP of `frame_0000.png`-style files named with the timeline's frame numbers. `quality`, `codec`, `bitDepth` and `alpha` apply to videos only. `scale` renders at a fraction of the composition's size, such as `0.5` for a half-size draft; it must be above 0 and defaults to 1, and a video encoder needs an even width and height of at least 2, which an odd scale can miss. The downloaded response carries the right `Content-Type` and filename, and `outputFile(output)` gives the same content type and extension up front:

```ts
const clip = await lumen.render(composition, { output: { frames: { start: 30, end: 90 } } });
const poster = await lumen.render(composition, {
  output: { format: "png", frames: { start: 45 } },
});
const frames = await lumen.render(composition, {
  output: { format: "jpeg_sequence", frames: { end: 24 }, jpegQuality: 85 },
});
// import { outputFile } from "@lumiscia/lumen-sdk"
const { contentType, extension } = outputFile({ format: "jpeg_sequence" }); // "application/zip", "zip"
```

A range that is empty or past the timeline, or a sequence past the host's limits, is rejected with `invalid_output` or `output_too_large`.

A render on `lumen-server` can be stopped with `cancelRender`, which returns the render: `cancelled` if it was still queued, otherwise still `processing` until it stops at its next frame. `waitForRender` and `download` then throw a `LumenError` with the code `render_cancelled`, which is not retryable. A render whose output is already complete may still end `succeeded`. `cancelRender` is for `lumen-server`.

```ts
import { LumenError } from "@lumiscia/lumen-sdk";

const render = await lumen.render(composition);
await lumen.cancelRender(render.id);
try {
  await lumen.waitForRender(render);
} catch (error) {
  if (!(error instanceof LumenError && error.code === "render_cancelled")) throw error;
}
```

To upload several files independently of rendering, declare their names and kinds once.

```ts
import { defineAssets, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ interview: "video", logo: "image" });
const picture = n.media_in({ source: assets.interview });
const uploaded = await lumen.uploadAssets(assets, { interview: clipFile, logo: logoFile });
console.log(uploaded.interview.id);
```

The picture refers to `interview` in the composition. The result holds media records under the same names. Each must finish validation as the declared kind. Any declared asset can be left out: `lumen.uploadAssets(assets, { logo: logoFile })` uploads only the logo. The batch runs up to four uploads concurrently by default. Pass `{ concurrency: 2, signal: AbortSignal.timeout(60_000) }` as the third argument to limit concurrency and waiting time. An `AssetUploadError` retains `uploaded` and `failed` so you can retry a subset. Cancelling rejects with the signal's reason. The upload endpoint accepts images, video, audio, fonts, models and environments.

Pass the result to `await lumen.check(film, { assets: uploaded })` and `await lumen.render(film, { assets: uploaded })`. Both send only the validated media ID for each name. You can also bind an existing upload with `{ assets: { interview: { media: id } } }`.

Pass `onProgress` in the third argument to hear as each asset starts uploading, waits for validation, and is `validated` or `failed`, with how many of the batch have settled.

Every media source a composition reads must be declared: `composition({ assets, root })` writes each name and kind into the JSON's `assets`, which the host checks the composition against. The option types of `render` and `check` then require a binding for each declared name, in `assets` or as a URL in `media`, and accept no other names. Fonts are the exception: a declared font with no binding is looked up by its family on the host, and the render fails if the host has no such font. The server itself is looser: it refuses only a name the composition reads that nothing binds, with `media.not_found`, warns `asset.unused` for a declared name nothing reads, and ignores `assets` entries the composition doesn't read. For a composition whose TypeScript type doesn't carry its declarations, such as plain JSON, the options take any names, and the host reports a source the composition doesn't declare as `asset.undeclared`.

Bind a single upload by passing its name and uploaded media to the render.

```ts
const clip = await lumen.uploadMedia({ body: file, fileName: "clip.mp4" });
const assets = defineAssets({ clip: "video" });
const film = composition({ assets, root: n.media_in({ source: assets.clip }) });
await lumen.render(film, { assets: { clip } });
```

A composition never holds an upload's id: a source or font family written `asset:<id>` fails as `node.invalid_param`.

`check` asks the server what is wrong with a composition without rendering it, and `getMedia` and `deleteMedia` read and remove uploaded media (an id, or the media itself). `render` and `check` take a `Composition` or any object with `toJSON()`:

```ts
const report = await lumen.check(composition); // { ok, diagnostics }
const upload = await lumen.getMedia(clip);
await lumen.deleteMedia(clip);
```

A `Render` is a union on `status`: a `queued` or `processing` render has neither `url` nor `error`, a `succeeded` one has `url` and a `failed` or `cancelled` one has `error`. `waitForRender` returns the succeeded one, so its `url` is always there; it throws the others.

Failed requests throw a `LumenError` with a `code` and `status`. When a render is rejected because the composition is invalid, its `diagnostics` say what is wrong and where:

```ts
import { LumenError } from "@lumiscia/lumen-sdk";

try {
  await lumen.render(composition);
} catch (error) {
  if (!(error instanceof LumenError)) throw error;
  for (const { severity, code, path, message } of error.diagnostics) {
    console.error(`${severity} ${code} at ${path || "/"}: ${message}`);
  }
}
```

`diagnostics` is empty for every other failure. Diagnostic codes are public API, and new ones can appear in a patch release, so handle codes you don't know by their `severity`. The [engine README](https://github.com/lumiscia/lumen-oss/tree/main/crates/engine#diagnostics) lists them.

The [3D guide](https://github.com/lumiscia/lumen-oss/blob/main/docs/3d.md) covers the 3D scene nodes, `render_3d` and glTF models.

See the [Lumen repository](https://github.com/lumiscia/lumen-oss#readme) for the full quickstart and `examples/`.
