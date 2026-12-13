# Migrating to Lumen 0.8

Lumen 0.8 changes the composition document, the TypeScript builder and the browser preview's options. There is no migration tool and no compatibility layer. The 0.8 engine rejects documents that explicitly declare a 0.7 schema, even when every node is unchanged. Regenerate documents with the 0.8 builder, or migrate the fields below and update `lumenSchemaVersion` to `"0.8"`. The field remains optional.

The engine checks the rest of the document separately. A removed node param is `node.unknown_param` at that param, a removed audio clip key is `document.invalid` at the first such key, and a media source the document doesn't declare is `asset.undeclared`. 0.7 TypeScript that uses a changed API fails to type-check. This guide lists each change with the code before and after.

## Imports

The composition builder, node functions and expression helpers come only from `@lumiscia/lumen-shared`. `@lumiscia/lumen-sdk` is the API client and no longer re-exports them.

Before:

```ts
import { Composition, Lumen, assetSource, nodes as n } from "@lumiscia/lumen-sdk";
```

After:

```ts
import { Composition, composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";
import { Lumen } from "@lumiscia/lumen-sdk";
```

## Key names

TypeScript uses the document's own keys, so the camelCase options are gone. Every time value carries its unit: `_frame` for a position in frames, `_frames` for a count of frames and `_seconds` for seconds.

| Where                                | 0.7                                                                                              | 0.8                                                                                                           |
| ------------------------------------ | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| `new Composition()`, `composition()` | `renderSettings`, `blendSpace`                                                                   | `render_settings`, `blend_space`                                                                              |
| `timeline`                           | `durationFrames`, `durationSeconds`                                                              | `duration_frames`, `duration_seconds`                                                                         |
| `connect()`                          | `toPort`                                                                                         | `to_port`                                                                                                     |
| `addAudio()`                         | `startSeconds`, `durationSeconds`, `offsetSeconds`, `trackId`, `fadeInSeconds`, `fadeOutSeconds` | `start_seconds`, `duration_seconds`, `range_start_seconds`, `track_id`, `fade_in_seconds`, `fade_out_seconds` |
| `defineComposition()`                | `size`, `fps`, `duration`                                                                        | `render_settings`, `timeline: { fps, duration_frames }`                                                       |
| `clip()` and the `clip` node         | `start`, `duration`, `offset`, `end`, `speed`                                                    | `start_frame`, `range_start_frame`, `range_end_frame`, `on_end`; see [Playback ranges](#playback-ranges)      |
| `media_in`                           | `range_start`, `range_end`, `loop_mode`, `kind`, `speed`                                         | `range_start_frame`, `range_end_frame`, `on_end`; `kind` and `speed` are gone                                 |
| `time_remap`                         | `loop_enabled`, `loop_start`, `loop_end`                                                         | gone; see [Playback ranges](#playback-ranges)                                                                 |
| Audio clip JSON                      | `source_id`, `start_ms`, `duration_ms`, `source_start_ms`, `fade_in_ms`, `fade_out_ms`           | `source`, `start_seconds`, `duration_seconds`, `range_start_seconds`, `fade_in_seconds`, `fade_out_seconds`   |

Before:

```ts
const film = new Composition({
  timeline: { durationSeconds: 3 },
  renderSettings: { width: 1280, height: 720 },
  blendSpace: "srgb",
});
film.connect(background, merged, { toPort: "base" });
```

After:

```ts
import { Composition, nodes as n } from "@lumiscia/lumen-shared";

const film = new Composition({
  timeline: { fps: 30, duration_seconds: 3 },
  render_settings: { width: 1280, height: 720 },
  blend_space: "srgb",
});
const background = film.addNode({ type: "background", params: { paint: [24, 28, 36, 255] } });
const merged = film.addNode({ type: "merge", inputs: { overlay: n.text({ content: "Hello" }) } });
film.connect(background, merged, { to_port: "base" });
film.addOutput(merged);
```

## Required inputs on node values

A node value built with `nodes` must be given every input port the node requires, as `addNode` must. A missing one is a type error rather than a diagnostic when the composition is checked.

Before, this type-checked and failed later:

```ts
const merged = n.merge({ overlay: title });
```

After:

```ts
import { nodes as n } from "@lumiscia/lumen-shared";

const title = n.text({ content: "Hello" });
const merged = n.merge({ base: n.background({ paint: [0, 0, 0, 255] }), overlay: title });
```

## Declared assets

Every media source a composition reads is a name it declares in its root `assets`, with its kind: `image`, `video`, `audio`, `font`, `model`, `environment` or `lut`. `media_in` no longer has `kind`: the declaration says what the name is. A source that isn't declared is `asset.undeclared`, a declared asset read as a kind it can't give is `asset.wrong_kind`, and a declared asset nothing reads is an `asset.unused` warning.

Before:

```ts
const film = new Composition({ timeline: { durationSeconds: 4 } }).addOutput(
  n.media_in({ kind: "video", source: "clips/interview.mp4" }),
);
```

```json
{ "id": 0, "type": "media_in", "params": { "kind": "video", "source": "clips/interview.mp4" } }
```

After:

```ts
import { composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ interview: "video" });

export const film = composition({
  assets,
  timeline: { fps: 30, duration_seconds: 4 },
  root: n.media_in({ source: assets.interview }),
});
```

```json
{
  "assets": { "interview": "video" },
  "nodes": [
    { "id": 0, "type": "media_in", "params": { "source": "interview" } },
    { "id": 1, "type": "media_output" }
  ]
}
```

A name can still look like a path, as `{ "clips/interview.mp4": "video" }`, and the `lumen` CLI then reads it under its media root when nothing binds it. A `font_family` stays a plain string. Declare a font when the family must resolve: a declared family that no host font has fails with `media.not_found`, where an undeclared one falls back to the bundled font with a `font.fallback` warning.

## Binding names to files

The document holds names only. Each host binds them to files outside it.

### `lumen` CLI

Pass a JSON file of bindings to `--assets` on `check`, `preview` and `render`. Paths are under `--media-root`. A declared name the file doesn't bind is still read as a path under the media root.

```json
{ "interview": { "file": "takes/interview.mp4" } }
```

```sh
lumen render film.json -o film.mp4 --assets bindings.json
```

### `@lumiscia/lumen-sdk` and `lumen-server`

`assetSource()` and `asset:<id>` sources are gone. Upload the file, then bind the upload to the name in `render` or `check`.

Before:

```ts
const clip = await lumen.uploadMedia({ body: file, fileName: "clip.mp4" });
film.addNode({ type: "media_in", params: { kind: "video", source: assetSource(clip) } });
await lumen.render(film);
```

After:

```ts
import { composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";
import { Lumen } from "@lumiscia/lumen-sdk";

declare const file: Blob;
const lumen = new Lumen({ apiKey: "local", baseUrl: "http://127.0.0.1:8080" });

const clip = await lumen.uploadMedia({ body: file, fileName: "clip.mp4" });
const assets = defineAssets({ clip: "video" });
const film = composition({ assets, root: n.media_in({ source: assets.clip }) });
await lumen.render(film, { assets: { clip } });
```

`lumen.uploadAssets(assets, files)` uploads several at once and returns the bindings. A URL in `media` still binds a name to a remote file. The option types of `render` and `check` require a binding for each declared name except fonts. The server checks only what the composition reads: a name it reads that nothing binds is `media.not_found`, except a font, which is looked up by family; a declared name nothing reads is an `asset.unused` warning; and `assets` entries the composition doesn't read are ignored. It never reads a name from its own disk.

### Browser preview

`media` and `fonts` are replaced by one `assets` option, keyed by the declared names, fonts included. Every declared name needs an entry, since the browser can't look anything up. A binding for a name the composition doesn't declare fails the load.

Before:

```tsx
<Player
  preview={preview}
  composition={film}
  media={{ "clips/interview.mp4": "/media/interview.mp4" }}
  fonts={{ Inter: "/fonts/Inter.ttf" }}
/>
```

After:

```tsx
import { Player, createLumenPreview } from "@lumiscia/lumen-react";
import { composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ interview: "video", Inter: "font" });
const film = composition({
  assets,
  timeline: { fps: 30, duration_seconds: 4 },
  root: n.merge({
    base: n.media_in({ source: assets.interview }),
    overlay: n.text({ content: "Interview", font_family: assets.Inter }),
  }),
});
const preview = createLumenPreview();

export const App = () => (
  <Player
    preview={preview}
    composition={film}
    assets={{ interview: "/media/interview.mp4", Inter: "/fonts/Inter.ttf" }}
  />
);
```

`mountPreview` and `@lumiscia/lumen-svelte` take the same `assets`. An entry is a URL, a `Blob`, bytes, or `{ source, fps, formats, track }`; the `kind` field is gone. The types `LumenPreviewMedia`, `LumenPreviewFonts`, `LumenPreviewMediaEntry` and `LumenPreviewMediaKind` are removed, and `LumenPreviewAssetEntry` describes an entry.

## Removed source prefixes

A source or font family written `asset:<id>` or starting with `lumen:` fails to load with `node.invalid_param` on every host. Write a name and bind it.

In the browser, a name is looked up by its exact text in `assets` whatever it looks like, `https://…` names included. In 0.7 the preview refused such names even when `media` had an entry for them.

## Static media sources

A media source is a literal name or a template's asset prop. An expression can't pick the file per frame. Read each file with its own node and choose between the pictures instead.

Before:

```json
{
  "id": 0,
  "type": "media_in",
  "params": { "kind": "video", "source": "=if(frame < 60, 'a.mp4', 'b.mp4')" }
}
```

After:

```ts
import { composition, defineAssets, expressions as e, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ a: "video", b: "video" });

export const film = composition({
  assets,
  timeline: { fps: 30, duration_frames: 120 },
  root: n.switch({
    layers: [n.media_in({ source: assets.a }), n.media_in({ source: assets.b })],
    selected_layer: e.expr`if(${e.frame} < 60, 0, 1)`,
  }),
});
```

A template that plays different files takes them as props, as [Precompositions](#precompositions) shows.

## Playback ranges

`media_in` and `clip` share one set of timing params: `range_start_frame` and `range_end_frame` select the content `[start, end)`, `reverse` plays it backwards, and `on_end` is `hide`, `hold`, `loop` or `ping_pong` once the range runs out. A clip also has `start_frame` and `duration_frames`, the window in the parent's frames outside which it shows nothing. These params are static: they can't read `frame`, `time` or a node, which is `timing.not_static`. There is no `speed` param; a `time_remap` above the node plays it faster or slower.

### `media_in`

| 0.7                        | 0.8                                                            |
| -------------------------- | -------------------------------------------------------------- |
| `range_start`, `range_end` | `range_start_frame`, `range_end_frame`                         |
| `loop_mode: "clamp"`       | `on_end: "hold"`, the default                                  |
| `loop_mode: "repeat"`      | `on_end: "loop"`                                               |
| `loop_mode: "ping_pong"`   | `on_end: "ping_pong"`                                          |
| `speed: k`, above 0        | a `time_remap` above the node, with `frame` set to `frame * k` |
| `speed: -k`                | `reverse: true`, plus that `time_remap` when `k` isn't 1       |
| `kind`                     | gone; the declaration gives the kind                           |

`loop_mode` and `speed` took expressions. `on_end` and `reverse` take literals only. A negative `time_remap` target clamps to frame 0, so a negative speed can't be written as a remap.

At matching frame rates the frames are the same as in 0.7. When the video's rate differs from the timeline's, 0.8 plays the range in steps of the rate ratio, and `hold`, reverse and ping-pong use the frames forward play reaches, never a frame it skips. A 60 fps video on a 30 fps timeline, over `[30, 36)`:

|                             | 0.7                    | 0.8                    |
| --------------------------- | ---------------------- | ---------------------- |
| `clamp`, `hold`             | 30, 32, 34, 35, 35     | 30, 32, 34, 34, 34     |
| `ping_pong`                 | 30, 32, 34, 34, 32, 30 | 30, 32, 34, 32, 30, 32 |
| negative `speed`, `reverse` | 35, 33, 31, 30, 30     | 34, 32, 30, 30, 30     |

Before:

```json
{
  "id": 0,
  "type": "media_in",
  "params": {
    "kind": "video",
    "source": "interview",
    "range_start": 30,
    "range_end": 90,
    "loop_mode": "repeat",
    "speed": 2
  }
}
```

After:

```ts
import { composition, defineAssets, expressions as e, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ interview: "video" });
const shot = n.media_in({
  source: assets.interview,
  range_start_frame: 30,
  range_end_frame: 90,
  on_end: "loop",
});

export const film = composition({
  assets,
  timeline: { fps: 30, duration_frames: 120 },
  root: n.time_remap({ source: shot, frame: e.frame.mul(2) }),
});
```

```json
{
  "nodes": [
    {
      "id": 0,
      "type": "media_in",
      "params": {
        "source": "interview",
        "range_start_frame": 30,
        "range_end_frame": 90,
        "on_end": "loop"
      }
    },
    { "id": 1, "type": "time_remap", "params": { "frame": "=(frame * 2)" } },
    { "id": 2, "type": "media_output" }
  ],
  "connections": [
    { "from_node": 0, "to_node": 1, "to_port": "source" },
    { "from_node": 1, "to_node": 2, "to_port": "source" }
  ]
}
```

### `clip`

In 0.7, `duration` was the window a clip played in, and `end` said what it showed after the window. In 0.8, the range says what plays and `on_end` what follows it, and `duration_frames` only bounds where the clip shows. For a 0.7 clip `{ start: s, duration: d, offset: o, end }` at speed 1:

| 0.7                     | 0.8                                      |
| ----------------------- | ---------------------------------------- |
| `start: s`, `offset: o` | `start_frame: s`, `range_start_frame: o` |
| `duration: d`           | `range_end_frame: o + d`                 |
| `duration: -1`          | no `range_end_frame`                     |
| `end`                   | `on_end`, the same value                 |

Leave `duration_frames` out. With `range_end_frame: o + d`, the clip plays the template past its own timeline when `o + d` runs past it, as 0.7 did; `duration_frames: d` alone hides it at the template's end instead.

`speed: k` has no param. Wrap the clip in a `time_remap` whose `frame` is `s + (frame - s) * k`, and set the clip's range and window as follows:

- `range_end_frame` is `o + d * k` for `hide` and `loop`, and `floor(o + (d - 1) * k) + 1` for `hold`, which then holds the frame 0.7 held. For a 0.7 clip that played to its template's end, leave it out for `hide` and `loop`, and for `hold` use `d = ceil((template frames - o) / k)`.
- For `loop` and `hold`, set `duration_frames` to at least `ceil((parent frames - s) * k)`. The remap's frames run past the parent's end when `k` is above 1, and a clip's default window stops there.
- Props the clip sets by expression are evaluated at the remapped frame.

This reproduces the frames 0.7 showed at matching frame rates with a whole `offset`, checked frame by frame for speeds from 0.5 to 3 with `hide`, `hold` and `loop`. It hasn't been checked at other frame rates or with a fractional `offset`, where the frames may differ.

Before:

```ts
card.clip({ start: 30, duration: 15, offset: 10, speed: 2, end: "loop" });
```

```json
{
  "id": 0,
  "type": "clip",
  "params": {
    "composition": "card",
    "start": 30,
    "duration": 15,
    "offset": 10,
    "speed": 2,
    "end": "loop"
  }
}
```

After, in a 120-frame parent:

```ts
import {
  composition,
  defineComposition,
  expressions as e,
  nodes as n,
} from "@lumiscia/lumen-shared";

const card = defineComposition({
  name: "card",
  timeline: { duration_frames: 60 },
  root: n.text({ content: "Card", font_size: 96 }),
});

export const film = composition({
  compositions: [card],
  timeline: { fps: 30, duration_frames: 120 },
  root: n.time_remap({
    source: card.clip({
      start_frame: 30,
      range_start_frame: 10,
      range_end_frame: 40,
      on_end: "loop",
      duration_frames: 180,
    }),
    frame: e.expr`30 + (${e.frame} - 30) * 2`,
  }),
});
```

```json
{
  "nodes": [
    {
      "id": 0,
      "type": "clip",
      "params": {
        "composition": "card",
        "start_frame": 30,
        "range_start_frame": 10,
        "range_end_frame": 40,
        "on_end": "loop",
        "duration_frames": 180
      }
    },
    { "id": 1, "type": "time_remap", "params": { "frame": "=30 + (frame - 30) * 2" } },
    { "id": 2, "type": "media_output" }
  ],
  "connections": [
    { "from_node": 0, "to_node": 1, "to_port": "source" },
    { "from_node": 1, "to_node": 2, "to_port": "source" }
  ]
}
```

### `time_remap` loops

`loop_enabled`, `loop_start` and `loop_end` are gone. A loop is a `mod()` in `frame`, or a range with `on_end: "loop"` on the node below. `loop_start + mod(frame - loop_start, loop_end - loop_start)` shows the same frames from `loop_start` on.

Before:

```json
{
  "id": 1,
  "type": "time_remap",
  "params": { "frame": "=frame", "loop_enabled": true, "loop_start": 0, "loop_end": 30 }
}
```

After:

```json
{ "id": 1, "type": "time_remap", "params": { "frame": "=mod(frame, 30)" } }
```

## Precompositions

### Defining a template

`defineComposition` takes the template's `timeline` and `render_settings` instead of `fps`, `duration` and `size`, and its graph as `root`, or as `build` when it adds nodes one at a time.

Before:

```ts
const card = defineComposition({
  name: "card",
  size: { width: 1280, height: 720 },
  fps: 30,
  duration: 90,
  props: { title: prop.string("Untitled") },
  build: (composition, { title }) =>
    composition.addNode({ type: "text", params: { content: title, font_size: 96 } }),
});
```

After:

```ts
import { defineComposition, defineProps, nodes as n, prop } from "@lumiscia/lumen-shared";

const props = defineProps({ title: prop.string("Untitled") });
const card = defineComposition({
  name: "card",
  render_settings: { width: 1280, height: 720 },
  timeline: { fps: 30, duration_frames: 90 },
  props,
  root: n.text({ content: props.title, font_size: 96 }),
});
```

### Registering templates

Placing a definition no longer registers it. The root lists the definitions it places in `compositions`, in `composition()` or `new Composition()`, and a template lists the ones it places in its own `compositions`, which register with it. Placing a definition that isn't listed throws, naming the definition. A template its root lists but nothing places is a `composition.unused` warning.

Before:

```ts
const film = new Composition({ timeline: { durationFrames: 120 } }).addOutput(
  card.clip({ start: 30 }),
);
```

After:

```ts
import { composition, defineComposition, nodes as n } from "@lumiscia/lumen-shared";

const card = defineComposition({
  name: "card",
  timeline: { duration_frames: 60 },
  root: n.text({ content: "Card", font_size: 96 }),
});

export const film = composition({
  compositions: [card],
  timeline: { fps: 30, duration_frames: 120 },
  root: card.clip({ start_frame: 30 }),
});
```

### Template media

A template that reads a file declares it with `assets`, which the root that registers it then declares too. A template that plays different files takes an asset prop:

```ts
import {
  composition,
  defineAssets,
  defineComposition,
  defineProps,
  nodes as n,
  prop,
} from "@lumiscia/lumen-shared";

const assets = defineAssets({ opening: "video", closing: "video" });
const props = defineProps({ shot: prop.asset("video") });
const shot = defineComposition({
  name: "shot",
  timeline: { duration_frames: 60 },
  props,
  root: n.media_in({ source: props.shot }),
});

export const film = composition({
  assets,
  compositions: [shot],
  timeline: { fps: 30, duration_frames: 120 },
  root: n.multimerge({
    layers: [
      shot.clip({ props: { shot: assets.opening } }),
      shot.clip({ start_frame: 60, props: { shot: assets.closing } }),
    ],
  }),
});
```

### Template sound

A `clip` node is silent. In 0.7 a template's audio played wherever a clip played it and followed the clip's timing and speed. In 0.8 its sound plays only where an audio clip with `composition` places it. Use `place()` to get the silent clip in `visual` and, when playback supports it, the matching audio clip in `audio`. For the picture alone, `clip(options)` is shorthand for `place(options).visual`.

Before:

```ts
const whoosh = defineComposition({
  name: "whoosh",
  duration: 30,
  build: (composition) => {
    composition.addAudio({ source: "whoosh.wav", startSeconds: 0, durationSeconds: 0.5 });
    return composition.addNode({ type: "background", params: { paint: [0, 0, 0, 0] } });
  },
});
const film = new Composition({ timeline: { durationSeconds: 3 } }).addOutput(
  whoosh.clip({ start: 45 }),
);
```

After:

```ts
import { composition, defineAssets, defineComposition, nodes as n } from "@lumiscia/lumen-shared";

const sounds = defineAssets({ whoosh: "audio" });
const whoosh = defineComposition({
  name: "whoosh",
  assets: sounds,
  timeline: { duration_frames: 30 },
  build: (template) => {
    template.addAudio({ source: sounds.whoosh, start_seconds: 0, duration_seconds: 0.5 });
    return n.background({ paint: [0, 0, 0, 0] });
  },
});
const hit = whoosh.place({ start_frame: 45 });

export const film = composition({
  compositions: [whoosh],
  timeline: { fps: 30, duration_seconds: 3 },
  root: n.merge({ base: n.background({ paint: [24, 28, 36, 255] }), overlay: hit.visual }),
  audio: [hit.audio],
});
```

```json
{
  "audio": {
    "tracks": [{ "id": "main" }],
    "clips": [
      { "id": "main-clip-1", "track_id": "main", "composition": "whoosh", "start_frame": 45 }
    ]
  }
}
```

With `reverse: true` or `on_end: "ping_pong"`, the placement's `audio` is `undefined`. If the mode can vary, narrow it before adding sound, for example with `audio: hit.audio === undefined ? [] : [hit.audio]`.

In this example the template has 30 frames, but the placement has no explicit duration. Omitting `duration_frames` or passing `-1` means the placement runs to the end of the parent. Its `start_frame`, `elapsed_frames` and `active` expressions remain available. Its `duration_frames`, `end_frame` and `progress` are `undefined`. To use those expressions, pass a duration such as `30` or `"=fps"`. If a numeric duration could be `-1`, check the field you need, for example with `hit.progress ?? 1` for opacity.

The audio clip takes the clip's `start_frame`, `duration_frames`, `range_start_frame`, `range_end_frame` and `on_end` (`hide`, `hold` or `loop`), plus `track_id`, `gain` and fades. With `hold`, the clip plays silence once the range runs out. The engine rejects reverse, ping-pong and speed changes on a template's audio clip. A `time_remap` above a clip changes only its picture. Placing a template that has no sound warns `audio.silent_composition`.

## Audio clips

Audio clip times are in seconds, and `source` names a declared `audio` or `video` asset.

Before:

```json
{
  "audio": {
    "tracks": [{ "id": "music" }],
    "clips": [
      {
        "id": "bed",
        "source_id": "music.mp3",
        "track_id": "music",
        "start_ms": 0,
        "duration_ms": 10000,
        "source_start_ms": 2000,
        "fade_in_ms": 1000
      }
    ]
  }
}
```

After:

```json
{
  "assets": { "music": "audio" },
  "audio": {
    "tracks": [{ "id": "music" }],
    "clips": [
      {
        "id": "bed",
        "source": "music",
        "track_id": "music",
        "start_seconds": 0,
        "duration_seconds": 10,
        "range_start_seconds": 2,
        "fade_in_seconds": 1
      }
    ]
  }
}
```

```ts
import { composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ music: "audio" });

export const film = composition({
  assets,
  timeline: { fps: 30, duration_seconds: 10 },
  root: n.background({ paint: [0, 0, 0, 255] }),
}).addAudio({
  id: "bed",
  source: assets.music,
  track_id: "music",
  start_seconds: 0,
  duration_seconds: 10,
  range_start_seconds: 2,
  fade_in_seconds: 1,
});
```

## Browser preview media

The preview reads video with its own MP4 and WebM index and the browser's WebCodecs. It no longer depends on Mediabunny, and reads fewer formats:

| Container                        | Picture                                                                              | Sound                                                    |
| -------------------------------- | ------------------------------------------------------------------------------------ | -------------------------------------------------------- |
| MP4 or QuickTime, not fragmented | H.264 Baseline, Main or High, 8-bit 4:2:0, in the first enabled video track          | AAC-LC, mono or stereo, in the first enabled sound track |
| WebM or Matroska                 | VP9 profile 0 (8-bit 4:2:0), optionally with alpha, in the first enabled video track | Opus, mono or stereo, in the first enabled audio track   |

Sound is optional. In an MP4, a sound track in another codec is skipped, so the file plays as a silent picture; in a WebM, an audio track that isn't Opus fails the whole file. Other video codecs and profiles, fragmented MP4 and MPEG-TS fail to load; convert them for the preview. Audio files decode with the browser's `decodeAudioData`. Native renders read the same containers as in 0.7, listed in the [server README](../crates/server/README.md#media-and-fonts), except that a still image bound to a `video` is now refused.

A video entry's `formats` takes container names, `"mp4"` or `"webm"`, instead of Mediabunny `InputFormat` objects. A URL entry's options are `maxCacheSize` and `requestInit`, which takes only the fields that can be copied to the preview's worker (`MediaRequestInit`), and a `Blob` entry's are `maxCacheSize`. Mediabunny's other options, such as `getRetryDelay`, `fetchFn`, `parallelism` and `useStreamReader`, are gone. A source can no longer be a `Request`: pass its URL, with headers and other request options in `{ kind: "url", url, options: { requestInit } }`.

Before:

```ts
import { WEBM } from "mediabunny";

const entry = { source: "/media/intro.webm", kind: "video", formats: [WEBM] };
```

After:

```ts
import type { LumenPreviewAssetEntry } from "@lumiscia/lumen-preview";

const entry: LumenPreviewAssetEntry = { source: "/media/intro.webm", formats: ["webm"] };
```

## Preview runtime files

The preview runtime is three files, not four: the worker, the wasm module and the audio worklet. The audio worker and its `audioWorker` manifest entry and `/audio-worker` export are gone, since the wasm module mixes the audio. A page that hosts the runtime itself copies the three files of one manifest together.

## Other changes

- `session.check(composition)` and the bindings' `check(json)` no longer take a list of font families. The fonts a page can load are the composition's declared `font` assets, and text in any other family except the bundled one is a `font.fallback` warning.
- `mediaDependencies` no longer returns `dynamic`, and `MediaInventory` has no `dynamic` field, since a source can't be computed.
- The wasm `LumenPreviewController`'s `audioTimeline()`, which returned the audio plan as JSON for a separate mixer, is gone. `planAudio()` plans the composition's audio and returns a revision that changes only when the plan does, and `mixAudio()` mixes stereo chunks from it.
- `ceil` and `floor` take a number within 1e-9 of a whole number as that number, in every expression, so `ceil(2.0000000001)` is now 2. An expression that relied on the old result changes.
- `lumen-engine` removes the `MediaSources` derive, `CompositionAudio::TIMING_PARAMS` and `impl MediaSourceField for String`.
