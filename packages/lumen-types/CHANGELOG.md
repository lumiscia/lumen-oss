# @lumiscia/lumen-types

## 0.8.3

### Patch Changes

- 61a6da3: Add `POST /media/batch` bulk media creation, SDK batch uploads with higher default concurrency (8) and transient retries, parallel custom WGSL shader compilation, parallel audio mixing and encoding, and open/compile timing fields on `RenderTiming`.

## 0.8.2

No changes in this release.

## 0.8.1

No changes in this release.

## 0.8.0

### Minor Changes

- 6c0a273: Calculate root timeline and audio durations from bound media, and use `audioClip` timing expressions to drive picture or other animated properties. Probe media before planning output so native and browser renders use the resolved duration.
- ccd1c2f: Declare named assets, use typed references in compositions and upload batches of files separately from rendering.
- eabb3e9: Bind validated uploads by name when checking and rendering with lumen-server. The SDK sends only the selected media IDs.
- 91b067c: Register compositions explicitly. `composition({ compositions: [intro, interview] })` and `new Composition({ compositions })` list the definitions a composition places, and `defineComposition({ compositions, assets })` lists the definitions a template places and the assets it reads. The root registers what it lists and what those list in turn, and declares its own assets with those of every registered definition; one asset name with two kinds, two different definitions with one name, and a definition that reaches itself are errors. A clip of a definition the enclosing composition or definition does not list throws where it is added; adding a clip no longer registers its template. A composition exposes `compositions` by name, and a definition its `name`, `props`, `template`, `assets` and `compositions`. A template nothing places is a `composition.unused` warning. Builder keys that describe the composition are the document's: `render_settings`, `blend_space` and `timeline: { fps, duration_frames }` (or `duration_seconds`) on the root and on `defineComposition`, which no longer takes `fps`, `duration` or `size`; `connect` takes `to_port`; and asset references expose `duration_frames` and `duration_seconds`.
- 39d358b: Share node validation constraints with the generated schema and require static media names or declared template asset props.
- e21f634: `composition()` keeps the asset names of its definitions when it has no `assets` of its own, a spread copy of a placement is still checked against the listed definition, and an audio clip of a composition rejects media clip options.
- 8fc9936: Place a composition's sound with an audio clip, independent of the picture. A `clip` node is silent; an audio clip with `composition` plays that template's audio timeline with the clip node's frame keys (`start_frame`, `duration_frames`, `range_start_frame`, `range_end_frame`, `on_end` of `hide`, `hold` or `loop`), `props`, `gain` and fades. It has no speed, reverse or ping-pong, and placing a template with no audio warns `audio.silent_composition`. Media audio clips take `source`, `start_seconds`, `duration_seconds`, `range_start_seconds`, `range_end_seconds`, `on_end` (`hide` or `loop`), `speed`, `reverse`, `pan`, `gain`, `fade_in_seconds` and `fade_out_seconds`, in fractional seconds rounded once to 48 kHz samples; the millisecond keys, `source_id`, `source_start_ms` and `loop_ms` are gone. Solo is scoped to its own timeline, and a muted track mutes what its clips place. The planner compiles each audio timeline once and places every clip by sample, so frame 31 at 30 fps starts at sample 49,600 and partial renders match the full render. In TypeScript, `addAudio` and `audioClip` take the same snake_case keys plus `crossfade_seconds`; `audioClip` returns `start_frame`, `end_frame`, `duration_frames`, `elapsed_frames`, `progress`, `active`, `source_seconds` and `source_frame`; and `definition.place(options)` returns the clip node in `visual`, the audio clip in `audio`, and the same timing fields, with `clip(options)` equal to `place(options).visual`.
- c82a247: Add audio speed, reverse, looping and stereo pan to clips in the renderer and preview.
- b256fef: Use plain source names and bind files, URLs or uploaded media outside the composition. Direct `asset:` and `lumen:` references and the SDK's `assetSource` helper are removed. Template asset props are required. Declaring `assets` on a composition gives the SDK and players a list of required names. Batch uploads report progress.
- 53dcce0: Read media metadata through the `media_duration`, `media_width`, `media_height`, `media_fps` and `media_frames` builtins on every host. They work in any expression, in the root and in templates, in timing values, audio clip durations and gains, node params, template params and the props a placement binds, written directly, through document functions or with an asset prop such as `media_width(prop('film'))`. A composition's metadata reads are found once when it loads, only those assets are read, and each is read as its declared kind, so in the browser a name declared as a video takes its metadata from the video given for it and never from audio. A read of a name that is not a declared asset is `asset.undeclared` at the param, a read of a value its declared kind does not have, such as the frames of an image, is `asset.wrong_kind`, and metadata that is not available, or a value the asset does not have, fails the load naming the asset and the param; no placeholder value is used. `lumen check` and `lumen-server` read the metadata the same way, so a declared file that is missing is an error at the value that reads it; only the browser's `check` and `mediaDependencies`, which run before the page has fetched any media, evaluate no `media_*` call. `ceil` and `floor` now take a number within 1e-9 of a whole number as that whole number in every expression, so `ceil(60.0000000001)` is 60 in the timeline, in timing params and in any other param alike. A media location may now be a `field`, such as `/timeline/duration_frames`, and a `text_width` or `text_height` with a literal family nested anywhere in an expression reads that font.
- dbf0d23: Select a `render_3d` matte by name on `merge` and `lens_blur`. Expose readable node properties and raster output metadata, and reject conflicting instance inputs in typed node constructors.
- 71b6813: Import authoring helpers from `@lumiscia/lumen-shared`. The `expressions` namespace exposes engine names such as `text_width` and `out_expo`. The SDK now exports only its client APIs and types.

  Use typed node properties in expressions and pass text nodes directly to measurement functions. Nested node constructors now require their mandatory input ports. For incremental wiring, pass a raw node to `addNode` and then call `connect`.

- d6d0ead: Mix preview and exported audio with the same Rust code and support configurable fade curves and crossfades. The preview runtime no longer includes an audio worker, and the serialized audio plan types are removed. Update self-hosted runtime files together.
- 34a0373: Give `media_in` and `clip` one static playback range: `range_start_frame`, `range_end_frame`, `reverse` and `on_end` (`hide`, `hold`, `loop` or `ping_pong`), with `clip` placed by `start_frame` and `duration_frames`. `reverse` and `on_end` take literals; the other timing params take literals and values known before the first frame, including a template param that reads the media a prop names. Speed moves to `time_remap`, which keeps only `frame` and now also remaps a scene.
- 0368ac2: Share `RenderConfig` between the CLI and SDK. Check scaled video dimensions before rendering and report GPU resource use with `--profile-nodes`.
- d5fba67: Declare assets in the composition document. A composition's root `assets` maps each media name to its kind (`video`, `audio`, `image`, `font`, `model`, `environment` or `lut`), and every media source it reads must be declared as a kind it can be read as, or check fails with `asset.undeclared` or `asset.wrong_kind`; a declared asset nothing reads is an `asset.unused` warning. `composition({ assets })` and `new Composition({ assets })` write it. `media_in.kind` is removed, as is the media inventory's `dynamic`, and a playback param (`range_start_frame`, `range_end_frame`, `reverse`, `on_end`) on an image `media_in` is an error. Media bound to a declared name must be of its declared kind however it is read, timing expressions included; a still image is never a video; a name both shown and heard needs a video with sound; and an empty source is an error where media must play. A `font_family`, or a literal family `text_width` or `text_height` measures in, that names a declared `font` must resolve on every host, and on the CLI a font family bound with `--assets` must load, `Roboto` included. A clip binds a video asset to an audio asset prop. The CLI resolves a declared name `--assets` doesn't bind as a path under `--media-root`; `lumen-server` and the browser never read media from the filesystem and refuse an unbound name, and `lumen-server` takes `--system-fonts false` to stop looking fonts up among the host's. In TypeScript, `render` and `check` don't require bindings for declared fonts, the preview players do, and `uploadAssets` uploads any subset of the declared assets.

## 0.7.1

### Patch Changes

- 32186e1: `text_2d` and `text_3d` now accept a numeric expression as their `content` in TypeScript, as `text` already did, so `n.text_2d({ content: frame })` type-checks and shows the frame number.

## 0.7.0

### Minor Changes

- 3f60516: Loading a composition, and so `lumen check`, now reports these mistakes that used to fail only when rendering, each at the node and param that holds it. `expression.evaluate` covers a `node(id, 'prop')` read of a node or prop that isn't there, reads that loop back to themselves or nest deeper than 96 levels of evaluation (counting only reads outside `if()` arms and the right of `&&` and `||`, which rendering still checks as it evaluates), `instance`, `instance_count`, `instance_data()` or the glyph globals read where they have no value, and an expression that reads nothing that changes and fails, such as `=1 / 0` or `=vec2(1, 2)` on a number. A clip's prop expressions are checked the same way, against the kind the template declares, and reported at `props.<name>`. `render.too_deeply_nested` covers a graph more than 48 nodes deep. `node.invalid_param` covers a transform pivot set by an expression without `custom_pivot`, a literal clip `speed` of 0 or below, a literal `media_in` `range_end` at or before `range_start`, a literal `time_remap` `frame` above 2^53, a literal `crop` or `resize` value beyond what the GPU takes, and literal `corner_pin` corners that don't form a convex quad. These are reported even in a param the render would skip, such as one of a hidden node. A `media_in` range that starts past its video's last frame now fails rendering with `media.empty_range`, naming the range, instead of saying that a media frame is out of range. Checking a composition with thousands of templates that play each other in a chain is also faster.
- ad2e133: On native builds, loading a composition and `check` compile each `wgsl_shader` a frame can reach as the renderer does, and report code that doesn't compile, or a `cs_main` that isn't a compute entry point, at the node's `shader` param (or its `shaders` entry) with the compiler's message and its line and column in the shader. A shader no frame reaches, behind a literal `switch` or in a template no clip plays, isn't compiled at load, as rendering doesn't compile it either. Shaders picked by an expression, and every shader in the browser, still compile only when rendering.
- af5086b: `check` and `render_2d` now agree on more 2D drawings. A `merge_2d` whose `clip` moves under `render_2d`'s `motion_blur` renders, with the clip cutting where it is at the frame, where it used to fail partway through the render. `instance_2d` `count` and `copies` now go up to 16384, the most a drawing can hold, so `check` rejects larger ones that could never render. A literal `count` larger than a `data` list that a per-copy param always reads now fails `check` instead of frame 0. A position, scale, rotation or anchor that is NaN or infinite now fails the render, naming the node, where it used to draw nothing. An open path that ends on its first point now gets caps there instead of a join, a butt-capped dash of length 0 draws nothing, and a `shape_2d` wider or taller than 10000000 draws as 10000000 instead of breaking the picture.
- 2df20b3: Raster effects behave at their edges. A `transform` param that is NaN or infinite now fails the render, naming the node and the param, where it used to wipe the whole frame to transparent, and so does a NaN or infinite `shadow_2d` offset, which used to make the shadow vanish. `corner_pin`'s linear sampling no longer darkens its antialiased edges, which it counted twice. `erode_dilate` with a `radius` of 0 and some `softness`, or a tiny `radius`, no longer turns half-transparent pixels opaque; the softness still fades outward from the edge. `color_correct`, `exposure`, `channels` and `lens_distortion` at neutral settings now pass the raster through, leaving translucent pixels exactly as they were instead of one code off. `chroma_key` now keys and suppresses spill on the premultiplied colour, so the pixels it leaves alone keep their exact colour. A 3-blade `lens_blur` bokeh no longer grows a spike below it and a notch above it on Metal. The docs now say that blurs, shadows, glows and `erode_dilate` stop at the edges of a source smaller than the canvas, and that a `transform` first lets them spread past.
- d3f82d8: Breaking: a boolean param no longer takes a number. `0` and `1` used to load as `false` and `true`, as did any other integer; write `false` and `true` instead. The published JSON schema and the loader now agree on more literals: the schema states the range of each integer param's type (such as 0 to 4294967295 for a width) and the limits of `motion_blur` `samples` and `shutter`, `aperture_blades`, `particles_3d` `count` and `clip` `duration`, and the loader takes a whole number written with a fraction, such as `1.0`, for colour components, node ids, connection ends and audio milliseconds. An audio error now points at the track or clip at fault rather than at `audio`, and a composition file that starts with a UTF-8 byte-order mark loads.
- 7c3ecfa: `POST /renders` on `lumen-server` takes an optional `scale`, as `lumen render --scale` does, and the SDK's `render` passes it on. `scale: 0.5` renders a half-size draft that looks like the full render scaled down. It must be above 0 and defaults to 1. A video encoder needs an even width and height of at least 2, which an odd scale can miss.
- f944e24: A `wgsl_shader` source, in a `shader` param, a `shaders` entry or picked by an expression, is limited to 262144 bytes (256 KiB); a longer one fails to load, or to render when an expression picks it, with its size and the limit. `wgslShader()` throws on one. On native builds, a `wgsl_shader`'s source is compiled on a thread with a stack sized for that limit, and an error from the GPU's shader compiler for a `wgsl_shader` is reported as an ordinary render error.
- d70a8d6: The three text nodes now share one rule for out-of-range values. A literal outside a param's range fails when the composition loads, so `lumen check` reports it: a `font_weight` outside 1 to 1000, a negative `font_size`, `max_width` or `line_height`, or a size past 1000000, ranges the generated schema now states too. This is breaking for `text`, which used to accept such literals, including in spans. A value an expression produces at render time is clamped into the range on all three, where `text_2d` and `text_3d` used to fail the render. `font_size` may be as small as 0 everywhere, and `text_2d` and `text` sizes under 1 pixel now draw and measure at their size instead of at 1. A frame whose glyphs do not all fit the glyph atlas now fails with an error naming the node instead of leaving glyphs blank, and `lumen check` reports a `text_width(node(id))` or `text_height(node(id))` whose node is missing or is not a `text` or `text_2d` node.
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

- 4648d9d: The composition builder now throws where it used to build something the engine rejects or that does something other than you meant. A `timeline` with the old `duration_frames` key throws, naming `durationFrames`, instead of making a one-frame composition. `sampledKeys` throws when its keys would make an expression larger than the engine's limit of 10,000 nodes, before sampling a range that could never fit. A `wgsl_shader` array uniform given more elements than its declared length throws. A reference that `addNode` did not return gets an error that shows it and says to pass the node `addNode` returned or its bare id. A run of one operator, such as the sum `moves()` builds, is written without a bracket per step, and `-0` in an expression is written as `-0`, as the engine reads it. `toJSON()` returns a copy of what `JSON.stringify` writes, so changing the result no longer changes the composition. `addNode` now says that a spread copy of a node value has no outputs of its own and that its outputs come from the node `addNode` returns. The `HexColor` type now says it takes only `#rrggbb` or `#rrggbbaa`, and the `@lumiscia/lumen-cli` README lists the `scale` and `profileNodes` options and says `@lumiscia/lumen-sdk` needs Node 22 or later.
- aa9cdb7: `color_grade` with the identity LUT or a `strength` of 0, `levels` at its defaults, and `hue_saturation` at its defaults now pass the raster through unchanged instead of clipping colour brighter than white. A `.cube` file's `DOMAIN_MIN` and `DOMAIN_MAX` now map the colour before it is clamped, so a table covering a range past 1 reads its last entry at the top of it. An inline `lut` is sampled at its own stops, so `nearest` reads a stop rather than a point on a ramp, and `linear` reaches a stop's colour exactly. `channels` has an `other_is_matte` param, which reads `other` as a packed matte such as `render_3d`'s `matte` output: `{ "type": "channels", "params": { "alpha": "other_red", "other_is_matte": true } }`, or `channels({ alpha: "other_red", other_is_matte: true })` in the TypeScript SDK. `boolean`'s `union` and `xor` cover both inputs' areas, `intersect` the area they share and `subtract` the area of `a`, so swapping the inputs of a union no longer changes the result.
- 7ca3dfb: Some wiring and values that failed only at render now fail when the composition loads: a `wgsl_shader` with more than 16 `source` inputs, a `material_3d` or `model_3d` with a `projector` but no `texture`, a `render_3d` with a literal `supersample` or `dof_samples` of 0 (an expression that evaluates to 0 still counts as 1), an `instance_2d` or `instance_3d` whose `count` reads `instance` or `instance_count`, and a `material_3d` with `alpha_mode` `mask` and `shadow_catcher` written as `1`. The schema and generated types now match what the loader accepts: `count` on `instance_2d` and `instance_3d` has a maximum of 100000, array elements of a shader uniform that are themselves arrays have 3 or 4 components, and a radial gradient's `focal` may be `null`. Each `nodeSpecs` param has an `acceptsExpressions` flag, and `ordered_dither`'s `levels` has a maximum of 65535, above which it saturates.
- d38dccb: Bundles that use the composition builder are much smaller. `@lumiscia/lumen-shared` no longer pulls in the documentation of every expression builtin, and the four packages declare `"sideEffects": false`, so a bundler can drop the node tables nothing imports. A bundle of `Composition`, `nodes` and `frame` went from 185,135 to 14,397 bytes minified with esbuild.
- ee44b04: A boolean param takes a comparison such as `frame.gte(108)` in the SDK, as it does `"=frame >= 108"` in JSON. `NodeOutputName` and `NodeOutputPortKind` keep the named outputs of every node kind when given a union of kinds, so `"depth"` is a `NodeOutputName`. A template whose `build` returns a bare node id is typed as fitting a raster or a scene input, where it was a raster. A template can name a shader its root registers: the missing-shader check runs when the root is serialised. When an `onError` handler calls `session.attach(host)` after a failed start or a worker crash, the new worker takes engine calls.

## 0.7.0-beta.2

### Minor Changes

- ebf1532: `lens_blur`'s `blades` and `rotation` are now `aperture_blades` and `aperture_rotation`, the names `camera_3d` gives them. `lens_distortion`'s `center` is now in canvas pixels, as `radial_blur`'s and `zoom_blur`'s is, and the canvas centre when absent, so `[0.5, 0.5]` becomes `[width / 2, height / 2]`.
- 8220888: `raster_multimerge` is now `multimerge`, matching `merge` and the other raster nodes, and the builder's `nodes.raster_multimerge` is `nodes.multimerge`. The old name no longer loads, so `{ "type": "raster_multimerge" }` becomes `{ "type": "multimerge" }`.

### Patch Changes

- aa9cdb7: `color_grade` with the identity LUT or a `strength` of 0, `levels` at its defaults, and `hue_saturation` at its defaults now pass the raster through unchanged instead of clipping colour brighter than white. A `.cube` file's `DOMAIN_MIN` and `DOMAIN_MAX` now map the colour before it is clamped, so a table covering a range past 1 reads its last entry at the top of it. An inline `lut` is sampled at its own stops, so `nearest` reads a stop rather than a point on a ramp, and `linear` reaches a stop's colour exactly. `channels` has an `other_is_matte` param, which reads `other` as a packed matte such as `render_3d`'s `matte` output: `{ "type": "channels", "params": { "alpha": "other_red", "other_is_matte": true } }`, or `channels({ alpha: "other_red", other_is_matte: true })` in the TypeScript SDK. `boolean`'s `union` and `xor` cover both inputs' areas, `intersect` the area they share and `subtract` the area of `a`, so swapping the inputs of a union no longer changes the result.
- 7ca3dfb: Some wiring and values that failed only at render now fail when the composition loads: a `wgsl_shader` with more than 16 `source` inputs, a `material_3d` or `model_3d` with a `projector` but no `texture`, a `render_3d` with a literal `supersample` or `dof_samples` of 0 (an expression that evaluates to 0 still counts as 1), an `instance_2d` or `instance_3d` whose `count` reads `instance` or `instance_count`, and a `material_3d` with `alpha_mode` `mask` and `shadow_catcher` written as `1`. The schema and generated types now match what the loader accepts: `count` on `instance_2d` and `instance_3d` has a maximum of 100000, array elements of a shader uniform that are themselves arrays have 3 or 4 components, and a radial gradient's `focal` may be `null`. Each `nodeSpecs` param has an `acceptsExpressions` flag, and `ordered_dither`'s `levels` has a maximum of 65535, above which it saturates.
- ee44b04: A boolean param takes a comparison such as `frame.gte(108)` in the SDK, as it does `"=frame >= 108"` in JSON. `NodeOutputName` and `NodeOutputPortKind` keep the named outputs of every node kind when given a union of kinds, so `"depth"` is a `NodeOutputName`. A template whose `build` returns a bare node id is typed as fitting a raster or a scene input, where it was a raster. A template can name a shader its root registers: the missing-shader check runs when the root is serialised. When an `onError` handler calls `session.attach(host)` after a failed start or a worker crash, the new worker takes engine calls.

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

- d38dccb: Bundles that use the composition builder are much smaller. `@lumiscia/lumen-shared` no longer pulls in the documentation of every expression builtin, and the four packages declare `"sideEffects": false`, so a bundler can drop the node tables nothing imports. A bundle of `Composition`, `nodes` and `frame` went from 185,135 to 14,397 bytes minified with esbuild.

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

- ec34c26: Small 3D API cleanups.

  `image_plane_3d`'s default `width` is 1. Every other 3D primitive defaults to one world unit (a `shape_3d` has `size` `[1, 1, 1]`), so a plane with no params is as wide as a default box beside it. For a 16:9 source about a unit tall, set `"width": 1.6`.

  `image_plane_3d` takes `opaque` (default false). A plane drawn blended, as every plane is by default, is ordered by its centre among the blended objects and doesn't write depth, so it can show in the wrong order against other blended objects it crosses. With `opaque` on, the plane is drawn with the opaque objects and writes depth, so it is ordered by depth against anything it intersects. Use it for a source with no transparent pixels. Alpha is ignored then, the colour's alpha, `opacity` and the source's: a transparent pixel shows its colour at full opacity, which is black for a fully transparent one, and a half-transparent one shows its colour undimmed. `opaque` casts a shadow over the whole rectangle, and has no effect on a `shadow_catcher`, which is always drawn as one.

  ```json
  {
    "id": 2,
    "type": "image_plane_3d",
    "params": { "width": 2, "rotation": [0, 45, 0], "opaque": true }
  }
  ```

  A gradient given as a 3D colour, `color` on `shape_3d`, `image_plane_3d`, `text_3d` or `light_3d`, or `fog_color` on `render_3d`, fails `check` with `node.invalid_param` at that param's path, such as `/nodes/3/params/color`, instead of failing the render. These params' schema type is a color rather than a paint, so `NodeParamKind` has a `"color"` member and the generated TypeScript types of these params don't accept a gradient. No expression can produce a gradient, so nothing but a composition built in Rust rather than parsed from JSON can still reach the render-time "3D colours must be solid" error.

- 4bacce6: **Video output with an alpha channel.** Two new output formats hold alpha: `mov`, ProRes 4444 from `prores_ks` (`yuva444p10le`) with AAC audio, and `webm`, VP9 from `libvpx-vp9` (`yuva420p`, tagged `alpha_mode=1`) with Opus audio from `libopus`. A render asks for alpha with the request's `alpha`, `lumen --alpha` or the SDK's `render(..., { alpha: true })`, which win over `render_settings.alpha`, as `codec` does. The default stays opaque, and an `mp4` is unchanged.

  ```json
  { "render_settings": { "width": 1920, "height": 1080, "alpha": true } }
  ```

  ```json
  { "composition": { "...": "..." }, "alpha": true, "output": { "format": "webm" } }
  ```

  The colour is straight, as a PNG of the frame holds it: the premultiplied linear colour is unpremultiplied in linear light, sRGB-encoded and converted to BT.709 limited range once, from float, with the same ordered dither as opaque output. Alpha is full range and never dithered, and a fully transparent pixel is black with neutral chroma. VP9's 4:2:0 chroma is the alpha-weighted average of each 2x2 block, `Σ aᵢ·cᵢ / Σ aᵢ`, so transparent pixels don't darken edges.

  `codec` takes `prores` and `vp9` alongside `h264`, `hevc` and `av1`. A `mov` or `webm` without a codec gets its own; `mp4` holds `h264`, `hevc` and `av1`, `mov` holds `prores` and `webm` holds `vp9`, and anything else is refused with `invalid_output`. ProRes is always 10-bit, VP9 with alpha 8-bit, and either also encodes opaque video. Every built-in preset but `lossless` has `prores_ks` settings (quantiser 8, 4 and 2), and every one has `libvpx-vp9` settings (constant quality, `cpu-used` 0 to 5 as its speed). No hardware encoder writes alpha: auto selection goes straight to the software encoder, and a pinned hardware encoder is refused with `invalid_quality`. Alpha in an `mp4`, or with `h264`, `hevc` or `av1`, is an error, never an opaque video, as is a `prores_ks` option that leaves a profile other than 4444 or, with alpha, an `alpha_bits` other than 16, either of which drops the alpha plane. A composition with audio is refused with `invalid_output` when the render is requested if this FFmpeg has no encoder for the container's audio (`libopus` for WebM, AAC otherwise).

  **Breaking, Rust API:** `lumen_server::render::resolve_encoder` takes the `OutputFormat` after the composition and returns a `ServerRenderError` (`invalid_output` or `invalid_quality`) rather than an `anyhow::Error`. `OutputFormat` has `Mov` and `Webm`, `OutputCodec` and `EncodeCodec` have `ProRes` and `Vp9` (so `EncodeCodec::ALL` has five), and `OutputSettings` has `alpha`. In `lumen-ffmpeg`, `VideoEncoderConfig::alpha`, `VideoEncoderChoice::with_alpha`, `QualityRequest::alpha`, `check_alpha` and `check_audio_encoder` are new, `EncoderFamily` has `Vpx` and `ProRes`, `PixelFormat` has `Yuva420p`, `Yuv444p10` and `Yuva444p10`, and `check_bit_depth` refuses 8-bit ProRes. `lumen_engine::gpu::YuvConverter` also converts to `Yuva420p`, `Yuv444p10` and `Yuva444p10`. Code matching these enums exhaustively needs the new arms.

  An audio encoder now writes the codec it was opened with, where it was always tagged AAC.

- a822c9b: `lumen-server`'s HTTP API has one definition: the new `lumen-server-api` crate holds its request, response, socket-event and error types, the server (de)serialises with them, and `definitions/openapi.json` is generated from them for other implementations of the API. `@lumiscia/lumen-types` exports the generated types (`RenderRequest`, `Render`, `RenderEvent`, `ErrorBody`, `ErrorCode`, `Media`, …), with `errorCodes` (each code and what it means) and `outputFiles` (each output format's content type and extension). `VideoCodec` and `VideoBitDepth` keep their names and now come from that schema.

  Every object on the wire is camelCase. The composition inside a request keeps its own format.

  | Before                                      | Now                                                |
  | ------------------------------------------- | -------------------------------------------------- |
  | `bit_depth` (render request)                | `bitDepth`                                         |
  | `output.jpeg_quality` (render request)      | `output.jpegQuality`                               |
  | `render.outputUrl`                          | `render.url`                                       |
  | `progress.artifactUrl`                      | `render.url`                                       |
  | `progress.renderId`                         | `render.id`                                        |
  | `progress.state`                            | `render.status`                                    |
  | `progress.progress`                         | `render.progress`                                  |
  | `progress.error`                            | `render.error.message`                             |
  | `progress.errorCode`                        | `render.error.code`                                |
  | `progress.retryable`                        | `render.error.retryable`                           |
  | `progress.durationMs`                       | `render.durationMs`                                |
  | `progress.outputBytes`                      | `render.outputBytes`                               |
  | `progress.stage`, `progress.organizationId` | removed (`render.status`, `render.organizationId`) |

  A render has one shape. `POST /renders`, `GET /renders/:id`, `POST /renders/:id/cancel` and `GET /renders/:id/progress` all return it as `render`, and `/progress` no longer adds a second `progress` object:

  ```json
  {
    "render": {
      "id": "r_…",
      "status": "succeeded",
      "progress": 1,
      "url": "/renders/r_…/artifact",
      "createdAt": "2026-11-14T00:00:00Z",
      "inputHash": "…",
      "organizationId": "self-hosted",
      "costMicros": 0,
      "outputBytes": 48213,
      "durationMs": 912
    }
  }
  ```

  When a render fails on a media source, its `error` (and the body of a `409` from its artifact) carries `media`, the engine's `MediaFailure` from `definitions/runtime.schema.json`:

  ```json
  {
    "code": "media.decode",
    "message": "…",
    "retryable": false,
    "media": { "code": "media.decode", "source": "hero.png", "wanted": ["image"], "details": "…" }
  }
  ```

  A `codec` or `bitDepth` that isn't one of the API's values is now refused with `422` and `invalid_request_body` instead of `invalid_quality`. Socket events keep their shape.

  The SDK sends and reads the new names; its public types are unchanged.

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

- 97c7016: **Breaking: `color_grade` has one LUT scale, and its inline LUT is the `lut` param.** `color_grade` also reads 3D `.cube` LUTs from files with the new `lut_source` param.

  - The inline 1D LUT, which was `lut_source`, is now `lut` (`"rgb1d:0,0,0;0.2,0.1,0.3;1,1,1"` or `"identity"`). Rename the param in existing compositions.
  - Its scale is 0 to 1. The engine no longer guesses per value whether a number above 1 was meant as 0–255. A value outside 0..1 or not finite fails the render, naming `lut` and the value. **Migration:** divide a 0–255 LUT by 255 (`rgb1d: 0,0,0; 255,128,0` becomes `rgb1d: 0,0,0; 1,0.5,0`).
  - `lut_source` is now a media source, a path, `media` alias or `asset:<id>`, naming an Adobe/Resolve `.cube` file. It reads `TITLE`, `LUT_3D_SIZE`, `DOMAIN_MIN` and `DOMAIN_MAX`, comments and blank lines, and uploads the table as a 3D texture once per media identity. Lookups are trilinear, with the half-texel offset so the end points land on the first and last entries; `interpolation: "nearest"` takes the nearest entry. `strength` blends the graded colour as it does for `lut`. Table values outside 0..1 are kept.
  - The lookup is in the sRGB-encoded domain on straight colour: the colour is unpremultiplied, encoded, clamped to 0..1, looked up, decoded and premultiplied again, and alpha is untouched.
  - A file is read as untrusted input: `LUT_3D_SIZE` up to 129, files up to 64 MiB, and a missing or wrong entry count, a non-finite or out-of-range number, a missing size line, and any other keyword (`LUT_1D_SIZE`, `LUT_3D_INPUT_RANGE`, ...) are errors that say which. 1D `.cube` tables are not supported.
  - Setting both `lut` and `lut_source` is an error. A literal `lut` that is out of range or malformed, both params set, and an inline LUT written in `lut_source` (as old compositions had it) are `node.invalid_param` diagnostics at the param when the composition is checked; an expression-valued param fails at render with the same message.

  **Rust API:** `AssetKind::Lut`, `Asset::Lut`, `MediaResolver::Lut`, the `LutResolver` trait and `MAX_LUT_BYTES` are new, and `#[media(lut)]` declares a param of that kind. A `MediaStore` that matches on `AssetKind` handles the new variant (a store with no LUTs answers `media.not_found`). `lumen_gpu::LayoutKind::Texture3d` binds a filterable 3D texture.

- b050d65: **Each entry of `diagnosticCodes` says where its code is found and what it means.** An entry is now `{ code, severity, foundBy, meaning }`: `foundBy` is `"check"`, `"render"` or `"check, render"`, and `meaning` is a sentence of Markdown. Each member of `DiagnosticCode` carries the same sentence as its doc comment, so an editor shows it on hover.

  ```ts
  import { diagnosticCodes } from "@lumiscia/lumen-types";

  const entry = diagnosticCodes.find(({ code }) => code === "node.unknown_param");
  // { code: "node.unknown_param", severity: "error", foundBy: "check",
  //   meaning: "A node has a param its type doesn't." }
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

- c4d3140: 3D scenes can be lit by an HDR environment map. Set `environment_map` on `render_3d` to an equirectangular Radiance `.hdr` or OpenEXR `.exr` file, by path or as `asset:<id>`, and it replaces the built-in studio: surfaces take their diffuse light and their reflections from it, rough ones blurred as much as their roughness. `environment` stays its brightness and `environment_rotation` turns it about +Y in degrees. A scene lit by a map and no lights gets no default lights. The map's centre is the view along -Z, with +X to its right and +Y at its top.

  `environment_background` shows the map behind the scene, through the exposure and tone mapping, and makes the render opaque; `environment_background_blur` blurs it from 0 (sharp) to 1. Shadow catchers darken the background by the light their shadows take away:

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "model_3d",
        "params": { "source": "asset:fox", "scale": [0.02, 0.02, 0.02] }
      },
      {
        "id": 2,
        "type": "shape_3d",
        "params": { "shape": "plane", "size": [10, 1, 10], "shadow_catcher": true }
      },
      {
        "id": 3,
        "type": "light_3d",
        "params": {
          "light": "directional",
          "intensity": 2,
          "rotation": [-55, -40, 0],
          "cast_shadows": true
        }
      },
      {
        "id": 4,
        "type": "camera_3d",
        "params": { "position": [0, 1.4, 4.2], "look_at": true, "target": [0, 0.7, 0] }
      },
      { "id": 5, "type": "merge_3d" },
      {
        "id": 6,
        "type": "render_3d",
        "params": {
          "environment_map": "asset:studio",
          "environment_rotation": 90,
          "environment_background": true,
          "environment_background_blur": 0.3
        }
      },
      { "id": 7, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 5, "to_port": "objects" },
      { "from_node": 2, "to_node": 5, "to_port": "objects" },
      { "from_node": 3, "to_node": 5, "to_port": "objects" },
      { "from_node": 4, "to_node": 5, "to_port": "objects" },
      { "from_node": 5, "to_node": 6, "to_port": "scene" },
      { "from_node": 6, "to_node": 7, "to_port": "source" }
    ]
  }
  ```

  Each map is read and prefiltered once and kept while renders use it; turning it or changing its brightness doesn't read it again. Files over 256 MiB, maps over 8192 pixels a side or 8192 × 4096 in all, and multi-part, deep or mip-mapped EXR files are refused before they are decoded, and larger maps are shrunk to 4096 × 2048 as they are read. Non-finite and negative pixels read as black, and a map that isn't 2:1 is stretched over the whole sphere. The server accepts `.hdr` and `.exr` uploads as `environment` media with their `width` and `height`.

  Limitations: a map is decoded and prefiltered on the render thread the first time a render uses it, so that frame takes about 0.35 s longer for a 2K or 4K map and about 0.5 s for an 8K one. The server's upload check decodes the whole map too, taking up to about half a second of CPU and 130 MiB at peak for an 8192 × 4096 file.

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

- cf41f99: **Expression helpers show their documentation and argument names on hover.** `abs`, `clamp`, `tween`, `keyframes` and the rest are now generated as one documented function per builtin from the engine's table, instead of being derived from it with conditional types. Hovering a helper shows the table's description and its real parameter names; before, an editor showed `args_0`.

  Before, hovering `smoothstep` showed `(args_0: Num, args_1: Num, args_2: Num) => Expr<number>` and no description. After:

  ```ts
  /** Hermite smoothing of `x` between two edges. */
  function smoothstep(edge0: Num, edge1: Num, x: Num): Expr<number>;
  ```

  Every call that type-checked before still does, with the same result type, with one loss: an optional argument can be skipped with an explicit `undefined` before a later one, as in `spring(0, undefined, 20)`, without a type error. It still throws at run time, as it did.

  The helper types `Builtins`, `CamelCase`, `Interpolate`, `Tween`, `MakeKey` and `Keyframes` are no longer exported; their overloads are part of the functions. `expressionBuiltins` in `@lumiscia/lumen-types` says `"same"` instead of `"any"` for the arguments of `lerp`, `tween` and `key` that must share one type, and for the return of `lerp` and `tween`. The engine accepts and evaluates the same expressions.

- 28eea4f: **`nodeSpecs` and `nodeSpecByKind` are exported.** They are generated from the composition schema, so an editor reads each node kind's ports, params, defaults, enum options and limits instead of walking the schema itself. They have the shape of the `NodeSpec` types the package already declared.

  ```ts
  import { nodeSpecByKind, nodeSpecs } from "@lumiscia/lumen-types";

  nodeSpecByKind.blur.params[0];
  // { id: "radius", name: "Radius", kind: "float", description: "…", defaultValue: 4,
  //   constraints: { min: 0, step: 0.5 } }
  nodeSpecs.map((spec) => spec.kind); // every node kind, in the schema's order
  ```

- c4d3f90: `image_plane_3d` shows a raster on a flat rectangle in a 3D scene, so text, video, an image or any other 2D node can sit in depth under a real camera. Its `source` input takes the raster, and it outputs a scene like `shape_3d`, with the same `position`, `rotation`, `scale` and material params. A video or image works the same way: wire a `media_in`, or a `resize` of one, into `source`. `width` is in world units and the height follows the source's aspect ratio, taken from its full display size; a `clip` keeps the canvas its content declares, padding or cropping the content to it, rather than the composition's.

  A plane is `unlit` and `double_sided` by default, so one that faces the camera shows its source's colours as in 2D, to within rounding, whatever `render_3d`'s `exposure` and `tone_mapping`. Set `unlit` to false to light it, with the raster as its base colour; `color` multiplies the raster, and `emissive` scales with it. A plane is drawn blended unless `opaque` is on, back to front with other blended objects, so its transparent texels show what is behind it and never hide it, and `opacity` multiplies the source's alpha. Seen from behind, the raster is mirrored. Planes are ordered by their centres, so planes that intersect, or overlap while crossing in depth, can show in the wrong order; layers separated in depth, and opaque shapes in front of or behind planes, are ordered correctly. A source keeps its detail when it is shown at its own size or larger, where `render_3d`'s `supersample` only antialiases the plane's edges; shown smaller, it is filtered with mipmaps before `supersample` averages it.

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "text",
        "params": {
          "content": "Lumen",
          "font_family": "Inter",
          "font_size": 160,
          "position": [420, 280]
        }
      },
      {
        "id": 2,
        "type": "image_plane_3d",
        "params": { "width": 4, "position": [0, 0, -1], "rotation": [0, 25, 0] }
      },
      { "id": 3, "type": "render_3d" },
      { "id": 4, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 2, "to_port": "source" },
      { "from_node": 2, "to_node": 3, "to_port": "scene" },
      { "from_node": 3, "to_node": 4, "to_port": "source" }
    ]
  }
  ```

  Wiring a raster into a scene input now fails `connection.wrong_kind` with a message that names `image_plane_3d`.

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

- d3e4ce9: **Breaking: the compositor works in linear light.** Every raster is now `Rgba16Float`, linear with BT.709 primaries and premultiplied alpha, with 1.0 as SDR white and room above it. JSON colours, images and video are sRGB-encoded and decode on the way in; `media_output` composites over black for opaque targets, encodes back to sRGB and quantises once. An 8-bit image passed straight through comes out byte for byte, and JSON colours render as the codes they name.

  **Pixel output changes** wherever colours mix:

  - Fades, normal merges, masks, blurs, glow, shadows, motion blur, transform and resize sampling, and antialiased edges of shapes and text mix light, not sRGB codes. 50% white over black is code 188, not 128, and a blurred black-white edge is brighter. Small dark text on a light background looks lighter, and light text on dark looks bolder.
  - A luma matte is the linear BT.709 luminance of the mask.
  - `render_3d`'s depth and normal output keeps its values in the working space, so a node reading it reads the value itself, while an 8-bit output encodes them as light: a depth of 0.5 is code 188, not 128.
  - Non-normal blend modes (`multiply`, `screen`, `overlay`, ...), `levels`, `hue_saturation`, the `color_grade` LUT, `exposure`'s contrast and offset, `displacement_map` and `fractal_noise` still work on sRGB-encoded values, so mid grey stays 128 and they look as they did, but what they composite onto is now linear. `exposure` multiplies linear light by 2^stops.
  - 8-bit output is ordered-dithered across the whole code step, so a flat area keeps its value as its mean and smooth gradients lose their banding, except within a tenth of a code of a code, where the output is that code exactly. That keeps 8-bit content and JSON colours bit-exact, dither on or off; a gradient that slow is flat for a tenth of a code at each end of each step. The YUV every video encoder takes is dithered in its final format; `GpuCompositionRenderer::set_output_dither(false)` turns it off.
  - Quantised colour never exceeds quantised alpha, and a pixel whose alpha rounds to 0 is transparent black.
  - Opaque outputs, video and JPEG, composite over black in linear light: half-covered red is code 188, not 128. PNG stills keep straight alpha, quantised from the straight colour.
  - Straight-alpha images are premultiplied on the GPU in linear light, so translucent PNG edges no longer darken. Premultiplied YUV video keeps colour brighter than its alpha.
  - Motion blur sums its samples in 32-bit float and divides once, so a still source comes through unchanged at any sample count. Glow keeps its light above 1 with alpha at most 1. Every raster holds finite values: `exposure`, `levels`, `hue_saturation`, the `color_grade` LUT, merges, glow and shadow clamp light to the largest half float (65504) and make NaN 0, and a `wgsl_shader`'s output has the same done to it, with its alpha clamped to `0..=1`.

  **Migrating a `wgsl_shader`:** inputs are linear and premultiplied, and values above 1 are kept. The output, and any storage texture you declare, must be `texture_storage_2d<rgba16float, write>`; a shader declaring `rgba8unorm` fails with a message saying so. Colour uniforms arrive decoded to linear and premultiplied; numbers and vectors arrive as written. The prelude has `lumen_srgb_to_linear` and `lumen_linear_to_srgb` for formulas that need encoded values:

  ```wgsl
  let color = textureLoad(input0, vec2<i32>(id.xy), 0);
  let encoded = lumen_linear_to_srgb(color.rgb / max(color.a, 1e-6));
  let curved = encoded * encoded * (3.0 - 2.0 * encoded); // a formula written for sRGB codes
  textureStore(output, vec2<i32>(id.xy), vec4<f32>(lumen_srgb_to_linear(curved) * color.a, color.a));
  ```

  **Rust API:** `MediaFrame::RawRgba` holds straight colour, which images now use; `premultiply_rgba_in_place_if_needed` is gone. `VulkanVideoTarget` and `CudaNvencTargetPool` render from `Rgba16Float`. `GpuCompositionRenderer::set_output_alpha` takes an `OutputAlpha`: `Premultiplied` (the default), `Straight`, or `Opaque`, which composites over black for targets without alpha; the server, bench and browser preview set it per output. A float output format takes the working space unchanged, linear and premultiplied.

- 89568da: A node param is declared as a media source in one place, and a composition can list what it needs before it renders.

  A param struct marks a `String` param with `#[media(image, video)]`, `#[media(model)]` or `#[media(environment)]`, and `by = kind` names the enum param that picks among several kinds. `media_in.source`, `model_3d.source`, `render_3d.environment_map` and an audio clip's `source_id` are declared this way. Asset validation, the schema and the browser preview now read the declaration instead of each knowing which nodes take sources.

  `Composition::media_dependencies()` returns the distinct sources a composition's nodes and audio clips name as written, with the kinds each use reads and where it is used (node and param, or audio clip, inside a template too). A source an expression computes is listed as dynamic, and the font families text uses are listed apart from media. The browser bindings expose it as `mediaDependencies(compositionJson)`, typed as `MediaInventory` in `@lumiscia/lumen-types`.

  The generated schema gives each such param `x-lumen-media` (`{ "kinds": ["image", "video"], "selectedBy": "kind" }`), and `@lumiscia/lumen-types` exports the generated `nodeMediaSources` table (node kind → param → kinds) with `MediaSourceParam` and `MediaSourceKind`. The preview reads it to tell what a `media` entry holds.

  **Breaking for Rust:** `PropertyDef` has a `media` field, and the `Node` and `NodeParams` traits have a required `for_each_media_source`; hand-written implementations must add it (the `Node` and `Delegate` derives do). `lumen_engine::media::resolve_asset_of` accepts any of several kinds. `LumenPreviewBindings` has a required `mediaDependencies`, so a bindings object built by hand must add it. Compositions change in one way only: a name in `compositions` may be at most 256 bytes long; a longer one fails with `document.invalid`.

- 16aae16: `model_3d` draws more of glTF:

  - **Vertex colours** (`COLOR_0`, RGB or RGBA, float or normalised 8- or 16-bit) multiply the base colour in linear light, as its factor and texture do, lit or unlit, and their alpha blends or masks with it.
  - **A second set of texture coordinates** (`TEXCOORD_1`): each map reads the set its `texCoord` names. A map naming a third set is left out.
  - **`KHR_texture_transform`** on every map: offset, rotation and scale, and its own `texCoord`, which overrides the map's. Rotation turns as the Khronos sample renderer and three.js do.
  - **Morph targets**: position and normal displacements, blended on the GPU by the mesh's or node's default weights and by clips animating `weights`, before skinning. Tangent displacements are ignored. A mesh may have up to 256 targets, and a model up to 4,000,000 displacements (one for each vertex of each target) and 1,048,576 weights; a scene draws up to 1,048,576 weights in a frame. A weight may be at most 10,000 either way (a clip sample overshooting it is held to it), and a vertex its targets would move past what a float holds at that weight is rejected. Shadows hold a morphed mesh at whatever weights it is drawn with. Morphed normals are unit length before skinning, falling back to the unmorphed normal where targets cancel it, and every vertex normal is normalised before it is interpolated. Draco-compressed primitives with morph targets are rejected. A model with still weights is kept across frames like any still model, and only the weights are uploaded each frame while a clip plays them. A clip's `duration` counts its weight channels.
  - **The model's own lights and cameras**, opt-in. `lights: true` adds its `KHR_lights_punctual` lights where its nodes place them. Their units are `light_3d`'s: a directional light's lux and a point or spot light's candela are used as they are, so a point light of intensity `I` lights a surface `d` metres away as a directional light of `I / d²` does, and a spot light fades from its inner cone to its outer one. A light whose colour times intensity overflows is rejected. They cast no shadows. `camera` views the scene from one of the model's cameras, by name or else index, placed by the first node that places it without that node's scale; it counts as a `camera_3d` at the model, so the first camera in the scene still wins, and the output's aspect ratio is used. `modelInfo` and an uploaded model's `metadata` list the cameras (`index`, and `name` when named).

  Points, lines, and triangle strips and fans are still not drawn, and now raise a `scene.model_primitives_skipped` warning naming the model and how many were left out.

  Nothing in a composition breaks, but models now look as their files describe: vertex colours tint them, maps naming `TEXCOORD_1` read it instead of the first set, and morph targets move them. Files requiring `KHR_texture_transform` or `KHR_lights_punctual` are no longer rejected. `LumenModelInfo` gains `cameras`, and the Rust `ModelInfo` a `cameras` field.

  ```json
  {
    "id": 1,
    "type": "model_3d",
    "params": { "source": "asset:robot", "animation": "Talk", "lights": true, "camera": "Closeup" }
  }
  ```

  ```ts
  import { createLumenBindings } from "@lumiscia/lumen-bindings";
  import { nodes } from "@lumiscia/lumen-shared";

  const robot = nodes.model_3d({
    source: "asset:robot",
    animation: "Talk",
    lights: true,
    camera: "Closeup",
  });
  const { modelInfo } = await createLumenBindings().preview();
  const { cameras } = modelInfo(bytes); // [{ index: 0, name: "Closeup" }]
  ```

- b9cc4f1: `model_3d` puts a glTF model in a 3D scene. Its `source` is a binary glTF (`.glb`) file, a path or `asset:<id>`, with its buffers and images packed inside it. It draws the model's default scene with its materials, and plays one of its animation clips: `animation` names the clip, by its name or its index, and empty plays none. `animation_speed` multiplies the clip's speed, `animation_offset` starts it that many seconds in, and `animation_loop`, on by default, plays it again from its start once it ends; off, the model holds the clip's last pose. `position`, `rotation` and `scale` place the model like any other scene node. A clip or material the model lacks fails the render with a message listing the ones it has. A model that plays no clip, or plays one at speed 0, is drawn once and kept across frames, like a still shape.

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "model_3d",
        "params": {
          "source": "asset:fox",
          "animation": "Walk",
          "scale": [0.02, 0.02, 0.02],
          "rotation": [0, 90, 0]
        }
      },
      { "id": 2, "type": "render_3d" },
      { "id": 3, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 2, "to_port": "scene" },
      { "from_node": 2, "to_node": 3, "to_port": "source" }
    ]
  }
  ```

  A raster wired into `texture` replaces the material `texture_material` names, shown unlit with its colours as in 2D and sampled as `image_plane_3d` samples it. That puts a video on a television's screen:

  ```json
  {
    "nodes": [
      { "id": 1, "type": "media_in", "params": { "kind": "video", "source": "asset:trailer" } },
      {
        "id": 2,
        "type": "model_3d",
        "params": { "source": "asset:television", "texture_material": "screen" }
      },
      { "id": 3, "type": "render_3d" },
      { "id": 4, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 2, "to_port": "texture" },
      { "from_node": 2, "to_node": 3, "to_port": "scene" },
      { "from_node": 3, "to_node": 4, "to_port": "source" }
    ]
  }
  ```

  What is read from the model:

  - The default scene's node hierarchy, with each node's matrix or translation, rotation and scale.
  - Triangle meshes: positions, normals (faces without them are lit flat), the first set of texture coordinates, and indices. Quantized attributes (`KHR_mesh_quantization`) are read too.
  - Metallic-roughness materials: base colour, metallic-roughness, normal, emissive and occlusion textures, with the normal scale and occlusion strength; opaque, mask and blend alpha modes; double-sided materials; `KHR_materials_unlit` and `KHR_materials_emissive_strength`.
  - PNG and JPEG textures, with their samplers' wrap and filter modes.
  - Skins, and animation clips of node translation, rotation and scale with step, linear and cubic-spline interpolation.

  What isn't:

  - Files outside the `.glb`: a model that refers to one is rejected.
  - glTF extensions this release doesn't read, such as `KHR_materials_clearcoat`. A model that requires one is rejected naming it; one that only uses it optionally loads without it.
  - Points, lines, and triangle strips and fans. A model with them loads and draws without them, with a `scene.model_primitives_skipped` warning.

  The Lumen server takes `.glb` uploads as `model` assets, checking each by reading it as renders do.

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

- 2a50568: **A template's `render_settings` has the same type as the root's.** `TemplateRenderSettings` is gone from `@lumiscia/lumen-types`; use `RenderSettings`.

  ```ts
  // Before
  import type { TemplateRenderSettings } from "@lumiscia/lumen-types";

  // After
  import type { RenderSettings } from "@lumiscia/lumen-types";
  ```

  A document that still carries the long-retired `background_color` in `render_settings`, or `start_frame`, `duration_frames` or `source_start_seconds` on an audio clip, now fails with the ordinary unknown-field error (`render_settings.background_color: unknown field`) instead of a message that says what to use instead. Remove the key; colour the canvas with a `background` node, and give audio clips `start_ms`, `duration_ms` and `source_start_ms`.

- 3a7cd1a: The HTTP API is described by an OpenAPI 3.1 document, `definitions/openapi.json`, which replaces `definitions/api.schema.json`. It has what the schema had (the request, response, event and error types, now under `components/schemas`) and what it lacked: every route with its method, path and parameters, the body each takes, the status and body of each answer, and the error codes each status carries (`x-lumen-codes`). `@lumiscia/lumen-types` ships it with the two schemas it refers to:

  ```ts
  import openapi from "@lumiscia/lumen-types/openapi.json" with { type: "json" };
  import { apiOperations, apiVersion, type ApiOperationTypes } from "@lumiscia/lumen-types";

  apiOperations.getRender; // { method: "GET", path: "/renders/{id}", request: "none", response: "json" }
  type Created = ApiOperationTypes["createRender"]["response"]; // CreateRenderResponse
  ```

  `lumen-server` builds its router from the same table of routes, so it serves the document's routes and no others, and `GET /health` answers `version`, the `info.version` of the document the server implements (`"0.6"`). The descriptions in `errorCodes` no longer start with a status: the document says which statuses carry which code.

  A host of the API can be checked against the document with the SDK's suite, `LUMEN_API_URL=... LUMEN_API_TOKEN=... pnpm test:conformance` in this repository, with a profile file for what it does differently on purpose (`definitions/README.md`).

  **Render webhooks** follow the Standard Webhooks payload as well as its signature. `verifyWebhook` returns the event with the render inside it, the same `Render` that `getRender` returns:

  ```ts
  // Before
  const event = await verifyWebhook({ body, headers, secret });
  event.event; // "render.succeeded"
  event.id;
  event.artifactUrl;
  event.error; // string

  // Now
  const event = await verifyWebhook({ body, headers, secret });
  event.type; // "render.succeeded" | "render.failed"
  event.timestamp;
  event.data.id;
  if (event.type === "render.succeeded") event.data.url;
  if (event.type === "render.failed") event.data.error.message;
  ```

  A host that sends webhooks posts `{ "type", "timestamp", "data": <render> }`; the flat body with `event`, `artifactUrl` and a string `error` is no longer accepted. `lumen-server` still delivers none.

- c0f96e6: `render_3d` can output its scene's depth or view-space normals as a raster for 2D effects such as fog, depth of field or relighting. Its new `output` param is `"color"` (the default, which renders as before), `"depth"` or `"normal"`. A node still has one output: a composition that wants colour and depth wires the same scene into two `render_3d` nodes, and the second shares the models, meshes and image-plane sources the first loaded.

  - `depth` is the distance along the camera's view, mapped from 0 at `depth_near` to 1 at `depth_far` (each 0 by default, which uses the camera's `near` or `far`), as opaque grey, and 1 where nothing is drawn. Rasters hold half floats, finest near 0, so set the range around the part of the scene the effect needs.
  - `normal` is the shaded normal (after normal maps, morph targets and skinning, reversed on the back of a double-sided surface) in the camera's space, +X right, +Y up, +Z towards the camera, stored as `n * 0.5 + 0.5`, opaque, and transparent where nothing is drawn.

  Both are stored as data, with no transfer function (an 8-bit output encodes them as it does light, so a depth of 0.5 is code 188), skip lighting, shadows and the environment, and ignore `supersample`: each pixel is the nearest surface at its centre. Opaque surfaces write them, masked ones where they reach their cutoff, and blended ones, such as image planes, where their alpha reaches half.

  Fog with existing nodes, `merge` with a luma mask: the scene is drawn twice, the colour render is the merge's `base`, a background is its `overlay`, and the depth render is its `mask`.

  ```json
  {
    "nodes": [
      { "id": 1, "type": "shape_3d" },
      { "id": 10, "type": "render_3d" },
      {
        "id": 11,
        "type": "render_3d",
        "params": { "output": "depth", "depth_near": 3, "depth_far": 14 }
      },
      { "id": 12, "type": "background", "params": { "paint": [205, 215, 228, 255] } },
      { "id": 13, "type": "merge", "params": { "mask_mode": "luma" } },
      { "id": 14, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 10, "to_port": "scene" },
      { "from_node": 1, "to_node": 11, "to_port": "scene" },
      { "from_node": 10, "to_node": 13, "to_port": "base" },
      { "from_node": 12, "to_node": 13, "to_port": "overlay" },
      { "from_node": 11, "to_node": 13, "to_port": "mask" },
      { "from_node": 13, "to_node": 14, "to_port": "source" }
    ]
  }
  ```

- edc2aa0: The types of what the engine returns while it runs (diagnostics, the media inventory, media failures, model info, the audio plan and frame requirements) are generated from the engine's own Rust types, so they can no longer drift from the JSON it writes. Their schema is `definitions/runtime.schema.json`.

  Some exports have new names:

  | Before                    | Now                             |
  | ------------------------- | ------------------------------- |
  | `LumenDiagnostic`         | `Diagnostic`                    |
  | `LumenDiagnosticSeverity` | `Severity`                      |
  | `LumenModelInfo`          | `ModelInfo`                     |
  | `LumenModelAnimation`     | `AnimationInfo`                 |
  | `LumenModelMaterial`      | `MaterialInfo`                  |
  | `LumenModelCamera`        | `CameraInfo`                    |
  | `NodeParamLocation`       | `NodeParamAt`                   |
  | `MediaFailureKind`        | `AssetKind` (also names `font`) |

  `Diagnostic.code` is now a `DiagnosticCode`, a union of every code the engine reports that still accepts any other string, because a newer engine can add codes. `diagnosticCodes` lists each code with its severity:

  ```ts
  import { diagnosticCodes, type Diagnostic } from "@lumiscia/lumen-types";

  const warnings = new Set<string>(
    diagnosticCodes.filter(({ severity }) => severity === "warning").map(({ code }) => code),
  );
  const isWarning = (diagnostic: Diagnostic) => warnings.has(diagnostic.code);
  ```

  The kinds in a `MediaInventory` are `AssetKind`s, which include `font`, where they were `MediaSourceKind`s. `MediaSourceKind` itself is unchanged.

- 5233133: 3D scenes, in a new `scene` node category. `shape_3d` makes a box, sphere, plane, cylinder, torus or cone; `camera_3d` is a perspective or orthographic viewpoint that can aim at a `target`; `light_3d` is a directional, point, spot or ambient light; and `merge_3d` groups any of them under one transform. Each outputs a scene, which only scene inputs take. `render_3d` draws the scene wired to its `scene` input into a raster with a transparent background, so it composites like any other layer: metallic-roughness lighting from the scene's lights and a built-in studio environment whose brightness is `environment`, opaque objects hiding what is behind them and blended ones (`opacity` below 1) drawn over them from back to front, with `exposure`, `tone_mapping` (`none`, `aces` or `agx`), fog, and `supersample` for antialiasing. A scene without lights gets a default key light and ambient fill, and one without a camera is seen from 5 units along +Z.

  World units are metres, Y is up and cameras look down -Z. `position`, `rotation` and `scale` are `[x, y, z]` values, so one expression can move all three axes, and a shape's `size` is its width, height and depth. `rotation` is in degrees, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z. A light's `intensity` is a unitless multiplier.

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "shape_3d",
        "params": {
          "shape": "torus",
          "rotation": "=vec3(70, frame * 3, 0)",
          "color": "#e6b45a",
          "metallic": 1,
          "roughness": 0.25
        }
      },
      { "id": 2, "type": "camera_3d", "params": { "position": [0, 1.5, 4], "look_at": true } },
      { "id": 3, "type": "merge_3d" },
      { "id": 4, "type": "render_3d", "params": { "tone_mapping": "agx" } },
      { "id": 5, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 3, "to_port": "objects" },
      { "from_node": 2, "to_node": 3, "to_port": "objects" },
      { "from_node": 3, "to_node": 4, "to_port": "scene" },
      { "from_node": 4, "to_node": 5, "to_port": "source" }
    ]
  }
  ```

  A `render_3d` whose scene has no expressions is kept across frames like any other still layer. Wiring a scene into a raster input fails `connection.wrong_kind`, whose message says to draw it through a `render_3d`. Rust embedders get the rendering behind the engine's new `3d` feature, which `lumen-server` and the WebAssembly bindings turn on; without it, a composition with any scene node fails `check` with the new `node.unsupported` code. The maths and meshes that need no GPU are in the new `lumen-engine-3d` crate.

- fe146b5: **Breaking:** `lumenSchemaVersion` is now the Lumen `major.minor` a composition was written for, `"0.6"` for the 0.6 line, instead of the frozen `"0.1.0"`. An engine reads only its own line: it accepts its `major.minor` or a full `major.minor.patch` of that line (`"0.6.3"`), and rejects everything else, including today's `"0.1.0"`, with `document.schema_version`:

  ```
  this composition declares schema version 0.1.0; this engine reads 0.6, so it was written for a different Lumen version
  ```

  Every stored composition that declares `"lumenSchemaVersion": "0.1.0"` must change it to `"0.6"`. A composition that leaves the field out is still read as the engine's own version. 0.x minor releases are breaking, so there is no migration between lines.

  `Composition.toJSON()` in the SDK always writes the current version, so compositions built with the SDK need no change, and the `lumenSchemaVersion` option of `Composition` is removed. `@lumiscia/lumen-types` exports `lumenSchemaVersion` (`"0.6"`), `lumen_engine::SCHEMA_VERSION` is the Rust side, and the JSON schema constrains the property to `^0\.6(\.[0-9]+)?$`. `just set-schema-version <major.minor>` moves the engine constant, the tracked fixtures and docs, and the generated output together.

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

- 0382574: 3D lights can cast shadows. Turn on `cast_shadows` on a directional, spot or point `light_3d`, and objects between it and others block its light. `shadow_softness`, 0.02 by default, is how wide in world units shadow edges blur. A directional light's shadows cover what the camera sees of the scene out to `shadow_distance`, 50 by default, measured from the camera along its view, and fade out over its last tenth. Its shadow map spreads over that much of what the camera sees, so a larger distance trades sharpness for reach, while a scene the camera sees nearer keeps its full sharpness. A spot light's shadows cover its cone, up to 170° across, and a point light's reach every direction. A `render_3d` draws shadows for the first 8 lights casting them in its scene, and the rest light the scene without shadows, named in a `scene.shadow_limit` warning. A scene with no light casting shadows renders exactly as before.

  `shape_3d`, `image_plane_3d` and `model_3d` take `cast_shadows` and `receive_shadows`, both on by default. Unlit and glowing surfaces cast shadows too, so a shape standing in for a light, such as a bulb around a point light, needs `cast_shadows` off. Masked surfaces cast shadows only where they aren't cut away, blended ones where their alpha is at least 0.5, a model's in the shape of its current pose, and an image plane's in the shape of its raster's alpha.

  On `shape_3d` and `image_plane_3d`, `shadow_catcher` shows nothing but the shadows falling on the surface: transparent black that darkens what the render is composited over by as much light as the shadows take away, times the colour's alpha, `opacity` and an image plane's raster's alpha, whether or not it is `unlit`. It shows none of its colours, hides what is behind it wherever that alpha isn't 0, and casts no shadows. That grounds a model on 2D footage or a flat background:

  ```json
  {
    "nodes": [
      { "id": 1, "type": "background", "params": { "paint": [70, 130, 160, 255] } },
      {
        "id": 2,
        "type": "model_3d",
        "params": { "source": "asset:fox", "animation": "Walk", "scale": [0.02, 0.02, 0.02] }
      },
      {
        "id": 3,
        "type": "shape_3d",
        "params": { "shape": "plane", "size": [10, 1, 10], "shadow_catcher": true }
      },
      {
        "id": 4,
        "type": "light_3d",
        "params": {
          "light": "directional",
          "intensity": 3,
          "rotation": [-55, -40, 0],
          "cast_shadows": true,
          "shadow_softness": 0.04
        }
      },
      { "id": 5, "type": "light_3d", "params": { "light": "ambient", "intensity": 0.4 } },
      {
        "id": 6,
        "type": "camera_3d",
        "params": { "position": [0, 1.4, 4.2], "look_at": true, "target": [0, 0.7, 0] }
      },
      { "id": 7, "type": "merge_3d" },
      { "id": 8, "type": "render_3d" },
      { "id": 9, "type": "merge" },
      { "id": 10, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 2, "to_node": 7, "to_port": "objects" },
      { "from_node": 3, "to_node": 7, "to_port": "objects" },
      { "from_node": 4, "to_node": 7, "to_port": "objects" },
      { "from_node": 5, "to_node": 7, "to_port": "objects" },
      { "from_node": 6, "to_node": 7, "to_port": "objects" },
      { "from_node": 7, "to_node": 8, "to_port": "scene" },
      { "from_node": 1, "to_node": 9, "to_port": "base" },
      { "from_node": 8, "to_node": 9, "to_port": "overlay" },
      { "from_node": 9, "to_node": 10, "to_port": "source" }
    ]
  }
  ```

  The GPU recorder can draw into a depth target alone and sample it with a comparison sampler.

- f045a94: **Opt-in 10-bit video output.** A render can ask for 10 bits per sample with `hevc` or `av1`: the request's `bit_depth`, `lumen --bit-depth 10` or the SDK's `render(..., { bitDepth: 10 })`, which win over `render_settings.bit_depth`, which wins over a custom preset's `bit_depth` in the quality config, as `codec` does. The default stays 8 everywhere.

  ```json
  { "render_settings": { "width": 1920, "height": 1080, "codec": "hevc", "bit_depth": 10 } }
  ```

  The renderer quantises its float working space straight to 10-bit BT.709 limited range (Y 64 to 940, C 64 to 960), with the same ordered dither as 8-bit. `libx265` and `libsvtav1` encode `yuv420p10le` (HEVC Main 10, AV1 Main); `hevc_vulkan`, `av1_vulkan` and NVENC take P010 where the device supports it. H.264 is always 8-bit and VideoToolbox has no 10-bit path, so asking either for 10 bits is an error. An encoder that can't write 10 bits is skipped like one that won't open, and a pinned one fails the render: a 10-bit request never comes out at 8.

  **CPU encoders now get dithered YUV from the GPU.** Every encoder that takes CPU frames, at either depth, receives YUV 4:2:0 converted on the GPU from float colour and quantised once, so 8-bit CPU output is dithered in its final domain too and no longer passes through swscale. Its chroma is the 2x2 average of encoded colour, as the Vulkan and NVENC paths already were, so 8-bit `libx264`, `libx265` and `libsvtav1` output changes slightly.

  **Rust API:** `VulkanVideoTarget::nv12(renderer, size)` is `VulkanVideoTarget::new(renderer, size, BitDepth, dither)`, and `CudaNvencTargetPool::rgba8(renderer, size)` is `CudaNvencTargetPool::new(renderer, size, BitDepth, dither)`. `VulkanVideoFrame::new` takes a `VulkanFrameLayout` (`nv12` or `p010`) in place of a width and height. `lumen_engine::gpu::YuvConverter` converts a frame to `Nv12`, `P010`, `Yuv420p` or `Yuv420p10`. In `lumen-ffmpeg`, `VideoEncoderConfig::bit_depth`, `VideoEncoderChoice::with_bit_depth`, `QualityRequest::bit_depth`, `check_bit_depth` and `MuxedEncoder::cpu_input_format` are new, `PixelFormat` has `Yuv420p` and `Yuv420p10`, and `write_video_frame` takes YUV frames in the encoder's own format as well as RGBA8, which a 10-bit encoder refuses.

  Output streams are now tagged with centred chroma (`chroma_location=center`), which is where the 2x2 average puts it. An encoder option that would change the pixel format, and with it the bit depth, is an error when the encoder opens.

- ef94bcb: `text_3d` extrudes text into a solid in a 3D scene. It shapes `content` as a `text` node with the same font and layout would, with its kerning, ligatures, font fallback and wrapping, then extrudes each glyph's outline `depth` deep along Z, centred on `position`, with front and back caps that keep counters open. `bevel_size` and `bevel_segments` round the edges off in a quarter-round profile, or a flat 45° chamfer at 1 segment; a glyph whose strokes are too thin for the bevel gets the widest one that fits it. It takes the `position`, `rotation`, `scale` and material params of a `shape_3d`.

  `font_size` is in world units, the height of the em square, so at the default of 1 a word stands about as tall as a default `shape_3d` box is wide. `max_width`, `letter_spacing` and `line_height` are in world units too. `alignment_horizontal` and `alignment_vertical` align lines as in 2D and choose which point of the text's box sits at `position`, its centre by default.

  Geometry is built in ems and kept per glyph, so repeated glyphs share one mesh and animating `font_size`, or `depth` of text without a bevel, builds nothing again; animating a bevelled text's `depth`, `bevel_size` or `font_size` builds its glyphs again. Glyph meshes are kept up to 64 MiB, least recently used first. Animating a `text_3d`'s transform or material costs no more than a `shape_3d`'s.

  Text is bounded while it is built. A node draws at most as many glyphs as the host's text glyph limit allows a `text` node, and at most 4000000 vertices and 12000000 indices, which the build counts glyph by glyph and stops at the first to pass; more is a render error. One glyph's outline may have 4096 commands, 64 contours and 8192 flattened points, and its mesh 262144 vertices and 786432 indices, and 3072 points where it is bevelled; a font with a glyph past one of these fails the render naming the limit, rather than the glyph being left out. A node's distinct glyphs together are bounded too, by the squares of their flattened points adding up to at most four glyphs at the point limit; every glyph of Roboto's Latin and symbol blocks takes under 1% of that. Real glyphs are far below them: the most complex Latin glyph of Roboto or Inter has 82 commands, 10 contours and 199 points, and 13924 vertices at 16 bevel segments.

  `font_size`, `max_width`, `line_height`, `depth` and `bevel_size` may not be negative, and none of these or `letter_spacing` may exceed 1000000 world units or, apart from `font_size`, 100000 times `font_size`; `font_weight` is 1 to 1000. `check` reports a literal outside them as `node.invalid_param`, and an expression that evaluates outside them is a render error naming the param. A `font_size` under 0.000001 draws nothing. Glyphs drawn from colour or bitmap tables, such as emoji, have no outline, so they are left out with a new `font.no_outlines` warning; a font that mixes colour glyphs with ordinary letters still outlines the letters. `check` reports a family no font answers to as `font.fallback`, as for `text`. Rich text spans, decorations, strokes and the `glyph_*` params of `text` have no counterpart.

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "text_3d",
        "params": {
          "content": "Lumen",
          "depth": 0.3,
          "bevel_size": 0.02,
          "rotation": [-20, 0, 0],
          "color": [232, 176, 96, 255]
        }
      },
      { "id": 2, "type": "light_3d" },
      { "id": 3, "type": "merge_3d" },
      { "id": 4, "type": "render_3d" },
      { "id": 5, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 3, "to_port": "objects" },
      { "from_node": 2, "to_node": 3, "to_port": "objects" },
      { "from_node": 3, "to_node": 4, "to_port": "scene" },
      { "from_node": 4, "to_node": 5, "to_port": "source" }
    ]
  }
  ```

- 49b2878: Node inputs and outputs have a kind, `raster` or `scene`, so a scene can't be wired where a raster goes or the reverse. A connection joining a node's output to an input of another kind fails validation with `connection.wrong_kind`, naming both nodes, the input and the two kinds, and its diagnostic points at the connection. The generated definitions give each port's and output's kind as `raster` or `scene`, where they said `raster_frame`, and list the kinds as `x-lumen-portKinds`; `NodePortKind` is `"raster" | "scene"`, and `NodeOutputKind` and `NodeInputPortKind` give a node kind's output and an input's kind. In the SDK, `addNode` inputs and `connect` only take nodes whose `type` outputs what the port takes. `NodeReference<"scene">` or `NodeReference<"raster">` is a node for a port of that kind, and a plain `NodeReference` is any node; a bare id isn't checked.
- 3ab8aa0: Params can now hold three numbers, written `[x, y, z]` in JSON or as an expression, ready for the 3D nodes' `position`, `rotation` and `scale`. Expressions gain `vec3(x, y, z)`, and vec3 values work like vec2 values: they add and subtract with each other, multiply and divide componentwise or by a number on either side, negate, and interpolate in `lerp`, `tween` and `keyframes`, e.g. `"=tween(vec3(0, 0, -400), vec3(0, 0, 0), 0, 24, 'out_expo') + vec3(0, 10 * sin(time), 0)"`. Mixing a vec3 with a vec2 is an error. Template props can be declared `"type": "vec3"`, and a `wgsl_shader` vec3 uniform takes a vec3 expression. In `@lumiscia/lumen-shared` the helper is `vec3`, which returns an `Expr<Vec3Value>` that TypeScript keeps apart from colour expressions, so a vec3 can't reach a colour param or share a `lerp` or keyframe track with a colour. `prop.vec3(..)` declares a prop, and params and prop defaults take a plain `Vec3` tuple `[x, y, z]`. A three-number tuple passed to a helper still means `rgb(..)`, so write `vec3(x, y, z)` there. `vec3` is now a reserved name, so composition functions and their parameters can't use it.

### Patch Changes

- d09b553: Documentation for 3D. The `lumen-sdk`, `lumen-shared` and `lumen-preview` READMEs link to the new 3D guide, and `lumen-shared`'s shows a scene. The descriptions of a 3D material's `color` and `shadow_catcher` params, which `lumen-types` carries as doc comments and `lumen-bindings` as node metadata, now say that only an image plane has a raster to multiply by `color` or to count in `shadow_catcher`. Nothing about how a composition renders changes.
- 06e8c8d: Add `evaluate` to the bindings, which gives the value of one param of a root node at a frame without rendering. It evaluates the param as a render does, at the frame of its own time that the composition frame maps to through any `clip` or `time_remap` before it, and with the expressions nested in `uniforms`, a `clip`'s `props` and text spans evaluated too, so an easing curve, a timing or a `table()` lookup can be checked without reading pixels, and it runs wherever `check` does: no GPU and no media. It returns the value as the JSON that sets the param, and a flattened param such as `position` is addressed by its own name. For an `instance_3d`, `instance` picks the copy whose `position`, `rotation` or `scale` is evaluated.

  It throws, with `diagnostics`, on a composition `check` reports errors for, a node or param that doesn't exist, a node inside a template (`render.template_node`, which is new), a node no clip or switch shows at that frame (`render.node_not_evaluated`), a node evaluated at several frames of its own through different clips (`render.ambiguous_node_frame`) and an expression that fails, such as one that needs media. `EvaluateRequest` is exported from `@lumiscia/lumen-types`.

  ```ts
  const { evaluate } = await loadLumenBindings();

  evaluate(composition, { node: 12, param: "position", frame: 90 });
  // [1.5, 0, -3]

  evaluate(composition, { node: 4, param: "position", frame: 0, instance: 3 });
  ```

- 84d1aa7: New 2D vector nodes draw any number of paths and shapes in one GPU pass. They use two new port kinds: `geometry`, an outline, and `drawing`, styled outlines.

  - `path_2d` and `shape_2d` make geometry, and `offset_2d` grows or shrinks it.
  - `fill_2d` and `stroke_2d` turn geometry into a drawing.
  - `shadow_2d` puts soft shadows under a whole drawing, and `merge_2d` stacks drawings and places them.
  - `render_2d` turns a drawing into a raster.

  The `path`, `shape` and `raster_multimerge` nodes are unchanged.

  A stroked, filled path with a shadow:

  ```json
  {
    "nodes": [
      { "id": 1, "type": "path_2d", "params": { "data": "M 0 0 L 120 20 L 40 100 Z" } },
      { "id": 2, "type": "fill_2d", "params": { "paint": [255, 120, 0, 255] } },
      { "id": 3, "type": "stroke_2d", "params": { "paint": [0, 0, 0, 255], "width": 4 } },
      { "id": 4, "type": "merge_2d", "params": { "position": [200, 120] } },
      {
        "id": 5,
        "type": "shadow_2d",
        "params": { "shadows": [{ "offset": [6, 10], "radius": 12, "opacity": 0.4 }] }
      },
      { "id": 6, "type": "render_2d" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 2, "to_port": "geometry" },
      { "from_node": 1, "to_node": 3, "to_port": "geometry" },
      { "from_node": 2, "to_node": 4, "to_port": "drawings" },
      { "from_node": 3, "to_node": 4, "to_port": "drawings" },
      { "from_node": 4, "to_node": 5, "to_port": "drawing" },
      { "from_node": 5, "to_node": 6, "to_port": "drawing" }
    ]
  }
  ```

- 0ffadaf: Add `extrude_3d` and `lathe_3d`, which turn a 2D `geometry` outline, a `path_2d` or `shape_2d`, into a solid. `extrude_3d` gives the outline `depth` along Z, with an optional bevel as on `text_3d`; `lathe_3d` spins it around the world Y axis in `segments` steps over a `sweep` of up to 360 degrees. Both take a `material_3d` through `material` and the `position`, `rotation` and `scale` of a `shape_3d`.

  The geometry's pixel coordinates, after its own transform, become world units at `units_per_pixel` each (0.01 by default), with Y flipped, so pixel (0, 0) is the origin the node places the solid about. A `lathe_3d` profile's X is its distance from the axis and its Y its height. A closed contour makes a ring solid and an open one a surface; a point on the axis is a pole with no degenerate triangles. An `offset_2d` in the geometry is not supported yet and fails the render, naming the node. Meshes are built once and kept while their outline and params stay the same, and share the `text_meshes` cache budget.

  ```json
  {
    "nodes": [
      {
        "id": 0,
        "type": "path_2d",
        "params": {
          "data": "M 50 0 L 61 35 L 98 35 L 68 57 L 79 91 L 50 70 L 21 91 L 32 57 L 2 35 L 39 35 Z",
          "position": [-50, -45]
        }
      },
      {
        "id": 1,
        "type": "material_3d",
        "params": { "color": [232, 176, 96, 255], "metallic": 0.8 }
      },
      {
        "id": 2,
        "type": "extrude_3d",
        "params": { "units_per_pixel": 0.02, "depth": 0.2, "bevel_size": 0.03 }
      },
      {
        "id": 3,
        "type": "path_2d",
        "params": {
          "data": "M 0 0 L 60 0 C 105 -40 105 -100 55 -150 L 45 -195 L 38 -195 L 46 -150 C 90 -100 90 -45 50 -10 L 0 -10 Z"
        }
      },
      { "id": 4, "type": "lathe_3d", "params": { "segments": 64, "position": [2, 0, 0] } }
    ],
    "connections": [
      { "from_node": 0, "to_node": 2, "to_port": "geometry" },
      { "from_node": 1, "to_node": 2, "to_port": "material" },
      { "from_node": 3, "to_node": 4, "to_port": "geometry" }
    ]
  }
  ```

- cab42d2: `image_plane_3d` takes `sampling`, `"linear"` by default as before, or `"nearest"` to show pixel art in a 3D scene unfiltered. A nearest plane gives each pixel the one texel under it: magnified, texels stay hard-edged squares, and shown smaller, a pixel picks a texel instead of averaging the ones it covers, so it aliases where `linear` is smooth. A raster shown only by nearest planes gets no mip chain.

  ```json
  {
    "id": 4,
    "type": "image_plane_3d",
    "params": { "width": 4, "sampling": "nearest" },
    "in": { "source": 3 }
  }
  ```

- ce70b5c: `image_plane_3d` takes `region`, `[x, y, width, height]` in its source's pixels, to show only that part of a raster on a rectangle that covers just that part.

  A plane with a region is where it would be and as big as it would be with the whole source on it, so it looks as a plane showing a `crop` of that region does and the two can be swapped. `width` is still the width of the whole source, and `position`, `rotation` and `scale` pivot about the whole source's centre. A region is cut off at the source's edges as `crop`'s is. Each number takes an integer or an expression; the whole `region` cannot be an expression. Unset shows the whole source, as before.

  Planes with regions of one source share its texture and its mip levels and draw together, so a region costs nothing beyond the plane, even one that changes every frame. A `crop` before each plane makes a raster the size of the source and a draw for every piece, on every frame it changes. Cutting a 1080p raster into 63 planes at 120 frames takes 0.6 s, holds 204 MB and submits 2 passes a frame, where 63 crops took 7.2 s, held 1.2 GB and submitted 64.

  ```json
  {
    "id": 4,
    "type": "image_plane_3d",
    "params": { "width": 16, "region": [320, 180, 640, 360], "position": [0, 0, -2] }
  }
  ```

  Sampling is kept inside the region, so what is outside it isn't meant to show, however small the plane is drawn. The price is under strong minification: the band along each edge of the region that is inside the source, and all of a narrow region, is sampled from a sharper mip level than its footprint, because a texel of a shared level can hold pixels from both sides of the edge. That band can alias or shimmer where a `crop` would be smooth.

- af40822: Add a `copies` param to `instance_3d`: a literal list of `{ position, rotation, scale, tint }` objects that places hand-set copies without an expression per param per copy. A field left out takes the default of the param of that name. The list and its numbers can't be expressions and it holds at most 100000 copies. It is used in place of `count`, `position`, `rotation`, `scale` and `tint`, and `check` fails, naming the node and the params, if any of them is set beside a list that has copies. The list is placed once and kept on the GPU like static expression placements, so a moving camera or parent costs nothing per copy, and `lumen-types` gains `InstanceCopies` and `InstanceCopy`.

  ```json
  {
    "id": 4,
    "type": "instance_3d",
    "in": { "scene": 3 },
    "params": {
      "copies": [
        { "position": [0, 0, 0], "scale": [1, 2, 1], "tint": "#ff8040" },
        { "position": [2, 0, 1], "rotation": [0, 45, 0] }
      ]
    }
  }
  ```

- ceaba3c: Add a `tint` param to `instance_3d`: a solid colour that multiplies the base colour of every object in a copy, texture or base colour map included, and the light the object gives off. It is white by default, and like `position`, `rotation` and `scale` it can be an expression evaluated for each copy, reading `instance` and `instance_count`. The tint's alpha is ignored, so a copy stays opaque or blended as its material makes it, and the tints of nested `instance_3d` nodes multiply. A still field with a literal or static tint keeps its tints on the GPU like its placements, and a tint that reads the frame is evaluated every frame.

  ```json
  {
    "nodes": [
      { "id": 1, "type": "shape_3d", "params": { "size": [0.6, 0.6, 0.6] } },
      {
        "id": 2,
        "type": "instance_3d",
        "params": {
          "count": 10,
          "position": "=vec3(instance * 1.2 - 5.4, 0, 0)",
          "tint": "=rgb(instance / instance_count * 255, 140, 255 - instance / instance_count * 255)"
        }
      }
    ],
    "connections": [{ "from_node": 1, "to_node": 2, "to_port": "scene" }]
  }
  ```

- 9cb96fe: Move the material params off `shape_3d`, `text_3d` and `image_plane_3d` onto a new `material_3d` node, which an object takes through a `material` input. `color`, `metallic`, `roughness`, `emissive`, `opacity`, `unlit`, `double_sided`, `cast_shadows`, `receive_shadows` and `shadow_catcher` are now params of `material_3d`, and those nodes no longer accept them. One `material_3d` can be wired into any number of objects, which then share its params, and every param still takes an expression. This breaks compositions that set those params on an object.

  An object with no `material_3d` wired in renders as before: `shape_3d` and `text_3d` are lit, single-sided and white, and `image_plane_3d` is unlit and double-sided. A wired `material_3d` applies exactly as it is set, so a default `material_3d` makes an `image_plane_3d` lit and single-sided; set `unlit` and `double_sided` to keep it as it was. `model_3d` keeps the materials of its glTF file.

  Before:

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "shape_3d",
        "params": { "color": "#e6b45a", "metallic": 1, "roughness": 0.2 }
      },
      {
        "id": 2,
        "type": "shape_3d",
        "params": { "color": "#e6b45a", "metallic": 1, "roughness": 0.2, "position": [2, 0, 0] }
      }
    ]
  }
  ```

  After:

  ```json
  {
    "nodes": [
      {
        "id": 0,
        "type": "material_3d",
        "params": { "color": "#e6b45a", "metallic": 1, "roughness": 0.2 }
      },
      { "id": 1, "type": "shape_3d" },
      { "id": 2, "type": "shape_3d", "params": { "position": [2, 0, 0] } }
    ],
    "connections": [
      { "from_node": 0, "to_node": 1, "to_port": "material" },
      { "from_node": 0, "to_node": 2, "to_port": "material" }
    ]
  }
  ```

  The TypeScript SDK takes the material as a nested node: `n.shape_3d({ material: n.material_3d({ color: "#e6b45a" }) })`.

- fe9ddf6: Add a `texture` input to `material_3d`, so a `shape_3d` can show a raster with real depth, fog and shadows, such as a pixel-art planet. The texture multiplies `color` and is lit like the rest of the surface. `sampling` reads it as `image_plane_3d` reads its source: `linear` by default, or `nearest` for pixel art. Primitives now have texture coordinates. A sphere is wrapped equirectangularly from −Z, so a camera on +Z sees the texture's middle. A box shows the whole texture on each face, and a plane shows it seen from above. A cylinder, cone or torus is wrapped around Y. The `shape_3d` docs give the exact layout. A textured material wired into `text_3d`, `extrude_3d`, `lathe_3d` or `image_plane_3d` fails the render, naming the node.

  ```json
  {
    "nodes": [
      { "id": 0, "type": "media_in", "params": { "kind": "image", "source": "planet.png" } },
      { "id": 1, "type": "material_3d", "params": { "sampling": "nearest" } },
      { "id": 2, "type": "shape_3d", "params": { "shape": "sphere", "size": [2, 2, 2] } },
      { "id": 3, "type": "render_3d" }
    ],
    "connections": [
      { "from_node": 0, "to_node": 1, "to_port": "texture" },
      { "from_node": 1, "to_node": 2, "to_port": "material" },
      { "from_node": 2, "to_node": 3, "to_port": "scene" }
    ]
  }
  ```

- ef0a093: Add a `particles_3d` node that draws up to 100,000 copies of its `object` scene as particles placed on the GPU. With the defaults it scatters them once over its `surface` scene, as likely anywhere as anywhere else of the same area, which suits grass or rocks; a `rate`, `lifetime`, `speed`, `spread` and `gravity` make it an emitter. Particles are stateless, so any frame renders alone and the same, and a frame's CPU work doesn't grow with `count`.

  ```json
  {
    "nodes": [
      { "id": 1, "type": "shape_3d", "params": { "shape": "plane", "size": [10, 1, 10] } },
      { "id": 2, "type": "shape_3d", "params": { "shape": "cylinder", "size": [0.03, 0.4, 0.03] } },
      {
        "id": 3,
        "type": "particles_3d",
        "params": { "count": 20000, "seed": 7, "align_to_normal": true, "scale": [0.6, 1.4] }
      }
    ],
    "connections": [
      { "from_node": 1, "to_node": 3, "to_port": "surface" },
      { "from_node": 2, "to_node": 3, "to_port": "object" }
    ]
  }
  ```

- f962b09: A `shape_3d` box takes a material for each face, through `top_material`, `bottom_material`, `left_material`, `right_material`, `front_material` and `back_material`, and `text_3d` and `extrude_3d` take a `side_material` for their walls and bevel, leaving the caps to `material`. A face or side with no material wired uses `material`. They draw from the one mesh as an object for each run of faces sharing a material, so a voxel-style scene needs a shape per voxel instead of one per face, and under `instance_3d` every run is drawn from the same instance buffer. Face materials on a shape other than a box fail the render, naming the node and the input.

  ```ts
  n.shape_3d({
    material: n.material_3d({ color: "#8a5a35" }),
    top_material: n.material_3d({ color: "#5fa04e" }),
  });
  ```

- 4be16fa: `wgsl_shader` takes an optional `camera` scene input, so a shader can line up with a 3D scene without rebuilding the camera from uniforms. The shader reads the scene's camera, chosen as `render_3d` chooses it, as `lumen.view` (world to view), `lumen.projection` (view to clip, for the shader's output aspect ratio) and `lumen.camera_position` (world space). A scene without a camera gives `render_3d`'s default camera, and a shader without a `camera` input sees the matrices as the identity and the position as zero, so existing shaders keep working. Scene inputs need the `3d` feature.

  ```json
  [
    { "id": 5, "type": "camera_3d", "params": { "position": [0, 2, 8], "look_at": true } },
    {
      "id": 6,
      "type": "wgsl_shader",
      "params": { "shader": "…uses lumen.projection * lumen.view…" },
      "in": { "source": [4], "camera": 5 }
    }
  ]
  ```

- e1d88ad: Add `unlit_shadows` to `material_3d`, so an unlit surface can darken where shadows fall on it. An unlit surface shows its base colour as is, multiplied by `1 - unlit_shadows × shadow`, where `shadow` is the fraction of the lights' light that shadows take away at that point, as a `shadow_catcher` measures it. It is 0 by default, which changes nothing, and at 1 a fully shadowed point is black. It reads the shadow maps lit surfaces already use, applies to the shadows of lights with `cast_shadows` on, and does nothing on lit surfaces or with `receive_shadows` off.

  ```json
  {
    "id": 1,
    "type": "material_3d",
    "params": { "color": "#e0c080", "unlit": true, "unlit_shadows": 0.45 }
  }
  ```

## 0.6.0-beta.5

### Patch Changes

- 06e8c8d: Add `evaluate` to the bindings, which gives the value of one param of a root node at a frame without rendering. It evaluates the param as a render does, at the frame of its own time that the composition frame maps to through any `clip` or `time_remap` before it, and with the expressions nested in `uniforms`, a `clip`'s `props` and text spans evaluated too, so an easing curve, a timing or a `table()` lookup can be checked without reading pixels, and it runs wherever `check` does: no GPU and no media. It returns the value as the JSON that sets the param, and a flattened param such as `position` is addressed by its own name. For an `instance_3d`, `instance` picks the copy whose `position`, `rotation` or `scale` is evaluated.

  It throws, with `diagnostics`, on a composition `check` reports errors for, a node or param that doesn't exist, a node inside a template (`render.template_node`, which is new), a node no clip or switch shows at that frame (`render.node_not_evaluated`), a node evaluated at several frames of its own through different clips (`render.ambiguous_node_frame`) and an expression that fails, such as one that needs media. `EvaluateRequest` is exported from `@lumiscia/lumen-types`.

  ```ts
  const { evaluate } = await loadLumenBindings();

  evaluate(composition, { node: 12, param: "position", frame: 90 });
  // [1.5, 0, -3]

  evaluate(composition, { node: 4, param: "position", frame: 0, instance: 3 });
  ```

- 84d1aa7: New 2D vector nodes draw any number of paths and shapes in one GPU pass. They use two new port kinds: `geometry`, an outline, and `drawing`, styled outlines.

  - `path_2d` and `shape_2d` make geometry, and `offset_2d` grows or shrinks it.
  - `fill_2d` and `stroke_2d` turn geometry into a drawing.
  - `shadow_2d` puts soft shadows under a whole drawing, and `merge_2d` stacks drawings and places them.
  - `render_2d` turns a drawing into a raster.

  The `path`, `shape` and `raster_multimerge` nodes are unchanged.

  A stroked, filled path with a shadow:

  ```json
  {
    "nodes": [
      { "id": 1, "type": "path_2d", "params": { "data": "M 0 0 L 120 20 L 40 100 Z" } },
      { "id": 2, "type": "fill_2d", "params": { "paint": [255, 120, 0, 255] } },
      { "id": 3, "type": "stroke_2d", "params": { "paint": [0, 0, 0, 255], "width": 4 } },
      { "id": 4, "type": "merge_2d", "params": { "position": [200, 120] } },
      {
        "id": 5,
        "type": "shadow_2d",
        "params": { "shadows": [{ "offset": [6, 10], "radius": 12, "opacity": 0.4 }] }
      },
      { "id": 6, "type": "render_2d" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 2, "to_port": "geometry" },
      { "from_node": 1, "to_node": 3, "to_port": "geometry" },
      { "from_node": 2, "to_node": 4, "to_port": "drawings" },
      { "from_node": 3, "to_node": 4, "to_port": "drawings" },
      { "from_node": 4, "to_node": 5, "to_port": "drawing" },
      { "from_node": 5, "to_node": 6, "to_port": "drawing" }
    ]
  }
  ```

- 0ffadaf: Add `extrude_3d` and `lathe_3d`, which turn a 2D `geometry` outline, a `path_2d` or `shape_2d`, into a solid. `extrude_3d` gives the outline `depth` along Z, with an optional bevel as on `text_3d`; `lathe_3d` spins it around the world Y axis in `segments` steps over a `sweep` of up to 360 degrees. Both take a `material_3d` through `material` and the `position`, `rotation` and `scale` of a `shape_3d`.

  The geometry's pixel coordinates, after its own transform, become world units at `units_per_pixel` each (0.01 by default), with Y flipped, so pixel (0, 0) is the origin the node places the solid about. A `lathe_3d` profile's X is its distance from the axis and its Y its height. A closed contour makes a ring solid and an open one a surface; a point on the axis is a pole with no degenerate triangles. An `offset_2d` in the geometry is not supported yet and fails the render, naming the node. Meshes are built once and kept while their outline and params stay the same, and share the `text_meshes` cache budget.

  ```json
  {
    "nodes": [
      {
        "id": 0,
        "type": "path_2d",
        "params": {
          "data": "M 50 0 L 61 35 L 98 35 L 68 57 L 79 91 L 50 70 L 21 91 L 32 57 L 2 35 L 39 35 Z",
          "position": [-50, -45]
        }
      },
      {
        "id": 1,
        "type": "material_3d",
        "params": { "color": [232, 176, 96, 255], "metallic": 0.8 }
      },
      {
        "id": 2,
        "type": "extrude_3d",
        "params": { "units_per_pixel": 0.02, "depth": 0.2, "bevel_size": 0.03 }
      },
      {
        "id": 3,
        "type": "path_2d",
        "params": {
          "data": "M 0 0 L 60 0 C 105 -40 105 -100 55 -150 L 45 -195 L 38 -195 L 46 -150 C 90 -100 90 -45 50 -10 L 0 -10 Z"
        }
      },
      { "id": 4, "type": "lathe_3d", "params": { "segments": 64, "position": [2, 0, 0] } }
    ],
    "connections": [
      { "from_node": 0, "to_node": 2, "to_port": "geometry" },
      { "from_node": 1, "to_node": 2, "to_port": "material" },
      { "from_node": 3, "to_node": 4, "to_port": "geometry" }
    ]
  }
  ```

- cab42d2: `image_plane_3d` takes `sampling`, `"linear"` by default as before, or `"nearest"` to show pixel art in a 3D scene unfiltered. A nearest plane gives each pixel the one texel under it: magnified, texels stay hard-edged squares, and shown smaller, a pixel picks a texel instead of averaging the ones it covers, so it aliases where `linear` is smooth. A raster shown only by nearest planes gets no mip chain.

  ```json
  {
    "id": 4,
    "type": "image_plane_3d",
    "params": { "width": 4, "sampling": "nearest" },
    "in": { "source": 3 }
  }
  ```

- af40822: Add a `copies` param to `instance_3d`: a literal list of `{ position, rotation, scale, tint }` objects that places hand-set copies without an expression per param per copy. A field left out takes the default of the param of that name. The list and its numbers can't be expressions and it holds at most 100000 copies. It is used in place of `count`, `position`, `rotation`, `scale` and `tint`, and `check` fails, naming the node and the params, if any of them is set beside a list that has copies. The list is placed once and kept on the GPU like static expression placements, so a moving camera or parent costs nothing per copy, and `lumen-types` gains `InstanceCopies` and `InstanceCopy`.

  ```json
  {
    "id": 4,
    "type": "instance_3d",
    "in": { "scene": 3 },
    "params": {
      "copies": [
        { "position": [0, 0, 0], "scale": [1, 2, 1], "tint": "#ff8040" },
        { "position": [2, 0, 1], "rotation": [0, 45, 0] }
      ]
    }
  }
  ```

- ceaba3c: Add a `tint` param to `instance_3d`: a solid colour that multiplies the base colour of every object in a copy, texture or base colour map included, and the light the object gives off. It is white by default, and like `position`, `rotation` and `scale` it can be an expression evaluated for each copy, reading `instance` and `instance_count`. The tint's alpha is ignored, so a copy stays opaque or blended as its material makes it, and the tints of nested `instance_3d` nodes multiply. A still field with a literal or static tint keeps its tints on the GPU like its placements, and a tint that reads the frame is evaluated every frame.

  ```json
  {
    "nodes": [
      { "id": 1, "type": "shape_3d", "params": { "size": [0.6, 0.6, 0.6] } },
      {
        "id": 2,
        "type": "instance_3d",
        "params": {
          "count": 10,
          "position": "=vec3(instance * 1.2 - 5.4, 0, 0)",
          "tint": "=rgb(instance / instance_count * 255, 140, 255 - instance / instance_count * 255)"
        }
      }
    ],
    "connections": [{ "from_node": 1, "to_node": 2, "to_port": "scene" }]
  }
  ```

- 9cb96fe: Move the material params off `shape_3d`, `text_3d` and `image_plane_3d` onto a new `material_3d` node, which an object takes through a `material` input. `color`, `metallic`, `roughness`, `emissive`, `opacity`, `unlit`, `double_sided`, `cast_shadows`, `receive_shadows` and `shadow_catcher` are now params of `material_3d`, and those nodes no longer accept them. One `material_3d` can be wired into any number of objects, which then share its params, and every param still takes an expression. This breaks compositions that set those params on an object.

  An object with no `material_3d` wired in renders as before: `shape_3d` and `text_3d` are lit, single-sided and white, and `image_plane_3d` is unlit and double-sided. A wired `material_3d` applies exactly as it is set, so a default `material_3d` makes an `image_plane_3d` lit and single-sided; set `unlit` and `double_sided` to keep it as it was. `model_3d` keeps the materials of its glTF file.

  Before:

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "shape_3d",
        "params": { "color": "#e6b45a", "metallic": 1, "roughness": 0.2 }
      },
      {
        "id": 2,
        "type": "shape_3d",
        "params": { "color": "#e6b45a", "metallic": 1, "roughness": 0.2, "position": [2, 0, 0] }
      }
    ]
  }
  ```

  After:

  ```json
  {
    "nodes": [
      {
        "id": 0,
        "type": "material_3d",
        "params": { "color": "#e6b45a", "metallic": 1, "roughness": 0.2 }
      },
      { "id": 1, "type": "shape_3d" },
      { "id": 2, "type": "shape_3d", "params": { "position": [2, 0, 0] } }
    ],
    "connections": [
      { "from_node": 0, "to_node": 1, "to_port": "material" },
      { "from_node": 0, "to_node": 2, "to_port": "material" }
    ]
  }
  ```

  The TypeScript SDK takes the material as a nested node: `n.shape_3d({ material: n.material_3d({ color: "#e6b45a" }) })`.

- fe9ddf6: Add a `texture` input to `material_3d`, so a `shape_3d` can show a raster with real depth, fog and shadows, such as a pixel-art planet. The texture multiplies `color` and is lit like the rest of the surface. `sampling` reads it as `image_plane_3d` reads its source: `linear` by default, or `nearest` for pixel art. Primitives now have texture coordinates. A sphere is wrapped equirectangularly from −Z, so a camera on +Z sees the texture's middle. A box shows the whole texture on each face, and a plane shows it seen from above. A cylinder, cone or torus is wrapped around Y. The `shape_3d` docs give the exact layout. A textured material wired into `text_3d`, `extrude_3d`, `lathe_3d` or `image_plane_3d` fails the render, naming the node.

  ```json
  {
    "nodes": [
      { "id": 0, "type": "media_in", "params": { "kind": "image", "source": "planet.png" } },
      { "id": 1, "type": "material_3d", "params": { "sampling": "nearest" } },
      { "id": 2, "type": "shape_3d", "params": { "shape": "sphere", "size": [2, 2, 2] } },
      { "id": 3, "type": "render_3d" }
    ],
    "connections": [
      { "from_node": 0, "to_node": 1, "to_port": "texture" },
      { "from_node": 1, "to_node": 2, "to_port": "material" },
      { "from_node": 2, "to_node": 3, "to_port": "scene" }
    ]
  }
  ```

- ef0a093: Add a `particles_3d` node that draws up to 100,000 copies of its `object` scene as particles placed on the GPU. With the defaults it scatters them once over its `surface` scene, as likely anywhere as anywhere else of the same area, which suits grass or rocks; a `rate`, `lifetime`, `speed`, `spread` and `gravity` make it an emitter. Particles are stateless, so any frame renders alone and the same, and a frame's CPU work doesn't grow with `count`.

  ```json
  {
    "nodes": [
      { "id": 1, "type": "shape_3d", "params": { "shape": "plane", "size": [10, 1, 10] } },
      { "id": 2, "type": "shape_3d", "params": { "shape": "cylinder", "size": [0.03, 0.4, 0.03] } },
      {
        "id": 3,
        "type": "particles_3d",
        "params": { "count": 20000, "seed": 7, "align_to_normal": true, "scale": [0.6, 1.4] }
      }
    ],
    "connections": [
      { "from_node": 1, "to_node": 3, "to_port": "surface" },
      { "from_node": 2, "to_node": 3, "to_port": "object" }
    ]
  }
  ```

- f962b09: A `shape_3d` box takes a material for each face, through `top_material`, `bottom_material`, `left_material`, `right_material`, `front_material` and `back_material`, and `text_3d` and `extrude_3d` take a `side_material` for their walls and bevel, leaving the caps to `material`. A face or side with no material wired uses `material`. They draw from the one mesh as an object for each run of faces sharing a material, so a voxel-style scene needs a shape per voxel instead of one per face, and under `instance_3d` every run is drawn from the same instance buffer. Face materials on a shape other than a box fail the render, naming the node and the input.

  ```ts
  n.shape_3d({
    material: n.material_3d({ color: "#8a5a35" }),
    top_material: n.material_3d({ color: "#5fa04e" }),
  });
  ```

- 4be16fa: `wgsl_shader` takes an optional `camera` scene input, so a shader can line up with a 3D scene without rebuilding the camera from uniforms. The shader reads the scene's camera, chosen as `render_3d` chooses it, as `lumen.view` (world to view), `lumen.projection` (view to clip, for the shader's output aspect ratio) and `lumen.camera_position` (world space). A scene without a camera gives `render_3d`'s default camera, and a shader without a `camera` input sees the matrices as the identity and the position as zero, so existing shaders keep working. Scene inputs need the `3d` feature.

  ```json
  [
    { "id": 5, "type": "camera_3d", "params": { "position": [0, 2, 8], "look_at": true } },
    {
      "id": 6,
      "type": "wgsl_shader",
      "params": { "shader": "…uses lumen.projection * lumen.view…" },
      "in": { "source": [4], "camera": 5 }
    }
  ]
  ```

- e1d88ad: Add `unlit_shadows` to `material_3d`, so an unlit surface can darken where shadows fall on it. An unlit surface shows its base colour as is, multiplied by `1 - unlit_shadows × shadow`, where `shadow` is the fraction of the lights' light that shadows take away at that point, as a `shadow_catcher` measures it. It is 0 by default, which changes nothing, and at 1 a fully shadowed point is black. It reads the shadow maps lit surfaces already use, applies to the shadows of lights with `cast_shadows` on, and does nothing on lit surfaces or with `receive_shadows` off.

  ```json
  {
    "id": 1,
    "type": "material_3d",
    "params": { "color": "#e0c080", "unlit": true, "unlit_shadows": 0.45 }
  }
  ```

## 0.6.0-beta.4

No changes in this release.

## 0.6.0-beta.3

### Minor Changes

- a822c9b: `lumen-server`'s HTTP API has one definition: the new `lumen-server-api` crate holds its request, response, socket-event and error types, the server (de)serialises with them, and `definitions/openapi.json` is generated from them for other implementations of the API. `@lumiscia/lumen-types` exports the generated types (`RenderRequest`, `Render`, `RenderEvent`, `ErrorBody`, `ErrorCode`, `Media`, …), with `errorCodes` (each code and what it means) and `outputFiles` (each output format's content type and extension). `VideoCodec` and `VideoBitDepth` keep their names and now come from that schema.

  Every object on the wire is camelCase. The composition inside a request keeps its own format.

  | Before                                      | Now                                                |
  | ------------------------------------------- | -------------------------------------------------- |
  | `bit_depth` (render request)                | `bitDepth`                                         |
  | `output.jpeg_quality` (render request)      | `output.jpegQuality`                               |
  | `render.outputUrl`                          | `render.url`                                       |
  | `progress.artifactUrl`                      | `render.url`                                       |
  | `progress.renderId`                         | `render.id`                                        |
  | `progress.state`                            | `render.status`                                    |
  | `progress.progress`                         | `render.progress`                                  |
  | `progress.error`                            | `render.error.message`                             |
  | `progress.errorCode`                        | `render.error.code`                                |
  | `progress.retryable`                        | `render.error.retryable`                           |
  | `progress.durationMs`                       | `render.durationMs`                                |
  | `progress.outputBytes`                      | `render.outputBytes`                               |
  | `progress.stage`, `progress.organizationId` | removed (`render.status`, `render.organizationId`) |

  A render has one shape. `POST /renders`, `GET /renders/:id`, `POST /renders/:id/cancel` and `GET /renders/:id/progress` all return it as `render`, and `/progress` no longer adds a second `progress` object:

  ```json
  {
    "render": {
      "id": "r_…",
      "status": "succeeded",
      "progress": 1,
      "url": "/renders/r_…/artifact",
      "createdAt": "2026-11-14T00:00:00Z",
      "inputHash": "…",
      "organizationId": "self-hosted",
      "costMicros": 0,
      "outputBytes": 48213,
      "durationMs": 912
    }
  }
  ```

  When a render fails on a media source, its `error` (and the body of a `409` from its artifact) carries `media`, the engine's `MediaFailure` from `definitions/runtime.schema.json`:

  ```json
  {
    "code": "media.decode",
    "message": "…",
    "retryable": false,
    "media": { "code": "media.decode", "source": "hero.png", "wanted": ["image"], "details": "…" }
  }
  ```

  A `codec` or `bitDepth` that isn't one of the API's values is now refused with `422` and `invalid_request_body` instead of `invalid_quality`. Socket events keep their shape.

  The SDK sends and reads the new names; its public types are unchanged.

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

- b050d65: **Each entry of `diagnosticCodes` says where its code is found and what it means.** An entry is now `{ code, severity, foundBy, meaning }`: `foundBy` is `"check"`, `"render"` or `"check, render"`, and `meaning` is a sentence of Markdown. Each member of `DiagnosticCode` carries the same sentence as its doc comment, so an editor shows it on hover.

  ```ts
  import { diagnosticCodes } from "@lumiscia/lumen-types";

  const entry = diagnosticCodes.find(({ code }) => code === "node.unknown_param");
  // { code: "node.unknown_param", severity: "error", foundBy: "check",
  //   meaning: "A node has a param its type doesn't." }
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

- 28eea4f: **`nodeSpecs` and `nodeSpecByKind` are exported.** They are generated from the composition schema, so an editor reads each node kind's ports, params, defaults, enum options and limits instead of walking the schema itself. They have the shape of the `NodeSpec` types the package already declared.

  ```ts
  import { nodeSpecByKind, nodeSpecs } from "@lumiscia/lumen-types";

  nodeSpecByKind.blur.params[0];
  // { id: "radius", name: "Radius", kind: "float", description: "…", defaultValue: 4,
  //   constraints: { min: 0, step: 0.5 } }
  nodeSpecs.map((spec) => spec.kind); // every node kind, in the schema's order
  ```

- 2a50568: **A template's `render_settings` has the same type as the root's.** `TemplateRenderSettings` is gone from `@lumiscia/lumen-types`; use `RenderSettings`.

  ```ts
  // Before
  import type { TemplateRenderSettings } from "@lumiscia/lumen-types";

  // After
  import type { RenderSettings } from "@lumiscia/lumen-types";
  ```

  A document that still carries the long-retired `background_color` in `render_settings`, or `start_frame`, `duration_frames` or `source_start_seconds` on an audio clip, now fails with the ordinary unknown-field error (`render_settings.background_color: unknown field`) instead of a message that says what to use instead. Remove the key; colour the canvas with a `background` node, and give audio clips `start_ms`, `duration_ms` and `source_start_ms`.

- 3a7cd1a: The HTTP API is described by an OpenAPI 3.1 document, `definitions/openapi.json`, which replaces `definitions/api.schema.json`. It has what the schema had (the request, response, event and error types, now under `components/schemas`) and what it lacked: every route with its method, path and parameters, the body each takes, the status and body of each answer, and the error codes each status carries (`x-lumen-codes`). `@lumiscia/lumen-types` ships it with the two schemas it refers to:

  ```ts
  import openapi from "@lumiscia/lumen-types/openapi.json" with { type: "json" };
  import { apiOperations, apiVersion, type ApiOperationTypes } from "@lumiscia/lumen-types";

  apiOperations.getRender; // { method: "GET", path: "/renders/{id}", request: "none", response: "json" }
  type Created = ApiOperationTypes["createRender"]["response"]; // CreateRenderResponse
  ```

  `lumen-server` builds its router from the same table of routes, so it serves the document's routes and no others, and `GET /health` answers `version`, the `info.version` of the document the server implements (`"0.6"`). The descriptions in `errorCodes` no longer start with a status: the document says which statuses carry which code.

  A host of the API can be checked against the document with the SDK's suite, `LUMEN_API_URL=... LUMEN_API_TOKEN=... pnpm test:conformance` in this repository, with a profile file for what it does differently on purpose (`definitions/README.md`).

  **Render webhooks** follow the Standard Webhooks payload as well as its signature. `verifyWebhook` returns the event with the render inside it, the same `Render` that `getRender` returns:

  ```ts
  // Before
  const event = await verifyWebhook({ body, headers, secret });
  event.event; // "render.succeeded"
  event.id;
  event.artifactUrl;
  event.error; // string

  // Now
  const event = await verifyWebhook({ body, headers, secret });
  event.type; // "render.succeeded" | "render.failed"
  event.timestamp;
  event.data.id;
  if (event.type === "render.succeeded") event.data.url;
  if (event.type === "render.failed") event.data.error.message;
  ```

  A host that sends webhooks posts `{ "type", "timestamp", "data": <render> }`; the flat body with `event`, `artifactUrl` and a string `error` is no longer accepted. `lumen-server` still delivers none.

- edc2aa0: The types of what the engine returns while it runs (diagnostics, the media inventory, media failures, model info, the audio plan and frame requirements) are generated from the engine's own Rust types, so they can no longer drift from the JSON it writes. Their schema is `definitions/runtime.schema.json`.

  Some exports have new names:

  | Before                    | Now                             |
  | ------------------------- | ------------------------------- |
  | `LumenDiagnostic`         | `Diagnostic`                    |
  | `LumenDiagnosticSeverity` | `Severity`                      |
  | `LumenModelInfo`          | `ModelInfo`                     |
  | `LumenModelAnimation`     | `AnimationInfo`                 |
  | `LumenModelMaterial`      | `MaterialInfo`                  |
  | `LumenModelCamera`        | `CameraInfo`                    |
  | `NodeParamLocation`       | `NodeParamAt`                   |
  | `MediaFailureKind`        | `AssetKind` (also names `font`) |

  `Diagnostic.code` is now a `DiagnosticCode`, a union of every code the engine reports that still accepts any other string, because a newer engine can add codes. `diagnosticCodes` lists each code with its severity:

  ```ts
  import { diagnosticCodes, type Diagnostic } from "@lumiscia/lumen-types";

  const warnings = new Set<string>(
    diagnosticCodes.filter(({ severity }) => severity === "warning").map(({ code }) => code),
  );
  const isWarning = (diagnostic: Diagnostic) => warnings.has(diagnostic.code);
  ```

  The kinds in a `MediaInventory` are `AssetKind`s, which include `font`, where they were `MediaSourceKind`s. `MediaSourceKind` itself is unchanged.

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

## 0.6.0-beta.2

No changes in this release.

## 0.6.0-beta.1

### Patch Changes

- ce70b5c: `image_plane_3d` takes `region`, `[x, y, width, height]` in its source's pixels, to show only that part of a raster on a rectangle that covers just that part.

  A plane with a region is where it would be and as big as it would be with the whole source on it, so it looks as a plane showing a `crop` of that region does and the two can be swapped. `width` is still the width of the whole source, and `position`, `rotation` and `scale` pivot about the whole source's centre. A region is cut off at the source's edges as `crop`'s is. Each number takes an integer or an expression; the whole `region` cannot be an expression. Unset shows the whole source, as before.

  Planes with regions of one source share its texture and its mip levels and draw together, so a region costs nothing beyond the plane, even one that changes every frame. A `crop` before each plane makes a raster the size of the source and a draw for every piece, on every frame it changes. Cutting a 1080p raster into 63 planes at 120 frames takes 0.6 s, holds 204 MB and submits 2 passes a frame, where 63 crops took 7.2 s, held 1.2 GB and submitted 64.

  ```json
  {
    "id": 4,
    "type": "image_plane_3d",
    "params": { "width": 16, "region": [320, 180, 640, 360], "position": [0, 0, -2] }
  }
  ```

  Sampling is kept inside the region, so what is outside it isn't meant to show, however small the plane is drawn. The price is under strong minification: the band along each edge of the region that is inside the source, and all of a narrow region, is sampled from a sharper mip level than its footprint, because a texel of a shared level can hold pixels from both sides of the edge. That band can alias or shimmer where a `crop` would be smooth.

## 0.6.0-beta.0

### Minor Changes

- ec34c26: Small 3D API cleanups.

  `image_plane_3d`'s default `width` is 1. Every other 3D primitive defaults to one world unit (a `shape_3d` has `size` `[1, 1, 1]`), so a plane with no params is as wide as a default box beside it. For a 16:9 source about a unit tall, set `"width": 1.6`.

  `image_plane_3d` takes `opaque` (default false). A plane drawn blended, as every plane is by default, is ordered by its centre among the blended objects and doesn't write depth, so it can show in the wrong order against other blended objects it crosses. With `opaque` on, the plane is drawn with the opaque objects and writes depth, so it is ordered by depth against anything it intersects. Use it for a source with no transparent pixels. Alpha is ignored then, the colour's alpha, `opacity` and the source's: a transparent pixel shows its colour at full opacity, which is black for a fully transparent one, and a half-transparent one shows its colour undimmed. `opaque` casts a shadow over the whole rectangle, and has no effect on a `shadow_catcher`, which is always drawn as one.

  ```json
  {
    "id": 2,
    "type": "image_plane_3d",
    "params": { "width": 2, "rotation": [0, 45, 0], "opaque": true }
  }
  ```

  A gradient given as a 3D colour, `color` on `shape_3d`, `image_plane_3d`, `text_3d` or `light_3d`, or `fog_color` on `render_3d`, fails `check` with `node.invalid_param` at that param's path, such as `/nodes/3/params/color`, instead of failing the render. These params' schema type is a color rather than a paint, so `NodeParamKind` has a `"color"` member and the generated TypeScript types of these params don't accept a gradient. No expression can produce a gradient, so nothing but a composition built in Rust rather than parsed from JSON can still reach the render-time "3D colours must be solid" error.

- 4bacce6: **Video output with an alpha channel.** Two new output formats hold alpha: `mov`, ProRes 4444 from `prores_ks` (`yuva444p10le`) with AAC audio, and `webm`, VP9 from `libvpx-vp9` (`yuva420p`, tagged `alpha_mode=1`) with Opus audio from `libopus`. A render asks for alpha with the request's `alpha`, `lumen --alpha` or the SDK's `render(..., { alpha: true })`, which win over `render_settings.alpha`, as `codec` does. The default stays opaque, and an `mp4` is unchanged.

  ```json
  { "render_settings": { "width": 1920, "height": 1080, "alpha": true } }
  ```

  ```json
  { "composition": { "...": "..." }, "alpha": true, "output": { "format": "webm" } }
  ```

  The colour is straight, as a PNG of the frame holds it: the premultiplied linear colour is unpremultiplied in linear light, sRGB-encoded and converted to BT.709 limited range once, from float, with the same ordered dither as opaque output. Alpha is full range and never dithered, and a fully transparent pixel is black with neutral chroma. VP9's 4:2:0 chroma is the alpha-weighted average of each 2x2 block, `Σ aᵢ·cᵢ / Σ aᵢ`, so transparent pixels don't darken edges.

  `codec` takes `prores` and `vp9` alongside `h264`, `hevc` and `av1`. A `mov` or `webm` without a codec gets its own; `mp4` holds `h264`, `hevc` and `av1`, `mov` holds `prores` and `webm` holds `vp9`, and anything else is refused with `invalid_output`. ProRes is always 10-bit, VP9 with alpha 8-bit, and either also encodes opaque video. Every built-in preset but `lossless` has `prores_ks` settings (quantiser 8, 4 and 2), and every one has `libvpx-vp9` settings (constant quality, `cpu-used` 0 to 5 as its speed). No hardware encoder writes alpha: auto selection goes straight to the software encoder, and a pinned hardware encoder is refused with `invalid_quality`. Alpha in an `mp4`, or with `h264`, `hevc` or `av1`, is an error, never an opaque video, as is a `prores_ks` option that leaves a profile other than 4444 or, with alpha, an `alpha_bits` other than 16, either of which drops the alpha plane. A composition with audio is refused with `invalid_output` when the render is requested if this FFmpeg has no encoder for the container's audio (`libopus` for WebM, AAC otherwise).

  **Breaking, Rust API:** `lumen_server::render::resolve_encoder` takes the `OutputFormat` after the composition and returns a `ServerRenderError` (`invalid_output` or `invalid_quality`) rather than an `anyhow::Error`. `OutputFormat` has `Mov` and `Webm`, `OutputCodec` and `EncodeCodec` have `ProRes` and `Vp9` (so `EncodeCodec::ALL` has five), and `OutputSettings` has `alpha`. In `lumen-ffmpeg`, `VideoEncoderConfig::alpha`, `VideoEncoderChoice::with_alpha`, `QualityRequest::alpha`, `check_alpha` and `check_audio_encoder` are new, `EncoderFamily` has `Vpx` and `ProRes`, `PixelFormat` has `Yuva420p`, `Yuv444p10` and `Yuva444p10`, and `check_bit_depth` refuses 8-bit ProRes. `lumen_engine::gpu::YuvConverter` also converts to `Yuva420p`, `Yuv444p10` and `Yuva444p10`. Code matching these enums exhaustively needs the new arms.

  An audio encoder now writes the codec it was opened with, where it was always tagged AAC.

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

- c4d3140: 3D scenes can be lit by an HDR environment map. Set `environment_map` on `render_3d` to an equirectangular Radiance `.hdr` or OpenEXR `.exr` file, by path or as `asset:<id>`, and it replaces the built-in studio: surfaces take their diffuse light and their reflections from it, rough ones blurred as much as their roughness. `environment` stays its brightness and `environment_rotation` turns it about +Y in degrees. A scene lit by a map and no lights gets no default lights. The map's centre is the view along -Z, with +X to its right and +Y at its top.

  `environment_background` shows the map behind the scene, through the exposure and tone mapping, and makes the render opaque; `environment_background_blur` blurs it from 0 (sharp) to 1. Shadow catchers darken the background by the light their shadows take away:

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "model_3d",
        "params": { "source": "asset:fox", "scale": [0.02, 0.02, 0.02] }
      },
      {
        "id": 2,
        "type": "shape_3d",
        "params": { "shape": "plane", "size": [10, 1, 10], "shadow_catcher": true }
      },
      {
        "id": 3,
        "type": "light_3d",
        "params": {
          "light": "directional",
          "intensity": 2,
          "rotation": [-55, -40, 0],
          "cast_shadows": true
        }
      },
      {
        "id": 4,
        "type": "camera_3d",
        "params": { "position": [0, 1.4, 4.2], "look_at": true, "target": [0, 0.7, 0] }
      },
      { "id": 5, "type": "merge_3d" },
      {
        "id": 6,
        "type": "render_3d",
        "params": {
          "environment_map": "asset:studio",
          "environment_rotation": 90,
          "environment_background": true,
          "environment_background_blur": 0.3
        }
      },
      { "id": 7, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 5, "to_port": "objects" },
      { "from_node": 2, "to_node": 5, "to_port": "objects" },
      { "from_node": 3, "to_node": 5, "to_port": "objects" },
      { "from_node": 4, "to_node": 5, "to_port": "objects" },
      { "from_node": 5, "to_node": 6, "to_port": "scene" },
      { "from_node": 6, "to_node": 7, "to_port": "source" }
    ]
  }
  ```

  Each map is read and prefiltered once and kept while renders use it; turning it or changing its brightness doesn't read it again. Files over 256 MiB, maps over 8192 pixels a side or 8192 × 4096 in all, and multi-part, deep or mip-mapped EXR files are refused before they are decoded, and larger maps are shrunk to 4096 × 2048 as they are read. Non-finite and negative pixels read as black, and a map that isn't 2:1 is stretched over the whole sphere. The server accepts `.hdr` and `.exr` uploads as `environment` media with their `width` and `height`.

  Limitations: a map is decoded and prefiltered on the render thread the first time a render uses it, so that frame takes about 0.35 s longer for a 2K or 4K map and about 0.5 s for an 8K one. The server's upload check decodes the whole map too, taking up to about half a second of CPU and 130 MiB at peak for an 8192 × 4096 file.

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

- c4d3f90: `image_plane_3d` shows a raster on a flat rectangle in a 3D scene, so text, video, an image or any other 2D node can sit in depth under a real camera. Its `source` input takes the raster, and it outputs a scene like `shape_3d`, with the same `position`, `rotation`, `scale` and material params. A video or image works the same way: wire a `media_in`, or a `resize` of one, into `source`. `width` is in world units and the height follows the source's aspect ratio, taken from its full display size; a `clip` keeps the canvas its content declares, padding or cropping the content to it, rather than the composition's.

  A plane is `unlit` and `double_sided` by default, so one that faces the camera shows its source's colours as in 2D, to within rounding, whatever `render_3d`'s `exposure` and `tone_mapping`. Set `unlit` to false to light it, with the raster as its base colour; `color` multiplies the raster, and `emissive` scales with it. A plane is drawn blended unless `opaque` is on, back to front with other blended objects, so its transparent texels show what is behind it and never hide it, and `opacity` multiplies the source's alpha. Seen from behind, the raster is mirrored. Planes are ordered by their centres, so planes that intersect, or overlap while crossing in depth, can show in the wrong order; layers separated in depth, and opaque shapes in front of or behind planes, are ordered correctly. A source keeps its detail when it is shown at its own size or larger, where `render_3d`'s `supersample` only antialiases the plane's edges; shown smaller, it is filtered with mipmaps before `supersample` averages it.

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "text",
        "params": {
          "content": "Lumen",
          "font_family": "Inter",
          "font_size": 160,
          "position": [420, 280]
        }
      },
      {
        "id": 2,
        "type": "image_plane_3d",
        "params": { "width": 4, "position": [0, 0, -1], "rotation": [0, 25, 0] }
      },
      { "id": 3, "type": "render_3d" },
      { "id": 4, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 2, "to_port": "source" },
      { "from_node": 2, "to_node": 3, "to_port": "scene" },
      { "from_node": 3, "to_node": 4, "to_port": "source" }
    ]
  }
  ```

  Wiring a raster into a scene input now fails `connection.wrong_kind` with a message that names `image_plane_3d`.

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

- d3e4ce9: **Breaking: the compositor works in linear light.** Every raster is now `Rgba16Float`, linear with BT.709 primaries and premultiplied alpha, with 1.0 as SDR white and room above it. JSON colours, images and video are sRGB-encoded and decode on the way in; `media_output` composites over black for opaque targets, encodes back to sRGB and quantises once. An 8-bit image passed straight through comes out byte for byte, and JSON colours render as the codes they name.

  **Pixel output changes** wherever colours mix:

  - Fades, normal merges, masks, blurs, glow, shadows, motion blur, transform and resize sampling, and antialiased edges of shapes and text mix light, not sRGB codes. 50% white over black is code 188, not 128, and a blurred black-white edge is brighter. Small dark text on a light background looks lighter, and light text on dark looks bolder.
  - A luma matte is the linear BT.709 luminance of the mask.
  - `render_3d`'s depth and normal output keeps its values in the working space, so a node reading it reads the value itself, while an 8-bit output encodes them as light: a depth of 0.5 is code 188, not 128.
  - Non-normal blend modes (`multiply`, `screen`, `overlay`, ...), `levels`, `hue_saturation`, the `color_grade` LUT, `exposure`'s contrast and offset, `displacement_map` and `fractal_noise` still work on sRGB-encoded values, so mid grey stays 128 and they look as they did, but what they composite onto is now linear. `exposure` multiplies linear light by 2^stops.
  - 8-bit output is ordered-dithered across the whole code step, so a flat area keeps its value as its mean and smooth gradients lose their banding, except within a tenth of a code of a code, where the output is that code exactly. That keeps 8-bit content and JSON colours bit-exact, dither on or off; a gradient that slow is flat for a tenth of a code at each end of each step. The YUV every video encoder takes is dithered in its final format; `GpuCompositionRenderer::set_output_dither(false)` turns it off.
  - Quantised colour never exceeds quantised alpha, and a pixel whose alpha rounds to 0 is transparent black.
  - Opaque outputs, video and JPEG, composite over black in linear light: half-covered red is code 188, not 128. PNG stills keep straight alpha, quantised from the straight colour.
  - Straight-alpha images are premultiplied on the GPU in linear light, so translucent PNG edges no longer darken. Premultiplied YUV video keeps colour brighter than its alpha.
  - Motion blur sums its samples in 32-bit float and divides once, so a still source comes through unchanged at any sample count. Glow keeps its light above 1 with alpha at most 1. Every raster holds finite values: `exposure`, `levels`, `hue_saturation`, the `color_grade` LUT, merges, glow and shadow clamp light to the largest half float (65504) and make NaN 0, and a `wgsl_shader`'s output has the same done to it, with its alpha clamped to `0..=1`.

  **Migrating a `wgsl_shader`:** inputs are linear and premultiplied, and values above 1 are kept. The output, and any storage texture you declare, must be `texture_storage_2d<rgba16float, write>`; a shader declaring `rgba8unorm` fails with a message saying so. Colour uniforms arrive decoded to linear and premultiplied; numbers and vectors arrive as written. The prelude has `lumen_srgb_to_linear` and `lumen_linear_to_srgb` for formulas that need encoded values:

  ```wgsl
  let color = textureLoad(input0, vec2<i32>(id.xy), 0);
  let encoded = lumen_linear_to_srgb(color.rgb / max(color.a, 1e-6));
  let curved = encoded * encoded * (3.0 - 2.0 * encoded); // a formula written for sRGB codes
  textureStore(output, vec2<i32>(id.xy), vec4<f32>(lumen_srgb_to_linear(curved) * color.a, color.a));
  ```

  **Rust API:** `MediaFrame::RawRgba` holds straight colour, which images now use; `premultiply_rgba_in_place_if_needed` is gone. `VulkanVideoTarget` and `CudaNvencTargetPool` render from `Rgba16Float`. `GpuCompositionRenderer::set_output_alpha` takes an `OutputAlpha`: `Premultiplied` (the default), `Straight`, or `Opaque`, which composites over black for targets without alpha; the server, bench and browser preview set it per output. A float output format takes the working space unchanged, linear and premultiplied.

- 89568da: A node param is declared as a media source in one place, and a composition can list what it needs before it renders.

  A param struct marks a `String` param with `#[media(image, video)]`, `#[media(model)]` or `#[media(environment)]`, and `by = kind` names the enum param that picks among several kinds. `media_in.source`, `model_3d.source`, `render_3d.environment_map` and an audio clip's `source_id` are declared this way. Asset validation, the schema and the browser preview now read the declaration instead of each knowing which nodes take sources.

  `Composition::media_dependencies()` returns the distinct sources a composition's nodes and audio clips name as written, with the kinds each use reads and where it is used (node and param, or audio clip, inside a template too). A source an expression computes is listed as dynamic, and the font families text uses are listed apart from media. The browser bindings expose it as `mediaDependencies(compositionJson)`, typed as `MediaInventory` in `@lumiscia/lumen-types`.

  The generated schema gives each such param `x-lumen-media` (`{ "kinds": ["image", "video"], "selectedBy": "kind" }`), and `@lumiscia/lumen-types` exports the generated `nodeMediaSources` table (node kind → param → kinds) with `MediaSourceParam` and `MediaSourceKind`. The preview reads it to tell what a `media` entry holds.

  **Breaking for Rust:** `PropertyDef` has a `media` field, and the `Node` and `NodeParams` traits have a required `for_each_media_source`; hand-written implementations must add it (the `Node` and `Delegate` derives do). `lumen_engine::media::resolve_asset_of` accepts any of several kinds. `LumenPreviewBindings` has a required `mediaDependencies`, so a bindings object built by hand must add it. Compositions change in one way only: a name in `compositions` may be at most 256 bytes long; a longer one fails with `document.invalid`.

- 16aae16: `model_3d` draws more of glTF:

  - **Vertex colours** (`COLOR_0`, RGB or RGBA, float or normalised 8- or 16-bit) multiply the base colour in linear light, as its factor and texture do, lit or unlit, and their alpha blends or masks with it.
  - **A second set of texture coordinates** (`TEXCOORD_1`): each map reads the set its `texCoord` names. A map naming a third set is left out.
  - **`KHR_texture_transform`** on every map: offset, rotation and scale, and its own `texCoord`, which overrides the map's. Rotation turns as the Khronos sample renderer and three.js do.
  - **Morph targets**: position and normal displacements, blended on the GPU by the mesh's or node's default weights and by clips animating `weights`, before skinning. Tangent displacements are ignored. A mesh may have up to 256 targets, and a model up to 4,000,000 displacements (one for each vertex of each target) and 1,048,576 weights; a scene draws up to 1,048,576 weights in a frame. A weight may be at most 10,000 either way (a clip sample overshooting it is held to it), and a vertex its targets would move past what a float holds at that weight is rejected. Shadows hold a morphed mesh at whatever weights it is drawn with. Morphed normals are unit length before skinning, falling back to the unmorphed normal where targets cancel it, and every vertex normal is normalised before it is interpolated. Draco-compressed primitives with morph targets are rejected. A model with still weights is kept across frames like any still model, and only the weights are uploaded each frame while a clip plays them. A clip's `duration` counts its weight channels.
  - **The model's own lights and cameras**, opt-in. `lights: true` adds its `KHR_lights_punctual` lights where its nodes place them. Their units are `light_3d`'s: a directional light's lux and a point or spot light's candela are used as they are, so a point light of intensity `I` lights a surface `d` metres away as a directional light of `I / d²` does, and a spot light fades from its inner cone to its outer one. A light whose colour times intensity overflows is rejected. They cast no shadows. `camera` views the scene from one of the model's cameras, by name or else index, placed by the first node that places it without that node's scale; it counts as a `camera_3d` at the model, so the first camera in the scene still wins, and the output's aspect ratio is used. `modelInfo` and an uploaded model's `metadata` list the cameras (`index`, and `name` when named).

  Points, lines, and triangle strips and fans are still not drawn, and now raise a `scene.model_primitives_skipped` warning naming the model and how many were left out.

  Nothing in a composition breaks, but models now look as their files describe: vertex colours tint them, maps naming `TEXCOORD_1` read it instead of the first set, and morph targets move them. Files requiring `KHR_texture_transform` or `KHR_lights_punctual` are no longer rejected. `LumenModelInfo` gains `cameras`, and the Rust `ModelInfo` a `cameras` field.

  ```json
  {
    "id": 1,
    "type": "model_3d",
    "params": { "source": "asset:robot", "animation": "Talk", "lights": true, "camera": "Closeup" }
  }
  ```

  ```ts
  import { createLumenBindings } from "@lumiscia/lumen-bindings";
  import { nodes } from "@lumiscia/lumen-shared";

  const robot = nodes.model_3d({
    source: "asset:robot",
    animation: "Talk",
    lights: true,
    camera: "Closeup",
  });
  const { modelInfo } = await createLumenBindings().preview();
  const { cameras } = modelInfo(bytes); // [{ index: 0, name: "Closeup" }]
  ```

- b9cc4f1: `model_3d` puts a glTF model in a 3D scene. Its `source` is a binary glTF (`.glb`) file, a path or `asset:<id>`, with its buffers and images packed inside it. It draws the model's default scene with its materials, and plays one of its animation clips: `animation` names the clip, by its name or its index, and empty plays none. `animation_speed` multiplies the clip's speed, `animation_offset` starts it that many seconds in, and `animation_loop`, on by default, plays it again from its start once it ends; off, the model holds the clip's last pose. `position`, `rotation` and `scale` place the model like any other scene node. A clip or material the model lacks fails the render with a message listing the ones it has. A model that plays no clip, or plays one at speed 0, is drawn once and kept across frames, like a still shape.

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "model_3d",
        "params": {
          "source": "asset:fox",
          "animation": "Walk",
          "scale": [0.02, 0.02, 0.02],
          "rotation": [0, 90, 0]
        }
      },
      { "id": 2, "type": "render_3d" },
      { "id": 3, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 2, "to_port": "scene" },
      { "from_node": 2, "to_node": 3, "to_port": "source" }
    ]
  }
  ```

  A raster wired into `texture` replaces the material `texture_material` names, shown unlit with its colours as in 2D and sampled as `image_plane_3d` samples it. That puts a video on a television's screen:

  ```json
  {
    "nodes": [
      { "id": 1, "type": "media_in", "params": { "kind": "video", "source": "asset:trailer" } },
      {
        "id": 2,
        "type": "model_3d",
        "params": { "source": "asset:television", "texture_material": "screen" }
      },
      { "id": 3, "type": "render_3d" },
      { "id": 4, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 2, "to_port": "texture" },
      { "from_node": 2, "to_node": 3, "to_port": "scene" },
      { "from_node": 3, "to_node": 4, "to_port": "source" }
    ]
  }
  ```

  What is read from the model:

  - The default scene's node hierarchy, with each node's matrix or translation, rotation and scale.
  - Triangle meshes: positions, normals (faces without them are lit flat), the first set of texture coordinates, and indices. Quantized attributes (`KHR_mesh_quantization`) are read too.
  - Metallic-roughness materials: base colour, metallic-roughness, normal, emissive and occlusion textures, with the normal scale and occlusion strength; opaque, mask and blend alpha modes; double-sided materials; `KHR_materials_unlit` and `KHR_materials_emissive_strength`.
  - PNG and JPEG textures, with their samplers' wrap and filter modes.
  - Skins, and animation clips of node translation, rotation and scale with step, linear and cubic-spline interpolation.

  What isn't:

  - Files outside the `.glb`: a model that refers to one is rejected.
  - glTF extensions this release doesn't read, such as `KHR_materials_clearcoat`. A model that requires one is rejected naming it; one that only uses it optionally loads without it.
  - Points, lines, and triangle strips and fans. A model with them loads and draws without them, with a `scene.model_primitives_skipped` warning.

  The Lumen server takes `.glb` uploads as `model` assets, checking each by reading it as renders do.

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

- c0f96e6: `render_3d` can output its scene's depth or view-space normals as a raster for 2D effects such as fog, depth of field or relighting. Its new `output` param is `"color"` (the default, which renders as before), `"depth"` or `"normal"`. A node still has one output: a composition that wants colour and depth wires the same scene into two `render_3d` nodes, and the second shares the models, meshes and image-plane sources the first loaded.

  - `depth` is the distance along the camera's view, mapped from 0 at `depth_near` to 1 at `depth_far` (each 0 by default, which uses the camera's `near` or `far`), as opaque grey, and 1 where nothing is drawn. Rasters hold half floats, finest near 0, so set the range around the part of the scene the effect needs.
  - `normal` is the shaded normal (after normal maps, morph targets and skinning, reversed on the back of a double-sided surface) in the camera's space, +X right, +Y up, +Z towards the camera, stored as `n * 0.5 + 0.5`, opaque, and transparent where nothing is drawn.

  Both are stored as data, with no transfer function (an 8-bit output encodes them as it does light, so a depth of 0.5 is code 188), skip lighting, shadows and the environment, and ignore `supersample`: each pixel is the nearest surface at its centre. Opaque surfaces write them, masked ones where they reach their cutoff, and blended ones, such as image planes, where their alpha reaches half.

  Fog with existing nodes, `merge` with a luma mask: the scene is drawn twice, the colour render is the merge's `base`, a background is its `overlay`, and the depth render is its `mask`.

  ```json
  {
    "nodes": [
      { "id": 1, "type": "shape_3d" },
      { "id": 10, "type": "render_3d" },
      {
        "id": 11,
        "type": "render_3d",
        "params": { "output": "depth", "depth_near": 3, "depth_far": 14 }
      },
      { "id": 12, "type": "background", "params": { "paint": [205, 215, 228, 255] } },
      { "id": 13, "type": "merge", "params": { "mask_mode": "luma" } },
      { "id": 14, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 10, "to_port": "scene" },
      { "from_node": 1, "to_node": 11, "to_port": "scene" },
      { "from_node": 10, "to_node": 13, "to_port": "base" },
      { "from_node": 12, "to_node": 13, "to_port": "overlay" },
      { "from_node": 11, "to_node": 13, "to_port": "mask" },
      { "from_node": 13, "to_node": 14, "to_port": "source" }
    ]
  }
  ```

- 5233133: 3D scenes, in a new `scene` node category. `shape_3d` makes a box, sphere, plane, cylinder, torus or cone; `camera_3d` is a perspective or orthographic viewpoint that can aim at a `target`; `light_3d` is a directional, point, spot or ambient light; and `merge_3d` groups any of them under one transform. Each outputs a scene, which only scene inputs take. `render_3d` draws the scene wired to its `scene` input into a raster with a transparent background, so it composites like any other layer: metallic-roughness lighting from the scene's lights and a built-in studio environment whose brightness is `environment`, opaque objects hiding what is behind them and blended ones (`opacity` below 1) drawn over them from back to front, with `exposure`, `tone_mapping` (`none`, `aces` or `agx`), fog, and `supersample` for antialiasing. A scene without lights gets a default key light and ambient fill, and one without a camera is seen from 5 units along +Z.

  World units are metres, Y is up and cameras look down -Z. `position`, `rotation` and `scale` are `[x, y, z]` values, so one expression can move all three axes, and a shape's `size` is its width, height and depth. `rotation` is in degrees, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z. A light's `intensity` is a unitless multiplier.

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "shape_3d",
        "params": {
          "shape": "torus",
          "rotation": "=vec3(70, frame * 3, 0)",
          "color": "#e6b45a",
          "metallic": 1,
          "roughness": 0.25
        }
      },
      { "id": 2, "type": "camera_3d", "params": { "position": [0, 1.5, 4], "look_at": true } },
      { "id": 3, "type": "merge_3d" },
      { "id": 4, "type": "render_3d", "params": { "tone_mapping": "agx" } },
      { "id": 5, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 3, "to_port": "objects" },
      { "from_node": 2, "to_node": 3, "to_port": "objects" },
      { "from_node": 3, "to_node": 4, "to_port": "scene" },
      { "from_node": 4, "to_node": 5, "to_port": "source" }
    ]
  }
  ```

  A `render_3d` whose scene has no expressions is kept across frames like any other still layer. Wiring a scene into a raster input fails `connection.wrong_kind`, whose message says to draw it through a `render_3d`. Rust embedders get the rendering behind the engine's new `3d` feature, which `lumen-server` and the WebAssembly bindings turn on; without it, a composition with any scene node fails `check` with the new `node.unsupported` code. The maths and meshes that need no GPU are in the new `lumen-engine-3d` crate.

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

- 0382574: 3D lights can cast shadows. Turn on `cast_shadows` on a directional, spot or point `light_3d`, and objects between it and others block its light. `shadow_softness`, 0.02 by default, is how wide in world units shadow edges blur. A directional light's shadows cover what the camera sees of the scene out to `shadow_distance`, 50 by default, measured from the camera along its view, and fade out over its last tenth. Its shadow map spreads over that much of what the camera sees, so a larger distance trades sharpness for reach, while a scene the camera sees nearer keeps its full sharpness. A spot light's shadows cover its cone, up to 170° across, and a point light's reach every direction. A `render_3d` draws shadows for the first 8 lights casting them in its scene, and the rest light the scene without shadows, named in a `scene.shadow_limit` warning. A scene with no light casting shadows renders exactly as before.

  `shape_3d`, `image_plane_3d` and `model_3d` take `cast_shadows` and `receive_shadows`, both on by default. Unlit and glowing surfaces cast shadows too, so a shape standing in for a light, such as a bulb around a point light, needs `cast_shadows` off. Masked surfaces cast shadows only where they aren't cut away, blended ones where their alpha is at least 0.5, a model's in the shape of its current pose, and an image plane's in the shape of its raster's alpha.

  On `shape_3d` and `image_plane_3d`, `shadow_catcher` shows nothing but the shadows falling on the surface: transparent black that darkens what the render is composited over by as much light as the shadows take away, times the colour's alpha, `opacity` and an image plane's raster's alpha, whether or not it is `unlit`. It shows none of its colours, hides what is behind it wherever that alpha isn't 0, and casts no shadows. That grounds a model on 2D footage or a flat background:

  ```json
  {
    "nodes": [
      { "id": 1, "type": "background", "params": { "paint": [70, 130, 160, 255] } },
      {
        "id": 2,
        "type": "model_3d",
        "params": { "source": "asset:fox", "animation": "Walk", "scale": [0.02, 0.02, 0.02] }
      },
      {
        "id": 3,
        "type": "shape_3d",
        "params": { "shape": "plane", "size": [10, 1, 10], "shadow_catcher": true }
      },
      {
        "id": 4,
        "type": "light_3d",
        "params": {
          "light": "directional",
          "intensity": 3,
          "rotation": [-55, -40, 0],
          "cast_shadows": true,
          "shadow_softness": 0.04
        }
      },
      { "id": 5, "type": "light_3d", "params": { "light": "ambient", "intensity": 0.4 } },
      {
        "id": 6,
        "type": "camera_3d",
        "params": { "position": [0, 1.4, 4.2], "look_at": true, "target": [0, 0.7, 0] }
      },
      { "id": 7, "type": "merge_3d" },
      { "id": 8, "type": "render_3d" },
      { "id": 9, "type": "merge" },
      { "id": 10, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 2, "to_node": 7, "to_port": "objects" },
      { "from_node": 3, "to_node": 7, "to_port": "objects" },
      { "from_node": 4, "to_node": 7, "to_port": "objects" },
      { "from_node": 5, "to_node": 7, "to_port": "objects" },
      { "from_node": 6, "to_node": 7, "to_port": "objects" },
      { "from_node": 7, "to_node": 8, "to_port": "scene" },
      { "from_node": 1, "to_node": 9, "to_port": "base" },
      { "from_node": 8, "to_node": 9, "to_port": "overlay" },
      { "from_node": 9, "to_node": 10, "to_port": "source" }
    ]
  }
  ```

  The GPU recorder can draw into a depth target alone and sample it with a comparison sampler.

- f045a94: **Opt-in 10-bit video output.** A render can ask for 10 bits per sample with `hevc` or `av1`: the request's `bit_depth`, `lumen --bit-depth 10` or the SDK's `render(..., { bitDepth: 10 })`, which win over `render_settings.bit_depth`, which wins over a custom preset's `bit_depth` in the quality config, as `codec` does. The default stays 8 everywhere.

  ```json
  { "render_settings": { "width": 1920, "height": 1080, "codec": "hevc", "bit_depth": 10 } }
  ```

  The renderer quantises its float working space straight to 10-bit BT.709 limited range (Y 64 to 940, C 64 to 960), with the same ordered dither as 8-bit. `libx265` and `libsvtav1` encode `yuv420p10le` (HEVC Main 10, AV1 Main); `hevc_vulkan`, `av1_vulkan` and NVENC take P010 where the device supports it. H.264 is always 8-bit and VideoToolbox has no 10-bit path, so asking either for 10 bits is an error. An encoder that can't write 10 bits is skipped like one that won't open, and a pinned one fails the render: a 10-bit request never comes out at 8.

  **CPU encoders now get dithered YUV from the GPU.** Every encoder that takes CPU frames, at either depth, receives YUV 4:2:0 converted on the GPU from float colour and quantised once, so 8-bit CPU output is dithered in its final domain too and no longer passes through swscale. Its chroma is the 2x2 average of encoded colour, as the Vulkan and NVENC paths already were, so 8-bit `libx264`, `libx265` and `libsvtav1` output changes slightly.

  **Rust API:** `VulkanVideoTarget::nv12(renderer, size)` is `VulkanVideoTarget::new(renderer, size, BitDepth, dither)`, and `CudaNvencTargetPool::rgba8(renderer, size)` is `CudaNvencTargetPool::new(renderer, size, BitDepth, dither)`. `VulkanVideoFrame::new` takes a `VulkanFrameLayout` (`nv12` or `p010`) in place of a width and height. `lumen_engine::gpu::YuvConverter` converts a frame to `Nv12`, `P010`, `Yuv420p` or `Yuv420p10`. In `lumen-ffmpeg`, `VideoEncoderConfig::bit_depth`, `VideoEncoderChoice::with_bit_depth`, `QualityRequest::bit_depth`, `check_bit_depth` and `MuxedEncoder::cpu_input_format` are new, `PixelFormat` has `Yuv420p` and `Yuv420p10`, and `write_video_frame` takes YUV frames in the encoder's own format as well as RGBA8, which a 10-bit encoder refuses.

  Output streams are now tagged with centred chroma (`chroma_location=center`), which is where the 2x2 average puts it. An encoder option that would change the pixel format, and with it the bit depth, is an error when the encoder opens.

- ef94bcb: `text_3d` extrudes text into a solid in a 3D scene. It shapes `content` as a `text` node with the same font and layout would, with its kerning, ligatures, font fallback and wrapping, then extrudes each glyph's outline `depth` deep along Z, centred on `position`, with front and back caps that keep counters open. `bevel_size` and `bevel_segments` round the edges off in a quarter-round profile, or a flat 45° chamfer at 1 segment; a glyph whose strokes are too thin for the bevel gets the widest one that fits it. It takes the `position`, `rotation`, `scale` and material params of a `shape_3d`.

  `font_size` is in world units, the height of the em square, so at the default of 1 a word stands about as tall as a default `shape_3d` box is wide. `max_width`, `letter_spacing` and `line_height` are in world units too. `alignment_horizontal` and `alignment_vertical` align lines as in 2D and choose which point of the text's box sits at `position`, its centre by default.

  Geometry is built in ems and kept per glyph, so repeated glyphs share one mesh and animating `font_size`, or `depth` of text without a bevel, builds nothing again; animating a bevelled text's `depth`, `bevel_size` or `font_size` builds its glyphs again. Glyph meshes are kept up to 64 MiB, least recently used first. Animating a `text_3d`'s transform or material costs no more than a `shape_3d`'s.

  Text is bounded while it is built. A node draws at most as many glyphs as the host's text glyph limit allows a `text` node, and at most 4000000 vertices and 12000000 indices, which the build counts glyph by glyph and stops at the first to pass; more is a render error. One glyph's outline may have 4096 commands, 64 contours and 8192 flattened points, and its mesh 262144 vertices and 786432 indices, and 3072 points where it is bevelled; a font with a glyph past one of these fails the render naming the limit, rather than the glyph being left out. A node's distinct glyphs together are bounded too, by the squares of their flattened points adding up to at most four glyphs at the point limit; every glyph of Roboto's Latin and symbol blocks takes under 1% of that. Real glyphs are far below them: the most complex Latin glyph of Roboto or Inter has 82 commands, 10 contours and 199 points, and 13924 vertices at 16 bevel segments.

  `font_size`, `max_width`, `line_height`, `depth` and `bevel_size` may not be negative, and none of these or `letter_spacing` may exceed 1000000 world units or, apart from `font_size`, 100000 times `font_size`; `font_weight` is 1 to 1000. `check` reports a literal outside them as `node.invalid_param`, and an expression that evaluates outside them is a render error naming the param. A `font_size` under 0.000001 draws nothing. Glyphs drawn from colour or bitmap tables, such as emoji, have no outline, so they are left out with a new `font.no_outlines` warning; a font that mixes colour glyphs with ordinary letters still outlines the letters. `check` reports a family no font answers to as `font.fallback`, as for `text`. Rich text spans, decorations, strokes and the `glyph_*` params of `text` have no counterpart.

  ```json
  {
    "nodes": [
      {
        "id": 1,
        "type": "text_3d",
        "params": {
          "content": "Lumen",
          "depth": 0.3,
          "bevel_size": 0.02,
          "rotation": [-20, 0, 0],
          "color": [232, 176, 96, 255]
        }
      },
      { "id": 2, "type": "light_3d" },
      { "id": 3, "type": "merge_3d" },
      { "id": 4, "type": "render_3d" },
      { "id": 5, "type": "media_output" }
    ],
    "connections": [
      { "from_node": 1, "to_node": 3, "to_port": "objects" },
      { "from_node": 2, "to_node": 3, "to_port": "objects" },
      { "from_node": 3, "to_node": 4, "to_port": "scene" },
      { "from_node": 4, "to_node": 5, "to_port": "source" }
    ]
  }
  ```

- 49b2878: Node inputs and outputs have a kind, `raster` or `scene`, so a scene can't be wired where a raster goes or the reverse. A connection joining a node's output to an input of another kind fails validation with `connection.wrong_kind`, naming both nodes, the input and the two kinds, and its diagnostic points at the connection. The generated definitions give each port's and output's kind as `raster` or `scene`, where they said `raster_frame`, and list the kinds as `x-lumen-portKinds`; `NodePortKind` is `"raster" | "scene"`, and `NodeOutputKind` and `NodeInputPortKind` give a node kind's output and an input's kind. In the SDK, `addNode` inputs and `connect` only take nodes whose `type` outputs what the port takes. `NodeReference<"scene">` or `NodeReference<"raster">` is a node for a port of that kind, and a plain `NodeReference` is any node; a bare id isn't checked.
- 3ab8aa0: Params can now hold three numbers, written `[x, y, z]` in JSON or as an expression, ready for the 3D nodes' `position`, `rotation` and `scale`. Expressions gain `vec3(x, y, z)`, and vec3 values work like vec2 values: they add and subtract with each other, multiply and divide componentwise or by a number on either side, negate, and interpolate in `lerp`, `tween` and `keyframes`, e.g. `"=tween(vec3(0, 0, -400), vec3(0, 0, 0), 0, 24, 'out_expo') + vec3(0, 10 * sin(time), 0)"`. Mixing a vec3 with a vec2 is an error. Template props can be declared `"type": "vec3"`, and a `wgsl_shader` vec3 uniform takes a vec3 expression. In `@lumiscia/lumen-shared` the helper is `vec3`, which returns an `Expr<Vec3Value>` that TypeScript keeps apart from colour expressions, so a vec3 can't reach a colour param or share a `lerp` or keyframe track with a colour. `prop.vec3(..)` declares a prop, and params and prop defaults take a plain `Vec3` tuple `[x, y, z]`. A three-number tuple passed to a helper still means `rgb(..)`, so write `vec3(x, y, z)` there. `vec3` is now a reserved name, so composition functions and their parameters can't use it.

### Patch Changes

- d09b553: Documentation for 3D. The `lumen-sdk`, `lumen-shared` and `lumen-preview` READMEs link to the new 3D guide, and `lumen-shared`'s shows a scene. The descriptions of a 3D material's `color` and `shadow_catcher` params, which `lumen-types` carries as doc comments and `lumen-bindings` as node metadata, now say that only an image plane has a raster to multiply by `color` or to count in `shadow_catcher`. Nothing about how a composition renders changes.

## 0.5.1

### Patch Changes

- 6285ab0: Expressions gain the `sine`, `quart`, `quint`, `circ`, `elastic` and `bounce` easing families (`in_`, `out_` and `in_out_` each, e.g. `out_bounce(t)` or `tween(0, 1, 0, 30, 'in_out_elastic')`), and the functions `sign`, `atan2`, `hypot` and `remap`. `@lumiscia/lumen-shared` exports a helper for each.
- 87164d8: Render errors name the node by its JSON `type`, like `media_in node 3 evaluation failed`, instead of a Rust-style `MediaIn`. `motion_blur` now says in its description that it blurs content that already has motion blur a second time, and `lumen-local --help` no longer reads as if a quality preset targeted 14 Mb/s.

## 0.5.0

### Minor Changes

- 6cddffa: A `motion_blur` node blurs any motion in its source, including what the analytic `motion_blur` shutter of shapes, paths, text and `transform` can't see: animated `width`, `height`, `font_size` and `border_radius`, path data, anything upstream of a `transform`, and motion inside video. `{ "type": "motion_blur", "params": { "samples": 8, "shutter": 180 } }` renders its source at `samples` sub-frame times across a `shutter` of that many degrees, centred on the frame like the analytic shutter, and averages them in premultiplied space. The result is the average of the sub-frames' 8-bit renders, rounded to the nearest level. Each sample renders the whole source again, so the cost grows with `samples`; the samples share the same pooled textures, so memory doesn't. Video shows the source frame each sub-frame time maps to, and media prediction asks for those frames. `samples` is 1 to 64 and `shutter` 0 to 360; other values fail the render. `samples: 1` or `shutter: 0` renders the source once, unchanged. While a `motion_blur` samples, analytic motion blur inside it is off, and a `motion_blur` inside it renders its source once per sample.
- db420ff: Source fields accept asset references, `asset:<id>`, naming a file in the host's asset store: `media_in`'s `source`, an audio clip's `source_id`, and a text node's or span's `font_family`. The `asset:` prefix is a scheme, so it can't be mistaken for a relative path, and plain paths and the `media` manifest keep working as before. An id the host doesn't have is an `asset.not_found` error, and an asset of another kind than its field reads, such as a font used as an image, is `asset.wrong_kind`. A host gives the engine its store as an `AssetResolver`, which resolves an id to an `Asset` (an image, video or audio file, or a font family's face files), and passing it to `json::check` checks literal references before rendering. `lumen-local` has no asset store, so references are `asset.not_found` errors there, and `lumen-server` resolves them against its media uploads.

  A font asset is one family, and weight and style choose among its faces. Fonts now shape under the name the composition asks for: a font staged under a `media` alias, or any file whose faces carry another family name, used to load and then silently fall back, and now draws as asked. Its faces answer to that name instead of their own, so they can't stand in for another font with the same internal family name. For Rust users, `MediaStore::get_font_resolver` returns a `Result`, and `json::check` and `check_value` take the asset store as a third argument.

- d21228a: `path` strokes take a dash pattern. `stroke_dash` lists up to 16 non-negative lengths in untransformed pixels that the stroke alternately draws and skips, starting with a dash; an odd number of lengths repeats, as in SVG. Each length takes a literal or an expression. Every dash has round caps, so a dash of length 0 draws a dot, and dashes that cross a corner join as a solid stroke does. `stroke_dash_offset` shifts the pattern along each contour and takes an expression, so `"=frame"` marches the dashes. Dashes are measured along the whole contour, and `trim_start` and `trim_end` then clip them. An empty or all-zero pattern strokes solidly. Undashed strokes no longer distort segments shorter than 0.01 units, and an untrimmed stroke now draws the whole of a segment that is very short next to its contour, where it was drawn only halfway.
- 4df3509: Diagnostics reach the TypeScript packages. The wasm bindings add `check(json, fonts?)`, which returns what is wrong with a composition without loading it, and a composition `loadComposition` rejects throws with the same `diagnostics`. `LumenError` in the SDK has `diagnostics`, filled when a render is rejected for an invalid composition. The preview and both `Player` components take `onError`, which receives each failure with its diagnostics. `LumenDiagnostic` is exported from `@lumiscia/lumen-types`.
- 428e0a7: `directional_blur`, `radial_blur` and `zoom_blur` nodes average their source along a path through each pixel, centred on it. `directional_blur` spreads each pixel along a line `distance` pixels long at `angle` degrees clockwise from horizontal. `radial_blur` spins it along an arc of `amount` degrees, up to 360, about `center`, and `zoom_blur` streaks it along the ray from `center` over `amount` times its distance from it. `edge` is `clamp`, which repeats the canvas's edge pixels, or `transparent`. `zoom_blur` samples its streak in equal ratios of scale, so it reaches farther away from `center` than towards it. Each blur takes about one sample per pixel of its longest streak, up to 4096, so streaks up to 4096 pixels long stay smooth; streaks longer than about 256 pixels are taken in two passes whose second resamples the first, which softens sharp edges by a few levels more than single samples would, and streaks from 64 to 256 pixels crossfade between the two so that animating a blur never jumps. The output is sized to the source grown along the path it is blurred over.
- 8a28aa1: A `displacement_map` node moves each pixel of its `source` input by the pixel of its `map` input over it, in a single pass. `channel_x` and `channel_y` pick the map channel that drives each axis, `red`, `green`, `blue` or `luma`, and `amount_x` and `amount_y` are the most pixels it moves: a byte of 0 moves the source the whole amount left or up, 255 nearly as far right or down, and 128 leaves it in place. Map bytes are premultiplied by alpha, so transparent areas of the map, and everything outside it, displace nothing, and a neutral grey stays neutral as it fades. `edge` is `clamp`, which repeats the source's edge pixels, or `transparent`, and `sampling` is `linear` or `nearest`. The output is sized to the source grown by the amounts where the map overlaps it.
- 08a87a7: Expressions gain `path_point(path_data, t)` and `path_angle(path_data, t)` for moving along a curve, e.g. `"position": "=path_point('M 0 0 C 100 0 100 100 200 100', t)"` with `"rotation": "=path_angle(..)"`. `t` is the fraction of the path's arc length, clamped to `0..=1`, so a steady `t` moves at a steady speed. `path_point` returns a vec2 on the curve; `path_angle` is the direction of travel in degrees clockwise from +x, like `rotation`, and counts whole turns instead of wrapping, so a clockwise circle ends at 360. Moves between contours add no length, and a closed contour's closing segment does. Path data is parsed like a `path` node's `data`, and each path is measured once and cached. In `@lumiscia/lumen-shared` they are `pathPoint` and `pathAngle`.
- 3861bfd: `lerp`, `tween` and `keyframes` interpolate path data, so a `path` node's `data` can morph: `"=lerp('M 0 0 L 100 0 L 50 80 Z', 'M 0 40 L 100 40 L 50 0 Z', ease('in_out_cubic', t))"`, or `"=keyframes(frame, key(0, 'M 0 0 L 100 0 L 50 80 Z'), key(30, 'M 0 40 L 100 40 L 50 0 Z'))"`. The two paths must have the same commands in the same order, with relative and absolute commands told apart and an arc's flags matching, and they interpolate point by point; otherwise the error names the first command that differs. Paths are not resampled to match. The result writes each command out, with numbers at the precision the `path` node draws with, and numbers that both paths share aren't mixed, so they don't jitter. Keys that don't interpolate, a `hold` or two keys at the same time, may switch between paths of any structure. Strings that aren't path data don't interpolate, and the error says which one is malformed. Literal paths are checked when the expression is parsed. In `@lumiscia/lumen-shared`, `lerp`, `tween` and `key` accept strings.
- 53e1e41: A `fractal_noise` source node generates opaque grey fractal noise on the GPU: 2D gradient noise, the per-pixel counterpart of the `noise()` expression builtin, summed over 1 to 8 `octaves` of halving size and strength. `scale` is the size of the largest features in pixels, `seed` picks an unrelated pattern, and `evolution` morphs it smoothly in turns, repeating every whole turn, so `"=time"` loops once a second. `mode` is `smooth` or `turbulent`, which folds each layer for dark creases. `contrast`, `brightness`, `offset_x` and `offset_y` adjust and move the pattern, and `width` and `height` size the output as on `background`. The noise is built from integer hashing, with its gradients and long offsets worked out on the CPU, so a pattern holds steady at any offset or time and GPUs agree to within a level of rounding.
- 3665a2c: `glow` takes an `edge` param like the blurs: `clamp`, the default, repeats the canvas's edge pixels as glow always has, and `transparent` lets the glow fade out towards the canvas edges. `radial_blur` and `zoom_blur` spin and zoom about the middle of the canvas, `[width / 2, height / 2]`, when `center` is left out, on any canvas size; before, they turned about pixel `[960, 540]`, which is off-centre on any canvas but 1920×1080.
- b7342d2: A `glow` node adds a blurred copy of its source's brightest pixels to it, as light. Luminance above `threshold` is remapped to full strength at white, so pixels at or below it, and black at any threshold, cast nothing, and a `threshold` of 1 lets nothing glow; past 254/255 white dims too, so the glow fades out continuously as the threshold reaches 1. The light is blurred with the `blur` node's Gaussian of `radius`, scaled by `intensity` (up to 1000), and added to the premultiplied source, clamped at full. With `tint_enabled`, the glow takes the solid `tint` colour at the luminance of the light that casts it. `glow_only` outputs the glow alone, whose alpha is its brightest channel. The output is sized to the source grown by the blur's reach.
- f31d22c: Shapes and paths take a `repeat` param that draws up to 1024 copies of the node in one pass. Copy `i` adds `i` times `rotation_offset`, `scale_offset` and `opacity_offset` to the node's own rotation, scale and opacity, about its own anchor, and moves by `position_offset` per column. With `columns` set, copies wrap into rows that move by `row_offset`. Each offset takes expressions, evaluated once per frame. Each copy's opacity is clamped to 0–1, later copies draw over earlier ones, and the node's texture covers only the copies that draw anything.
- 8857666: Expressions gain keyframe tracks: `keyframes(t, keys...)` or `keyframes(t, ease, keys...)`, with one `key(at, value, ease?)` per key. Values are numbers, vec2 values or colours, and colours mix premultiplied like `lerp`. A key's `ease` is how the curve leaves it toward the next key, and keys without one use the track's default, which is `'linear'`. Before the first key and after the last the value holds, and two keys at the same `at` jump.

  Easings are now values. An easing is a name such as `'out_expo'`, the new `'hold'`, which keeps the value until the next key and then jumps, or `cubic_bezier(out, in)`, which is CSS `cubic-bezier(out.x, out.y, in.x, in.y)` with `vec2` handles. `tween` takes any easing, and `ease(easing, t)` applies one to progress `t`. In `@lumiscia/lumen-shared`, `ease` is callable as `ease(easing, t)` and still holds the easing names, such as `ease.outExpo`, and `key` and `keyframes` helpers are added.

  **Breaking:** `cubic_bezier(x1, y1, x2, y2, t)` no longer parses. Write `ease(cubic_bezier(vec2(x1, y1), vec2(x2, y2)), t)` instead; the parse error says so. The TS helper changes to `cubicBezier(out, in)` with it. `ease`, `key` and `keyframes` are now reserved names, so composition functions and their parameters can't use them.

- 48ad23c: `media_in` takes an `alpha` param for video: `"straight"` (the default, as before) or `"premultiplied"`, for sources like many ProRes exports whose colour is already multiplied by alpha and would otherwise be premultiplied twice and show dark edges. For Rust users, `MediaFrame` has a new `RawRgba` variant for RGBA frames whose premultiplication is left to the node reading them; FFmpeg RGB video with alpha now comes out as one.
- c491e28: Merge and RasterMultiMerge gain the hue, saturation, color and luminosity blend modes.
- 1d76f93: `path` fills take an `offset` and a `feather`, both in untransformed pixels and both animatable. A positive `offset` grows the fill outward, rounding the corners it grows around, and a negative one shrinks it; a fill shrunk past its middle vanishes, and the stroke stays on the original outline. `feather` fades the fill's edge over that width, centred on the edge, without a blur pass. Under non-uniform scale both stretch with the path, as `stroke_width` does. At 0, the default, fills render as before, and an offset or feather animated to 0 meets them there. Edges that coincide and cancel under the even-odd rule, such as the side two adjoining squares share, are no longer edges of the fill: they are neither offset nor feathered, and sharp fills no longer show a faint seam along them.
- 404f117: Renders pick their quality by preset and their codec by name. Every host defines `draft`, `standard`, `high` and `lossless`, each with settings per FFmpeg encoder, and `render_settings` in a composition gains `codec` (`h264`, `hevc` or `av1`) and `quality` (a preset name), which the `RenderSettings` type and `new Composition({ renderSettings: { codec, quality } })` carry. Templates' render settings are now `TemplateRenderSettings`, without them. Previews ignore both.

  A render with no preset now uses `standard` instead of a 14 Mb/s target. Each codec tries its encoders in order, with one warning for each that won't open: on Linux the Vulkan encoder, then `libx264`, `libx265` or `libsvtav1`, and on macOS VideoToolbox, then the same software encoders. A preset only tries the encoders it has settings for, so `lossless` uses `libx264`, `libx265` or NVENC H.264 and HEVC. `LUMEN_VIDEO_ENCODER` still pins one encoder with no fallback. On `lumen-server`, a preset, codec or pinned encoder this FFmpeg build can't serve is a `422` when the render is requested. An output container that can't hold the codec, such as H.264 in `.webm`, fails when the encoder is created.

  `LUMEN_QUALITY_CONFIG` (and `lumen-server --quality-config`) names a JSON file that sets the default preset and codec, each codec's encoder order, and presets' settings per encoder: `crf`, `qp` or `bitrate`, an encoder `preset`, and raw FFmpeg `options`. It is checked when `lumen-server` starts or `lumen-local` loads it, so an unknown field, codec, encoder or option, or a value outside an option's range, fails then instead of on a render.

  `lumen-local` gains `--quality`, `--codec` and `--quality-config`. `--bitrate`, `--crf`, `--qp` and `--preset` keep their meaning, replacing the preset on every encoder tried, and can't be combined with `--quality`. `--crf`, `--qp` and `--preset` now also work on `libx265` and `libsvtav1`.

  For Rust users of `lumen-engine-ffmpeg`, `QualityConfig` loads and resolves presets into a `VideoEncoderChoice`, which holds the ordered `EncoderCandidate`s a render tries; `EncoderQuality` gains raw `options`, and its `rate_control` is optional, so `EncoderQuality::default()` and `VideoEncoderConfig::cpu_rgba` leave rate control at the encoder's default. `VideoEncoderChoice::resolve` and `check_quality` are gone. In `lumen-server`, `RenderOptions::encoder` and `resolve_encoder` replace `video_encoder` and `quality`, and `Mp4Render::open` takes the choice.

- ef422d1: Radial gradients take an optional `focal` point, which makes them two-point conical gradients for off-centre highlights. The first stop sits at the focal point and the last on the circle at `center` and `radius`. A focal point on or outside that circle is moved just inside it. Without `focal`, or with `focal` equal to `center`, gradients render as before.
- 5db9958: Merge and RasterMultiMerge gain the add, difference, exclusion, color dodge, color burn, hard light and soft light blend modes.

### Patch Changes

- 92b28e3: Every package now has a README, so its npm page describes it.

## 0.4.0

### Minor Changes

- c1c57b2: `addNode` takes `inputs`, so a node connects to the nodes that feed it where it is added: `addNode({ type: "merge", inputs: { base: background, overlay: title } })`. A variadic port such as `layers` takes an array, `{ layers: [background, image, title] }`. Ports are typed from the node kind, and the new generated `NodeVariadicInputPortName<Kind>` marks the ones that take arrays. The connections are the ordinary ones, in the order written, so the JSON is the same as with `connect`, which stays. `literal(text)` escapes a leading `=` as `==`, and `expr("if(frame > 30, 1, 0)")` wraps raw expression text, such as `if(..)` and `node(..)`, as an `Expr`.

  Breaking: `Composition` loses `setSize`, `setFps`, `setDurationFrames`, `setDurationSeconds`, `setMetadata` and `setAudio`; pass `renderSettings`, `timeline` and `metadata` to the constructor. `connect` loses `fromPort`, which the engine only accepts as `output`. `connect` and `inputs` throw for a node handle from another composition; numeric ids are left to the engine. A failed `addNode` leaves the composition, including its templates, functions and next automatic id, as it was. A composition definition no longer has `.composition`. `moves(base, [{ by, .. }])` emits `by * tween(0, 1, ..)` instead of `tween(0, by, ..)`, with the same value, and `Expr` no longer tracks a kind. `fn` and `addFunction` no longer check names and `wgslShader` no longer checks uniform names or types; the engine rejects function names when the composition loads, and the shader compiler reports bad uniform names and types. A `toJSON` on a plain array in a param, or a non-enumerable one on a plain param object, is no longer called: `{ text: "draft" }` with a hidden `toJSON` returning `{ text: "final" }` now serializes as `draft`. An enumerable `toJSON` on a plain object still runs, and so does one on a class instance or array subclass.

- b6ece6b: Composition errors now name the JSON path, such as `timeline.fps: ...`, and more mistakes fail instead of being ignored. Unknown keys in `timeline` and `render_settings` are errors, including in templates, so a typo like `fpss` no longer falls back to 30 fps. Other unknown keys at the root and in `audio` are still ignored.

  `render_settings.background_color`, which rendering never read, is an error: connect a `background` node instead. `Composition.setBackgroundColor` is gone. Audio clips need whole-number `start_ms` and `duration_ms`, and `source_start_ms` must be a whole number when set; `start_frame`, `duration_frames` and `source_start_seconds` are errors. `schemaVersion` is ignored and the schema no longer types it, `lumenSchemaVersion` must be absent or `0.1.0` in the schema too, and a non-string `$schema` or a `metadata` that isn't an object with a string `name` now fails at load, as it already did in the schema. The builder no longer writes `durationSeconds` into `timeline`. `CompositionBuilder::build` now rejects fps that isn't positive and finite, a zero size or duration, and a prop default of the wrong kind, for the root and templates.

- 6b3a821: `Composition.connect()` takes the target port explicitly instead of defaulting to `input`, which no node has, so a connection without `toPort` no longer builds a composition the engine rejects. Given the target node, `toPort` is typed to its inputs, from the new generated `NodeInputPortName<Kind>` type: `composition.connect(background, merge, { toPort: "base" })` type-checks, and `toPort: "source"` on a `merge` does not. `addNode` now infers the node kind it returns.
- 0003560: Expressions fail earlier and accept more number forms. An unknown variable such as `=frmae + 1` is now rejected when the composition loads instead of failing mid-render, an unknown string escape such as `'\q'` is an error rather than dropping the backslash, and `node(id)` rejects ids above 2^53. Numbers may now use exponents and a leading dot (`1e3`, `1.5e-3`, `.5`), and a number too large to represent is rejected rather than becoming infinity. The SDK's helpers write large and small numbers in exponent form as a result.

  The `linear(a, b, t)` builtin and the SDK's `linear` helper are gone; use `lerp`. `'linear'` stays as an easing name. `x-lumen-expressions` in the schema now lists `forms` (`if` and `node`) and `reserved` names, which `@lumiscia/lumen-types` exports as `expressionForms` and `expressionReservedNames`.

- 75572c3: The composition schema's paint, shader uniform and clip prop `$defs` are now generated from the Rust param definitions, with the same accepted values as before. New `$defs` name the shapes that were inline: `gradientPaint`, `gradientStop`, `paintKind`, `gradientUnits`, `gradientSpread`, `gradientInterpolation`, `shaderUniformComponent`, `shaderUniforms` and `clipProps`; gradient fields carry descriptions, defaults and enum options. `@lumiscia/lumen-types` generates `Paint`, `GradientPaint`, `GradientStop`, `ShaderUniforms`, `ShaderUniformValue`, `ShaderUniformComponent`, `ClipProps` and `ClipPropValue` from these `$defs`, with JSDoc, and exports the gradient enums as `PaintKind`, `GradientUnits`, `GradientSpread` and `GradientInterpolation`.

  For Rust: `GradientPaintDelegate` and `GradientStopDelegate` are exported from `vector::paint`, and the gradient enums implement `NodeEnum` with an `enum` property kind.

  Required fields and enum aliases come from the Rust types: `#[meta(required)]` on a `Delegate` field marks it required in the schema and, for `#[delegate(properties)]` structs, makes deserializing reject objects without it. `PropertyDef` gains `required` and `EnumOptionDef` gains `aliases`, read from the variant's `#[serde(alias)]` attributes.

- eb354e6: The text node draws underlines, strikethroughs and highlights. The new node-level `underline`, `strikethrough` and `highlight` params are off when absent and apply to string content and to every span that leaves its own unset. A span's own decoration replaces the node's, and `null` turns it off for that span.

  Consecutive spans that take the node's decoration form one run, which draws one line or box per line of text, so mixed font sizes don't step or seam. A line's absent `thickness` and `offset` come from the tallest span on that line, and its absent `paint` is the text's own paint. Highlights break per line like CSS `box-decoration-break: clone`: each line gets its own padding and corner radius. `extent` maps `0..1` along the run's text in reading order, continuing across line breaks and following right-to-left text, so `"extent": "=vec2(0, clamp(time * 2, 0, 1))"` draws an underline in across wrapped lines. Lines can be `solid`, `double`, `dotted`, `dashed` or `wavy`.

  Decorations are painted in CSS order (highlights, underlines, glyphs, then strikethroughs). They follow the node's transform, opacity and motion blur but not the `glyph_*` params. They never change the text's layout or `text_width` and `text_height`, and they count toward the text node's glyph limit. Text without decorations renders as before.

  For Rust: `TextParams` has `underline`, `strikethrough` and `highlight` fields. `GpuGlyphInstance` has a `GLYPH_MODE_RECT` render mode for decoration rects, made with `GpuGlyphInstance::rect`, and `ShapedText::decorate` lays out a `TextDecoration`. Node params can now be `Option<T>`, unset unless given, and their specs then have no default value. The generated `NodeParamSpec.defaultValue` is optional.

- 4f3894f: The text node takes a `font_features` param, and spans take the same field: OpenType features by four-character tag, such as `{ "tnum": 1, "liga": 0, "ss01": 1 }`. A value of `0` turns a feature off, `1` turns it on and larger values select an alternate. A span's features merge over the node's: the span's keys win and the rest are inherited. Tags must be exactly 4 printable ASCII characters and values non-negative integers, and errors name the field. Each value takes a literal or an `=expression`, but the whole map cannot be an expression.

  Features shape the text, so `text_width`, `text_height` and `text_bounds` follow them. A word takes the features of the first span that starts it, because cosmic-text shapes the spans of a word together. Text without features renders as before.

  For Rust: `lumen_text::TextSpan` has a `font_features` field of `FontFeature` settings, and the new `FontFeatures` param kind is generated as `FontFeatures` in `@lumiscia/lumen-types`.

- 93fb454: The text node can limit its text to a number of lines or a box, and shrink text to fit. The new `max_lines` and `max_height` params drop the lines past them, and are unlimited when absent. `overflow` sets how the last line shown ends: `clip`, the default, leaves it as it is, and `ellipsis` ends it with `…`. Clusters at that line's end, and whitespace before the ellipsis, are dropped until it fits `max_width`. The ellipsis goes at the line's end in reading order, so it sits on the left of right-to-left text, and it takes the style, paint and decorations of the text it follows.

  `fit: "shrink"` scales every font size, the node's and each span's, by one factor of at most 1, so the text fits `max_width`, `max_lines` and `max_height` without breaking a word. Letter spacing, a pixel `line_height`, and decoration thickness, offset, padding and radius scale with it. The factor is the largest that fits, down to the one that takes `font_size` to `min_font_size` (8 by default); lines that still don't fit there are dropped by `overflow`. A fit takes at most 12 shapes, and is kept for the text's layout, so measuring, bounding and drawing the same text share one fit, and constant text pays for it once.

  `text_width`, `text_height`, bounded output and decorations all cover the text as drawn, after truncation and fit. The `glyph_*` params count only the glyphs and lines shown. Glyphs keep their numbers, and the ellipsis is one glyph numbered after the last. Text that sets none of these params lays out as before.

  For Rust: `TextParams` has `max_lines`, `max_height`, `overflow`, `fit` and `min_font_size` fields. `TextLayoutRequest` has `max_lines`, `max_height`, `overflow` and `min_fit_scale`, and `ShapedText::fit_scale` gives the factor a fit chose.

- 5a0939c: Add the `text_content`, `text_line` and `text_highlight` param kinds for rich text. No node uses them yet. Text content is a string or an array of spans. Each span needs `text` and can override the node's font family, size, weight, style, letter spacing and color, and can set an underline, strikethrough or highlight; `null` turns off a decoration the span would otherwise inherit. Span fields, including enums, accept `=expressions` like node params, and evaluation errors name their path, such as `content[1].font_weight`. The composition schema describes these kinds in `$defs` (`textContent`, `textSpan`, `textLine`, `textHighlight`, `textLineStyle`), which are generated from the Rust param definitions. `@lumiscia/lumen-types` exports matching `TextContent`, `TextSpan`, `TextLine`, `TextHighlight` and `TextLineStyle` types.

  For Rust: nested `Delegate` structs can now have `Option<T>` fields, which are left out when absent, and `Override<T>` fields, which inherit, clear or set a value. A struct delegate marked `#[delegate(properties)]` parses its nested JSON field by field the way node params do, rejects unknown fields, and has a `to_json` method; other struct delegates still deserialize through serde. `PropertyDef` has a new `nullable` field. `TextFontStyle` accepts expressions, which also lets the text node's `font_style` take one.

- 37500c3: The text node's `content` takes styled spans as well as a string. Each span's font family, size, weight, style, letter spacing and color override the node's, and anything a span leaves out comes from the node. Span text and every span field can be an `=expression`. String content, including `=expressions`, renders as before. Span decorations parse but are not drawn yet.

  Each span is drawn in its own `color` paint. The new `paint_space` param (`span` by default, or `text`) sets whether a span's own gradient covers just that span or the whole text. The node's `color`, which spans without a color use, always covers the whole text. `paint_supersample` still applies to the whole node.

  The `glyph_*` params can read the new `span` and `span_count` expression globals, so they can target a single span, as in `=if(span == 1, vec2(0, -10 * sin(time * 6 + glyph)), vec2(0, 0))`. `@lumiscia/lumen-shared` exports them as `span` and `spanCount`, and a text node's `content` takes a string `Expr`. `text_width(node(id))` and `text_height(node(id))` measure the spans, and `node(id, "content")` reads span content as its joined text when that text is literal.

  For Rust: `TextParams::content` is now a `TextContent`, and `TextParamsDelegate::content` is now a `TextContentDelegate`, so wrap string content in `TextContentDelegate::Text`. `GpuGlyphInstance` packs a paint index into the upper bits of `mode` (read and set with `render_mode()`, `paint()` and `set_paint()`), and `GpuTextGlobals` no longer has `paint_bounds`, since each paint now carries its own bounds.

- f35c132: The text node can outline its glyphs. The new node-level `stroke` param is off when absent and applies to string content and to every span that leaves its own unset. A span's own `stroke` replaces the node's, and `null` turns it off for that span. A stroke has a `paint`, a `width` in pixels and an `align`, and each field takes a literal or an `=expression`:

  ```json
  { "stroke": { "paint": [0, 0, 0, 255], "width": "=4 + 2 * sin(time * 6)", "align": "outside" } }
  ```

  `outside`, the default, draws the outline behind every glyph's fill, reaching `width` pixels past the glyph's edge, as video captions do. The fill covers the outline's inner half. `center` draws the outline over the fills, centred on the glyph's edge, like `-webkit-text-stroke`. Joins are round. The stroke's paint respects `paint_space` the way a span's `color` does. Strokes follow their glyph's `glyph_*` transform and fade, and the node's transform, opacity and motion blur. Decorations are not stroked.

  Distance-field glyphs draw their stroke from a true distance field in the text shader, at the fill's resolution, whose distance range doubles as often as the stroke needs, so animated widths stay smooth and share fields. Raster glyphs draw a stroked outline, keyed by its half width rounded to a quarter pixel up to 4 px and otherwise to a sixteenth of its power of two, so animated widths reuse them. A raster stroke too large for the glyph atlas is drawn from a distance field instead, and a stroke whose field is too large for the atlas is dropped. In `auto` mode each glyph's stroke takes the path its glyph does. `glyph_opacity` fades a glyph's stroke and fill as one, so a faded glyph's fill still hides the stroke under it. Neighbouring glyphs fade separately, so where one's stroke overlaps another both show. Shrink-to-fit scales stroke widths with the text. Strokes count toward the text node's glyph limit, and `text_bounds` and motion blur cover them. They don't change the layout or `text_width` and `text_height`. Colour and bitmap glyphs are not stroked. Text without a stroke renders as before.

  For Rust: `TextParams` has a `stroke` field and `TextSpan` a `stroke` override, both of the new `TextStroke` kind. `TextSystem::prepare_stroked_glyphs` takes a half width per span and returns the stroke instances in `PreparedGlyphs::strokes`, each outlining the glyph instance `PreparedGlyphs::stroke_glyphs` names. `GpuGlyphInstance::color` is replaced by `opacity`, since the shader only read its alpha, and a `partner` index used by the new `GLYPH_PARTNER` flag.

- 0d47151: The text node gains `text_transform`, `paragraph_spacing` and, on spans, `baseline_shift`.

  `text_transform` is `none`, `uppercase`, `lowercase` or `capitalize`, on the node and on spans, where an unset span takes the node's. It maps the text before shaping with Unicode case mapping, so `ß` becomes `SS`. `capitalize` uppercases the first letter or digit of each word, and a word continues across spans. Glyph, word and line numbering, `span` indices, `text_width` and `text_height` count the transformed text, as do decoration extents, which are fractions of its bytes.

  `baseline_shift` is a span's offset in pixels, positive up. It moves the span's glyphs, its own underline, strikethrough and highlight, and its gradient box, while the node's decorations that the span inherits stay on the line. The line keeps its height, so shifted text can overlap its neighbours, unlike CSS `vertical-align` with a length. `text_bounds` includes the shift, and `text_width` and `text_height` do not. Superscripts are a smaller `font_size` with a `baseline_shift`.

  `paragraph_spacing` adds pixels after each paragraph, which a hard line break starts, but not after the last. Wrapped lines of one paragraph keep their line pitch. It adds to `text_height`.

  Text that sets none of these renders as before.

  For Rust: `lumen_text::TextSpan` has `transform` and `baseline_shift`, `TextLayoutRequest` has `paragraph_spacing`, `TextSegment` has `shift`, and `TextDecoration` has `shifted`. `ShapedText::bounds` can start above the first line when a span is raised. The generated type for the `text_transform` param is `TextTransform`, and a node param named after its node is no longer prefixed with the node kind a second time.

- e3d02e6: `boolean` `operation`, `raster_multimerge` `blend_mode` and `color_grade` `interpolation` are now real enums, so a value an enum doesn't have is an error instead of falling back to the first option. `color_grade` `interpolation` takes `"nearest"` or `"linear"` instead of `0` or `1`, and `shadow` `color` fails with a clear message when it is a gradient, which it used to replace with the gradient's first stop. `merge` `blend_mode` and the `sampling` of `resize` and `transform` now also accept expressions.
- ca87eaa: `@lumiscia/lumen-types` now generates every node and composition type from `composition.schema.json`, so node params carry their schema descriptions as JSDoc and the root types can no longer drift from the schema. Enums that several nodes share are one type (`BlendMode`, `LoopMode`, `MaskMode`, `ChannelSelector`, `MediaInSourceKind`) and the old per-node names are aliases of it. New exports are `AudioClip`, `AudioTrack`, `RenderSettings` and `Timeline`. `MetaManifest` is gone, and `Connection`, `CompositionTemplate` and `LumenComposition` are type aliases rather than interfaces.

  The composition schema defines `timeline` and `render_settings` once in `$defs` and gives `metadata`, `$schema` and `lumenSchemaVersion` root types: a non-string version or `$schema`, or a `metadata` that is not an object with a string `name`, is now rejected. The `fps` default of 30 moves from the schema to its description. Consumers that vendor the schema need the new copy.

## 0.3.1

No changes in this release.

## 0.3.0

### Minor Changes

- 2c68ade: Add an animatable opacity processing node with correct premultiplied and straight-alpha handling.
- 5726783: Render SVG path commands with adaptive curve flattening, including relative, smooth, quadratic, and closed subpaths.
- 577d694: Add expression animation builtins: `progress`, `tween`, the `in`/`out`/`in_out` quad, cubic, expo and back easings, `cubic_bezier` and `spring`, plus `s` and `ms` suffixes on numbers. `vec2` values now support `+`, `-` and scaling, and `lerp`/`tween` work on numbers, `vec2` values and colours. Colours are expression values (`#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`), so colour and paint params accept expressions. Compositions can declare reusable `functions`, such as `"rise(start)": "tween(vec2(0, 60), vec2(0, 0), start, 16, 'out_expo')"`, which expand where they're called. The builtin table, easing names and globals are published in the schema and as `expressionBuiltins`, `easingNames`/`EasingName` and `expressionGlobals` in the types.
- 3f45d73: The GPU renderer now renders unchanging parts of a composition once and reuses them: a node whose params hold no expression and that reads no media or shader time, fed only by such nodes, is neither bound nor dispatched again on later frames of its plan. Output frames are unchanged. Kept output lives in the plan's own textures, so it counts against the plan cache budget and is dropped with its plan, and recompiles, font loads and texture replacements render it again.

  `memo` now caches. Its `cache_id` and `allow_expressions` params are removed in favour of `key`, an expression evaluated at the frame being rendered: while it gives the same value as on the frame `memo` last rendered, `memo` shows that output and nothing only it reads is bound or dispatched. `"key": "=floor(frame / 4)"` runs a heavy shader on one frame in four, and `"=floor(frame / 2)"` animates on twos. What `memo` holds is the source as rendered on the first frame of each key value that is rendered, so pair it with a `time_remap` to `floor(frame / 4) * 4` when frames may render out of order. The snapshot belongs to the memo node and its time-remap path rather than to a plan, so fractional frames and upstream switches that bind another plan show it too; it is taken again once every plan holding it is evicted, and any edit to the composition drops it, since a key holds output across frames, never across edits. Bounds a `crop` publishes are kept with the pixels. A literal or missing `key` adds nothing to the caching above. From TypeScript, `composition.addNode({ type: "memo", params: { key: floor(frame.div(4)) } })`.

  `GpuCompositionRenderer::cached_pass_count` and `submitted_pass_count` report how many passes were skipped and submitted, and `lumen-local` prints the per-frame averages as `static_cached` and `passes`.

- 076bf72: Text nodes take `glyph_offset`, `glyph_scale`, `glyph_rotation` and `glyph_opacity`, evaluated for every glyph to stagger glyphs, words and lines apart. Inside them, expressions can read the `glyph`, `word` and `line` index of the glyph being drawn and the `glyph_count`, `word_count` and `line_count` of the text, such as `"glyph_opacity": "=tween(0, 1, 10 + glyph * 2, 12)"`; elsewhere those globals are an error. Each glyph scales and turns about the middle of its advance and line, before the text's own transform, and fades before its `opacity`. `@lumiscia/lumen-shared` exports them as `glyph`, `word`, `line`, `glyphCount`, `wordCount` and `lineCount`.
- 2b50b73: Add opt-in `render_mode: "msdf"` text rendering through the `msdf` Cargo feature (enabled by default). Raster and MSDF glyphs share a fixed 4096² RGBA8 atlas costing 64 MiB per renderer once text is used. Standalone GPU callers can install the atlas with `CompiledComposition::prepare_text_atlas`.
- 97f55bf: Harden runtime rendering and preview lifecycle cleanup, add configurable local font discovery, and make CUDA frame ownership explicit in the Rust API.
- 1b30cb7: Add animatable start and end trimming for path strokes while keeping fill geometry intact.
- b88aeda: Add typed `vec2` expression values for animating vector node parameters and referencing vector properties.
- 4e61e7a: `wgsl_shader` now takes up to 16 inputs (`input0..input15` plus a shared `input_sampler`), gives every shader `lumen.time`, `lumen.frame` and `lumen.resolution`, binds typed uniforms by name from the shader's uniform struct, rebuilds its pipeline when the source changes, premultiplies straight-alpha inputs before the shader sees them, and rejects unknown or malformed uniform values and shader bindings above 2 instead of ignoring them.

  Uniforms are set with a `uniforms` object instead of the `bindings` string, which is removed. Each value is a number, an array of 2-4 numbers or `=expression`s, a whole-value `=expression`, or, for `vec3<f32>` and `vec4<f32>` fields, a `#rrggbb` / `#rrggbbaa` colour or a colour expression such as `=rgb(255, 128, 0)`. `wgslShader()` values also take typed `Expr`s from the expression helpers. The schema and the generated `ShaderUniforms` / `ShaderUniformValue` types describe it, and `wgslShader()` in `@lumiscia/lumen-shared` declares the uniform struct in TypeScript and type-checks each field's value.

  The GPU renderer now keeps compiled plans within an estimated memory budget (1 GiB by default, configurable with `GpuCompositionRenderer::set_plan_cache_budget`), dropping least recently used plans instead of keeping one per animated switch or shader combination.

### Patch Changes

- d52b7d6: Allow `=` expressions in the schema and TypeScript types exactly where the engine accepts them. Paints, colours, named enums and `alpha_premultiply.mode` no longer type-check with an expression.
- b314e00: Render transformed media into the composition bounds so translation and rotation are not clipped to the source texture.
- f054aaf: Add `paint_supersample` for background and text nodes and `edge_antialias` for shape and path nodes.
- d658d6c: Emit a valid JSON schema by moving the node kind list to `x-lumen-nodeKinds`, and drop the unsupported `map` field from node types.

## 0.2.2

## 0.2.0

### Minor Changes

- 072169a: Replace legacy node property metadata with typed node params.
- cb6f4dc: Add external GPU frame targets and GPU media import plumbing for lower-copy render and encode paths.

## 0.1.0

### Minor Changes

- 906481a: Prepare the Lumen TypeScript package family for coordinated public releases.
