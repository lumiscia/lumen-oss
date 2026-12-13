# @lumiscia/lumen-shared

Builds Lumen compositions in TypeScript. A composition is a graph of typed nodes saved as one JSON document, which the `lumen` CLI, `lumen-server` and the browser preview all render. This package writes that JSON. It depends only on `@lumiscia/lumen-types`.

```bash
pnpm add @lumiscia/lumen-shared
```

Coming from 0.7? [Migrating to 0.8](https://github.com/lumiscia/lumen-oss/blob/main/docs/migrating-to-0.8.md) lists every breaking change with before and after examples.

## A first composition

```ts
import { composition, nodes as n } from "@lumiscia/lumen-shared";

export const film = composition({
  timeline: { fps: 30, duration_seconds: 3 },
  render_settings: { width: 1280, height: 720 },
  root: n.merge({
    base: n.background({ paint: [24, 28, 36, 255] }),
    overlay: n.text({ content: "Hello, Lumen", font_size: 96, position: [96, 320] }),
  }),
});
```

`nodes` has one function per node kind, named after its `type`, which takes the node's params and input ports in one object. `root` is the final picture: `composition` adds the `media_output` that reads it. `JSON.stringify(film)` gives the document every host reads, here without its `lumenSchemaVersion`. The JSON shown with later examples is the part each one is about.

```json
{
  "timeline": { "duration_frames": 90, "fps": 30 },
  "render_settings": { "height": 720, "width": 1280 },
  "nodes": [
    { "id": 0, "type": "background", "params": { "paint": [24, 28, 36, 255] } },
    {
      "id": 1,
      "type": "text",
      "params": { "content": "Hello, Lumen", "font_size": 96, "position": [96, 320] }
    },
    { "id": 2, "type": "merge" },
    { "id": 3, "type": "media_output" }
  ],
  "connections": [
    { "from_node": 0, "to_node": 2, "to_port": "base" },
    { "from_node": 1, "to_node": 2, "to_port": "overlay" },
    { "from_node": 2, "to_node": 3, "to_port": "source" }
  ]
}
```

The TypeScript keys that describe a composition are the JSON keys: `render_settings`, `blend_space`, `timeline`, `assets`, `compositions`, `functions`, `audio` and `metadata` on the root, and the node params by their engine names. Every time value carries its unit: `_frame` is a position in frames, `_frames` a count of frames and `_seconds` seconds, which may be fractional. `duration_seconds` becomes the `duration_frames` that cover it at `fps`, counting 29.97 as 30000/1001.

Render the composition with `@lumiscia/lumen-sdk`, the `lumen` CLI or the browser `Player`.

## Components are functions

A part of a picture is an ordinary function that returns node values:

```ts
import { composition, nodes as n } from "@lumiscia/lumen-shared";

function lowerThird(name: string, role: string) {
  return n.merge({
    base: n.text({ content: name, font_size: 64, position: [96, 860] }),
    overlay: n.text({ content: role, font_size: 36, position: [96, 940] }),
  });
}

export const film = composition({
  timeline: { duration_seconds: 4 },
  root: n.merge({
    base: n.background({ paint: [24, 28, 36, 255] }),
    overlay: lowerThird("Ada Lovelace", "Analyst"),
  }),
});
```

A node value adds nothing until a node that reads it is added, and a value read by two nodes is one node with two readers. A function call writes its nodes into the graph that uses it; for a graph with its own timeline, props and sound that the JSON holds once and places many times, use a [precomposition](#precompositions).

## Expressions and node properties

A param can be an expression, evaluated on every frame. `expressions` holds the engine's globals and builtins by their engine names, such as `e.frame`, `e.time`, `e.text_width` and `e.out_expo`, beside helpers such as `e.when`, `e.expr`, `e.hex` and `e.sec`. Each builtin is also a camelCase named export, as `textWidth` and `outExpo`. A node value's `props` reads its params, and a text node can be measured directly:

```ts
import { composition, expressions as e, nodes as n } from "@lumiscia/lumen-shared";

const title = n.text({ content: "On location", font_size: 72, position: [96, 400] });
const caption = n.text({
  content: "Day one",
  font_size: title.props.font_size.mul(0.5),
  position: e.vec2(e.text_width(title).add(120), 400),
  opacity: e.out_expo(e.progress(0, 18)),
});

export const film = composition({
  timeline: { duration_seconds: 3 },
  root: n.merge({ base: title, overlay: caption }),
});
```

In the JSON an expression is a string starting with `=`, and a read of another node names it by id:

```json
{
  "id": 1,
  "type": "text",
  "params": {
    "content": "Day one",
    "font_size": "=(node(0, 'font_size') * 0.5)",
    "position": "=vec2((text_width(node(0)) + 120), 400)",
    "opacity": "=out_expo(progress(0, 18))"
  }
}
```

Nodes get their ids when the composition is assembled. A node read only by an expression is added once. A node whose input ports are required, such as `merge`'s `base`, must be given them when it is nested; to wire a graph step by step, see [Adding nodes one at a time](#adding-nodes-one-at-a-time).

`e.keyframes` takes its keys as arguments or as one non-empty array, after an optional easing, as in `e.keyframes(e.frame, "smooth", keys)`. `e.num(value)` makes a number an expression and returns an expression as it is. `e.text_width` and `e.text_height` take a font asset as the font family, as in `e.text_width("Interview", 72, 0, assets.Inter)`, which reads it by its alias, `'Inter'`.

## Assets

A composition declares every media file it reads, with its kind: `video`, `audio`, `image`, `font`, `model`, `environment` or `lut`. `defineAssets` returns a typed reference for each name, and `composition({ assets })` writes the declarations into the JSON:

```ts
import { composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ interview: "video", Inter: "font" });

export const film = composition({
  assets,
  timeline: { fps: 30, duration_frames: 120 },
  root: n.merge({
    base: n.media_in({ source: assets.interview }),
    overlay: n.text({ content: "Interview", font_family: assets.Inter, font_size: 72 }),
  }),
});
```

```json
{
  "assets": { "interview": "video", "Inter": "font" },
  "nodes": [
    { "id": 0, "type": "media_in", "params": { "source": "interview" } },
    {
      "id": 1,
      "type": "text",
      "params": { "content": "Interview", "font_family": "Inter", "font_size": 72 }
    },
    { "id": 2, "type": "merge" },
    { "id": 3, "type": "media_output" }
  ]
}
```

The document holds names only, never a path, URL or upload id. Each host binds the names to files outside it, so the same JSON renders everywhere:

| Host                                     | Binding                                                                                                | A declared name nothing binds                                                                                                                          |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `lumen` CLI                              | `--assets bindings.json`, as `{ "interview": { "file": "takes/a.mp4" } }`, a path under `--media-root` | is read as a path under `--media-root`                                                                                                                 |
| `lumen-server` and `@lumiscia/lumen-sdk` | `assets: { interview: upload }`, from `uploadAssets` or `{ media: id }`, or a URL in `media`           | is refused with `media.not_found` when the composition reads it, except a font, which is looked up by family; one nothing reads is only `asset.unused` |
| Browser preview and `Player`             | `assets: { interview: "/media/interview.mp4", Inter: "/fonts/Inter.ttf" }`, a URL, `Blob` or bytes     | fails the load with `media.not_found`                                                                                                                  |

Every media param, audio clip `source` and media metadata read must name a declared asset of a kind it can read, or an asset prop of a template. Otherwise checking the composition fails:

- `asset.undeclared`: a name `assets` doesn't declare, at the param, audio clip or expression that reads it.
- `asset.wrong_kind`: a declared asset read as a kind it can't give, such as an image in an audio clip. A video can be read for its sound.
- `asset.unused`, a warning: a declared asset nothing reads.

Bound files are checked against their declared kind. A still image, GIF or APNG bound to a name declared `video` fails on every host: as `media.wrong_kind` on the CLI and the server, and as `media.decode` in the browser. A name that is both shown and heard needs a video with sound. A name can't be empty or start with `=`, `asset:` or `lumen:`.

`font_family` stays a plain string, so a text node can name any family. When it names a declared `font`, the family must resolve, on every host: one that doesn't fails with `media.not_found`. A family that names nothing declared is looked up and falls back to the bundled font with a `font.fallback` warning. Native hosts look a family up in a binding, then `--font-dir` or `LUMEN_FONT_DIR`, then the CLI's `<media-root>/assets/fonts`, then the system fonts, which `lumen-server --system-fonts false` (`LUMEN_SERVER_SYSTEM_FONTS=false`) turns off. `Roboto` skips the system fonts, so it is the bundled font unless a binding or a font directory has it. The browser can't look fonts up, so the preview needs a binding for every declared font.

The option types of the SDK's `render` and `check` require a binding for each declared name except fonts, and the preview players require one for every name at run time too. `film.assets` holds the references, so those types know the names. `uploadAssets` uploads any subset of them.

## Duration from media

An asset reference reads its file's metadata: `width` and `height` for an image or video, `duration_seconds` and `duration_frames` for a video or audio file, and `fps` and `frames` for a video. Here the timeline lasts as long as the interview:

```ts
import { composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ interview: "video" });

export const film = composition({
  assets,
  timeline: { fps: 30, duration_seconds: assets.interview.duration_seconds },
  root: n.media_in({ source: assets.interview }),
});
```

```json
{ "timeline": { "duration_frames": "=ceil((media_duration('interview') * fps))", "fps": 30 } }
```

These are the expression builtins `media_duration`, `media_width`, `media_height`, `media_fps` and `media_frames`, and they work in any expression: the root's timeline, node params, template params, the props a placement binds, and audio gains and durations. Each file is read once when the composition loads, as its declared kind, so a name declared as a video takes its metadata from the video bound to it. A read of a value the kind doesn't have, such as the frames of an image, is `asset.wrong_kind`, and metadata that isn't available fails the load naming the asset and the param. No placeholder value is used. `ceil` and `floor` take a number within 1e-9 of a whole number as that number, so `ceil(media_duration('interview') * fps)` gives the same frame count wherever it is written. On `lumen-server`, only uploaded media can be read this way: a file in the `media` URL map is fetched after the composition loads.

The root's `duration_frames` or `duration_seconds` may be such an expression, resolved before the first frame. It can't read the frame, the time or a node. A template's timeline takes numbers.

## Playing part of a video

`media_in` plays its video from frame 0 and holds the last frame. `range_start_frame` and `range_end_frame` select the source frames `[start, end)`, `reverse` plays them backwards, and `on_end` says what shows once the range runs out: `hold` (the default), `hide`, `loop` or `ping_pong`.

```ts
import { composition, defineAssets, expressions as e, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ interview: "video" });
const shot = n.media_in({
  source: assets.interview,
  range_start_frame: 30,
  range_end_frame: 90,
  on_end: "ping_pong",
});

export const film = composition({
  assets,
  timeline: { fps: 30, duration_frames: 120 },
  // Twice as fast: speed is a time remap.
  root: n.time_remap({ source: shot, frame: e.frame.mul(2) }),
});
```

There is no `speed` param: `time_remap` evaluates its input at the frame its `frame` expression gives, for a picture or a scene. `source` is a declared asset or a template's asset prop; any other expression there is `node.invalid_param`. Timing is static: the range params take literals and values known before the first frame, such as `assets.interview.frames.sub(30)`, and a read of `frame`, `time` or a node there is `timing.not_static`. `reverse` and `on_end` take literals only. `reverse`, `loop` and `ping_pong` need the length of what they play, which is `range_end_frame` or the video's frame count. A clip of a template uses the same params, as [Precompositions](#precompositions) shows. The [engine README](https://github.com/lumiscia/lumen-oss/tree/main/crates/engine#playback-ranges) gives the exact frame each one shows when the rates differ.

## Audio

`addAudio` on a composition, or the `audio` list of `composition()`, places a clip of a media file on a track. Its times are in seconds and may be fractional: `start_seconds`, `duration_seconds`, `range_start_seconds`, `range_end_seconds`, `fade_in_seconds` and `fade_out_seconds`. Each is rounded once to a 48 kHz sample. The fades take the clip from and to silence, and `gain` takes a number or an `Expr<number>` evaluated in the composition's time, so a track can duck under a voice-over:

```ts
import { Composition, defineAssets, nodes as n, time, when } from "@lumiscia/lumen-shared";

const assets = defineAssets({ music: "audio", voice: "audio" });
const composition = new Composition({ assets, timeline: { duration_seconds: 10 } })
  .addOutput(n.background({ paint: [0, 0, 0, 255] }))
  .addAudioTrack({ id: "music", gain: when(time.gte(2).and(time.lt(6)), 0.25, 1) })
  .addAudio({
    source: assets.music,
    track_id: "music",
    start_seconds: 0,
    duration_seconds: 10,
    fade_in_seconds: 1,
    fade_out_seconds: 1,
  })
  .addAudio({ source: assets.voice, track_id: "voice", start_seconds: 2, duration_seconds: 4 });
```

```json
{
  "assets": { "music": "audio", "voice": "audio" },
  "audio": {
    "tracks": [
      { "id": "music", "gain": "=if(((time >= 2) && (time < 6)), 0.25, 1)" },
      { "id": "voice" }
    ],
    "clips": [
      {
        "id": "music-clip-1",
        "track_id": "music",
        "source": "music",
        "start_seconds": 0,
        "duration_seconds": 10,
        "fade_in_seconds": 1,
        "fade_out_seconds": 1
      },
      {
        "id": "voice-clip-1",
        "track_id": "voice",
        "source": "voice",
        "start_seconds": 2,
        "duration_seconds": 4
      }
    ]
  }
}
```

`fade_in_curve` and `fade_out_curve` shape the fades: `equal_power`, the default, `linear`, or `s_curve`, which eases in and out. `crossfade_seconds` crossfades into a clip from the one added before it on its track, which fades out over the same seconds, so start the clip that long before the other ends. When the new clip sets `fade_in_curve`, the earlier clip's `fade_out_curve` becomes that curve; otherwise it keeps its own. Equal power keeps the loudness of a crossfade between different sounds, and `linear` or `s_curve` the level of one between takes of the same sound.

`composition()` and `defineComposition()` accept `audio: { tracks, clips }`. Either list can be omitted. For clips alone, `audio: [clip]` still works. Pass expression functions as `functions: [fade]`. Functions declared on a template register at the root when you include it in `compositions`.

```ts
import { composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ music: "audio" });
export const film = composition({
  assets,
  timeline: { duration_seconds: 10 },
  root: n.background(),
  audio: {
    tracks: [{ id: "music", gain: 0.5 }],
    clips: [{ source: assets.music, track_id: "music", start_seconds: 0, duration_seconds: 10 }],
  },
});
```

`speed` resamples the source, so pitch follows it. `on_end: "loop"` repeats the range from `range_start_seconds` to `range_end_seconds` until the clip ends, and `"hide"`, the default, is silence after it. `reverse` plays the range, or the source the clip covers, backwards, and `pan` places the clip from -1, left, to 1, right, on an equal-power curve:

```ts
import { Composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ riser: "audio" });
const composition = new Composition({ assets, timeline: { duration_seconds: 8 } });
composition.addOutput(n.background({ paint: [0, 0, 0, 255] })).addAudio({
  source: assets.riser,
  start_seconds: 6,
  duration_seconds: 2,
  range_end_seconds: 0.5,
  on_end: "loop",
  speed: 0.5,
  reverse: true,
  pan: -0.5,
});
```

`audioClip` makes the same clip and also says when it plays, as expressions the rest of the graph can read: `start_frame`, `end_frame`, `duration_frames` and `elapsed_frames` in composition frames, `active`, a boolean that is true while the clip plays, `progress` from 0 to 1, and the position in the source, `source_seconds`, or `source_frame` in composition frames. Its `start_seconds` defaults to 0, and its `duration_seconds` to the range, or the rest of a named source, at its speed. A clip that loops, or whose source is a template's asset prop and has no `range_end_seconds`, needs `duration_seconds`: `audioClip` throws without it. This film skips the first second of an interview, plays the rest at 1.25× speed, keeps the picture in step through a `time_remap`, and ends with the dialogue; a four-second interview gives 72 frames at 30 fps:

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

export const film = composition({
  assets,
  timeline: { fps: 30, duration_frames: e.ceil(dialogue.end_frame) },
  root: n.time_remap({
    source: n.media_in({ source: assets.interview }),
    frame: dialogue.source_frame,
  }),
  audio: [dialogue],
});
```

```json
{
  "id": "main-clip-1",
  "track_id": "main",
  "source": "interview",
  "start_seconds": 0,
  "duration_seconds": "=((media_duration('interview') - 1) / 1.25)",
  "range_start_seconds": 1,
  "speed": 1.25
}
```

## Precompositions

`defineComposition` defines a graph once, with its own timeline, props and sound, as a template under the document's `compositions`. A composition lists the definitions it places in `compositions`, and `clip()` places one as a `clip` node:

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

export const film = composition({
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
    { "id": 0, "type": "clip", "params": { "composition": "card", "props": { "title": "First" } } },
    {
      "id": 1,
      "type": "clip",
      "params": { "composition": "card", "start_frame": 30, "props": { "title": "Second" } }
    },
    { "id": 2, "type": "multimerge" },
    { "id": 3, "type": "media_output" }
  ]
}
```

A clip takes the timing a `media_in` takes, in the template's frames, and places it in the parent's frames:

- `start_frame` and `duration_frames` say when the clip is on screen, in the parent's frames. `duration_frames` defaults to -1, to the end of the parent; nothing shows outside the clip's window.
- `range_start_frame` and `range_end_frame` select the template's frames `[start, end)`; the end defaults to the template's own length.
- `reverse` and `on_end` (`hide`, the default, `hold`, `loop` or `ping_pong`) work as on `media_in`. `reverse`, `loop` and `ping_pong` need a known length: `range_end_frame`, or the template's own `timeline`.

Registration is explicit:

- A definition places only the definitions it lists in its own `compositions`, and a composition only those it lists. A clip of an unlisted definition throws where it is added, naming both and asking for the definition to be listed.
- The root registers what it lists and, in turn, what those list. Its JSON `assets` holds its own assets and those every registered definition declares with `defineComposition({ assets })`. One asset name with two kinds is an error.
- Two different definitions with one name throw, and so does a definition that reaches itself through `compositions`.
- A template nothing places is a `composition.unused` warning when the composition is checked.
- `film.compositions` holds the registered definitions by name, and `film.assets` the assets. A definition exposes `name`, `props`, `template`, `assets` and `compositions`.

```ts
import { composition, defineAssets, defineComposition, nodes as n } from "@lumiscia/lumen-shared";

const assets = defineAssets({ logo: "image" });
const badge = defineComposition({
  name: "badge",
  assets,
  timeline: { duration_frames: 60 },
  root: n.media_in({ source: assets.logo }),
});
const card = defineComposition({
  name: "card",
  compositions: [badge],
  timeline: { duration_frames: 60 },
  root: n.merge({ base: n.text({ content: "Lumen", font_size: 96 }), overlay: badge.clip() }),
});

export const film = composition({ compositions: [card], root: card.clip() });
// film.compositions: { card, badge }. film.assets: { logo }.
```

A template's `timeline` takes numbers, `duration_frames` or `duration_seconds` with its own `fps`, and its `render_settings` its size; without them it takes the root's. `build: (composition, props) => node` writes a template step by step in place of `root`.

## Typed props

`defineProps` declares a template's props and returns typed reads of them for its nodes. `prop.string`, `prop.number`, `prop.color`, `prop.vec2` and `prop.vec3` take an optional default. `prop.asset(kind)` holds the name of a media file of that kind: it has no default, so every clip binds it to a declared asset or forwards an asset prop of the parent's.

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
const props = defineProps({
  shot: prop.asset("video"),
  title: prop.string(""),
  tint: prop.color([255, 255, 255, 255]),
});
const card = defineComposition({
  name: "card",
  timeline: { fps: 30, duration_frames: 90 },
  props,
  root: n.merge({
    base: n.media_in({ source: props.shot }),
    overlay: n.text({ content: props.title, color: props.tint, font_size: 72 }),
  }),
});

export const film = composition({
  assets,
  compositions: [card],
  timeline: { fps: 30, duration_frames: 180 },
  root: n.multimerge({
    layers: [
      card.clip({ props: { shot: assets.opening, title: "Opening" } }),
      card.clip({ start_frame: 90, props: { shot: assets.closing, title: "Closing" } }),
    ],
  }),
});
```

`clip()` checks the props against their declarations: an unknown prop, a value of the wrong type or an asset of another kind doesn't type-check, and a template with asset props needs its `props`. A video asset can be bound to an `audio` prop. A prop value may be an expression in the parent's time, except one that feeds a template's timing params, which must be known before the first frame.

## Picture and sound, placed independently

A `clip` node is silent. Use `place()` to put a template's picture and sound on the same frames. Add `visual` to the graph and `audio` to the audio list, or use either one alone. For just the picture, `clip(options)` is shorthand for `place(options).visual`.

Every placement has `start_frame`, `elapsed_frames` and `active` expressions. Give it a duration in the parent's frames to get `duration_frames`, `end_frame` and `progress` too. Here `progress` fades in the picture over the 30 frames of the placement.

```ts
import {
  composition,
  defineAssets,
  defineComposition,
  nodes as n,
  prop,
} from "@lumiscia/lumen-shared";

const sounds = defineAssets({ whoosh: "audio" });
const whoosh = defineComposition({
  name: "whoosh",
  assets: sounds,
  timeline: { duration_frames: 30 },
  props: { level: prop.number(1) },
  build: (template, { level }) => {
    template.addAudio({
      source: sounds.whoosh,
      start_seconds: 0,
      duration_seconds: 0.5,
      gain: level,
    });
    return n.background({ paint: [255, 255, 255, 40] });
  },
});

const hit = whoosh.place({
  start_frame: 45,
  duration_frames: 30,
  props: { level: 0.5 },
  track_id: "sfx",
  fade_out_seconds: 0.1,
});

export const film = composition({
  compositions: [whoosh],
  timeline: { fps: 30, duration_seconds: 3 },
  root: n.merge({
    base: n.background({ paint: [24, 28, 36, 255] }),
    overlay: hit.visual,
    opacity: hit.progress,
  }),
  audio: [hit.audio],
});
```

```json
{
  "nodes": [
    {
      "id": 1,
      "type": "clip",
      "params": {
        "composition": "whoosh",
        "start_frame": 45,
        "duration_frames": 30,
        "props": { "level": 0.5 }
      }
    }
  ],
  "audio": {
    "tracks": [{ "id": "sfx" }],
    "clips": [
      {
        "id": "sfx-clip-1",
        "track_id": "sfx",
        "composition": "whoosh",
        "start_frame": 45,
        "duration_frames": 30,
        "props": { "level": 0.5 },
        "fade_out_seconds": 0.1
      }
    ]
  }
}
```

If you omit `duration_frames` or pass `-1`, the placement runs to the end of the parent. Its `duration_frames`, `end_frame` and `progress` are all `undefined`, even if the template has its own duration. A duration expression such as `sec(1)` or `"=fps"` supplies all three.

With `reverse: true` or `on_end: "ping_pong"`, `audio` is `undefined`. You can safely read, destructure or spread the placement.

TypeScript infers which fields are available from literal options. If you store the options in a variable, use `as const` to keep `30` from widening to `number`, which could also be `-1`.

```ts
const timing = { duration_frames: 30 } as const;
const fade = whoosh.place(timing).progress.mul(0.5);
```

For dynamic options, check the fields you use. When passing an options object through a helper, keep its full type or use `PlaceOptions<typeof whoosh.props>`. A narrower type such as `Pick<Options, "start_frame">` can hide playback settings that still affect the result at runtime.

```ts
function placeHit(reverse: boolean, duration_frames: number) {
  const { visual, audio, progress } = whoosh.place({ reverse, duration_frames });
  return composition({
    compositions: [whoosh],
    root: n.opacity({ source: visual, opacity: progress ?? 1 }),
    audio: audio === undefined ? [] : [audio],
  });
}
```

An audio clip of a composition takes the clip node's `start_frame`, `duration_frames`, `range_start_frame`, `range_end_frame` and `on_end`, plus `props`, `track_id`, `gain` and the fade keys. Its `on_end` is `hide`, `hold` or `loop`. With `hold`, the clip plays silence once the range runs out. The engine rejects `speed`, `reverse`, `pan` and ping-pong on a composition audio clip. A `time_remap` changes only the picture. A soloed track inside a template silences only that template's other tracks, and muting a parent track mutes the template sound placed on it. Placing a template that has no sound plays silence and warns `audio.silent_composition`.

Times are placed by sample: frame 31 at 30 fps is sample 49,600 at 48 kHz, through nested templates and differing frame rates.

## Named outputs and mattes

A node with several outputs has an `out` holding each one. A `render_3d` that lists `mattes` also has `mattes`, one per name, so a mask names the object it keeps:

```ts
import { composition, nodes as n } from "@lumiscia/lumen-shared";

const scene = n.merge_3d({
  objects: [
    n.text_3d({ content: "LUMEN", font_size: 0.8, matte: "title" }),
    n.shape_3d({ shape: "sphere", position: [1.6, 0.6, -2] }),
    n.camera_3d({ position: [0, 1, 6], look_at: true }),
  ],
});
const render = n.render_3d({ scene, mattes: ["title"] });

export const film = composition({
  timeline: { duration_seconds: 2 },
  root: n.merge({
    base: n.blur({ source: render.out.color, radius: 12 }),
    overlay: render.out.color,
    mask: render.mattes.title,
  }),
});
```

```json
{ "from_node": 4, "from_port": "matte", "matte": "title", "to_node": 6, "to_port": "mask" }
```

The connection carries the matte's name, and the engine finds its channel when the document loads, so reordering `mattes` keeps the mask on the same object. An unknown name, or a `mask_mode` that picks another channel, fails the load. The [3D guide](https://github.com/lumiscia/lumen-oss/blob/main/docs/3d.md) covers outputs, mattes and the scene nodes.

## Adding nodes one at a time

`new Composition()` takes the same options as `composition()` without `root`. `addNode` adds a node and returns a reference to it, `connect` wires two added nodes, and `addOutput` adds the `media_output`. A raw node passed to `addNode` may leave its required inputs out until `connect` sets them. A reference can be a node value's input, and a node value can be one of `addNode`'s `inputs`:

```ts
import { Composition, nodes as n } from "@lumiscia/lumen-shared";

const composition = new Composition({ timeline: { duration_seconds: 3 } });
const bg = composition.addNode({ type: "background", params: { paint: [24, 28, 36, 255] } });
const merged = composition.addNode({
  type: "merge",
  inputs: { overlay: n.text({ content: "Hello, Lumen", font_size: 120 }) },
});
composition.connect(bg, merged, { to_port: "base" });
composition.addOutput(merged);
```

## 3D scenes

The scene nodes (`shape_3d`, `model_3d`, `camera_3d`, `light_3d`, `merge_3d`, `render_3d` and the rest) are built the same way. A scene input takes scene nodes, and `render_3d` turns a scene into a picture. The [3D guide](https://github.com/lumiscia/lumen-oss/blob/main/docs/3d.md) covers cameras, lights, materials, glTF models and the rest, with the JSON of every example.

See the [Lumen repository](https://github.com/lumiscia/lumen-oss#readme) for the quickstart and `examples/`.
