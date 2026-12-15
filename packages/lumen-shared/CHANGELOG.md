# @lumiscia/lumen-shared

## 0.8.3

### Patch Changes

- Updated dependencies [61a6da3]
  - @lumiscia/lumen-types@0.8.3

## 0.8.2

### Patch Changes

- @lumiscia/lumen-types@0.8.2

## 0.8.1

### Patch Changes

- 7941b8a: `addNode` walks the node values it adds once, instead of a second time to find their explicit ids.
- @lumiscia/lumen-types@0.8.1

## 0.8.0

### Minor Changes

- 6c0a273: Calculate root timeline and audio durations from bound media, and use `audioClip` timing expressions to drive picture or other animated properties. Probe media before planning output so native and browser renders use the resolved duration.
- ccd1c2f: Declare named assets, use typed references in compositions and upload batches of files separately from rendering.
- a90afc7: Build a composition from its root node with `composition({ root })`. Reuse a graph with `defineComposition({ name, props, root })`, `defineProps()` and independently timed clips.
- 91b067c: Register compositions explicitly. `composition({ compositions: [intro, interview] })` and `new Composition({ compositions })` list the definitions a composition places, and `defineComposition({ compositions, assets })` lists the definitions a template places and the assets it reads. The root registers what it lists and what those list in turn, and declares its own assets with those of every registered definition; one asset name with two kinds, two different definitions with one name, and a definition that reaches itself are errors. A clip of a definition the enclosing composition or definition does not list throws where it is added; adding a clip no longer registers its template. A composition exposes `compositions` by name, and a definition its `name`, `props`, `template`, `assets` and `compositions`. A template nothing places is a `composition.unused` warning. Builder keys that describe the composition are the document's: `render_settings`, `blend_space` and `timeline: { fps, duration_frames }` (or `duration_seconds`) on the root and on `defineComposition`, which no longer takes `fps`, `duration` or `size`; `connect` takes `to_port`; and asset references expose `duration_frames` and `duration_seconds`.
- e21f634: `composition()` keeps the asset names of its definitions when it has no `assets` of its own, a spread copy of a placement is still checked against the listed definition, and an audio clip of a composition rejects media clip options.
- 8fc9936: Place a composition's sound with an audio clip, independent of the picture. A `clip` node is silent; an audio clip with `composition` plays that template's audio timeline with the clip node's frame keys (`start_frame`, `duration_frames`, `range_start_frame`, `range_end_frame`, `on_end` of `hide`, `hold` or `loop`), `props`, `gain` and fades. It has no speed, reverse or ping-pong, and placing a template with no audio warns `audio.silent_composition`. Media audio clips take `source`, `start_seconds`, `duration_seconds`, `range_start_seconds`, `range_end_seconds`, `on_end` (`hide` or `loop`), `speed`, `reverse`, `pan`, `gain`, `fade_in_seconds` and `fade_out_seconds`, in fractional seconds rounded once to 48 kHz samples; the millisecond keys, `source_id`, `source_start_ms` and `loop_ms` are gone. Solo is scoped to its own timeline, and a muted track mutes what its clips place. The planner compiles each audio timeline once and places every clip by sample, so frame 31 at 30 fps starts at sample 49,600 and partial renders match the full render. In TypeScript, `addAudio` and `audioClip` take the same snake_case keys plus `crossfade_seconds`; `audioClip` returns `start_frame`, `end_frame`, `duration_frames`, `elapsed_frames`, `progress`, `active`, `source_seconds` and `source_frame`; and `definition.place(options)` returns the clip node in `visual`, the audio clip in `audio`, and the same timing fields, with `clip(options)` equal to `place(options).visual`.
- c82a247: Add audio speed, reverse, looping and stereo pan to clips in the renderer and preview.
- b256fef: Use plain source names and bind files, URLs or uploaded media outside the composition. Direct `asset:` and `lumen:` references and the SDK's `assetSource` helper are removed. Template asset props are required. Declaring `assets` on a composition gives the SDK and players a list of required names. Batch uploads report progress.
- dbf0d23: Select a `render_3d` matte by name on `merge` and `lens_blur`. Expose readable node properties and raster output metadata, and reject conflicting instance inputs in typed node constructors.
- 71b6813: Import authoring helpers from `@lumiscia/lumen-shared`. The `expressions` namespace exposes engine names such as `text_width` and `out_expo`. The SDK now exports only its client APIs and types.

  Use typed node properties in expressions and pass text nodes directly to measurement functions. Nested node constructors now require their mandatory input ports. For incremental wiring, pass a raw node to `addNode` and then call `connect`.

- d6d0ead: Mix preview and exported audio with the same Rust code and support configurable fade curves and crossfades. The preview runtime no longer includes an audio worker, and the serialized audio plan types are removed. Update self-hosted runtime files together.
- 34a0373: Give `media_in` and `clip` one static playback range: `range_start_frame`, `range_end_frame`, `reverse` and `on_end` (`hide`, `hold`, `loop` or `ping_pong`), with `clip` placed by `start_frame` and `duration_frames`. `reverse` and `on_end` take literals; the other timing params take literals and values known before the first frame, including a template param that reads the media a prop names. Speed moves to `time_remap`, which keeps only `frame` and now also remaps a scene.
- d5fba67: Declare assets in the composition document. A composition's root `assets` maps each media name to its kind (`video`, `audio`, `image`, `font`, `model`, `environment` or `lut`), and every media source it reads must be declared as a kind it can be read as, or check fails with `asset.undeclared` or `asset.wrong_kind`; a declared asset nothing reads is an `asset.unused` warning. `composition({ assets })` and `new Composition({ assets })` write it. `media_in.kind` is removed, as is the media inventory's `dynamic`, and a playback param (`range_start_frame`, `range_end_frame`, `reverse`, `on_end`) on an image `media_in` is an error. Media bound to a declared name must be of its declared kind however it is read, timing expressions included; a still image is never a video; a name both shown and heard needs a video with sound; and an empty source is an error where media must play. A `font_family`, or a literal family `text_width` or `text_height` measures in, that names a declared `font` must resolve on every host, and on the CLI a font family bound with `--assets` must load, `Roboto` included. A clip binds a video asset to an audio asset prop. The CLI resolves a declared name `--assets` doesn't bind as a path under `--media-root`; `lumen-server` and the browser never read media from the filesystem and refuse an unbound name, and `lumen-server` takes `--system-fonts false` to stop looking fonts up among the host's. In TypeScript, `render` and `check` don't require bindings for declared fonts, the preview players do, and `uploadAssets` uploads any subset of the declared assets.

### Patch Changes

- bfe5f1f: `composition()` and `defineComposition` take `functions` and the document's `audio: { tracks, clips }` shape.
- 76ab0b5: Template placements now return `undefined` for unsupported audio and for timing fields that need an explicit duration. Reading or spreading a placement is safe, and TypeScript reflects which fields are available.
- 8f7b496: Accept `keyframes` keys as one array, add `num` to make a number an expression, and let `textWidth` and `textHeight` take a font asset as the font family.
- b020934: Building an audio timeline with `addAudio` and `addAudioTrack` now takes linear time as the timeline grows.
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

- f7949d8: `addNode` no longer gives a nested node value an automatic id that the added node, or another node in the same call, asks for explicitly. `addNode({ id: 0, type: "blur", inputs: { source: nodes.background() } })` now adds the blur as node `0` instead of throwing.
- 32186e1: `text_2d` and `text_3d` now accept a numeric expression as their `content` in TypeScript, as `text` already did, so `n.text_2d({ content: frame })` type-checks and shows the frame number.
- Updated dependencies [32186e1]
  - @lumiscia/lumen-types@0.7.1

## 0.7.0

### Minor Changes

- 6e35dd2: `lumen check` now finds two mistakes that used to pass it and then fail every render. A `wgsl_shader` whose entry point isn't named `cs_main` now fails to load, with a message saying the entry point must be `@compute @workgroup_size(8, 8, 1) fn cs_main(...)`, at the node's `shader` or the `shaders` entry; the node reference and the SDK's `wgslShader` docs now say so. Other WGSL that doesn't compile is still found only by the render. A media source that is a path to a file missing from the media root, or outside it, is now a `media.not_found` error from `lumen check` at the param that names it; the file is looked up as a render looks it up, but not opened. In the Rust `lumen-engine` crate, the `check` functions take a `SourceChecker` instead of an asset store: pass `&AssetSources(assets)` to check `asset:` references as before, or a `LocalMediaStore` to check paths too.
- f944e24: A `wgsl_shader` source, in a `shader` param, a `shaders` entry or picked by an expression, is limited to 262144 bytes (256 KiB); a longer one fails to load, or to render when an expression picks it, with its size and the limit. `wgslShader()` throws on one. On native builds, a `wgsl_shader`'s source is compiled on a thread with a stack sized for that limit, and an error from the GPU's shader compiler for a `wgsl_shader` is reported as an ordinary render error.
- 791d61e: A composition can define a WGSL shader once in a top-level `shaders` map and use it from any `wgsl_shader` node, in the root or any template, as `shader:<name>`; an expression may pick between names, such as `=if(frame < 120, 'shader:grain', 'shader:halftone')`. Each entry, and each distinct inline source, is checked once when the composition loads, so a broken shader is one error, at `/shaders/<name>` or at the first node holding it, listing every node that uses it. Rendering finds each node's shader by a handle instead of copying and hashing its source every frame, so existing compositions that repeat an inline source get the faster bind too. In the SDK, `wgslShader({ name, shader, uniforms })` makes nodes that emit `shader:<name>` and registers the source in `shaders` once, including through templates.

  ```ts
  const grain = wgslShader({ name: "grain", uniforms: { amount: "f32" }, shader: grainSource });
  composition.addNode(grain.node({ amount: 0.3 })); // params.shader is "shader:grain"
  ```

- 0e272ad: `timeline: { duration_frames }` is now `timeline: { durationFrames }` in the builder: `new Composition({ timeline: { durationFrames: 90 } })` takes its length in frames under a camelCase name, beside `durationSeconds`, and `TimelineInput` says so. The composition JSON keeps `timeline.duration_frames`, so `toJSON()` and the `LumenComposition` type are unchanged.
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

- ba22c38: `text_width(node(id))` and `text_height(node(id))` measure a `text_2d` node as well as a `text` node, so a box or rule can be sized to a `text_2d` by reference. The string forms take the text's `line_height` in pixels as an eighth argument, after `letter_spacing`, where 0 is 1.2 × the font size, so `=text_height('Two lines\nof text', 40, 0, 'Inter', 400, 'normal', 0, 60)` measures lines 60 pixels apart. `textWidth` and `textHeight` in `@lumiscia/lumen-shared` take the same argument.
- 7c97d81: `text_width` and `text_height` take a string's `font_weight`, `font_style` and `letter_spacing` as optional arguments after `font_family`, and measure the face, variation axes and spacing a `text` node with the same params draws, so `=text_width('Sale', 64, 0, 'Inter', 900, 'italic')` measures bold italic Inter instead of the regular face. A `font_style` other than `'normal'`, `'italic'` or `'oblique'` is an error. `textWidth` and `textHeight` in `@lumiscia/lumen-shared` take the same arguments. `text_width(node(id))` still measures a text node with all its params, `font_features` included.
- 8220888: `raster_multimerge` is now `multimerge`, matching `merge` and the other raster nodes, and the builder's `nodes.raster_multimerge` is `nodes.multimerge`. The old name no longer loads, so `{ "type": "raster_multimerge" }` becomes `{ "type": "multimerge" }`.
- 9ef7811: A node kind can name outputs beside its default `output`, and a connection reads one with `from_port`. `render_3d` names `color`, `depth` and `normal`: one `render_3d` draws every output something reads in one walk of the scene, so colour and depth no longer take two nodes, and a `from_port` the source doesn't have fails with `connection.invalid_from_port`, naming the outputs it has. An omitted `from_port` reads `output` as before. Definitions list each kind's outputs under `x-lumen-outputs`, and `@lumiscia/lumen-types` exports `nodeNamedOutputs`, each kind's outputs beside `output`. In the SDK, a node value or `addNode` reference of a kind that names outputs has an `out` holding each of them, typed so a port takes only an output of the kind it reads; `out` never reaches the composition's JSON:

  ```ts
  const render = n.render_3d({ scene, depth_near: 3, depth_far: 20 });
  n.merge({ base: render.out.color, mask: render.out.depth, mask_mode: "luma" });
  const { normal } = composition.addNode(render).out;
  ```

- d8bd61e: The params that only ever took a solid colour now take a plain colour instead of a paint: `shadow`'s `color`, `halftone`'s and `ordered_dither`'s `ink` and `paper`, `chroma_key`'s `key_color`, `glow`'s `tint`, a `shadow_2d` shadow's `color`, `material_3d`'s and `light_3d`'s `color`, `render_3d`'s `fog_color` and `instance_3d`'s `tint`. They accept the same values as before (`[r, g, b]`, `[r, g, b, a]`, `#rrggbb`, `#rrggbbaa` and a colour expression) and render the same. A gradient there is now an invalid type that `check` reports at the param, as for any other colour, where the 2D ones used to pass `check` and fail only when the frame rendered. The schema and the TypeScript types say so: these params are `ExpressionValue<Color>`, not `ExpressionValue<Paint>`. A literal one can also be read by another node's expression with `node(id, "param")`.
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

- e175ae8: `wgslShader(...).node()` takes the node's inputs after its uniforms, typed from the `wgsl_shader` node's ports, so a named shader keeps its registration when it reads a source. Spreading its `params` into `n.wgsl_shader` still loses the registration, so pass the inputs here instead:

  ```ts
  const tint = wgslShader({ name: "tint", uniforms: { amount: "f32" }, shader });
  composition.addOutput(tint.node({ amount: 0.5 }, { source: n.background({ paint: "#ff0000" }) }));
  ```

- 5278620: A `wgsl_shader` uniform field can be a fixed-size array, `array<vec3<f32>, N>` or `array<vec4<f32>, N>`, so a shader can loop over a list of boxes, bars or markers instead of declaring one field per item. Its value is a list of at most `N` elements, each a list of components, a `#rrggbb` colour or an `=expression`, and elements left out are zero. WGSL's uniform layout gives array elements a 16-byte stride, so only `vec3` and `vec4` elements are accepted; an array of scalars or `vec2` fails with a message to pack them into a `vec4`. In the SDK, `WgslUniformType` takes the array form and `.node()` checks each element against its type:

  ```ts
  const boxes = wgslShader({ uniforms: { boxes: "array<vec4<f32>, 4>" }, shader });
  boxes.node({ boxes: [[1, 0, 0, 1], "#00ff00", [frame.div(30), 0, 1, 1]] });
  ```

### Patch Changes

- 4648d9d: The composition builder now throws where it used to build something the engine rejects or that does something other than you meant. A `timeline` with the old `duration_frames` key throws, naming `durationFrames`, instead of making a one-frame composition. `sampledKeys` throws when its keys would make an expression larger than the engine's limit of 10,000 nodes, before sampling a range that could never fit. A `wgsl_shader` array uniform given more elements than its declared length throws. A reference that `addNode` did not return gets an error that shows it and says to pass the node `addNode` returned or its bare id. A run of one operator, such as the sum `moves()` builds, is written without a bracket per step, and `-0` in an expression is written as `-0`, as the engine reads it. `toJSON()` returns a copy of what `JSON.stringify` writes, so changing the result no longer changes the composition. `addNode` now says that a spread copy of a node value has no outputs of its own and that its outputs come from the node `addNode` returns. The `HexColor` type now says it takes only `#rrggbb` or `#rrggbbaa`, and the `@lumiscia/lumen-cli` README lists the `scale` and `profileNodes` options and says `@lumiscia/lumen-sdk` needs Node 22 or later.
- 6c1df44: The composition builder now throws for a timeline the engine would reject, saying what it takes, instead of building a composition that fails to load: an `fps` that is not a positive number up to 3.4e38, a `durationFrames` that is not a whole number from 1 to 4294967295, a `durationSeconds` that comes to no frames, or a key other than `durationFrames`, `durationSeconds` and `fps`. `defineComposition` checks its `duration` and `fps` the same way. `render` in `@lumiscia/lumen-sdk` throws for a `scale` that is not a positive number up to 3.4e38 before sending it, where `NaN` and `Infinity` used to reach the server as no scale and render at full size.
- 05416ac: `new Expr("frame + 1").mul(2)` is `(frame + 1) * 2`: an expression made with the `Expr` constructor is bracketed when it is an operand, as one made with `expr` is. A preview session's awaited `seek()` settles when a subscriber disposes the session during it. `whenReady()` resolves with the retry's outcome when `onError` starts another load, and waits for the replacement worker's first frame after `attach()` is called again.
- 8124482: Times that land on a frame boundary now land on that frame instead of a hair off it. A `tween` or `progress` timed in seconds or milliseconds ends on the frame it is timed for, a looped clip restarts on its first frame at each cycle boundary, a clip that plays its template to the end stops after the template's last frame at any frame rate, an identity `time_remap` no longer changes a nested clip's frame, and nested clips at related rates like 29.97 and 59.94 fps keep whole frames. The TypeScript builder's `durationSeconds` no longer adds a frame when seconds times fps rounds a hair past a whole frame. The node reference now says that `time_remap`'s `loop_end` is excluded from the loop, as it always was.
- d38dccb: Bundles that use the composition builder are much smaller. `@lumiscia/lumen-shared` no longer pulls in the documentation of every expression builtin, and the four packages declare `"sideEffects": false`, so a bundler can drop the node tables nothing imports. A bundle of `Composition`, `nodes` and `frame` went from 185,135 to 14,397 bytes minified with esbuild.
- ee44b04: A boolean param takes a comparison such as `frame.gte(108)` in the SDK, as it does `"=frame >= 108"` in JSON. `NodeOutputName` and `NodeOutputPortKind` keep the named outputs of every node kind when given a union of kinds, so `"depth"` is a `NodeOutputName`. A template whose `build` returns a bare node id is typed as fitting a raster or a scene input, where it was a raster. A template can name a shader its root registers: the missing-shader check runs when the root is serialised. When an `onError` handler calls `session.attach(host)` after a failed start or a worker crash, the new worker takes engine calls.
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

- 8220888: `raster_multimerge` is now `multimerge`, matching `merge` and the other raster nodes, and the builder's `nodes.raster_multimerge` is `nodes.multimerge`. The old name no longer loads, so `{ "type": "raster_multimerge" }` becomes `{ "type": "multimerge" }`.

### Patch Changes

- 05416ac: `new Expr("frame + 1").mul(2)` is `(frame + 1) * 2`: an expression made with the `Expr` constructor is bracketed when it is an operand, as one made with `expr` is. A preview session's awaited `seek()` settles when a subscriber disposes the session during it. `whenReady()` resolves with the retry's outcome when `onError` starts another load, and waits for the replacement worker's first frame after `attach()` is called again.
- 8124482: Times that land on a frame boundary now land on that frame instead of a hair off it. A `tween` or `progress` timed in seconds or milliseconds ends on the frame it is timed for, a looped clip restarts on its first frame at each cycle boundary, a clip that plays its template to the end stops after the template's last frame at any frame rate, an identity `time_remap` no longer changes a nested clip's frame, and nested clips at related rates like 29.97 and 59.94 fps keep whole frames. The TypeScript builder's `durationSeconds` no longer adds a frame when seconds times fps rounds a hair past a whole frame. The node reference now says that `time_remap`'s `loop_end` is excluded from the loop, as it always was.
- ee44b04: A boolean param takes a comparison such as `frame.gte(108)` in the SDK, as it does `"=frame >= 108"` in JSON. `NodeOutputName` and `NodeOutputPortKind` keep the named outputs of every node kind when given a union of kinds, so `"depth"` is a `NodeOutputName`. A template whose `build` returns a bare node id is typed as fitting a raster or a scene input, where it was a raster. A template can name a shader its root registers: the missing-shader check runs when the root is serialised. When an `onError` handler calls `session.attach(host)` after a failed start or a worker crash, the new worker takes engine calls.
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

- Updated dependencies [49e4e82]
  - @lumiscia/lumen-types@0.7.0-beta.1

## 0.7.0-beta.0

### Minor Changes

- 791d61e: A composition can define a WGSL shader once in a top-level `shaders` map and use it from any `wgsl_shader` node, in the root or any template, as `shader:<name>`; an expression may pick between names, such as `=if(frame < 120, 'shader:grain', 'shader:halftone')`. Each entry, and each distinct inline source, is checked once when the composition loads, so a broken shader is one error, at `/shaders/<name>` or at the first node holding it, listing every node that uses it. Rendering finds each node's shader by a handle instead of copying and hashing its source every frame, so existing compositions that repeat an inline source get the faster bind too. In the SDK, `wgslShader({ name, shader, uniforms })` makes nodes that emit `shader:<name>` and registers the source in `shaders` once, including through templates.

  ```ts
  const grain = wgslShader({ name: "grain", uniforms: { amount: "f32" }, shader: grainSource });
  composition.addNode(grain.node({ amount: 0.3 })); // params.shader is "shader:grain"
  ```

- 0e272ad: `timeline: { duration_frames }` is now `timeline: { durationFrames }` in the builder: `new Composition({ timeline: { durationFrames: 90 } })` takes its length in frames under a camelCase name, beside `durationSeconds`, and `TimelineInput` says so. The composition JSON keeps `timeline.duration_frames`, so `toJSON()` and the `LumenComposition` type are unchanged.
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

- ba22c38: `text_width(node(id))` and `text_height(node(id))` measure a `text_2d` node as well as a `text` node, so a box or rule can be sized to a `text_2d` by reference. The string forms take the text's `line_height` in pixels as an eighth argument, after `letter_spacing`, where 0 is 1.2 × the font size, so `=text_height('Two lines\nof text', 40, 0, 'Inter', 400, 'normal', 0, 60)` measures lines 60 pixels apart. `textWidth` and `textHeight` in `@lumiscia/lumen-shared` take the same argument.
- 7c97d81: `text_width` and `text_height` take a string's `font_weight`, `font_style` and `letter_spacing` as optional arguments after `font_family`, and measure the face, variation axes and spacing a `text` node with the same params draws, so `=text_width('Sale', 64, 0, 'Inter', 900, 'italic')` measures bold italic Inter instead of the regular face. A `font_style` other than `'normal'`, `'italic'` or `'oblique'` is an error. `textWidth` and `textHeight` in `@lumiscia/lumen-shared` take the same arguments. `text_width(node(id))` still measures a text node with all its params, `font_features` included.
- 9ef7811: A node kind can name outputs beside its default `output`, and a connection reads one with `from_port`. `render_3d` names `color`, `depth` and `normal`: one `render_3d` draws every output something reads in one walk of the scene, so colour and depth no longer take two nodes, and a `from_port` the source doesn't have fails with `connection.invalid_from_port`, naming the outputs it has. An omitted `from_port` reads `output` as before. Definitions list each kind's outputs under `x-lumen-outputs`, and `@lumiscia/lumen-types` exports `nodeNamedOutputs`, each kind's outputs beside `output`. In the SDK, a node value or `addNode` reference of a kind that names outputs has an `out` holding each of them, typed so a port takes only an output of the kind it reads; `out` never reaches the composition's JSON:

  ```ts
  const render = n.render_3d({ scene, depth_near: 3, depth_far: 20 });
  n.merge({ base: render.out.color, mask: render.out.depth, mask_mode: "luma" });
  const { normal } = composition.addNode(render).out;
  ```

- d8bd61e: The params that only ever took a solid colour now take a plain colour instead of a paint: `shadow`'s `color`, `halftone`'s and `ordered_dither`'s `ink` and `paper`, `chroma_key`'s `key_color`, `glow`'s `tint`, a `shadow_2d` shadow's `color`, `material_3d`'s and `light_3d`'s `color`, `render_3d`'s `fog_color` and `instance_3d`'s `tint`. They accept the same values as before (`[r, g, b]`, `[r, g, b, a]`, `#rrggbb`, `#rrggbbaa` and a colour expression) and render the same. A gradient there is now an invalid type that `check` reports at the param, as for any other colour, where the 2D ones used to pass `check` and fail only when the frame rendered. The schema and the TypeScript types say so: these params are `ExpressionValue<Color>`, not `ExpressionValue<Paint>`. A literal one can also be read by another node's expression with `node(id, "param")`.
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

- 65259e0: `keyframes` has a `smooth` easing: the curve passes through every key with continuous speed, taking each key's slope from its neighbours, so a path through a few keys no longer kinks at each one. It works for numbers, vec2, vec3 and colours, doesn't overshoot between keys, and mixes with other easings. The SDK's `sampledKeys` samples a function every few frames into a `smooth` track instead of one key per frame.

  ```ts
  sampledKeys((f) => [Math.sin(f / 20) * 100, Math.cos(f / 20) * 100], {
    start: 0,
    end: 120,
    step: 5,
  });
  // =keyframes(frame, 'smooth', key(0, vec2(0, 100)), key(5, vec2(24.7404, 96.89124)), ...)
  ```

- e175ae8: `wgslShader(...).node()` takes the node's inputs after its uniforms, typed from the `wgsl_shader` node's ports, so a named shader keeps its registration when it reads a source. Spreading its `params` into `n.wgsl_shader` still loses the registration, so pass the inputs here instead:

  ```ts
  const tint = wgslShader({ name: "tint", uniforms: { amount: "f32" }, shader });
  composition.addOutput(tint.node({ amount: 0.5 }, { source: n.background({ paint: "#ff0000" }) }));
  ```

- 5278620: A `wgsl_shader` uniform field can be a fixed-size array, `array<vec3<f32>, N>` or `array<vec4<f32>, N>`, so a shader can loop over a list of boxes, bars or markers instead of declaring one field per item. Its value is a list of at most `N` elements, each a list of components, a `#rrggbb` colour or an `=expression`, and elements left out are zero. WGSL's uniform layout gives array elements a 16-byte stride, so only `vec3` and `vec4` elements are accepted; an array of scalars or `vec2` fails with a message to pack them into a `vec4`. In the SDK, `WgslUniformType` takes the array form and `.node()` checks each element against its type:

  ```ts
  const boxes = wgslShader({ uniforms: { boxes: "array<vec4<f32>, 4>" }, shader });
  boxes.node({ boxes: [[1, 0, 0, 1], "#00ff00", [frame.div(30), 0, 1, 1]] });
  ```

### Patch Changes

- d38dccb: Bundles that use the composition builder are much smaller. `@lumiscia/lumen-shared` no longer pulls in the documentation of every expression builtin, and the four packages declare `"sideEffects": false`, so a bundler can drop the node tables nothing imports. A bundle of `Composition`, `nodes` and `frame` went from 185,135 to 14,397 bytes minified with esbuild.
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

- 0b4d4bc: **An audio track's or clip's level is `gain` in the document, as it is in the builder.** The JSON key was `volume` while `addAudio({ gain })` wrote it, so a hand-written `"gain"` was ignored and the clip played at full level. Audio tracks, clips and the `audio` object now reject keys they do not list, like the rest of the document, so a leftover `volume` (or any other stray key) is an error naming its path, such as `audio.clips[0].volume: unknown field`. `name` stays accepted on tracks and clips. Error messages and JSON pointers say `gain` too: `audio.tracks[0].gain: must be at least 0`.

  Before:

  ```json
  {
    "audio": {
      "tracks": [{ "id": "music", "volume": 0.5 }],
      "clips": [
        {
          "id": "a",
          "source_id": "music.mp3",
          "track_id": "music",
          "start_ms": 0,
          "duration_ms": 4000,
          "volume": "=tween(0, 1, 60, 15)"
        }
      ]
    }
  }
  ```

  After:

  ```json
  {
    "audio": {
      "tracks": [{ "id": "music", "gain": 0.5 }],
      "clips": [
        {
          "id": "a",
          "source_id": "music.mp3",
          "track_id": "music",
          "start_ms": 0,
          "duration_ms": 4000,
          "gain": "=tween(0, 1, 60, 15)"
        }
      ]
    }
  }
  ```

  `addAudio` and `addAudioTrack` keep taking `gain`; they now write `gain`. In a connection, `from_port` may be left out: it defaults to `output`, the only output any node has, and the schema no longer lists it as required.

- 811741d: **`addAudio` names the unit of its times, and a timeline takes one length.** Audio clip options were `start`, `duration`, `offset`, `fadeIn` and `fadeOut`, in seconds, next to visual clip nodes whose `start` and `duration` are frames. They are now `startSeconds`, `durationSeconds`, `offsetSeconds`, `fadeInSeconds` and `fadeOutSeconds`. The JSON they write (`start_ms` and the rest) is unchanged.

  Before:

  ```ts
  composition.addAudio({
    source: "music.mp3",
    start: 2,
    duration: 10,
    offset: 1.5,
    fadeIn: 1,
    fadeOut: 0.5,
  });
  ```

  After:

  ```ts
  composition.addAudio({
    source: "music.mp3",
    startSeconds: 2,
    durationSeconds: 10,
    offsetSeconds: 1.5,
    fadeInSeconds: 1,
    fadeOutSeconds: 0.5,
  });
  ```

  `timeline` takes `duration_frames` or `durationSeconds`, not both. TypeScript rejects passing both, and a JavaScript caller that does gets a `TypeError` instead of the seconds silently winning.

  ```ts
  new Composition({ timeline: { durationSeconds: 3 } });
  new Composition({ timeline: { duration_frames: 90 } });
  new Composition({ timeline: { duration_frames: 90, durationSeconds: 3 } }); // type error, throws
  ```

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

- c657075: Expressions can write numbers as text with a fixed number of decimals and padding, and join text from parts, so a frame counter, timecode or coordinate readout follows the frame.

  `format(value, decimals?, width?, fill?)` gives `decimals` digits after the point (default 0), then pads on the left with the one-character `fill` (default a space) to `width` characters (default 0). Halves round away from zero on the number as written, so `format(2.5)` is `"3"`, `format(-2.5)` is `"-3"`, `format(0.125, 2)` is `"0.13"` and `format(1.005, 2)` is `"1.01"`; a result that rounds to zero never prints a minus. With a `"0"` fill the sign stays first: `format(-5, 0, 4, "0")` is `"-005"`. `value` must be finite, `decimals` a whole number from 0 to 20 and `width` one from 0 to 64. `concat(a, b, ...)` joins strings and numbers, with numbers shown as a text param shows them (`concat("f ", frame / 7)` reads like `=frame / 7`); vec2, vec3 and colour parts are errors. `+` stays numeric.

  ```json
  {
    "type": "text",
    "params": { "content": "=concat('frame ', format(frame, 0, 4, '0'), ' / 1200')" }
  }
  ```

  ```ts
  c.addNode({
    type: "text",
    params: { content: concat("frame ", format(frame, 0, 4, "0"), " / 1200") },
  });
  ```

  In the TypeScript builder, `format` and `concat` are `Expr<string>`, and a text node's `content` and a span's `text` take `Expr<number>` as well, so `content: round(frame.mul(3.7))` type-checks.

  `format` and `concat` are now reserved names: a composition function or parameter called either needs another name.

- dd03a5c: `expr` can be used as a template tag. ``expr<Vec2>`vec2(0, ${lift})` `` lowers each interpolated value the way builtin arguments are lowered, so built expressions, numbers, strings and tuples go in without stripping a leading `=` by hand. Raw expressions are bracketed where they meet an operator.
- d94ba0e: Expressions gain typed conditions. `Expr` has `gt`, `gte`, `lt`, `lte`, `eq` and `neq`, which evaluate to `Expr<boolean>`, and `and`, `or` and `not` on booleans. `when(condition, then, otherwise)` builds `if(..)` for numbers, vec2 and vec3 values, colours and strings, and `node(id, 'property')` reads another node's param.
- cf41f99: **Expression helpers show their documentation and argument names on hover.** `abs`, `clamp`, `tween`, `keyframes` and the rest are now generated as one documented function per builtin from the engine's table, instead of being derived from it with conditional types. Hovering a helper shows the table's description and its real parameter names; before, an editor showed `args_0`.

  Before, hovering `smoothstep` showed `(args_0: Num, args_1: Num, args_2: Num) => Expr<number>` and no description. After:

  ```ts
  /** Hermite smoothing of `x` between two edges. */
  function smoothstep(edge0: Num, edge1: Num, x: Num): Expr<number>;
  ```

  Every call that type-checked before still does, with the same result type, with one loss: an optional argument can be skipped with an explicit `undefined` before a later one, as in `spring(0, undefined, 20)`, without a type error. It still throws at run time, as it did.

  The helper types `Builtins`, `CamelCase`, `Interpolate`, `Tween`, `MakeKey` and `Keyframes` are no longer exported; their overloads are part of the functions. `expressionBuiltins` in `@lumiscia/lumen-types` says `"same"` instead of `"any"` for the arguments of `lerp`, `tween` and `key` that must share one type, and for the return of `lerp` and `tween`. The engine accepts and evaluates the same expressions.

- dc06fed: `instance_3d` draws its input scene `count` times, from 0 to 100000, sharing the input's meshes, textures, materials and skinned models' joint matrices on the GPU instead of repeating a node for each copy. Each copy is placed by `position`, `rotation` and `scale`, which are evaluated once per copy, and two new expression globals say which copy that is: `instance` is its index from 0 and `instance_count` is `count`, so one node lays out a grid, a ring or a path (`path_point(d, instance / instance_count)`) without separate layout modes. They are only readable in this node's `position`, `rotation` and `scale`, and reading them elsewhere fails like `glyph` does outside a text node's `glyph_*` params. In the TypeScript SDK they are `instance` and `instanceCount`, exported with `frame` and `time`.

  Only the input's objects are copied. Its lights and camera appear once, placed as without the node. Every copy of a skinned model plays the same clip at the same time, and shadows, fog and the environment treat copies like any other object. An `instance_3d` may hold another, up to 8 deep, with their counts multiplied. A scene draws at most 100000 objects in all, counting every copy's objects, and one that would draw more, or more vertices than fit one draw, fails the render naming the node before anything is copied. `count` 0 leaves the scene out entirely. A node whose params don't read `frame` or `time`, or another node, stays static when its input is, so its `render_3d` is kept across frames. The names `instance` and `instance_count` are now reserved, so a composition function can't use them as parameter names.

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "shape_3d",
        "params": { "size": [0.6, 0.6, 0.6], "position": [0, 0.3, 0] }
      },
      {
        "id": 2,
        "type": "instance_3d",
        "params": {
          "count": 100,
          "position": "=vec3(instance % 10 * 1.5 - 6.75, 0, floor(instance / 10) * 1.5 - 6.75)"
        }
      },
      { "id": 3, "type": "render_3d" },
      { "id": 4, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 2, "to_port": "scene" },
      { "from_node": 2, "to_node": 3, "to_port": "scene" },
      { "from_node": 3, "to_node": 4, "to_port": "source" }
    ]
  }
  ```

- fe146b5: **Breaking:** `lumenSchemaVersion` is now the Lumen `major.minor` a composition was written for, `"0.6"` for the 0.6 line, instead of the frozen `"0.1.0"`. An engine reads only its own line: it accepts its `major.minor` or a full `major.minor.patch` of that line (`"0.6.3"`), and rejects everything else, including today's `"0.1.0"`, with `document.schema_version`:

  ```
  this composition declares schema version 0.1.0; this engine reads 0.6, so it was written for a different Lumen version
  ```

  Every stored composition that declares `"lumenSchemaVersion": "0.1.0"` must change it to `"0.6"`. A composition that leaves the field out is still read as the engine's own version. 0.x minor releases are breaking, so there is no migration between lines.

  `Composition.toJSON()` in the SDK always writes the current version, so compositions built with the SDK need no change, and the `lumenSchemaVersion` option of `Composition` is removed. `@lumiscia/lumen-types` exports `lumenSchemaVersion` (`"0.6"`), `lumen_engine::SCHEMA_VERSION` is the Rust side, and the JSON schema constrains the property to `^0\.6(\.[0-9]+)?$`. `just set-schema-version <major.minor>` moves the engine constant, the tracked fixtures and docs, and the generated output together.

- ac4bc51: Compositions can be built as nested node values. `nodes` has one function per node kind, named after its `type`, that takes the node's params and input ports by name in one object and returns the `NodeInput` `addNode` takes, without adding anything. A port takes a node value as well as a node, and `composition.addOutput(source)` adds a `media_output` reading it. A value is added when a node reading it is, after its own inputs, so it gets the ids and JSON the same `addNode` calls would; the same object read twice is one node with two readers, and a value mutated into a cycle is an error. Ports keep their kinds: a scene value in a raster port, or a raster in `render_3d`'s `scene`, doesn't compile.

  ```ts
  import { Composition, nodes as n } from "@lumiscia/lumen-sdk";

  const scene = n.merge_3d({
    objects: [n.camera_3d({ position: [0, 1, 6] }), n.shape_3d({ shape: "torus" })],
  });
  const composition = new Composition().addOutput(
    n.raster_multimerge({
      layers: [
        n.render_3d({ scene, tone_mapping: "agx" }),
        n.glow({ glow_only: true, radius: 46, source: n.render_3d({ scene, exposure: -1 }) }),
      ],
    }),
  );
  ```

  `defineComposition`'s `build` may return a node value, and a `clip()` nests in one like any other node. `addNode` takes node values in its `inputs` too, and values may read nodes `addNode` returned.

  `@lumiscia/lumen-types` adds `nodeInputPorts`, each kind's input ports with their kind and whether they take a list, and `NodeParamPortNameClash`, which is `never`: the generated types stop compiling if a kind ever gives a param and an input port the same name.

  `addNode` itself still adds a node every time it is called. A failed `addNode` leaves the composition as it was, nested values included.

- 49b2878: Node inputs and outputs have a kind, `raster` or `scene`, so a scene can't be wired where a raster goes or the reverse. A connection joining a node's output to an input of another kind fails validation with `connection.wrong_kind`, naming both nodes, the input and the two kinds, and its diagnostic points at the connection. The generated definitions give each port's and output's kind as `raster` or `scene`, where they said `raster_frame`, and list the kinds as `x-lumen-portKinds`; `NodePortKind` is `"raster" | "scene"`, and `NodeOutputKind` and `NodeInputPortKind` give a node kind's output and an input's kind. In the SDK, `addNode` inputs and `connect` only take nodes whose `type` outputs what the port takes. `NodeReference<"scene">` or `NodeReference<"raster">` is a node for a port of that kind, and a plain `NodeReference` is any node; a bare id isn't checked.
- 3ab8aa0: Params can now hold three numbers, written `[x, y, z]` in JSON or as an expression, ready for the 3D nodes' `position`, `rotation` and `scale`. Expressions gain `vec3(x, y, z)`, and vec3 values work like vec2 values: they add and subtract with each other, multiply and divide componentwise or by a number on either side, negate, and interpolate in `lerp`, `tween` and `keyframes`, e.g. `"=tween(vec3(0, 0, -400), vec3(0, 0, 0), 0, 24, 'out_expo') + vec3(0, 10 * sin(time), 0)"`. Mixing a vec3 with a vec2 is an error. Template props can be declared `"type": "vec3"`, and a `wgsl_shader` vec3 uniform takes a vec3 expression. In `@lumiscia/lumen-shared` the helper is `vec3`, which returns an `Expr<Vec3Value>` that TypeScript keeps apart from colour expressions, so a vec3 can't reach a colour param or share a `lerp` or keyframe track with a colour. `prop.vec3(..)` declares a prop, and params and prop defaults take a plain `Vec3` tuple `[x, y, z]`. A three-number tuple passed to a helper still means `rgb(..)`, so write `vec3(x, y, z)` there. `vec3` is now a reserved name, so composition functions and their parameters can't use it.

### Patch Changes

- d09b553: Documentation for 3D. The `lumen-sdk`, `lumen-shared` and `lumen-preview` READMEs link to the new 3D guide, and `lumen-shared`'s shows a scene. The descriptions of a 3D material's `color` and `shadow_catcher` params, which `lumen-types` carries as doc comments and `lumen-bindings` as node metadata, now say that only an image plane has a raster to multiply by `color` or to count in `shadow_catcher`. Nothing about how a composition renders changes.
- e716303: `fn()` now rejects a signature the engine would reject, such as `1bad(x)` or `f(x + y)`, when you call it instead of when the composition renders. The function name and each parameter must be an identifier: a letter or `_`, then letters, digits or `_`.

  `uploadMedia` no longer throws when it cannot tell a file's content type. It sends `application/octet-stream`, which hosts accept because they read the file's bytes to tell what it is. It also names `.ttf`, `.otf`, `.woff`, `.woff2`, `.hdr`, `.exr`, `.cube` and `.gltf` files by their extension.

  `RenderOptions.idempotencyKey` is documented as honoured only by the hosted API; `lumen-server` ignores it.

- cd82e6d: A node whose expressions can't change from frame to frame is kept across frames like one with literal params. `"=vec3(0, 0, 520)"` or `"=max(0.9, 0.5)"` no longer redraws its node, and everything downstream, on every frame. An expression counts as changing when it reads `frame` or `time`, calls `progress` or `tween`, or reads another node, a template prop or measured text, as an `instance_3d` already counted.

  `vec2(..)` and `vec3(..)` of plain numbers are written to a node's params as the literal `[x, y]` or `[x, y, z]`. They are still expressions, so `vec2(1, 2).add(..)` works and `String(vec2(1, 2))` is `"=vec2(1, 2)"`.

  A number written in a composition's JSON is now read exactly, so `[0.9999999999999999, 0]` compares equal to `vec2(0.9999999999999999, 0)` as it does when the vector is written as an expression.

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

- @lumiscia/lumen-types@0.6.0-beta.4

## 0.6.0-beta.3

### Minor Changes

- 0b4d4bc: **An audio track's or clip's level is `gain` in the document, as it is in the builder.** The JSON key was `volume` while `addAudio({ gain })` wrote it, so a hand-written `"gain"` was ignored and the clip played at full level. Audio tracks, clips and the `audio` object now reject keys they do not list, like the rest of the document, so a leftover `volume` (or any other stray key) is an error naming its path, such as `audio.clips[0].volume: unknown field`. `name` stays accepted on tracks and clips. Error messages and JSON pointers say `gain` too: `audio.tracks[0].gain: must be at least 0`.

  Before:

  ```json
  {
    "audio": {
      "tracks": [{ "id": "music", "volume": 0.5 }],
      "clips": [
        {
          "id": "a",
          "source_id": "music.mp3",
          "track_id": "music",
          "start_ms": 0,
          "duration_ms": 4000,
          "volume": "=tween(0, 1, 60, 15)"
        }
      ]
    }
  }
  ```

  After:

  ```json
  {
    "audio": {
      "tracks": [{ "id": "music", "gain": 0.5 }],
      "clips": [
        {
          "id": "a",
          "source_id": "music.mp3",
          "track_id": "music",
          "start_ms": 0,
          "duration_ms": 4000,
          "gain": "=tween(0, 1, 60, 15)"
        }
      ]
    }
  }
  ```

  `addAudio` and `addAudioTrack` keep taking `gain`; they now write `gain`. In a connection, `from_port` may be left out: it defaults to `output`, the only output any node has, and the schema no longer lists it as required.

- 811741d: **`addAudio` names the unit of its times, and a timeline takes one length.** Audio clip options were `start`, `duration`, `offset`, `fadeIn` and `fadeOut`, in seconds, next to visual clip nodes whose `start` and `duration` are frames. They are now `startSeconds`, `durationSeconds`, `offsetSeconds`, `fadeInSeconds` and `fadeOutSeconds`. The JSON they write (`start_ms` and the rest) is unchanged.

  Before:

  ```ts
  composition.addAudio({
    source: "music.mp3",
    start: 2,
    duration: 10,
    offset: 1.5,
    fadeIn: 1,
    fadeOut: 0.5,
  });
  ```

  After:

  ```ts
  composition.addAudio({
    source: "music.mp3",
    startSeconds: 2,
    durationSeconds: 10,
    offsetSeconds: 1.5,
    fadeInSeconds: 1,
    fadeOutSeconds: 0.5,
  });
  ```

  `timeline` takes `duration_frames` or `durationSeconds`, not both. TypeScript rejects passing both, and a JavaScript caller that does gets a `TypeError` instead of the seconds silently winning.

  ```ts
  new Composition({ timeline: { durationSeconds: 3 } });
  new Composition({ timeline: { duration_frames: 90 } });
  new Composition({ timeline: { duration_frames: 90, durationSeconds: 3 } }); // type error, throws
  ```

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

- cf41f99: **Expression helpers show their documentation and argument names on hover.** `abs`, `clamp`, `tween`, `keyframes` and the rest are now generated as one documented function per builtin from the engine's table, instead of being derived from it with conditional types. Hovering a helper shows the table's description and its real parameter names; before, an editor showed `args_0`.

  Before, hovering `smoothstep` showed `(args_0: Num, args_1: Num, args_2: Num) => Expr<number>` and no description. After:

  ```ts
  /** Hermite smoothing of `x` between two edges. */
  function smoothstep(edge0: Num, edge1: Num, x: Num): Expr<number>;
  ```

  Every call that type-checked before still does, with the same result type, with one loss: an optional argument can be skipped with an explicit `undefined` before a later one, as in `spring(0, undefined, 20)`, without a type error. It still throws at run time, as it did.

  The helper types `Builtins`, `CamelCase`, `Interpolate`, `Tween`, `MakeKey` and `Keyframes` are no longer exported; their overloads are part of the functions. `expressionBuiltins` in `@lumiscia/lumen-types` says `"same"` instead of `"any"` for the arguments of `lerp`, `tween` and `key` that must share one type, and for the return of `lerp` and `tween`. The engine accepts and evaluates the same expressions.

### Patch Changes

- e716303: `fn()` now rejects a signature the engine would reject, such as `1bad(x)` or `f(x + y)`, when you call it instead of when the composition renders. The function name and each parameter must be an identifier: a letter or `_`, then letters, digits or `_`.

  `uploadMedia` no longer throws when it cannot tell a file's content type. It sends `application/octet-stream`, which hosts accept because they read the file's bytes to tell what it is. It also names `.ttf`, `.otf`, `.woff`, `.woff2`, `.hdr`, `.exr`, `.cube` and `.gltf` files by their extension.

  `RenderOptions.idempotencyKey` is documented as honoured only by the hosted API; `lumen-server` ignores it.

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

- cd82e6d: A node whose expressions can't change from frame to frame is kept across frames like one with literal params. `"=vec3(0, 0, 520)"` or `"=max(0.9, 0.5)"` no longer redraws its node, and everything downstream, on every frame. An expression counts as changing when it reads `frame` or `time`, calls `progress` or `tween`, or reads another node, a template prop or measured text, as an `instance_3d` already counted.

  `vec2(..)` and `vec3(..)` of plain numbers are written to a node's params as the literal `[x, y]` or `[x, y, z]`. They are still expressions, so `vec2(1, 2).add(..)` works and `String(vec2(1, 2))` is `"=vec2(1, 2)"`.

  A number written in a composition's JSON is now read exactly, so `[0.9999999999999999, 0]` compares equal to `vec2(0.9999999999999999, 0)` as it does when the vector is written as an expression.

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

- c657075: Expressions can write numbers as text with a fixed number of decimals and padding, and join text from parts, so a frame counter, timecode or coordinate readout follows the frame.

  `format(value, decimals?, width?, fill?)` gives `decimals` digits after the point (default 0), then pads on the left with the one-character `fill` (default a space) to `width` characters (default 0). Halves round away from zero on the number as written, so `format(2.5)` is `"3"`, `format(-2.5)` is `"-3"`, `format(0.125, 2)` is `"0.13"` and `format(1.005, 2)` is `"1.01"`; a result that rounds to zero never prints a minus. With a `"0"` fill the sign stays first: `format(-5, 0, 4, "0")` is `"-005"`. `value` must be finite, `decimals` a whole number from 0 to 20 and `width` one from 0 to 64. `concat(a, b, ...)` joins strings and numbers, with numbers shown as a text param shows them (`concat("f ", frame / 7)` reads like `=frame / 7`); vec2, vec3 and colour parts are errors. `+` stays numeric.

  ```json
  {
    "type": "text",
    "params": { "content": "=concat('frame ', format(frame, 0, 4, '0'), ' / 1200')" }
  }
  ```

  ```ts
  c.addNode({
    type: "text",
    params: { content: concat("frame ", format(frame, 0, 4, "0"), " / 1200") },
  });
  ```

  In the TypeScript builder, `format` and `concat` are `Expr<string>`, and a text node's `content` and a span's `text` take `Expr<number>` as well, so `content: round(frame.mul(3.7))` type-checks.

  `format` and `concat` are now reserved names: a composition function or parameter called either needs another name.

- dd03a5c: `expr` can be used as a template tag. ``expr<Vec2>`vec2(0, ${lift})` `` lowers each interpolated value the way builtin arguments are lowered, so built expressions, numbers, strings and tuples go in without stripping a leading `=` by hand. Raw expressions are bracketed where they meet an operator.
- d94ba0e: Expressions gain typed conditions. `Expr` has `gt`, `gte`, `lt`, `lte`, `eq` and `neq`, which evaluate to `Expr<boolean>`, and `and`, `or` and `not` on booleans. `when(condition, then, otherwise)` builds `if(..)` for numbers, vec2 and vec3 values, colours and strings, and `node(id, 'property')` reads another node's param.
- dc06fed: `instance_3d` draws its input scene `count` times, from 0 to 100000, sharing the input's meshes, textures, materials and skinned models' joint matrices on the GPU instead of repeating a node for each copy. Each copy is placed by `position`, `rotation` and `scale`, which are evaluated once per copy, and two new expression globals say which copy that is: `instance` is its index from 0 and `instance_count` is `count`, so one node lays out a grid, a ring or a path (`path_point(d, instance / instance_count)`) without separate layout modes. They are only readable in this node's `position`, `rotation` and `scale`, and reading them elsewhere fails like `glyph` does outside a text node's `glyph_*` params. In the TypeScript SDK they are `instance` and `instanceCount`, exported with `frame` and `time`.

  Only the input's objects are copied. Its lights and camera appear once, placed as without the node. Every copy of a skinned model plays the same clip at the same time, and shadows, fog and the environment treat copies like any other object. An `instance_3d` may hold another, up to 8 deep, with their counts multiplied. A scene draws at most 100000 objects in all, counting every copy's objects, and one that would draw more, or more vertices than fit one draw, fails the render naming the node before anything is copied. `count` 0 leaves the scene out entirely. A node whose params don't read `frame` or `time`, or another node, stays static when its input is, so its `render_3d` is kept across frames. The names `instance` and `instance_count` are now reserved, so a composition function can't use them as parameter names.

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "shape_3d",
        "params": { "size": [0.6, 0.6, 0.6], "position": [0, 0.3, 0] }
      },
      {
        "id": 2,
        "type": "instance_3d",
        "params": {
          "count": 100,
          "position": "=vec3(instance % 10 * 1.5 - 6.75, 0, floor(instance / 10) * 1.5 - 6.75)"
        }
      },
      { "id": 3, "type": "render_3d" },
      { "id": 4, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 2, "to_port": "scene" },
      { "from_node": 2, "to_node": 3, "to_port": "scene" },
      { "from_node": 3, "to_node": 4, "to_port": "source" }
    ]
  }
  ```

- fe146b5: **Breaking:** `lumenSchemaVersion` is now the Lumen `major.minor` a composition was written for, `"0.6"` for the 0.6 line, instead of the frozen `"0.1.0"`. An engine reads only its own line: it accepts its `major.minor` or a full `major.minor.patch` of that line (`"0.6.3"`), and rejects everything else, including today's `"0.1.0"`, with `document.schema_version`:

  ```
  this composition declares schema version 0.1.0; this engine reads 0.6, so it was written for a different Lumen version
  ```

  Every stored composition that declares `"lumenSchemaVersion": "0.1.0"` must change it to `"0.6"`. A composition that leaves the field out is still read as the engine's own version. 0.x minor releases are breaking, so there is no migration between lines.

  `Composition.toJSON()` in the SDK always writes the current version, so compositions built with the SDK need no change, and the `lumenSchemaVersion` option of `Composition` is removed. `@lumiscia/lumen-types` exports `lumenSchemaVersion` (`"0.6"`), `lumen_engine::SCHEMA_VERSION` is the Rust side, and the JSON schema constrains the property to `^0\.6(\.[0-9]+)?$`. `just set-schema-version <major.minor>` moves the engine constant, the tracked fixtures and docs, and the generated output together.

- ac4bc51: Compositions can be built as nested node values. `nodes` has one function per node kind, named after its `type`, that takes the node's params and input ports by name in one object and returns the `NodeInput` `addNode` takes, without adding anything. A port takes a node value as well as a node, and `composition.addOutput(source)` adds a `media_output` reading it. A value is added when a node reading it is, after its own inputs, so it gets the ids and JSON the same `addNode` calls would; the same object read twice is one node with two readers, and a value mutated into a cycle is an error. Ports keep their kinds: a scene value in a raster port, or a raster in `render_3d`'s `scene`, doesn't compile.

  ```ts
  import { Composition, nodes as n } from "@lumiscia/lumen-sdk";

  const scene = n.merge_3d({
    objects: [n.camera_3d({ position: [0, 1, 6] }), n.shape_3d({ shape: "torus" })],
  });
  const composition = new Composition().addOutput(
    n.raster_multimerge({
      layers: [
        n.render_3d({ scene, tone_mapping: "agx" }),
        n.glow({ glow_only: true, radius: 46, source: n.render_3d({ scene, exposure: -1 }) }),
      ],
    }),
  );
  ```

  `defineComposition`'s `build` may return a node value, and a `clip()` nests in one like any other node. `addNode` takes node values in its `inputs` too, and values may read nodes `addNode` returned.

  `@lumiscia/lumen-types` adds `nodeInputPorts`, each kind's input ports with their kind and whether they take a list, and `NodeParamPortNameClash`, which is `never`: the generated types stop compiling if a kind ever gives a param and an input port the same name.

  `addNode` itself still adds a node every time it is called. A failed `addNode` leaves the composition as it was, nested values included.

- 49b2878: Node inputs and outputs have a kind, `raster` or `scene`, so a scene can't be wired where a raster goes or the reverse. A connection joining a node's output to an input of another kind fails validation with `connection.wrong_kind`, naming both nodes, the input and the two kinds, and its diagnostic points at the connection. The generated definitions give each port's and output's kind as `raster` or `scene`, where they said `raster_frame`, and list the kinds as `x-lumen-portKinds`; `NodePortKind` is `"raster" | "scene"`, and `NodeOutputKind` and `NodeInputPortKind` give a node kind's output and an input's kind. In the SDK, `addNode` inputs and `connect` only take nodes whose `type` outputs what the port takes. `NodeReference<"scene">` or `NodeReference<"raster">` is a node for a port of that kind, and a plain `NodeReference` is any node; a bare id isn't checked.
- 3ab8aa0: Params can now hold three numbers, written `[x, y, z]` in JSON or as an expression, ready for the 3D nodes' `position`, `rotation` and `scale`. Expressions gain `vec3(x, y, z)`, and vec3 values work like vec2 values: they add and subtract with each other, multiply and divide componentwise or by a number on either side, negate, and interpolate in `lerp`, `tween` and `keyframes`, e.g. `"=tween(vec3(0, 0, -400), vec3(0, 0, 0), 0, 24, 'out_expo') + vec3(0, 10 * sin(time), 0)"`. Mixing a vec3 with a vec2 is an error. Template props can be declared `"type": "vec3"`, and a `wgsl_shader` vec3 uniform takes a vec3 expression. In `@lumiscia/lumen-shared` the helper is `vec3`, which returns an `Expr<Vec3Value>` that TypeScript keeps apart from colour expressions, so a vec3 can't reach a colour param or share a `lerp` or keyframe track with a colour. `prop.vec3(..)` declares a prop, and params and prop defaults take a plain `Vec3` tuple `[x, y, z]`. A three-number tuple passed to a helper still means `rgb(..)`, so write `vec3(x, y, z)` there. `vec3` is now a reserved name, so composition functions and their parameters can't use it.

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

- 6285ab0: Expressions gain the `sine`, `quart`, `quint`, `circ`, `elastic` and `bounce` easing families (`in_`, `out_` and `in_out_` each, e.g. `out_bounce(t)` or `tween(0, 1, 0, 30, 'in_out_elastic')`), and the functions `sign`, `atan2`, `hypot` and `remap`. `@lumiscia/lumen-shared` exports a helper for each.
- Updated dependencies [6285ab0]
- Updated dependencies [87164d8]
  - @lumiscia/lumen-types@0.5.1

## 0.5.0

### Minor Changes

- 08a87a7: Expressions gain `path_point(path_data, t)` and `path_angle(path_data, t)` for moving along a curve, e.g. `"position": "=path_point('M 0 0 C 100 0 100 100 200 100', t)"` with `"rotation": "=path_angle(..)"`. `t` is the fraction of the path's arc length, clamped to `0..=1`, so a steady `t` moves at a steady speed. `path_point` returns a vec2 on the curve; `path_angle` is the direction of travel in degrees clockwise from +x, like `rotation`, and counts whole turns instead of wrapping, so a clockwise circle ends at 360. Moves between contours add no length, and a closed contour's closing segment does. Path data is parsed like a `path` node's `data`, and each path is measured once and cached. In `@lumiscia/lumen-shared` they are `pathPoint` and `pathAngle`.
- 3861bfd: `lerp`, `tween` and `keyframes` interpolate path data, so a `path` node's `data` can morph: `"=lerp('M 0 0 L 100 0 L 50 80 Z', 'M 0 40 L 100 40 L 50 0 Z', ease('in_out_cubic', t))"`, or `"=keyframes(frame, key(0, 'M 0 0 L 100 0 L 50 80 Z'), key(30, 'M 0 40 L 100 40 L 50 0 Z'))"`. The two paths must have the same commands in the same order, with relative and absolute commands told apart and an arc's flags matching, and they interpolate point by point; otherwise the error names the first command that differs. Paths are not resampled to match. The result writes each command out, with numbers at the precision the `path` node draws with, and numbers that both paths share aren't mixed, so they don't jitter. Keys that don't interpolate, a `hold` or two keys at the same time, may switch between paths of any structure. Strings that aren't path data don't interpolate, and the error says which one is malformed. Literal paths are checked when the expression is parsed. In `@lumiscia/lumen-shared`, `lerp`, `tween` and `key` accept strings.
- 8857666: Expressions gain keyframe tracks: `keyframes(t, keys...)` or `keyframes(t, ease, keys...)`, with one `key(at, value, ease?)` per key. Values are numbers, vec2 values or colours, and colours mix premultiplied like `lerp`. A key's `ease` is how the curve leaves it toward the next key, and keys without one use the track's default, which is `'linear'`. Before the first key and after the last the value holds, and two keys at the same `at` jump.

  Easings are now values. An easing is a name such as `'out_expo'`, the new `'hold'`, which keeps the value until the next key and then jumps, or `cubic_bezier(out, in)`, which is CSS `cubic-bezier(out.x, out.y, in.x, in.y)` with `vec2` handles. `tween` takes any easing, and `ease(easing, t)` applies one to progress `t`. In `@lumiscia/lumen-shared`, `ease` is callable as `ease(easing, t)` and still holds the easing names, such as `ease.outExpo`, and `key` and `keyframes` helpers are added.

  **Breaking:** `cubic_bezier(x1, y1, x2, y2, t)` no longer parses. Write `ease(cubic_bezier(vec2(x1, y1), vec2(x2, y2)), t)` instead; the parse error says so. The TS helper changes to `cubicBezier(out, in)` with it. `ease`, `key` and `keyframes` are now reserved names, so composition functions and their parameters can't use them.

- 404f117: Renders pick their quality by preset and their codec by name. Every host defines `draft`, `standard`, `high` and `lossless`, each with settings per FFmpeg encoder, and `render_settings` in a composition gains `codec` (`h264`, `hevc` or `av1`) and `quality` (a preset name), which the `RenderSettings` type and `new Composition({ renderSettings: { codec, quality } })` carry. Templates' render settings are now `TemplateRenderSettings`, without them. Previews ignore both.

  A render with no preset now uses `standard` instead of a 14 Mb/s target. Each codec tries its encoders in order, with one warning for each that won't open: on Linux the Vulkan encoder, then `libx264`, `libx265` or `libsvtav1`, and on macOS VideoToolbox, then the same software encoders. A preset only tries the encoders it has settings for, so `lossless` uses `libx264`, `libx265` or NVENC H.264 and HEVC. `LUMEN_VIDEO_ENCODER` still pins one encoder with no fallback. On `lumen-server`, a preset, codec or pinned encoder this FFmpeg build can't serve is a `422` when the render is requested. An output container that can't hold the codec, such as H.264 in `.webm`, fails when the encoder is created.

  `LUMEN_QUALITY_CONFIG` (and `lumen-server --quality-config`) names a JSON file that sets the default preset and codec, each codec's encoder order, and presets' settings per encoder: `crf`, `qp` or `bitrate`, an encoder `preset`, and raw FFmpeg `options`. It is checked when `lumen-server` starts or `lumen-local` loads it, so an unknown field, codec, encoder or option, or a value outside an option's range, fails then instead of on a render.

  `lumen-local` gains `--quality`, `--codec` and `--quality-config`. `--bitrate`, `--crf`, `--qp` and `--preset` keep their meaning, replacing the preset on every encoder tried, and can't be combined with `--quality`. `--crf`, `--qp` and `--preset` now also work on `libx265` and `libsvtav1`.

  For Rust users of `lumen-engine-ffmpeg`, `QualityConfig` loads and resolves presets into a `VideoEncoderChoice`, which holds the ordered `EncoderCandidate`s a render tries; `EncoderQuality` gains raw `options`, and its `rate_control` is optional, so `EncoderQuality::default()` and `VideoEncoderConfig::cpu_rgba` leave rate control at the encoder's default. `VideoEncoderChoice::resolve` and `check_quality` are gone. In `lumen-server`, `RenderOptions::encoder` and `resolve_encoder` replace `video_encoder` and `quality`, and `Mp4Render::open` takes the choice.

### Patch Changes

- 92b28e3: Every package now has a README, so its npm page describes it.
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

- c1c57b2: `addNode` takes `inputs`, so a node connects to the nodes that feed it where it is added: `addNode({ type: "merge", inputs: { base: background, overlay: title } })`. A variadic port such as `layers` takes an array, `{ layers: [background, image, title] }`. Ports are typed from the node kind, and the new generated `NodeVariadicInputPortName<Kind>` marks the ones that take arrays. The connections are the ordinary ones, in the order written, so the JSON is the same as with `connect`, which stays. `literal(text)` escapes a leading `=` as `==`, and `expr("if(frame > 30, 1, 0)")` wraps raw expression text, such as `if(..)` and `node(..)`, as an `Expr`.

  Breaking: `Composition` loses `setSize`, `setFps`, `setDurationFrames`, `setDurationSeconds`, `setMetadata` and `setAudio`; pass `renderSettings`, `timeline` and `metadata` to the constructor. `connect` loses `fromPort`, which the engine only accepts as `output`. `connect` and `inputs` throw for a node handle from another composition; numeric ids are left to the engine. A failed `addNode` leaves the composition, including its templates, functions and next automatic id, as it was. A composition definition no longer has `.composition`. `moves(base, [{ by, .. }])` emits `by * tween(0, 1, ..)` instead of `tween(0, by, ..)`, with the same value, and `Expr` no longer tracks a kind. `fn` and `addFunction` no longer check names and `wgslShader` no longer checks uniform names or types; the engine rejects function names when the composition loads, and the shader compiler reports bad uniform names and types. A `toJSON` on a plain array in a param, or a non-enumerable one on a plain param object, is no longer called: `{ text: "draft" }` with a hidden `toJSON` returning `{ text: "final" }` now serializes as `draft`. An enumerable `toJSON` on a plain object still runs, and so does one on a class instance or array subclass.

- b6ece6b: Composition errors now name the JSON path, such as `timeline.fps: ...`, and more mistakes fail instead of being ignored. Unknown keys in `timeline` and `render_settings` are errors, including in templates, so a typo like `fpss` no longer falls back to 30 fps. Other unknown keys at the root and in `audio` are still ignored.

  `render_settings.background_color`, which rendering never read, is an error: connect a `background` node instead. `Composition.setBackgroundColor` is gone. Audio clips need whole-number `start_ms` and `duration_ms`, and `source_start_ms` must be a whole number when set; `start_frame`, `duration_frames` and `source_start_seconds` are errors. `schemaVersion` is ignored and the schema no longer types it, `lumenSchemaVersion` must be absent or `0.1.0` in the schema too, and a non-string `$schema` or a `metadata` that isn't an object with a string `name` now fails at load, as it already did in the schema. The builder no longer writes `durationSeconds` into `timeline`. `CompositionBuilder::build` now rejects fps that isn't positive and finite, a zero size or duration, and a prop default of the wrong kind, for the root and templates.

- 6b3a821: `Composition.connect()` takes the target port explicitly instead of defaulting to `input`, which no node has, so a connection without `toPort` no longer builds a composition the engine rejects. Given the target node, `toPort` is typed to its inputs, from the new generated `NodeInputPortName<Kind>` type: `composition.connect(background, merge, { toPort: "base" })` type-checks, and `toPort: "source"` on a `merge` does not. `addNode` now infers the node kind it returns.
- 0003560: Expressions fail earlier and accept more number forms. An unknown variable such as `=frmae + 1` is now rejected when the composition loads instead of failing mid-render, an unknown string escape such as `'\q'` is an error rather than dropping the backslash, and `node(id)` rejects ids above 2^53. Numbers may now use exponents and a leading dot (`1e3`, `1.5e-3`, `.5`), and a number too large to represent is rejected rather than becoming infinity. The SDK's helpers write large and small numbers in exponent form as a result.

  The `linear(a, b, t)` builtin and the SDK's `linear` helper are gone; use `lerp`. `'linear'` stays as an easing name. `x-lumen-expressions` in the schema now lists `forms` (`if` and `node`) and `reserved` names, which `@lumiscia/lumen-types` exports as `expressionForms` and `expressionReservedNames`.

- 8eac30a: Audio has one API, `Composition.addAudio`, with every time in seconds: `composition.addAudio({ source: "music", start: 0.5, duration: 2.5, offset: 1.25, trackId: "music", gain: 0.8 })`. Seconds become the whole milliseconds the composition JSON uses, whatever the composition's fps. A clip's track is declared as a plain track if it isn't one yet, `trackId` defaults to `main`, and clips may overlap. `addAudioTrack({ id, name, muted, solo, gain })` sets a track's mute, solo and gain; call it before the track's first clip. `AudioTrack`, its `addClip`, and the `startMs`, `startSeconds`, `durationMs`, `durationSeconds`, `sourceId`, `sourceStartMs` and `sourceStartSeconds` clip options are gone, as are the builder's overlap check and its `AudioTimelineInput`, `AudioClipInput` and `AudioTrackInput` types. `@lumiscia/lumen-sdk` no longer re-exports `AudioTrack`.
- 7c5ccae: `Composition.addNode` takes typed `Expr` values inside rich text, not just top-level params: span fields in `content`, and the fields of `underline`, `strikethrough` and `highlight` at node and span level (`{ extent: vec2(0, progress(0, 30)) }`). Any nested field that accepts an `=...` string accepts an `Expr` of the matching type, and the new `ExpressionInput<T>` type applies the same mapping to a value built outside `addNode`, such as `ExpressionInput<TextSpan>`.
- fb4c25b: Compositions now fail to load instead of silently rendering something else. These are errors: `params` that isn't an object, unknown keys on nodes and connections (such as `properties` for `params`), duplicate node ids within a graph, repeated audio track or clip ids, audio clips on a track the timeline doesn't declare, and non-finite or negative audio gains. The audio checks also apply to compositions built in Rust. `lumen-server` and WASM parse errors now include the nested cause, such as the bad param inside a template, not just `composition `card``. `AudioTrack.addClip` now gives clips without an id the default `<track id>-clip-<n>`, so clips on different tracks don't collide.

  Media now renders correctly. A canvas-sized `media_in` wired straight to `media_output` writes to external targets, where GPU encodes previously got an empty frame. Media that changes size renders at its own size instead of stretched into the old one. Replacing an image in a `LumenMediaStore` with one of the same size shows the new pixels. Cycling one `media_in` through several same-size images uploads each once instead of on every switch; images no plan is showing are freed, least recently used first, once they exceed 256 MiB.

  For Rust: `MediaTextureKey` loses `frame`, `MediaTextureUpload::key` and `BoundFrame::use_media_texture` take `Option<MediaTextureKey>`, with `None` for video frames, and `GraphValidationError::InvalidAudio` and `MediaError::UnknownAudioTrack` are new. `texture_from_metal` takes an optional drop callback, and `GpuCompositionRenderer` gains `set_media_texture_cache_budget`.

- 37500c3: The text node's `content` takes styled spans as well as a string. Each span's font family, size, weight, style, letter spacing and color override the node's, and anything a span leaves out comes from the node. Span text and every span field can be an `=expression`. String content, including `=expressions`, renders as before. Span decorations parse but are not drawn yet.

  Each span is drawn in its own `color` paint. The new `paint_space` param (`span` by default, or `text`) sets whether a span's own gradient covers just that span or the whole text. The node's `color`, which spans without a color use, always covers the whole text. `paint_supersample` still applies to the whole node.

  The `glyph_*` params can read the new `span` and `span_count` expression globals, so they can target a single span, as in `=if(span == 1, vec2(0, -10 * sin(time * 6 + glyph)), vec2(0, 0))`. `@lumiscia/lumen-shared` exports them as `span` and `spanCount`, and a text node's `content` takes a string `Expr`. `text_width(node(id))` and `text_height(node(id))` measure the spans, and `node(id, "content")` reads span content as its joined text when that text is literal.

  For Rust: `TextParams::content` is now a `TextContent`, and `TextParamsDelegate::content` is now a `TextContentDelegate`, so wrap string content in `TextContentDelegate::Text`. `GpuGlyphInstance` packs a paint index into the upper bits of `mode` (read and set with `render_mode()`, `paint()` and `set_paint()`), and `GpuTextGlobals` no longer has `paint_bounds`, since each paint now carries its own bounds.

### Patch Changes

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

- @lumiscia/lumen-types@0.3.1

## 0.3.0

### Minor Changes

- 3f45d73: The GPU renderer now renders unchanging parts of a composition once and reuses them: a node whose params hold no expression and that reads no media or shader time, fed only by such nodes, is neither bound nor dispatched again on later frames of its plan. Output frames are unchanged. Kept output lives in the plan's own textures, so it counts against the plan cache budget and is dropped with its plan, and recompiles, font loads and texture replacements render it again.

  `memo` now caches. Its `cache_id` and `allow_expressions` params are removed in favour of `key`, an expression evaluated at the frame being rendered: while it gives the same value as on the frame `memo` last rendered, `memo` shows that output and nothing only it reads is bound or dispatched. `"key": "=floor(frame / 4)"` runs a heavy shader on one frame in four, and `"=floor(frame / 2)"` animates on twos. What `memo` holds is the source as rendered on the first frame of each key value that is rendered, so pair it with a `time_remap` to `floor(frame / 4) * 4` when frames may render out of order. The snapshot belongs to the memo node and its time-remap path rather than to a plan, so fractional frames and upstream switches that bind another plan show it too; it is taken again once every plan holding it is evicted, and any edit to the composition drops it, since a key holds output across frames, never across edits. Bounds a `crop` publishes are kept with the pixels. A literal or missing `key` adds nothing to the caching above. From TypeScript, `composition.addNode({ type: "memo", params: { key: floor(frame.div(4)) } })`.

  `GpuCompositionRenderer::cached_pass_count` and `submitted_pass_count` report how many passes were skipped and submitted, and `lumen-local` prints the per-frame averages as `static_cached` and `passes`.

- 076bf72: Text nodes take `glyph_offset`, `glyph_scale`, `glyph_rotation` and `glyph_opacity`, evaluated for every glyph to stagger glyphs, words and lines apart. Inside them, expressions can read the `glyph`, `word` and `line` index of the glyph being drawn and the `glyph_count`, `word_count` and `line_count` of the text, such as `"glyph_opacity": "=tween(0, 1, 10 + glyph * 2, 12)"`; elsewhere those globals are an error. Each glyph scales and turns about the middle of its advance and line, before the text's own transform, and fades before its `opacity`. `@lumiscia/lumen-shared` exports them as `glyph`, `word`, `line`, `glyphCount`, `wordCount` and `lineCount`.
- b0bbf52: Default new compositions to 30 fps in the TypeScript builder, matching the engine, and convert audio `start_frame`/`duration_frames` at the composition's frame rate instead of a fixed 30. Compositions that relied on the old 24 fps builder default now play faster (240 frames last 8 s instead of 10 s); call `setFps(24)` to keep the old timing.
- 1ab946d: Add typed expression helpers that build `=...` expression strings: one helper per expression builtin (`tween`, `vec2`, `rgb`, `spring`, `outExpo`, ...), `ease.*` easing names, `sec`/`ms` units, `hex` colours, the `frame`/`time`/`fps`/`width`/`height` globals, and `.add`/`.sub`/`.mul`/`.div`/`.oneMinus`/`.clamp` with the evaluator's vec2 and colour rules. `fn("rise(start)", ...)` defines a composition function, which `Composition.addFunction` adds to `functions`, and `moves(base, [...])` sums tweens. Node params accept these expressions directly.
- 4e61e7a: `wgsl_shader` now takes up to 16 inputs (`input0..input15` plus a shared `input_sampler`), gives every shader `lumen.time`, `lumen.frame` and `lumen.resolution`, binds typed uniforms by name from the shader's uniform struct, rebuilds its pipeline when the source changes, premultiplies straight-alpha inputs before the shader sees them, and rejects unknown or malformed uniform values and shader bindings above 2 instead of ignoring them.

  Uniforms are set with a `uniforms` object instead of the `bindings` string, which is removed. Each value is a number, an array of 2-4 numbers or `=expression`s, a whole-value `=expression`, or, for `vec3<f32>` and `vec4<f32>` fields, a `#rrggbb` / `#rrggbbaa` colour or a colour expression such as `=rgb(255, 128, 0)`. `wgslShader()` values also take typed `Expr`s from the expression helpers. The schema and the generated `ShaderUniforms` / `ShaderUniformValue` types describe it, and `wgslShader()` in `@lumiscia/lumen-shared` declares the uniform struct in TypeScript and type-checks each field's value.

  The GPU renderer now keeps compiled plans within an estimated memory budget (1 GiB by default, configurable with `GpuCompositionRenderer::set_plan_cache_budget`), dropping least recently used plans instead of keeping one per animated switch or shader combination.

### Patch Changes

- 38a05a8: Prevent explicit and automatically allocated composition node IDs from colliding.
- Updated dependencies [2c68ade]
- Updated dependencies [5726783]
- Updated dependencies [577d694]
- Updated dependencies [d52b7d6]
- Updated dependencies [b314e00]
- Updated dependencies [3f45d73]
- Updated dependencies [076bf72]
- Updated dependencies [2b50b73]
- Updated dependencies [f054aaf]
- Updated dependencies [97f55bf]
- Updated dependencies [1b30cb7]
- Updated dependencies [d658d6c]
- Updated dependencies [b88aeda]
- Updated dependencies [4e61e7a]
  - @lumiscia/lumen-types@0.3.0

## 0.2.2

### Patch Changes

- @lumiscia/lumen-types@0.2.2

## 0.2.0

### Minor Changes

- 072169a: Replace legacy node property metadata with typed node params.
- cb6f4dc: Add external GPU frame targets and GPU media import plumbing for lower-copy render and encode paths.
- cb6c9fa: Add composition audio track and clip builder helpers with canonical timeline output.

### Patch Changes

- Updated dependencies [072169a]
- Updated dependencies [cb6f4dc]
  - @lumiscia/lumen-types@0.2.0

## 0.1.0

### Minor Changes

- 906481a: Prepare the Lumen TypeScript package family for coordinated public releases.

### Patch Changes

- Updated dependencies [906481a]
  - @lumiscia/lumen-types@0.1.0
