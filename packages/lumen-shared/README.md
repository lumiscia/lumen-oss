# @lumiscia/lumen-shared

The `Composition` builder for Lumen. You add nodes to an explicit node graph, wire them with typed `inputs`, and get composition JSON. It depends only on `@lumiscia/lumen-types`.

```bash
pnpm add @lumiscia/lumen-shared
```

```ts
import { Composition } from "@lumiscia/lumen-shared";

const composition = new Composition({ timeline: { duration_seconds: 3 } });
const bg = composition.addNode({ type: "background", params: { paint: [24, 28, 36, 255] } });
const title = composition.addNode({
  type: "text",
  params: { content: "Hello, Lumen", font_size: 120, position: [96, 480] },
});
const merged = composition.addNode({ type: "merge", inputs: { base: bg, overlay: title } });
composition.addNode({ type: "media_output", inputs: { source: merged } });

console.log(JSON.stringify(composition));
```

The same graph can be written as node values. `nodes` has one function per node kind, named after its `type`, taking its params and input ports in one object. A value adds nothing until a node that reads it is added, here by `addOutput`, which adds a `media_output`. A value read by two nodes is one node with two readers.

```ts
import { Composition, nodes as n } from "@lumiscia/lumen-shared";

const composition = new Composition({ timeline: { duration_seconds: 3 } }).addOutput(
  n.merge({
    base: n.background({ paint: [24, 28, 36, 255] }),
    overlay: n.text({ content: "Hello, Lumen", font_size: 120, position: [96, 480] }),
  }),
);
```

Both produce the same JSON, and they mix: a node `addNode` returned can be a value's input, and a value can be one of `addNode`'s `inputs`. A `defineComposition` `build` can return a value too, and its `clip()` nests like any other node.

Render the composition with `@lumiscia/lumen-sdk`, the `lumen` CLI or the browser `Player`.

## Expressions

`expressions` builds expression params by the engine's own names: its globals and builtins in snake_case, such as `e.frame`, `e.instance_count`, `e.text_width` and `e.out_expo`, beside helpers such as `e.when`, `e.expr`, `e.hex` and `e.sec`. Node params keep their engine names too:

```ts
import { Composition, expressions as e, nodes as n } from "@lumiscia/lumen-shared";

const composition = new Composition({ timeline: { duration_seconds: 3 } }).addOutput(
  n.merge({
    base: n.background({ paint: [24, 28, 36, 255] }),
    overlay: n.text({
      content: "Hello, Lumen",
      font_size: 120,
      position: e.vec2(e.width.sub(e.text_width("Hello, Lumen", 120)).div(2), 480),
      opacity: e.out_expo(e.progress(0, 18)),
      glyph_opacity: e.when(e.glyph.lt(e.frame), 1, 0),
    }),
  }),
);
```

Each builtin is also a camelCase named export, as `textWidth`, `outExpo` and `instanceCount`.

## Reusing a title card

`composition({ root })` builds a renderable composition from its final raster. Use `defineComposition` for a template, list it in `compositions`, then place it with `.clip()`. This example shows each title for 30 frames.

```ts
import {
  composition,
  defineComposition,
  defineProps,
  nodes as n,
  prop,
} from "@lumiscia/lumen-shared";

const props = defineProps({ title: prop.string("Untitled") });
const card = defineComposition({
  name: "card",
  timeline: { duration_frames: 30 },
  props,
  root: n.text({ content: props.title, font_size: 96 }),
});

const film = composition({
  compositions: [card],
  timeline: { fps: 30, duration_frames: 60 },
  root: n.multimerge({
    layers: [
      card.clip({ props: { title: "First" } }),
      card.clip({ start_frame: 30, props: { title: "Second" } }),
    ],
  }),
});
```

Both clips share one template in the JSON. Omit `props` for a fixed graph. A template can also use `build` when you need to register nodes or functions imperatively. Choose one of `root` and `build` for each template. Both templates and root compositions take an optional `audio` array of clips with the same options as `addAudio`.

## Binding picture and sound together

An asset prop is a required input to a template. The parent chooses the source name for each placement. Pass the same video prop to `media_in` and to the template's audio clip to play its sound. A `clip` node is silent: `place` returns the template's clip node in `visual` and an audio clip that plays its sound over the same frames in `audio`.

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
const card = defineComposition({
  name: "card",
  timeline: { fps: 30, duration_frames: 30 },
  props,
  root: n.media_in({ source: props.shot }),
  audio: [{ source: props.shot, start_seconds: 0, duration_seconds: 1 }],
});

const opening = card.place({ props: { shot: assets.opening } });
const closing = card.place({ start_frame: 30, props: { shot: assets.closing } });
const film = composition({
  assets,
  compositions: [card],
  timeline: { fps: 30, duration_frames: 60 },
  root: n.multimerge({ layers: [opening.visual, closing.visual] }),
  audio: [opening.audio, closing.audio],
});
```

Every media source a composition reads must be declared. `composition({ assets })` writes each name and kind into the JSON's `assets`, here `{ "opening": "video", "closing": "video" }`, and keeps the references in `film.assets` so the SDK's `render` and `check` and the preview players ask for a binding for each. Bind them to files with `--assets`, to URLs or Blobs in preview, or to upload records in the SDK. To change which source appears during playback, use a switch between nodes. Media names are fixed before the first frame.

## Deriving duration from a source

This example skips the first second of an interview, plays the rest at 1.25× speed and ends with the dialogue. A four-second interview produces 72 frames at 30 fps.

```ts
import {
  audioClip,
  composition,
  defineAssets,
  expressions as e,
  nodes as n,
} from "@lumiscia/lumen-shared";

const assets = defineAssets({ interview: "video" });
const dialogue = audioClip({ source: assets.interview, range_start_seconds: 1, speed: 1.25 });
const film = composition({
  assets,
  timeline: { fps: 30, duration_frames: e.ceil(dialogue.end_frame) },
  root: n.time_remap({
    source: n.media_in({ source: assets.interview }),
    frame: dialogue.source_frame,
  }),
  audio: [dialogue],
});
```

The engine resolves metadata once the host binds the file. The timeline takes whole frames. Use `e.ceil` to include a final partial frame. A duration can read `fps`, canvas dimensions, literal media names and arithmetic. It cannot depend on the playhead or a node. Keep calculated durations on the root composition. Templates still use fixed durations.

An audio clip from `audioClip` exposes `start_frame`, `duration_frames`, `end_frame` and `elapsed_frames` in composition frames, `active` as a boolean and `progress` from zero to one. `source_seconds` is in seconds. `source_frame` applies the same range, speed, loop and direction on the composition grid. A placement from `place` has the same timing fields. Connecting it to `time_remap` is optional. A plain `media_in` keeps its own timing controls.

A video reference exposes `frames` and `fps` on the source grid, `duration_frames` on the composition grid, and `duration_seconds`. Images and video have `width` and `height`. Standalone audio has the two duration properties. On the server, upload files before using their metadata. Remote URLs in a render's `media` map are fetched too late to determine its duration.

## Audio

`addAudio` places a clip, and its `start_seconds`, `duration_seconds`, `range_start_seconds`, `range_end_seconds`, `fade_in_seconds` and `fade_out_seconds` are in seconds, which may be fractional. The fades take it from and to silence, and `gain` takes a number or an `Expr<number>` evaluated in the composition's time, so a track can duck under a voice-over:

```ts
import { Composition, time, when } from "@lumiscia/lumen-shared";

const composition = new Composition({ timeline: { duration_seconds: 10 } });
composition
  .addAudioTrack({ id: "music", gain: when(time.gte(2).and(time.lt(6)), 0.25, 1) })
  .addAudio({
    source: "music.mp3",
    start_seconds: 0,
    duration_seconds: 10,
    track_id: "music",
    fade_in_seconds: 1,
    fade_out_seconds: 1,
  })
  .addAudio({ source: "voice.wav", start_seconds: 2, duration_seconds: 4, track_id: "voice" });
```

`fade_in_curve` and `fade_out_curve` shape the fades: `equal_power`, the default, `linear`, or `s_curve`, which eases in and out. `crossfade_seconds` crossfades into a clip from the one added before it on its track, which fades out over the same seconds on the same curve, so start the clip that long before the other ends. Equal power keeps the loudness of a crossfade between different sounds, and `linear` or `s_curve` the level of one between takes of the same sound:

```ts
composition.addAudio({ source: "take-1.wav", start_seconds: 0, duration_seconds: 4 }).addAudio({
  source: "take-2.wav",
  start_seconds: 3.5,
  duration_seconds: 4,
  crossfade_seconds: 0.5,
  fade_in_curve: "s_curve",
});
```

`speed` resamples the source, so pitch follows it. `on_end: "loop"` repeats the range from `range_start_seconds` to `range_end_seconds` until the clip ends, `reverse` plays the range, or the source the clip covers, backwards, and `pan` places the clip from -1, left, to 1, right, on an equal-power curve:

```ts
composition.addAudio({
  source: "riser.wav",
  start_seconds: 6,
  duration_seconds: 2,
  range_end_seconds: 0.5,
  on_end: "loop",
  speed: 0.5,
  reverse: true,
  pan: -0.5,
});
```

A template can have its own sound. A `clip` node of the template is silent; the sound plays where an audio clip places the template, timed in frames like a clip: `start_frame`, `duration_frames`, the range and `on_end` (`hide`, `hold` or `loop`). `place` returns both, over the same frames. Template sound has no speed, reverse or ping-pong, so reading `audio` from such a placement throws:

```ts
import { Composition, defineAssets, defineComposition, prop } from "@lumiscia/lumen-shared";

const sounds = defineAssets({ whoosh: "audio" });
const whoosh = defineComposition({
  name: "whoosh",
  assets: sounds,
  timeline: { duration_frames: 30 },
  props: { level: prop.number(1) },
  build: (composition, { level }) => {
    composition.addAudio({
      source: sounds.whoosh,
      start_seconds: 0,
      duration_seconds: 0.5,
      gain: level,
    });
    return composition.addNode({ type: "background", params: { paint: [0, 0, 0, 0] } });
  },
});

const composition = new Composition({
  compositions: [whoosh],
  timeline: { duration_seconds: 3 },
});
const first = whoosh.place();
const second = whoosh.place({ start_frame: 45, props: { level: 0.5 }, track_id: "sfx" });
composition.addAudio(first.audio).addAudio(second.audio);
const merged = composition.addNode({
  type: "merge",
  inputs: { base: first.visual, overlay: second.visual },
});
composition.addNode({ type: "media_output", inputs: { source: merged } });
```

## 3D scenes

The scene nodes (`shape_3d`, `model_3d`, `camera_3d`, `light_3d`, `merge_3d`, `render_3d` and the rest) are built the same way. A scene input takes scene nodes, and `render_3d` turns a scene into a raster:

```ts
import { Composition, nodes as n } from "@lumiscia/lumen-shared";

const composition = new Composition({ timeline: { duration_seconds: 3 } }).addOutput(
  n.render_3d({
    scene: n.merge_3d({
      objects: [
        n.shape_3d({
          rotation: [20, 35, 0],
          material: n.material_3d({ color: "#e6b45a" }),
        }),
        n.camera_3d({ position: [0, 1.5, 4], look_at: true }),
      ],
    }),
  }),
);
```

The [3D guide](https://github.com/lumiscia/lumen-oss/blob/main/docs/3d.md) covers cameras, lights, materials, glTF models and the rest.

See the [Lumen repository](https://github.com/lumiscia/lumen-oss#readme) for the full quickstart and `examples/`.
