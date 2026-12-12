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

Both clips share one template in the JSON. Omit `props` for a fixed graph. A template can also use `build` when you need to register nodes or functions imperatively. Choose one of `root` and `build` for each template. Both templates and root compositions take an optional `audio` array of placements with the same options as `addAudio`.

## Binding picture and sound together

An asset prop is a required input to a template. The parent chooses the source name for each clip. Pass the same video prop to `media_in` and to the audio placement to play its sound.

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
  audio: [{ source: props.shot, startSeconds: 0, durationSeconds: 1 }],
});

const film = composition({
  assets,
  compositions: [card],
  timeline: { fps: 30, duration_frames: 60 },
  root: n.multimerge({
    layers: [
      card.clip({ props: { shot: assets.opening } }),
      card.clip({ start_frame: 30, props: { shot: assets.closing } }),
    ],
  }),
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
const dialogue = audioClip({ source: assets.interview, offsetSeconds: 1, speed: 1.25 });
const film = composition({
  assets,
  timeline: { fps: 30, duration_frames: e.ceil(dialogue.end) },
  root: n.time_remap({
    source: n.media_in({ source: assets.interview }),
    frame: dialogue.sourceFrame,
  }),
  audio: [dialogue],
});
```

The engine resolves metadata once the host binds the file. The timeline takes whole frames. Use `e.ceil` to include a final partial frame. A duration can read `fps`, canvas dimensions, literal media names and arithmetic. It cannot depend on the playhead or a node. Keep calculated durations on the root composition. Templates still use fixed durations.

An audio placement exposes `start`, `duration`, `end` and `elapsed` in composition frames, `active` as a boolean and `progress` from zero to one. `sourceTime` is in seconds. `sourceFrame` applies the same trim, speed, loop and direction on the composition grid. Connecting it to `time_remap` is optional. A plain `media_in` keeps its own timing controls.

A video reference exposes `frames` and `fps` on the source grid, `duration_frames` on the composition grid, and `duration_seconds`. Images and video have `width` and `height`. Standalone audio has the two duration properties. On the server, upload files before using their metadata. Remote URLs in a render's `media` map are fetched too late to determine its duration.

## Audio

`addAudio` places a clip, and its `startSeconds`, `durationSeconds`, `offsetSeconds`, `fadeInSeconds` and `fadeOutSeconds` are in seconds. The fades take it from and to silence, and `gain` takes a number or an `Expr<number>` evaluated in the composition's time, so a track can duck under a voice-over:

```ts
import { Composition, time, when } from "@lumiscia/lumen-shared";

const composition = new Composition({ timeline: { duration_seconds: 10 } });
composition
  .addAudioTrack({ id: "music", gain: when(time.gte(2).and(time.lt(6)), 0.25, 1) })
  .addAudio({
    source: "music.mp3",
    startSeconds: 0,
    durationSeconds: 10,
    trackId: "music",
    fadeInSeconds: 1,
    fadeOutSeconds: 1,
  })
  .addAudio({ source: "voice.wav", startSeconds: 2, durationSeconds: 4, trackId: "voice" });
```

`fadeInCurve` and `fadeOutCurve` shape the fades: `equal_power`, the default, `linear`, or `s_curve`, which eases in and out. `crossfadeSeconds` crossfades into a clip from the one added before it on its track, which fades out over the same seconds on the same curve, so start the clip that long before the other ends. Equal power keeps the loudness of a crossfade between different sounds, and `linear` or `s_curve` the level of one between takes of the same sound:

```ts
composition.addAudio({ source: "take-1.wav", startSeconds: 0, durationSeconds: 4 }).addAudio({
  source: "take-2.wav",
  startSeconds: 3.5,
  durationSeconds: 4,
  crossfadeSeconds: 0.5,
  fadeInCurve: "s_curve",
});
```

`speed` resamples the source, so pitch follows it. `loopSeconds` repeats that much of the source from `offsetSeconds` until the clip ends, `reverse` plays the loop, or the source the clip covers, backwards, and `pan` places the clip from -1, left, to 1, right, on an equal-power curve:

```ts
composition.addAudio({
  source: "riser.wav",
  startSeconds: 6,
  durationSeconds: 2,
  speed: 0.5,
  reverse: true,
  loopSeconds: 0.5,
  pan: -0.5,
});
```

A template can have its own sound. It plays wherever a `clip` plays the template, following the clip's start, trim, speed and end like its frames; speed changes pitch:

```ts
import { Composition, defineComposition, prop } from "@lumiscia/lumen-shared";

const whoosh = defineComposition({
  name: "whoosh",
  timeline: { duration_frames: 30 },
  props: { level: prop.number(1) },
  build: (composition, { level }) => {
    composition.addAudio({
      source: "whoosh.wav",
      startSeconds: 0,
      durationSeconds: 0.5,
      gain: level,
    });
    return composition.addNode({ type: "background", params: { paint: [0, 0, 0, 0] } });
  },
});

const composition = new Composition({
  compositions: [whoosh],
  timeline: { duration_seconds: 3 },
});
const first = composition.addNode(whoosh.clip());
const second = composition.addNode(whoosh.clip({ start_frame: 45, props: { level: 0.5 } }));
const merged = composition.addNode({ type: "merge", inputs: { base: first, overlay: second } });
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
