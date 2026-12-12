# Node reference

Every node kind, with its inputs and params, then the types they share. This file is generated from `definitions/composition.schema.json`: run `just generate-types` to update it.

A param or field takes an expression, a string that starts with `=`, unless it is marked. **Literal only** means the value is a plain JSON value. **Literal as a whole** means an object, array or map is never an expression itself, but its fields or elements are marked the same way: in a one-line type such as `{ offset: number }` or `array of (number | expression)`, a field or element takes an expression only where `expression` is among its types. Defaults are the JSON values a node uses when it leaves a param out.

## `background`

Generates a background raster texture.

Category: source. Output: raster.

Params:

- **`height`** (integer, 0 to 4294967295; default `0`; literal only) Output height in pixels. Use 0 to match the composition height.
- **`paint`** ([paint](#type-paint); default `[0,0,0,255]`) Background paint.
- **`paint_supersample`** (boolean; default `true`) Enables 4×4 supersampling when evaluating paint at each pixel.
- **`width`** (integer, 0 to 4294967295; default `0`; literal only) Output width in pixels. Use 0 to match the composition width.

## `fractal_noise`

Generates opaque grey fractal noise, the same for a given seed and evolution.

Category: source. Output: raster.

Params:

- **`brightness`** (number, -1 to 1; default `0`) Added to every pixel after contrast.
- **`contrast`** (number, at least 0; default `1`) Contrast multiplier around mid grey.
- **`evolution`** (number; default `0`) Morphs the pattern smoothly, in turns: it repeats every whole turn, so `=time` loops once a second.
- **`height`** (integer, 0 to 4294967295; default `0`; literal only) Output height in pixels. Use 0 to match the composition height.
- **`mode`** (`"smooth"` | `"turbulent"`; default `"smooth"`) How the layers are summed.
- **`octaves`** (integer, 1 to 8; default `4`) Layers of detail, from 1 to 8. Each adds features half the size, at half the strength.
- **`offset_x`** (number; default `0`) Moves the pattern right by this many pixels.
- **`offset_y`** (number; default `0`) Moves the pattern down by this many pixels.
- **`scale`** (number, at least 1; default `64`) Size of the largest features in pixels.
- **`seed`** (integer; default `0`) Picks an unrelated pattern.
- **`width`** (integer, 0 to 4294967295; default `0`; literal only) Output width in pixels. Use 0 to match the composition width.

## `media_in`

Binds an external image or video frame as a GPU texture.

Category: source. Output: raster.

Params:

- **`alpha`** (`"straight"` | `"premultiplied"`; default `"straight"`) Whether a video's colour is already multiplied by its alpha. Images ignore it.
- **`kind`** (`"image"` | `"video"`; default `"image"`) Type of external media source.
- **`on_end`** (`"hide"` | `"hold"` | `"loop"` | `"ping_pong"`; default `"hold"`; literal only) What shows once playback is past the range: nothing, its last frame, the range again, or the range back and forth, showing its first and last frames once a turn. A literal.
- **`range_end_frame`** (integer, at least 0) Source frame the range ends before; the source's end when unset.
- **`range_start_frame`** (integer, at least 0; default `0`) First source frame of the range.
- **`reverse`** (boolean; default `false`; literal only) Plays the frames forward play shows in reverse order, from the range's last to `range_start_frame`. A literal.
- **`source`** (string; media: image, video, chosen by `kind`; default `""`) External media source: a path, or a name the host binds to media.

## `text`

Produces a text source.

Category: source. Output: raster.

Params:

- **`alignment_horizontal`** (`"left"` | `"center"` | `"right"` | `"justify"`; default `"left"`; literal only) How lines align with each other, and which point of the text's box sits at `position`: its left edge, centre or right edge. The box is `max_width` wide, or as wide as the widest line when that is 0. Justified lines anchor at the left edge.
- **`alignment_vertical`** (`"top"` | `"middle"` | `"bottom"` | `"baseline"`; default `"top"`; literal only) Vertical text alignment: `top`, `middle` and `bottom` put that edge of the text at `position`. `baseline`: the position is on the first line's baseline, so texts in different fonts line up.
- **`anchor`** ([number, number]; default `[0,0]`) Pivot for scale and rotation, in pixels relative to `position`.
- **`color`** ([paint](#type-paint); default `[255,255,255,255]`) Text color, and that of spans without their own.
- **`content`** ([textContent](#type-textcontent); default `""`) Text to render: a string, or spans that each override the style these params give. A node draws at most 16384 glyphs unless the host sets another limit, counting a stroked glyph twice and each decoration rect once; whitespace is not drawn, and more is a render error. So are more distinct glyphs in one frame than the glyph atlas holds, as hundreds at hundreds of pixels can be; MSDF glyphs take less of it.
- **`fit`** (`"none"` | `"shrink"`; default `"none"`; literal only) Whether the text shrinks to fit `max_width`, `max_lines` and `max_height` without breaking a word, before any lines are dropped. Every font size, letter spacing, `line_height`, baseline shift, paragraph spacing, decoration size and stroke width scales by the largest factor up to 1 that fits.
- **`font_family`** (string; default `"Roboto"`) Font family name, which the host may bind to a font.
- **`font_features`** ([fontFeatures](#type-fontfeatures); default `{}`; literal as a whole) OpenType features by four-character tag, such as `{ "tnum": 1, "liga": 0 }`. 0 turns a feature off, 1 turns it on and larger values select an alternate. Values take literals or expressions, but the whole map cannot be an expression.
- **`font_size`** (number, 0 to 1000000; default `16`) Font size in pixels; 0 draws nothing. At most 1000000, as are `max_width`, `letter_spacing` and `line_height`, and those of spans. A literal outside these ranges fails the check, and a value from an expression is clamped into them.
- **`font_style`** (`"normal"` | `"italic"` | `"oblique"`; default `"normal"`) Font style.
- **`font_weight`** (integer, 1 to 1000; default `400`) Font weight. Variable fonts render any value in their weight range. A literal outside 1 to 1000 fails the check, and a value from an expression is clamped into that range.
- **`glyph_offset`** ([number, number]; default `[0,0]`) Offset of each glyph in pixels. The `glyph_*` params are evaluated for every glyph, and can read its `glyph`, `word`, `line` and `span` index and their counts.
- **`glyph_opacity`** (number, 0 to 1; default `1`) Opacity multiplier of each glyph, applied before `opacity`.
- **`glyph_rotation`** (number; default `0`) Clockwise rotation of each glyph in degrees, about the middle of its advance and line.
- **`glyph_scale`** ([number, number]; default `[1,1]`) Scale multiplier of each glyph per axis, about the middle of its advance and line.
- **`highlight`** ([textHighlight](#type-texthighlight); literal as a whole) Box behind each line of the text, and of spans that leave theirs unset. Off when absent.
- **`letter_spacing`** (number, -1000000 to 1000000; default `0`) Extra space after every glyph in pixels. Negative values tighten the text.
- **`line_height`** (number, 0 to 1000000; default `0`) Distance between lines in pixels. Use 0 for 1.2 × the font size.
- **`max_height`** (number, at least 0) Most height in pixels of the lines to show. Unlimited when absent.
- **`max_lines`** (integer, at least 0) Most lines to show. Unlimited when absent.
- **`max_width`** (number, 0 to 1000000; default `0`) Maximum line width in pixels. Use 0 for automatic width.
- **`min_font_size`** (number, at least 1; default `8`) Smallest `font_size` that `fit` shrinks the text to. Lines that still do not fit are dropped by `overflow`.
- **`motion_blur`** (number, 0 to 360; default `0`) Motion blur shutter angle in degrees, centred on the frame. 0 is off, 180 is the usual film look and 360 smears over the whole frame. Blurs the text's own movement, not that of the `glyph_*` params.
- **`opacity`** (number, 0 to 1; default `1`) Opacity multiplier.
- **`overflow`** (`"clip"` | `"ellipsis"`; default `"clip"`; literal only) How the last line shown ends when lines past `max_lines` or `max_height` are dropped: as it is, or in an ellipsis. Clusters at that line's end are dropped until the ellipsis fits `max_width`. The ellipsis takes the style and paint of the text it follows, and is one glyph, numbered after the last one shown.
- **`paint_space`** (`"span"` | `"text"`; default `"span"`; literal only) Box a span's own gradient `color` spans: the span's lines, or the whole text. The node's `color` always spans the whole text.
- **`paint_supersample`** (boolean; default `true`) Enables 4×4 supersampling when evaluating paint at each glyph pixel.
- **`paragraph_spacing`** (number, at least 0; default `0`) Extra space in pixels after each paragraph, but the last. A line break starts a new paragraph.
- **`position`** ([number, number]; default `[0,0]`) Text origin in pixels.
- **`render_mode`** (`"raster"` | `"msdf"` | `"auto"`; default `"raster"`; literal only) Glyph rendering mode. MSDF reuses outline distance fields across sizes; Auto is MSDF from 512 px.
- **`rotation`** (number; default `0`) Clockwise rotation in degrees, about the anchor.
- **`scale`** ([number, number]; default `[1,1]`) Scale multiplier per axis, about the anchor. Raster glyphs are resampled, so use MSDF rendering to keep scaled text sharp.
- **`strikethrough`** ([textLine](#type-textline); literal as a whole) Line through the text, and through spans that leave theirs unset. Off when absent.
- **`stroke`** ([textStroke](#type-textstroke); literal as a whole) Outline along the glyphs, and along those of spans that leave theirs unset. Off when absent. It does not change the layout or the measured size. `glyph_opacity` fades a glyph's stroke and fill as one.
- **`text_transform`** (`"none"` | `"uppercase"` | `"lowercase"` | `"capitalize"`; default `"none"`) Case applied to the text, and to spans that leave theirs unset.
- **`underline`** ([textLine](#type-textline); literal as a whole) Line under the text, and under spans that leave theirs unset. Off when absent. Its fields take literals or expressions, but the whole line cannot be an expression.

## `fill_2d`

Fills its geometry's outline with a paint, as a drawing of one drawable.

Category: vector. Output: drawing.

Inputs:

- `geometry`: geometry, required

Params:

- **`edge_antialias`** (boolean; default `true`) Antialiases the fill's edge from its distance. Off, every pixel is covered or not.
- **`feather`** (number, at least 0; default `0`) Width in the geometry's untransformed pixels over which the fill's edge fades out, centred on the edge.
- **`opacity`** (number, 0 to 1; default `1`) Opacity multiplier.
- **`paint`** ([paint](#type-paint); default `[255,255,255,255]`) Fill paint. Accepts a solid color or gradient, laid out in the geometry's untransformed pixels.

## `instance_2d`

Draws its input drawing `count` times, each copy placed by `position`, `scale`, `rotation` and `anchor` evaluated for that copy, where `instance` is the copy's index from 0 and `instance_count` is `count`. Copies are drawn in index order, the first lowest, each placed over the drawing's own pixels as a `merge_2d` with those params would place it, strokes and shadows included. A grid of 10 columns 40 pixels apart:

```json
{ "id": 1, "type": "shape_2d", "params": { "geometry_kind": "ellipse", "width": 24, "height": 24 } },
{ "id": 2, "type": "fill_2d", "params": { "paint": "#ee5b24" } },
{ "id": 3, "type": "instance_2d", "params": { "count": 50, "position": "=vec2((instance % 10) * 40, floor(instance / 10) * 40)" } },
{ "id": 4, "type": "render_2d" },
{ "from_node": 1, "to_node": 2, "to_port": "geometry" },
{ "from_node": 2, "to_node": 3, "to_port": "drawing" },
{ "from_node": 3, "to_node": 4, "to_port": "drawing" }
```

Numbers that differ from copy to copy without a formula, such as a bar chart's values, are listed in `data` and read with `instance_data('name')`. Bars on a baseline at y 900, scaled up from it by their heights, entering one every two frames:

```json
{ "id": 1, "type": "shape_2d", "params": { "width": 10, "height": 1 } },
{ "id": 2, "type": "fill_2d", "params": { "paint": "#d9480f" } },
{ "id": 3, "type": "instance_2d", "params": { "count": "=min(floor(frame / 2), 3)", "data": { "height": [200, 254.2, 163.9] }, "position": "=vec2(40 + instance * 12, 900)", "scale": "=vec2(1, -instance_data('height'))" } },
{ "id": 4, "type": "render_2d" },
{ "from_node": 1, "to_node": 2, "to_port": "geometry" },
{ "from_node": 2, "to_node": 3, "to_port": "drawing" },
{ "from_node": 3, "to_node": 4, "to_port": "drawing" }
```

with `height` holding a number for each bar, so `count` stops at 3, its length: a copy past the end of a list fails the render. `count` is evaluated once per frame, so copies enter and leave as it changes, and `instance_count` is its value at that frame.

A ring follows from `sin` and `cos` of `instance / instance_count`: `position = vec2(960 + 300 * cos(6.283 * instance / instance_count), 540 + 300 * sin(6.283 * instance / instance_count))` with `rotation = 360 * instance / instance_count` turns each copy to face along the ring. `opacity` fades copies and `tint` colours them: `tint = rgb(255 * instance / instance_count, 128, 255)` shifts the colour along the copies.

Copies placed by hand are listed in `copies` instead, as literals: `copies = [{ "position": [0, 0] }, { "position": [80, 0], "rotation": 45, "tint": "#ff8040" }]` places two. `count`, `position`, `scale`, `rotation`, `anchor`, `opacity`, `tint` and `data` must not be set beside a `copies` list that has copies, or `check` fails.

The input drawing is walked once, and its outlines are flattened and measured once for every copy that turns and scales them alike, so copies that only move cost a drawable each. A copy's scale scales the softness and spread of the shadows inside it. An `instance_2d` may hold another, which multiplies their counts, up to 8 deep; `instance`, `instance_count` and `instance_data('name')` read the node whose params they are in. A drawing holds at most 16384 drawables in all, counting each copy's, and a count that would exceed this fails the render. The node is static when its params don't read the frame and its drawing is static.

Category: vector. Output: drawing.

Inputs:

- `drawing`: drawing, required

Params:

- **`anchor`** ([number, number]; default `[0,0]`) Pivot for each copy's scale and rotation, in pixels relative to its `position`. Evaluated for every copy, and can read `instance`, `instance_count` and `data`.
- **`copies`** ([instance2dCopies](#type-instance2dcopies); default `[]`; literal as a whole) Copies to place, each given literally as `{ position, scale, rotation, anchor, opacity, tint }` with any field left out taking the default of the param of that name. The list can't hold expressions and holds at most 16384 copies. An empty list places none of its own. When it has copies, `count`, `position`, `scale`, `rotation`, `anchor`, `opacity`, `tint` and `data` must not be set, and `check` fails if they are.
- **`count`** (integer, 0 to 16384; default `1`) Copies to place, from 0 to 16384. 0 draws nothing. Takes an expression, evaluated once per frame for all copies: it can read `frame` but not `instance` or `data`, and is rounded down and clamped to 0..16384. Not set together with `copies`.
- **`data`** ([instance2dData](#type-instance2ddata); default `{}`; literal as a whole) Numbers for each copy, as named lists that the per-copy params read with `instance_data('name')`: `{ "height": [200, 254.2, 163.9] }` gives copy 1 an `instance_data('height')` of 254.2. Names are identifiers, and each list holds at most 100000 literal numbers. A copy past the end of a list it reads fails the render. Not set together with `copies`.
- **`opacity`** (number, 0 to 1; default `1`) Opacity multiplier of each copy. Evaluated for every copy, and can read `instance`, `instance_count` and `data`. Opacities of nested `instance_2d` nodes multiply.
- **`position`** ([number, number]; default `[0,0]`) Origin in pixels of each copy, in the drawing's own pixels. Evaluated for every copy, and can read `instance`, `instance_count` and `data`.
- **`rotation`** (number; default `0`) Clockwise rotation in degrees of each copy, about its anchor. Evaluated for every copy, and can read `instance`, `instance_count` and `data`.
- **`scale`** ([number, number]; default `[1,1]`) Scale multiplier per axis of each copy, about its anchor. Evaluated for every copy, and can read `instance`, `instance_count` and `data`.
- **`tint`** ([color](#type-color); default `[255,255,255,255]`) Colour that multiplies the paint of every fill and stroke in each copy, gradients included. White leaves a copy as it is. Evaluated for every copy, and can read `instance`, `instance_count` and `data`. Its alpha is ignored, and shadows keep their own colour. Tints of nested `instance_2d` nodes multiply.

## `merge_2d`

Draws drawings one over another in input order, the first lowest, placing them together by its transform. The transform applies to everything inside, strokes and shadows included.

With a `clip` geometry, everything inside shows only where a fill of that geometry would cover, measured in the same pass. The clip is laid out in the merge's own pixels, so the transform moves it with the drawings, and clips of nested merges multiply. A wipe that reveals a circle from the bottom up:

```json
{ "id": 1, "type": "shape_2d", "params": { "geometry_kind": "ellipse", "width": 300, "height": 300, "position": [50, 50] } },
{ "id": 2, "type": "fill_2d", "params": { "paint": "#ffd23f" } },
{ "id": 3, "type": "shape_2d", "params": { "width": 400, "height": 400, "position": "=vec2(0, 400 - frame * 6)" } },
{ "id": 4, "type": "merge_2d" },
{ "id": 5, "type": "render_2d" },
{ "from_node": 1, "to_node": 2, "to_port": "geometry" },
{ "from_node": 2, "to_node": 4, "to_port": "drawings" },
{ "from_node": 3, "to_node": 4, "to_port": "clip" },
{ "from_node": 4, "to_node": 5, "to_port": "drawing" }
```

With `clip_invert` the clip cuts its shape out instead, as a hole through the drawings. A `shadow_2d` around a clipped merge casts the clipped drawing, its clip moved and softened with each shadow. A `text_2d` clip of more than 8192 outline points is a render error.

Category: vector. Output: drawing.

Inputs:

- `drawings`: drawing, optional, takes several connections
- `clip`: geometry, optional

Params:

- **`anchor`** ([number, number]; default `[0,0]`) Pivot for scale and rotation, in pixels relative to `position`.
- **`clip_invert`** (boolean; default `false`) Shows the drawings only where a fill of the `clip` geometry would not cover, cutting its shape out of them.
- **`position`** ([number, number]; default `[0,0]`) Origin in pixels.
- **`rotation`** (number; default `0`) Clockwise rotation in degrees, about the anchor.
- **`scale`** ([number, number]; default `[1,1]`) Scale multiplier per axis, about the anchor.

## `offset_2d`

Grows its geometry's outline by `offset`, or shrinks it when negative, rounding the corners it grows around; chained offsets add up. Fills and strokes of the result follow the offset outline: a stroke is centred on it, so it lies where the signed distance from the original outline equals the offset. The offset is taken from the outline the fill covers, so a path's open contours count as closed by their closing segment, and a stroke of an offset path strokes that closed outline. Trim and dash on such a stroke are measured along the original outline and carried across to the offset one, so around a corner the offset rounds, the stroke keeps the place the corner has.

Category: vector. Output: geometry.

Inputs:

- `geometry`: geometry, required

Params:

- **`offset`** (number; default `0`) Distance in the geometry's untransformed pixels that the outline grows outward by, or shrinks inward by when negative.

## `path_2d`

The outline of SVG path data, without paint. The fill covers it under the even-odd rule, and a stroke follows its contours, leaving the closing segment of an open contour unstroked. Curves are flattened for the largest scale `render_2d` draws them at.

Category: vector. Output: geometry.

Params:

- **`anchor`** ([number, number]; default `[0,0]`) Pivot for scale and rotation, in pixels relative to `position`.
- **`data`** (string; default `"M 0 0 L 100 0 L 100 100 L 0 100 Z"`) SVG-style path data, laid out in untransformed pixels from `position`.
- **`position`** ([number, number]; default `[0,0]`) Path origin in pixels.
- **`rotation`** (number; default `0`) Clockwise rotation in degrees, about the anchor.
- **`scale`** ([number, number]; default `[1,1]`) Scale multiplier per axis, about the anchor.

## `render_2d`

Rasterizes a drawing in one pass over the canvas: each 16 by 16 pixel tile composites the drawables that reach it, in order, with normal blending. Outlines are measured per pixel, so they stay sharp under any transform.

Category: vector. Output: raster.

Inputs:

- `drawing`: drawing, required

Params:

- **`motion_blur`** (number, 0 to 360; default `0`) Motion blur shutter angle in degrees, centred on the frame. 0 is off, 180 is the usual film look and 360 smears over the whole frame. Only where each drawable is placed blurs: the `position`, `scale`, `rotation` and `anchor` of its geometry node and of the `merge_2d` and `instance_2d` nodes around it. Its outline, paint and opacity are taken at the frame, so an animated path, trim, dash, offset or text content, or a fade, doesn't blur; a `motion_blur` node around this one blurs those. A `merge_2d`'s `clip` is placed where it is at the frame too, so it cuts sharply while it moves. Off inside a `motion_blur`, whose samples blur the motion instead.

## `shadow_2d`

Casts shadows of every drawable in its drawing, all beneath the drawing's own drawables rather than between them. Each shadow's copies of the drawables are drawn in the drawing's order, and the shadows in list order. Shadows of drawables that overlap composite over each other, so where they overlap they are darker than one Gaussian shadow of their union would be. A shadow of a fill follows the filled outline, a shadow of a stroke the stroked band, and a shadow of a shadow combines both: offsets and spreads add up and radii add as Gaussians do. Lengths are in the drawing's pixels, so a `merge_2d` around this node scales them. A shadow is as opaque as the paint it falls from, so a transparent fill casts none.

Category: vector. Output: drawing.

Inputs:

- `drawing`: drawing, required

Params:

- **`shadows`** ([shadows](#type-shadows); default `[]`; literal as a whole) Shadows cast beneath the whole drawing, the first lowest.

## `shape_2d`

The outline of a rectangle or ellipse, without paint, measured analytically. A stroke of a shape is always whole: `stroke_2d`'s trim and dash apply to paths only.

Category: vector. Output: geometry.

Params:

- **`anchor`** ([number, number]; default `[0,0]`) Pivot for scale and rotation, in pixels relative to `position`.
- **`border_radius`** (number, at least 0; default `0`) Corner radius for rectangle geometry.
- **`geometry_kind`** (`"rectangle"` | `"ellipse"`; default `"rectangle"`; literal only) Geometry primitive the outline follows.
- **`height`** (number, at least 0; default `1`) Shape height in pixels; 0 draws nothing, anything thinner than a pixel draws a pixel tall and anything over 10000000 draws 10000000 tall.
- **`position`** ([number, number]; default `[0,0]`) Shape origin in pixels: its top left corner.
- **`rotation`** (number; default `0`) Clockwise rotation in degrees, about the anchor.
- **`scale`** ([number, number]; default `[1,1]`) Scale multiplier per axis, about the anchor.
- **`width`** (number, at least 0; default `1`) Shape width in pixels; 0 draws nothing, anything thinner than a pixel draws a pixel wide and anything over 10000000 draws 10000000 wide.

## `stroke_2d`

Strokes its geometry's outline with a paint, as a drawing of one drawable. Trim, dash, caps and joins apply to paths. A shape's stroke is always whole, with round corners, and a stroke of an `offset_2d` outline keeps round joins, with flat ends where trim and dash cut it.

Category: vector. Output: drawing.

Inputs:

- `geometry`: geometry, required

Params:

- **`cap`** (`"round"` | `"butt"` | `"square"`; default `"round"`; literal only) How the stroke ends: at an open contour's ends, where the trim cuts it, and at both ends of every dash, including where a dash ends exactly at a corner.
- **`dash`** ([dashPattern](#type-dashpattern); default `[]`; literal as a whole) Lengths in the geometry's untransformed pixels that the stroke alternately draws and skips along each contour of a path, starting with a dash.
- **`dash_offset`** (number; default `0`) Distance in the geometry's untransformed pixels into the dash pattern at which each contour starts.
- **`join`** (`"round"` | `"miter"` | `"bevel"`; default `"round"`; literal only) How the stroke turns corners, including those within a dash. Curves are smooth, so their joins don't show.
- **`miter_limit`** (number, at least 1; default `4`) Longest a miter join reaches, as a multiple of the stroke's width, measured from the inner corner to the tip as in SVG. A corner sharper than that bevels; a right angle needs about 1.414.
- **`opacity`** (number, 0 to 1; default `1`) Opacity multiplier.
- **`paint`** ([paint](#type-paint); default `[0,0,0,255]`) Stroke paint. Accepts a solid color or gradient, laid out in the geometry's untransformed pixels.
- **`trim_end`** (number, 0 to 1; default `1`) Normalized end of the visible stroke range for each contour of a path.
- **`trim_start`** (number, 0 to 1; default `0`) Normalized start of the visible stroke range for each contour of a path.
- **`width`** (number, at least 0; default `1`) Stroke width in the geometry's untransformed pixels. Under non-uniform scale the stroke stretches with the geometry, so it is wider across the more scaled axis.

## `switch_2d`

Draws only the input drawing at index `selected_layer`, and nothing when the index is out of range. A `selected_layer` that reads `frame` cycles between variants of a drawing inside one `render_2d`, and the inputs that aren't selected cost nothing. It takes drawings, so to switch geometry, switch the `fill_2d` or `stroke_2d` nodes that style each variant. Three outlines cycling every 4 frames:

```json
{ "id": 1, "type": "path_2d", "params": { "data": "M 100 100 L 500 140 L 900 100" } },
{ "id": 2, "type": "path_2d", "params": { "data": "M 100 108 L 500 128 L 900 112" } },
{ "id": 3, "type": "path_2d", "params": { "data": "M 100 94 L 500 148 L 900 98" } },
{ "id": 4, "type": "stroke_2d", "params": { "paint": "#ffffff", "width": 4 } },
{ "id": 5, "type": "stroke_2d", "params": { "paint": "#ffffff", "width": 4 } },
{ "id": 6, "type": "stroke_2d", "params": { "paint": "#ffffff", "width": 4 } },
{ "id": 7, "type": "switch_2d", "params": { "selected_layer": "=mod(floor(frame / 4), 3)" } },
{ "id": 8, "type": "merge_2d" },
{ "id": 9, "type": "render_2d" },
{ "from_node": 1, "to_node": 4, "to_port": "geometry" },
{ "from_node": 2, "to_node": 5, "to_port": "geometry" },
{ "from_node": 3, "to_node": 6, "to_port": "geometry" },
{ "from_node": 4, "to_node": 7, "to_port": "drawings" },
{ "from_node": 5, "to_node": 7, "to_port": "drawings" },
{ "from_node": 6, "to_node": 7, "to_port": "drawings" },
{ "from_node": 7, "to_node": 8, "to_port": "drawings" },
{ "from_node": 8, "to_node": 9, "to_port": "drawing" }
```

Category: vector. Output: drawing.

Inputs:

- `drawings`: drawing, optional, takes several connections

Params:

- **`selected_layer`** (integer, at least 0; default `0`) Zero-based input index to route to the output.

## `text_2d`

The outlines of text's glyphs, without paint, so fills, strokes, offsets and shadows style type as they do any other geometry, and one `text_2d` can feed several of them:

```json
{ "id": 1, "type": "text_2d", "params": { "content": "Lumen", "font_size": 240, "position": [960, 540], "alignment_horizontal": "center", "alignment_vertical": "middle" } },
{ "id": 2, "type": "offset_2d", "params": { "offset": 12 } },
{ "id": 3, "type": "fill_2d", "params": { "paint": "#ee5b24" } },
{ "id": 4, "type": "fill_2d", "params": { "paint": "#ffffff" } },
{ "id": 5, "type": "stroke_2d", "params": { "paint": "#111111", "width": 4 } },
{ "id": 6, "type": "merge_2d" },
{ "id": 7, "type": "render_2d" },
{ "from_node": 1, "to_node": 2, "to_port": "geometry" },
{ "from_node": 2, "to_node": 3, "to_port": "geometry" },
{ "from_node": 1, "to_node": 4, "to_port": "geometry" },
{ "from_node": 1, "to_node": 5, "to_port": "geometry" },
{ "from_node": 3, "to_node": 6, "to_port": "drawings" },
{ "from_node": 4, "to_node": 6, "to_port": "drawings" },
{ "from_node": 5, "to_node": 6, "to_port": "drawings" },
{ "from_node": 6, "to_node": 7, "to_port": "drawing" }
```

The text is shaped as a `text` node with the same font, size and layout shapes it, with its kerning, ligatures, font fallback and wrapping, so with left and top alignment a white fill lines up with a white `text` node at the same `position`. The outline covers what the glyphs cover by the nonzero rule, as fonts expect, so contours that overlap, as in variable fonts, and glyphs that overlap each other fill as one, and a stroke follows only the outline's edge, measuring trim and dash along each of its contours. Glyphs are shaped and outlined again only when the text, font or layout change, not when the transform or the styles animate. Text of more than 8192 outline points is drawn as several outlines one after another, glyph by glyph, which shadows and translucent paints treat as separate drawables where they overlap. Curves are flattened for the largest scale `render_2d` draws them at, coarser where a text would pass 1048576 points.

It suits titles and short lines. A moving paragraph costs far more than a `text` node, whose glyphs are drawn from cached images, since its outline is placed again every frame. One style covers the whole text: rich text spans, decorations and the `glyph_*` params of a `text` node have no counterpart.

Category: vector. Output: geometry.

Params:

- **`alignment_horizontal`** (`"left"` | `"center"` | `"right"` | `"justify"`; default `"left"`; literal only) How lines align with each other, and which point of the text's box sits at `position`: its left edge, centre or right edge. Justified lines anchor at the left edge.
- **`alignment_vertical`** (`"top"` | `"middle"` | `"bottom"` | `"baseline"`; default `"top"`; literal only) Which point of the text sits at `position` vertically: the top of its first line, its middle, or the bottom of its last line. `baseline`: the position is on the first line's baseline, so texts in different fonts line up.
- **`anchor`** ([number, number]; default `[0,0]`) Pivot for scale and rotation, in pixels relative to `position`.
- **`content`** (string; default `"Text"`) Text to outline, in one style. Line breaks start new lines. Whitespace has no outline, and glyphs that their font draws from colour or bitmap tables, such as emoji, have none either and are left out with a `font.no_outlines` warning. A node outlines at most as many glyphs as the host's text glyph limit lets a `text` node draw, 16384 unless the host sets another, and one glyph's outline has at most 4096 commands; more is a render error.
- **`font_family`** (string; default `"Roboto"`) Font family name, which the host may bind to a font. A family no font answers to falls back as a `text` node's does.
- **`font_features`** ([fontFeatures](#type-fontfeatures); default `{}`; literal as a whole) OpenType features by four-character tag, such as `{ "tnum": 1, "liga": 0 }`. 0 turns a feature off, 1 turns it on and larger values select an alternate. Values take literals or expressions, but the whole map cannot be an expression.
- **`font_size`** (number, 0 to 1000000; default `64`) Font size in pixels: the height of the font's em square. 0 draws nothing, and so does anything under 0.000001. At most 1000000, as are `max_width`, `letter_spacing` and `line_height`. A literal outside these ranges fails the check, and a value from an expression is clamped into them.
- **`font_style`** (`"normal"` | `"italic"` | `"oblique"`; default `"normal"`) Font style.
- **`font_weight`** (integer, 1 to 1000; default `400`) Font weight. Variable fonts render any value in their weight range. A literal outside 1 to 1000 fails the check, and a value from an expression is clamped into that range.
- **`letter_spacing`** (number, -1000000 to 1000000; default `0`) Extra space after every glyph in pixels. Negative values tighten the text.
- **`line_height`** (number, 0 to 1000000; default `0`) Distance between lines in pixels. Use 0 for 1.2 × the font size.
- **`max_width`** (number, 0 to 1000000; default `0`) Maximum line width in pixels, at which lines wrap. Use 0 for automatic width.
- **`position`** ([number, number]; default `[0,0]`) Where the point of the text's box that the alignments pick sits, in pixels.
- **`rotation`** (number; default `0`) Clockwise rotation in degrees, about the anchor.
- **`scale`** ([number, number]; default `[1,1]`) Scale multiplier per axis, about the anchor.
- **`text_transform`** (`"none"` | `"uppercase"` | `"lowercase"` | `"capitalize"`; default `"none"`) Case applied to the text.

## `blur`

Applies a separable Gaussian blur to a raster. It averages colour in the composition's `blend_space`: in the default `linear`, detailed or high-contrast content comes out lighter than the same blur in a browser, while `srgb` keeps its mean sRGB-encoded brightness.

A blur spreads past the source's pixels but not past its size, so a source smaller than the canvas, such as an image or a `background` with a `width` and `height`, is cut off at its own edges. Put it through a `transform` first to give it the canvas's size, and the blur spreads over the canvas. `shadow`, `glow`, `lens_blur`, `directional_blur` and `erode_dilate` stop at the source's size the same way.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`radius`** (number, at least 0; default `4`) Blur radius in pixels. Fractional radii blend smoothly. Radii above about 588 look the same.

## `channels`

Builds each channel of a raster from a channel of `source`, a channel of `other`, the luma of either, 0 or 1. The output covers the area of `source`, and `other` is read at the same canvas pixels, as transparent outside its own area. Choosing an `other_*` value with nothing connected to `other` is an error. Colour is taken unpremultiplied and the result is premultiplied by the output alpha, which is kept between 0 and 1.

To set a raster's alpha from another raster's luma, connect it to `other` and set `alpha` to `other_luma`. To use the green channel of a matte as alpha, connect the matte to `other`, set `alpha` to `other_green` and set `other_is_matte` to `true`, so the matte's channels are read as stored.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required
- `other`: raster, optional

Params:

- **`alpha`** (`"source_red"` | `"source_green"` | `"source_blue"` | `"source_alpha"` | `"source_luma"` | `"other_red"` | `"other_green"` | `"other_blue"` | `"other_alpha"` | `"other_luma"` | `"zero"` | `"one"`; default `"source_alpha"`; literal only) Where the output's alpha comes from.
- **`blue`** (`"source_red"` | `"source_green"` | `"source_blue"` | `"source_alpha"` | `"source_luma"` | `"other_red"` | `"other_green"` | `"other_blue"` | `"other_alpha"` | `"other_luma"` | `"zero"` | `"one"`; default `"source_blue"`; literal only) Where the output's blue comes from.
- **`green`** (`"source_red"` | `"source_green"` | `"source_blue"` | `"source_alpha"` | `"source_luma"` | `"other_red"` | `"other_green"` | `"other_blue"` | `"other_alpha"` | `"other_luma"` | `"zero"` | `"one"`; default `"source_green"`; literal only) Where the output's green comes from.
- **`other_is_matte`** (boolean; default `false`; literal only) Reads `other` as a packed matte, such as `render_3d`'s `matte` output, whose channels are coverage values rather than colour, so they're taken as stored.
- **`red`** (`"source_red"` | `"source_green"` | `"source_blue"` | `"source_alpha"` | `"source_luma"` | `"other_red"` | `"other_green"` | `"other_blue"` | `"other_alpha"` | `"other_luma"` | `"zero"` | `"one"`; default `"source_red"`; literal only) Where the output's red comes from.

## `chroma_key`

Removes a green or blue screen from a raster, in the composition's `blend_space`.

Each pixel's chromaticity, its colour divided by its brightness, is compared with the key color's, so a screen keys evenly from its shadows to its highlights. Pixels within `tolerance` of the key are removed, kept in full beyond `tolerance + softness`, and fade between. Near-black pixels have no reliable hue and are always kept. Then `spill` pulls the key's dominant channel down to the larger of the other two on the pixels that remain, which takes the green or blue cast out of edges and reflections. The result keeps the source's alpha times the matte. With `matte_only`, the output is white with that alpha instead, which can feed `merge`'s mask or `channels`.

For example, `{ "key_color": [0, 177, 64, 255], "tolerance": 0.1, "softness": 0.1 }` on footage shot against a green screen leaves the subject over transparency.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`key_color`** ([color](#type-color); default `[0,255,0,255]`) The screen color.
- **`matte_only`** (boolean; default `false`) Outputs the matte as white over transparent instead of the keyed image.
- **`softness`** (number, at least 0; default `0.08`) How much further out the edge is feathered, from fully removed to fully kept. 0 is a hard edge at `tolerance`.
- **`spill`** (number, 0 to 1; default `0.5`) How much of the key color's cast is removed from the colors that are kept, from 0 for none to 1 for all of it.
- **`tolerance`** (number, at least 0; default `0.08`) How far a color may be from the key color in chromaticity, 0 for the same hue to 1.4 for the furthest, and still be fully removed.

## `color_correct`

Corrects the colour of a raster. Each step works on the straight colour in linear light, in either blend space, in this order, and the alpha is untouched, so the defaults leave the raster unchanged.

1. White balance multiplies red, green and blue by `2^(temperature / 2)`, `2^(-tint / 2)` and `2^(-temperature / 2)`, divided by the Rec. 709 luminance of those three, so a neutral grey keeps its brightness.

2. Lift, gain and offset: `gain * (x + lift * (1 - x)) + offset` on each channel.

3. Gamma: `max(x, 0) ^ (1 / gamma)` on each channel.

4. Contrast: `pivot * (max(x, 0) / pivot) ^ contrast` on each channel.

5. Curves act on the sRGB-encoded colour, clamped to 0..1: `master` on every channel, then `red`, `green` and `blue` on theirs. Each is a smooth monotone curve through its points, flat before the first and after the last. With no curves set, values above 1 pass through.

Each channel param is `[red, green, blue]`; an expression for one is a `vec3`. A curve is up to 16 `[x, y]` points of numbers or expressions, with `x` increasing, all in 0..1: `"curves": { "master": [[0, 0], [0.5, 0.65], [1, 1]] }` brightens the midtones.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`contrast`** (number, at least 0; default `1`) Contrast around the pivot, in linear light: above 1 pushes values away from it.
- **`curves`** ([colorCurves](#type-colorcurves); default `{}`; literal as a whole) Tone curves on the sRGB-encoded colour, applied last.
- **`gain`** ([number, number, number]; default `[1,1,1]`) Multiplier of each channel's linear light.
- **`gamma`** ([number, number, number]; default `[1,1,1]`) Midtone gamma of each channel: above 1 brightens the midtones. Each is at least 0.01.
- **`lift`** ([number, number, number]; default `[0,0,0]`) Raises the darks of each channel by this much, leaving white where it is.
- **`offset`** ([number, number, number]; default `[0,0,0]`) Linear light added to each channel after the gain.
- **`pivot`** (number, at least 0.001; default `0.18`) Linear light the contrast leaves unchanged, 0.18 for mid grey.
- **`temperature`** (number, -1 to 1; default `0`) Colour temperature. Positive warms, scaling red up and blue down by half a stop at 1; negative cools.
- **`tint`** (number, -1 to 1; default `0`) Green–magenta tint. Positive shifts toward magenta, scaling green down by half a stop at 1; negative shifts toward green.

## `color_grade`

Applies a LUT-driven color transform to a raster, looking up its sRGB-encoded colour. It works on SDR colour, so colour brighter than white or below black is clipped, and at neutral settings (a `strength` of 0, or the `identity` LUT) the raster passes through unchanged.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`interpolation`** (`"nearest"` | `"linear"`; default `"linear"`) Sampling filter used when reading LUT data.
- **`lut`** (string; default `"identity"`) An inline 1D LUT: `rgb1d:` and RGB stops separated by `;`, each three numbers from 0 to 1, such as `rgb1d:0,0,0;0.2,0.1,0.3;1,1,1`; or `identity`. A value outside 0..1 is an error: divide 0..255 values by 255. Set either this or `lut_source`.
- **`lut_source`** (string; media: lut; default `""`) A 3D `.cube` LUT file (Adobe/Resolve) to grade with: a path, or a name the host binds to a LUT. Tables up to 129 points per axis and 64 MiB are read, sampled with trilinear interpolation (`interpolation` `nearest` takes the nearest point), and `DOMAIN_MIN`/`DOMAIN_MAX` set the input range they cover. 1D `.cube` tables are not supported. Empty uses `lut`; setting both is an error.
- **`strength`** (number, 0 to 1; default `1`) Blend amount for the LUT transform.

## `corner_pin`

Pins a raster's four corners to four points of the canvas, with the perspective that takes.

`top_left`, `top_right`, `bottom_right` and `bottom_left` are where the source's own corners land, in canvas pixels, which run clockwise on screen from the top left when the source is pinned upright. The source is stretched across the quad they make, with perspective, and the canvas outside the quad is transparent. The corners can't default to the source's own, so they default to a 100 pixel square at the canvas's top left; set all four.

The corners must make a convex quad with some area. Corners that cross each other, bend a corner inwards or lie in a line fail the render, naming the corner at fault when it can. Run the other way round, the corners mirror the source. They are checked at every frame, so animated corners must stay convex throughout.

The quad's edges are antialiased, and the source is filtered for how much the pin shrinks it at each pixel, so the far end of a steep pin does not alias. With `motion_blur`, animated corners smear along their motion.

For example, pinning a 1920 by 1080 video onto a tilted screen in a plate: `{ "top_left": [412, 210], "top_right": [905, 262], "bottom_right": [893, 540], "bottom_left": [405, 498] }`.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`bottom_left`** ([number, number]; default `[0,100]`) Where the source's bottom-left corner lands, in canvas pixels.
- **`bottom_right`** ([number, number]; default `[100,100]`) Where the source's bottom-right corner lands, in canvas pixels.
- **`motion_blur`** (number, 0 to 360; default `0`) Motion blur shutter angle in degrees, centred on the frame. 0 is off, 180 is the usual film look and 360 smears over the whole frame.
- **`sampling`** (`"nearest"` | `"linear"`; default `"linear"`) Sampling filter used when pinning.
- **`top_left`** ([number, number]; default `[0,0]`) Where the source's top-left corner lands, in canvas pixels.
- **`top_right`** ([number, number]; default `[100,0]`) Where the source's top-right corner lands, in canvas pixels.

## `crop`

Keeps a raster region in place and clears everything outside it.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`height`** (integer, at least 0; default `1`) Height of the crop region in pixels.
- **`width`** (integer, at least 0; default `1`) Width of the crop region in pixels.
- **`x`** (integer; default `0`) Left edge of the crop region in pixels.
- **`y`** (integer; default `0`) Top edge of the crop region in pixels.

## `directional_blur`

Blurs a raster along a line, as a straight motion blur.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`angle`** (number; default `0`) Direction of the blur in degrees, clockwise from horizontal.
- **`distance`** (number, at least 0; default `20`) Length in pixels of the line each pixel is spread along, centred on it.
- **`edge`** (`"clamp"` | `"transparent"`; default `"clamp"`) What the source reads as beyond the canvas.

## `displacement_map`

Moves each pixel of `source` by the `map` pixel over it, in canvas pixels. A channel byte is the sRGB code of the map's colour, and its move is scaled by the map's alpha, so transparent areas of the map, and everything outside it, leave the source in place.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required
- `map`: raster, required

Params:

- **`amount_x`** (number; default `10`) Pixels the source moves horizontally at full strength: a channel byte of 0 moves it this far left, 255 nearly as far right, and 128 leaves it in place. Negative amounts reverse it.
- **`amount_y`** (number; default `10`) Pixels the source moves vertically at full strength: a channel byte of 0 moves it this far up, 255 nearly as far down, and 128 leaves it in place. Negative amounts reverse it.
- **`channel_x`** (`"red"` | `"green"` | `"blue"` | `"luma"`; default `"red"`) Map channel that drives horizontal displacement.
- **`channel_y`** (`"red"` | `"green"` | `"blue"` | `"luma"`; default `"green"`) Map channel that drives vertical displacement.
- **`edge`** (`"clamp"` | `"transparent"`; default `"clamp"`) What the source reads as beyond its edges.
- **`sampling`** (`"nearest"` | `"linear"`; default `"linear"`) Sampling filter used to read the displaced source.

## `erode_dilate`

Grows or shrinks the opaque part of a raster by `radius` pixels, for pulling a key's edge in, widening a matte so a blur covers the whole object, or outlining a letter that is already pixels.

A pixel counts as part of the shape when its alpha is at least 0.5. A positive `radius` makes every pixel within that distance of the shape opaque, in the colour of the nearest pixel of the shape, so the result composites without a dark fringe. Under a pixel of `radius`, the shape's own pixels are raised only part of the way, and at 0 they stay as they are, so `softness` only fades outward from the edge. A negative `radius` makes every pixel within that distance of transparency, or of an edge of the raster's area that is not an edge of the canvas, transparent, and keeps the colour of the pixels that remain. Alpha is never lowered by growing nor raised by shrinking, and `softness` fades the new edge over that many pixels. Growing widens the output past the source's area by the radius, up to the source's size as `blur` does; shrinking keeps the source's area. With `radius` and `softness` 0, the raster is unchanged.

For example, `radius` 3 grows a key's matte by 3 pixels, and merging the original over a `radius` 4 result outlines a rasterized letter.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`radius`** (number; default `2`) How far the alpha edge moves, in pixels: positive grows it, negative shrinks it. 0 leaves the edge where it is and the shape's own pixels as they are, though a `softness` above 0 still fades outward from the edge, giving the transparent pixels beside it some alpha.
- **`shape`** (`"round"` | `"square"`; default `"round"`) Whether corners round off or stay square.
- **`softness`** (number, at least 0; default `0`) Width in pixels of the fade that feathers the moved edge. 0 gives a hard edge, one pixel wide.

## `exposure`

Adjusts raster exposure, contrast, and offset.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`contrast`** (number, at least 0; default `1`) Contrast multiplier around sRGB-encoded mid grey, after the exposure.
- **`exposure`** (number; default `0`) Exposure in stops, multiplying linear light by 2 to the power of this, in either blend space.
- **`offset`** (number; default `0`) Offset added to the sRGB-encoded colour, after the exposure and before the contrast.

## `film_grain`

Adds film grain to a raster: noise that follows the picture's brightness, in a pattern fixed to the canvas, so it stays put as the source moves and looks the same at any render scale. Alpha is untouched. Set `seed` to `"=frame"` for grain that changes every frame, as in `{ "amount": 0.1, "size": 2, "seed": "=frame" }`.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`amount`** (number, at least 0; default `0.15`) Grain strength: the standard deviation of the grain in sRGB-encoded units, at the brightness where `response` makes it strongest.
- **`monochrome`** (boolean; default `true`) Uses one grain for all channels, which adds no colour noise, rather than one per channel.
- **`response`** (number, 0 to 1; default `0.5`) How much the strength follows the brightness. 0 grains every brightness alike, and 1 grains midtones only, leaving black and white clean.
- **`roughness`** (number, 0 to 1; default `0`) Mixes in a coarser grain four times the size, for a paper-like tooth, without changing the strength. 0 is fine grain only and 1 coarse grain only.
- **`seed`** (integer; default `0`) Picks an unrelated pattern. Use an expression such as `=frame` to animate the grain.
- **`size`** (number, at least 0.5; default `1.5`) Size of one grain in composition pixels.

## `glow`

Adds a blurred copy of a raster's brightest pixels to it, as light: the glow's alpha is its brightest channel, so dark pixels add nothing.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`edge`** (`"clamp"` | `"transparent"`; default `"clamp"`) What the source reads as beyond the canvas.
- **`glow_only`** (boolean; default `false`) Outputs only the glow instead of adding it to the source.
- **`intensity`** (number, 0 to 1000; default `1`) Multiplies the glow's brightness, up to 1000.
- **`radius`** (number, at least 0; default `12`) Glow blur radius in pixels, as on `blur`. Radii above about 588 look the same.
- **`threshold`** (number, 0 to 1; default `0.6`) Luminance from 0 to 1 where the glow starts, on the sRGB-encoded scale, so 0.5 is half way up from black to white as they look. Brighter pixels glow more, white at full strength, and at 1 only light brighter than white glows. Past 254/255 white dims too, so the glow fades out continuously as the threshold reaches 1.
- **`tint`** ([color](#type-color); default `[255,255,255,255]`) Glow colour when `tint_enabled` is set, at the brightness of the light that casts it.
- **`tint_enabled`** (boolean; default `false`) Colours the glow with `tint` instead of the colours that cast it.

## `halftone`

Redraws a raster as a grid of dots or lines in `ink` on `paper`, as in a print screen. Each cell takes the darkness, 1 minus the luma of the sRGB-encoded colour, at its centre, and covers that fraction of its area, so a flat colour gives uniform dots and black fills the whole cell. The grid is anchored to the canvas origin, so the pattern stays put when the source moves. The output's alpha is the source's times the alpha of the `ink` and `paper` mix, so opaque colours keep the source's alpha and a transparent `paper` leaves only the marks.

For example, `{ "pitch": 55, "angle": -19, "ink": [110, 28, 38, 255], "paper": [120, 134, 150, 255] }` over a flat colour gives oxblood dots on a grey-blue ground, on a grid rotated -19 degrees.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`angle`** (number; default `45`) Rotation of the grid in degrees.
- **`ink`** ([color](#type-color); default `[0,0,0,255]`) Color where the source is dark.
- **`paper`** ([color](#type-color); default `[255,255,255,255]`) Color where the source is light.
- **`pitch`** (number, at least 1; default `8`) Width and height of a cell in pixels.
- **`shape`** (`"round"` | `"line"`; default `"round"`) What each cell draws.

## `hue_saturation`

Adjusts raster hue, saturation, and lightness of the sRGB-encoded colour. It works on SDR colour, so colour brighter than white or below black is clipped, and at neutral settings the raster passes through unchanged.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`hue_degrees`** (number; default `0`) Hue rotation in degrees.
- **`lightness`** (number; default `0`) Lightness offset.
- **`saturation`** (number; default `1`) Saturation multiplier.

## `lens_blur`

Blurs a raster as an out-of-focus lens does: every point spreads into an evenly lit disc, or a polygon with `aperture_blades`, so highlights turn into bokeh rather than the soft glow of `blur`.

Without `depth`, everything blurs by `radius`. With it, each pixel blurs by its depth: sharp within `focus_range` of `focus`, and more so further away, up to `radius`. Depth is the red channel of `depth`, read where each pixel is, and 0 where it stores nothing, so a `render_3d`'s `depth` output gives depth of field and any greyscale raster works, as a gradient that is dark in a band across the frame gives tilt-shift. `focus` is in that 0 to 1 range, not in world units. A blurred pixel nearer than its neighbours spreads over them even where they are sharp, and one further away doesn't spread over nearer, sharper pixels, so a sharp subject keeps its edges in front of a blurred background.

For a 3D scene, the `f_stop` of its `camera_3d` gives more accurate depth of field. Use `lens_blur` for a cheaper blur, tilt-shift, or depth from elsewhere.

An optional `mask` keeps pieces sharp: where it is 1 a pixel stays as it is, doesn't spread over its neighbours and isn't covered by a blurred foreground, where it is 0 the blur is as above, and in between the blur and the foreground over it shrink by that share. `mask_mode` picks the channel read, as `merge`'s does, and `mask` reads 0 where it stores nothing. Pairing a `render_3d`'s `depth` with one of its `matte` channels defocuses a scene while a piece of it, such as its lyrics, stays crisp.

The cost stays bounded at any radius: circles of more than 6 pixels are gathered from copies of the source at half, a quarter or less of its resolution, so each pixel reads about 210 texels at most, twice that with `depth`. The widest blurs have softer bokeh edges. Blurring widens the output past the source's area by the radius, up to the source's size, as `blur` does.

Defocusing a whole frame into hexagonal bokeh:

```json
{ "id": 2, "type": "lens_blur", "params": { "radius": 12, "aperture_blades": 6 } },
{ "from_node": 1, "to_node": 2, "to_port": "source" }
```

```ts
n.lens_blur({ source: photo, radius: 12, aperture_blades: 6 });
```

Depth of field from a `render_3d`, node 9, sharp at a fifth of the way from its `depth_near` to its `depth_far`:

```json
{ "id": 10, "type": "lens_blur", "params": { "radius": 16, "focus": 0.2 } },
{ "from_node": 9, "from_port": "color", "to_node": 10, "to_port": "source" },
{ "from_node": 9, "from_port": "depth", "to_node": 10, "to_port": "depth" }
```

```ts
const { color, depth } = render.out;
n.lens_blur({ source: color, depth, radius: 16, focus: 0.2 });
```

Tilt-shift, sharp across the middle of the frame and blurred towards the top and bottom:

```json
{ "id": 2, "type": "background", "params": { "paint": { "type": "linear_gradient", "interpolation": "linear_srgb", "start": [0, 0], "end": [0, 1], "stops": [{ "offset": 0, "color": [255, 255, 255, 255] }, { "offset": 0.5, "color": [0, 0, 0, 255] }, { "offset": 1, "color": [255, 255, 255, 255] }] } } },
{ "id": 3, "type": "lens_blur", "params": { "radius": 10, "focus": 0, "focus_range": 0.1, "aperture": 1.5 } },
{ "from_node": 1, "to_node": 3, "to_port": "source" },
{ "from_node": 2, "to_node": 3, "to_port": "depth" }
```

The same depth of field, keeping sharp the objects of a `render_3d`'s `mattes: ["lyrics"]`, which its `matte` output holds in its red channel:

```json
{ "id": 10, "type": "lens_blur", "params": { "radius": 16, "focus": 0.2, "mask_mode": "red" } },
{ "from_node": 9, "from_port": "color", "to_node": 10, "to_port": "source" },
{ "from_node": 9, "from_port": "depth", "to_node": 10, "to_port": "depth" },
{ "from_node": 9, "from_port": "matte", "to_node": 10, "to_port": "mask" }
```

```ts
const { color, depth, matte } = render.out;
n.lens_blur({ source: color, depth, mask: matte, radius: 16, focus: 0.2, mask_mode: "red" });
```

Category: processing. Output: raster.

Inputs:

- `source`: raster, required
- `depth`: raster, optional
- `mask`: raster, optional

Params:

- **`aperture`** (number, at least 0; default `4`) How fast the blur grows past `focus_range`: a pixel `aperture × (|depth - focus| - focus_range)` of the way to `radius`, up to all of it. Higher is a shallower depth of field.
- **`aperture_blades`** (integer, 0 or 3 to 16; default `0`) Blades of the aperture, which shape a blurred highlight: 0 is a circle, and 3 to 16 a polygon with that many sides.
- **`aperture_rotation`** (number; default `0`) Turn of the aperture polygon in degrees, clockwise. At 0 one corner points up.
- **`focus`** (number, 0 to 1; default `0.5`) The depth that stays sharp, in the depth raster's 0 to 1 range. For a `render_3d`'s `depth`, 0 is at its `depth_near` and 1 at its `depth_far`, so a distance in world units is `(distance - depth_near) / (depth_far - depth_near)`. Unused without `depth`.
- **`focus_range`** (number, 0 to 1; default `0.05`) How far either side of `focus`, in the same range, depth stays sharp.
- **`mask_mode`** (`"alpha"` | `"luma"` | `"red"` | `"green"` | `"blue"`; default `"alpha"`; literal only) Channel of the `mask` input that keeps pixels sharp.
- **`radius`** (number, at least 0; default `8`) Blur radius in pixels: the blur everywhere without `depth`, and the largest blur with it. 0 leaves the source as it is. Radii above 4096 look the same.

## `lens_distortion`

Bends a raster the way a lens does. With `direction: "distort"`, a pixel at `p` from the optical centre reads the source at `p * (1 + k1 r² + k2 r⁴)`, where `r` is its distance in half-diagonals, so positive `k1` gives barrel distortion and negative `k1` pincushion. With `direction: "undistort"` it reads where that lens would have put it, undoing a distortion with the same coefficients. The result covers the source's frame, and looks the same at any render scale.

To match graphics to footage, set the footage's coefficients and `direction: "undistort"` on the footage, or leave `direction` as `"distort"` on the graphics. For a finishing look, try `k1: 0.15` with `chromatic_aberration: 0.004`.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`center`** ([number, number]) The optical centre in canvas pixels. The canvas centre, `[width / 2, height / 2]`, when absent.
- **`chromatic_aberration`** (number; default `0`) How far red and blue scale apart from green, as a fraction of each pixel's distance from the optical centre. Positive values magnify red and shrink blue, so red fringes lie outside blue ones and grow toward the corners.
- **`direction`** (`"distort"` | `"undistort"`; default `"distort"`) Whether to apply the lens or remove it.
- **`edge`** (`"clamp"` | `"transparent"`; default `"clamp"`) What the source reads as beyond its frame.
- **`fit`** (`"none"` | `"fill"`; default `"none"`) Whether to scale the result so that no edge is exposed.
- **`k1`** (number; default `0`) Radial distortion, the `r²` coefficient. Positive values bow straight lines outward (barrel), negative values bow them inward (pincushion). Distances are measured from the optical centre in units of the frame's half-diagonal, so the corners are at 1.
- **`k2`** (number; default `0`) Radial distortion, the `r⁴` coefficient. It bends mostly toward the corners.

## `levels`

Remaps raster black, white, gamma, and output range of the sRGB-encoded colour. It works on SDR colour, so colour brighter than white or below black is clipped, and at neutral settings the raster passes through unchanged.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`black_point`** (number, 0 to 1; default `0`) Input black point.
- **`gamma`** (number, at least 0.01; default `1`) Midtone gamma adjustment.
- **`output_black`** (number, 0 to 1; default `0`) Output black level.
- **`output_white`** (number, 0 to 1; default `1`) Output white level.
- **`white_point`** (number, 0 to 1; default `1`) Input white point.

## `motion_blur`

Blurs everything that moves in its source, including what analytic motion blur can't see: animated sizes, path data, motion upstream of a transform and motion inside video. Analytic motion blur in the source is off while it samples, and so is a `motion_blur` inside it. Content that already has its own motion blur, like a video recorded with it, is blurred twice.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`samples`** (integer, 1 to 64; default `8`) Sub-frames rendered across the shutter, from 1 to 64. Each renders the whole source again, so the cost grows with it. 1 renders the source once, at the frame.
- **`shutter`** (number, 0 to 360; default `180`) Shutter angle in degrees, centred on the frame, from 0 to 360. 0 is off, 180 is the usual film look and 360 smears over the whole frame.

## `opacity`

Uniformly adjusts raster opacity.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`opacity`** (number, 0 to 1; default `1`) Opacity multiplier applied to the raster. What shows through mixes in the composition's `blend_space`: in the default `linear`, a fade looks lighter than the same opacity in a browser.

## `ordered_dither`

Reduces a raster to a few levels with a Bayer threshold matrix, which trades the banding of plain quantizing for a fixed, regular pattern. Values quantize in sRGB-encoded space. The matrix is anchored to the canvas origin and each cell is a whole number of device pixels, so cell edges are never antialiased. With `mode` `source` the output keeps the source's alpha. With `ink_paper` its alpha is the source's times the alpha of the `ink` and `paper` mix, so opaque colours keep the source's alpha and a transparent `paper` makes light areas transparent.

For example, `{ "matrix": "bayer8", "pitch": 2, "ink": [20, 24, 40, 255], "paper": [240, 232, 210, 255] }` redraws a photo in two colours with cells of 2 pixels.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`ink`** ([color](#type-color); default `[0,0,0,255]`) Color of the darkest level. Only `ink_paper` uses it.
- **`levels`** (integer, 2 to 65535; default `2`) Levels each value quantizes to, 2 to 65535. 2 gives only the extremes, and more than 65535 gives 65535.
- **`matrix`** (`"bayer2"` | `"bayer4"` | `"bayer8"`; default `"bayer4"`) The threshold matrix.
- **`mode`** (`"ink_paper"` | `"source"`; default `"ink_paper"`) What the node draws.
- **`paper`** ([color](#type-color); default `[255,255,255,255]`) Color of the lightest level. Only `ink_paper` uses it.
- **`pitch`** (number, at least 1; default `1`) Width and height of a matrix cell in pixels. A cell is a whole number of output pixels, at least one, so the pitch rounds at render scales where it isn't.

## `pixel_sort`

Sorts runs of pixels along rows or columns by brightness, hue or saturation, which smears a picture into streaks.

Only pixels whose `key` lies from `low` to `high` are sorted. A run is a span of those pixels along the `direction`; pixels outside the band, and fully transparent ones, stay where they are and end the run. A run longer than `max_length` is cut into pieces at multiples of `max_length` pixels from the canvas origin. Each run is sorted from the lowest `key` to the highest, or the reverse, and pixels with equal keys keep their order. A pixel moves whole, its alpha with its colour, so the output holds exactly the pixels of the source.

For example, `{ "key": "luma", "low": 0.2, "high": 0.9, "max_length": 120 }` drags the lit parts of a photo into horizontal streaks up to 120 pixels long.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`direction`** (`"horizontal"` | `"vertical"`; default `"horizontal"`) The direction runs of pixels are taken along.
- **`high`** (number, 0 to 1; default `0.8`) The highest `key`, 0 to 1, a pixel may have and still be sorted.
- **`key`** (`"luma"` | `"hue"` | `"saturation"`; default `"luma"`) The value that selects pixels and orders them.
- **`low`** (number, 0 to 1; default `0.25`) The lowest `key`, 0 to 1, a pixel may have and still be sorted.
- **`max_length`** (number, at least 2; default `256`) The most pixels one run holds, 2 and up. Longer runs are cut at multiples of it from the canvas origin, and each piece is sorted alone. At most 1024 device pixels: a larger value, or one that a render scale takes past that, counts as 1024.
- **`reverse`** (boolean; default `false`) Sorts from the highest `key` to the lowest instead.

## `posterize`

Reduces a raster to a few colours, either by quantizing each channel to `levels` steps or by mapping the brightness of each pixel onto the colours of a palette. Both work on the sRGB-encoded colour, where steps are evenly spaced to the eye, and keep the source's alpha.

In `palette` mode the colours are sorted by their brightness, the Rec. 709 luma of the encoded colour, and a pixel takes the colour whose band it falls in, the bands splitting at the midpoints between neighbouring colours. `dither` places the pixels near a boundary in an 8 × 8 Bayer pattern anchored to the canvas origin, so it holds still when the source moves and when the render scale changes.

For example, `{ "mode": "palette", "colors": [[8, 8, 8, 255], [191, 20, 20, 255], [201, 209, 214, 255]] }` prints a photo in three inks.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`colors`** ([palette](#type-palette); default `[[0,0,0,255],[255,255,255,255]]`; literal as a whole) The colours a pixel may take, 2 to 16, as solid sRGB colours. Only `palette` uses it. Their alpha is ignored.
- **`dither`** (number, 0 to 1; default `0`) How much of an 8 × 8 Bayer pattern is added before quantizing, 0 to 1. 0 gives hard bands, and 1 mixes neighbouring steps or colours in proportion to how far between them a pixel lies.
- **`levels`** (integer, 2 to 256; default `4`) Steps each channel quantizes to, 2 to 256. 2 gives only the extremes. Only `levels` uses it.
- **`mode`** (`"levels"` | `"palette"`; default `"levels"`) What the node reduces the colour to.

## `radial_blur`

Blurs a raster along circles about a centre, as a spin.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`amount`** (number, 0 to 360; default `10`) Arc in degrees each pixel is spread along about `center`, centred on it, up to 360.
- **`center`** ([number, number]) Centre of the spin in canvas pixels. The canvas centre, `[width / 2, height / 2]`, when absent.
- **`edge`** (`"clamp"` | `"transparent"`; default `"clamp"`) What the source reads as beyond the canvas.

## `resize`

Resamples a raster into a rectangle placed on the composition canvas.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`height`** (integer, at least 1; default `1`) Output height in pixels.
- **`mode`** (`"stretch"` | `"fit"` | `"fill"`; default `"stretch"`; literal only) How the source raster should fit the output bounds.
- **`sampling`** (`"nearest"` | `"linear"`; default `"linear"`) Sampling filter used when resizing.
- **`width`** (integer, at least 1; default `1`) Output width in pixels.
- **`x`** (integer; default `0`) Left edge of the output rectangle in pixels.
- **`y`** (integer; default `0`) Top edge of the output rectangle in pixels.

## `shadow`

Composites a blurred alpha shadow behind a raster.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`color`** ([color](#type-color); default `[0,0,0,255]`) Shadow color.
- **`offset_x`** (number; default `8`) Horizontal shadow offset in pixels.
- **`offset_y`** (number; default `8`) Vertical shadow offset in pixels.
- **`opacity`** (number, 0 to 1; default `0.5`) Shadow opacity.
- **`radius`** (number, at least 0; default `8`) Shadow blur radius in pixels. Fractional radii blend smoothly. Radii above about 588 look the same.

## `sharpen`

Sharpens a raster with an unsharp mask: detail is the difference between a pixel's luminance and that of a blurred copy, and sharpening adds `amount` times it back.

It works on straight colour, with luminance (Rec. 709) on the sRGB-encoded values. The detail is `luminance - blurred luminance`, reduced towards 0 by `threshold`, and the sharpened luminance is `luminance + amount * detail`. That is held between the darkest and brightest luminance in the 3×3 pixels around it, so hard edges get no light or dark halo. The change is added equally to red, green and blue, which keeps the hue and adds no colour fringes; colour brighter than white stays unclipped. Alpha is unchanged and the output covers the source's area. For example, `amount` 1.5 with `radius` 2 and `threshold` 0.02 firms up edges and fine texture while leaving faint grain alone.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`amount`** (number, at least 0; default `1`) Strength of the sharpening. 0 leaves the raster as it is; 1 adds the detail back once.
- **`radius`** (number, at least 0; default `1.5`) Blur radius in pixels of the soft copy the detail is measured against, as on `blur`. Small radii sharpen fine texture, large ones broad edges. 0 leaves the raster as it is.
- **`threshold`** (number, 0 to 1; default `0`) The smallest local contrast that is sharpened, from 0 to 1, in sRGB-encoded luminance. Finer detail, such as noise, is left alone, and stronger detail is sharpened by what exceeds it.

## `time_remap`

Evaluates its input at another frame: a raster, or a scene, which it outputs as it was given.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`frame`** (number, at least 0; default `0`) Frame of the input to show, which may be fractional; frames below 0 show frame 0, and a frame within 1e-9 of a whole one is that frame.

## `transform`

Transforms a raster into the composition canvas bounds.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`custom_pivot`** (boolean; default `false`) Uses the pivot as given; when off, the pivot is the source centre.
- **`motion_blur`** (number, 0 to 360; default `0`) Motion blur shutter angle in degrees, centred on the frame. 0 is off, 180 is the usual film look and 360 smears over the whole frame.
- **`pivot_x`** (number; default `0`) Horizontal pivot point in pixels.
- **`pivot_y`** (number; default `0`) Vertical pivot point in pixels.
- **`rotate`** (number; default `0`) Rotation in degrees.
- **`sampling`** (`"nearest"` | `"linear"`; default `"linear"`) Sampling filter used when transforming.
- **`scale_x`** (number; default `1`) Horizontal scale multiplier.
- **`scale_y`** (number; default `1`) Vertical scale multiplier.
- **`translate_x`** (number; default `0`) Horizontal translation in pixels.
- **`translate_y`** (number; default `0`) Vertical translation in pixels.

## `wgsl_shader`

Runs a custom WGSL compute shader over zero or more rasters. With none, it runs over the composition's canvas, and `input0` reads as transparent.

Category: processing. Output: raster.

Inputs:

- `source`: raster, optional, takes several connections
- `camera`: scene, optional

Params:

- **`shader`** (string; default `""`) WGSL compute shader, or `shader:<name>` for the composition's `shaders` entry of that name. Its entry point must be `@compute @workgroup_size(8, 8, 1) fn cs_main(...)`. The prelude provides inputs, `input_sampler`, `output` and `lumen`, which holds `resolution`, `render_scale`, `time`, `frame`, and from the `camera` input `view`, `projection` and `camera_position`. A source is at most 262144 bytes (256 KiB).
- **`uniforms`** ([shaderUniforms](#type-shaderuniforms); default `{}`; literal as a whole) Uniform struct field values by name; unset fields are zero. A field of type `array<vec3<f32>, N>` or `array<vec4<f32>, N>` (WGSL's uniform layout has a 16-byte element stride, so pack scalars into a `vec4`) takes a list of at most `N` values, each anything the element type takes; elements left out are zero.

## `zoom_blur`

Blurs a raster along rays from a centre, as a zoom.

Category: processing. Output: raster.

Inputs:

- `source`: raster, required

Params:

- **`amount`** (number, at least 0; default `0.2`) Length of the streak through each pixel, as a fraction of its distance from `center`. The streak runs both ways along the ray, sampled in equal ratios of scale, so it reaches farther away from `center` than towards it.
- **`center`** ([number, number]) Centre of the zoom in canvas pixels. The canvas centre, `[width / 2, height / 2]`, when absent.
- **`edge`** (`"clamp"` | `"transparent"`; default `"clamp"`) What the source reads as beyond the canvas.

## `boolean`

Combines two raster alpha masks with boolean operations. The output covers the larger width and the larger height of `a` and `b` for `union` and `xor`, the smaller of each for `intersect`, and the area of `a` for `subtract`; a mask is transparent outside its own area.

Category: compositing. Output: raster.

Inputs:

- `a`: raster, required
- `b`: raster, required

Params:

- **`operation`** (`"union"` | `"intersect"` | `"subtract"` | `"xor"`; default `"union"`) Boolean operation used to combine the two input masks.
- **`threshold`** (number, 0 to 1; default `0`) Alpha above this cutoff counts as opaque; 0 applies no cutoff and keeps antialiased edges.

## `clip`

Plays a composition template, or its source, over a window of time.

Category: compositing. Output: raster.

Inputs:

- `source`: raster, optional

Params:

- **`composition`** (string not an expression; default `""`; literal only) Template from `compositions` to play; empty plays the `source` input instead. A template whose `media_output` reads a scene makes the clip output that scene, for a `merge_3d` or `render_3d` to take.
- **`duration_frames`** (number, -1 or at least 0; default `-1`) Frames the clip shows for, -1 or at least 0; -1 shows it to the end of this composition.
- **`on_end`** (`"hide"` | `"hold"` | `"loop"` | `"ping_pong"`; default `"hide"`; literal only) What fills the clip's duration once the range runs out: nothing, its last frame, the range again, or the range back and forth, showing its first and last frames once a turn. A literal.
- **`props`** ([clipProps](#type-clipprops); default `{}`; literal as a whole) Values for the template's props by name; expressions run in this composition's time.
- **`range_end_frame`** (number) Content frame the range ends before; the template's end when unset.
- **`range_start_frame`** (number; default `0`) First frame of the content to play, in the content's frames.
- **`reverse`** (boolean; default `false`; literal only) Plays the frames forward play shows in reverse order, from the range's last to `range_start_frame`. A literal.
- **`start_frame`** (number; default `0`) Frame the clip starts at, in this composition's frames.

## `merge`

Composites an overlay raster over a base raster. The output covers the area of `base`, so an overlay that reaches past it is cut off.

Category: compositing. Output: raster.

Inputs:

- `base`: raster, required
- `overlay`: raster, required
- `mask`: raster, optional

Params:

- **`blend_mode`** (`"normal"` | `"multiply"` | `"screen"` | `"overlay"` | `"darken"` | `"lighten"` | `"add"` | `"difference"` | `"exclusion"` | `"color_dodge"` | `"color_burn"` | `"hard_light"` | `"soft_light"` | `"hue"` | `"saturation"` | `"color"` | `"luminosity"`; default `"normal"`) Blend mode used when combining the overlay with the base raster. `normal` composites in the composition's `blend_space`; every other mode applies its formula to the sRGB-encoded colours and composites the result in the blend space.
- **`feather`** (number, at least 0; default `0`) Softens the mask edge with a Gaussian blur of this radius in pixels, applied before `invert`. Radii above about 588 look the same.
- **`invert`** (boolean; default `false`) Swaps the masked and unmasked areas.
- **`mask_mode`** (`"alpha"` | `"luma"` | `"red"` | `"green"` | `"blue"`; default `"alpha"`; literal only) Channel of the `mask` input that controls overlay visibility.
- **`opacity`** (number, 0 to 1; default `1`) Overlay opacity applied before compositing. Like every blend, it mixes in the composition's `blend_space`: in the default `linear`, a translucent overlay looks lighter than the same opacity in a browser.

## `multimerge`

Composites a variadic stack of raster layers in order. The output covers the area of the first layer, and the layers above it reach only as far as it does.

Category: compositing. Output: raster.

Inputs:

- `layers`: raster, optional, takes several connections

Params:

- **`blend_mode`** (`"normal"` | `"multiply"` | `"screen"` | `"overlay"` | `"darken"` | `"lighten"` | `"add"` | `"difference"` | `"exclusion"` | `"color_dodge"` | `"color_burn"` | `"hard_light"` | `"soft_light"` | `"hue"` | `"saturation"` | `"color"` | `"luminosity"`; default `"normal"`) Blend mode used for each layer in the stack. `normal` composites in the composition's `blend_space`; every other mode applies its formula to the sRGB-encoded colours and composites the result in the blend space.
- **`opacity`** (number, 0 to 1; default `1`) Opacity of each layer above the first, which is the base and is used as is.

## `switch`

Selects one raster input according to a controlled layer index.

Category: compositing. Output: raster.

Inputs:

- `layers`: raster, optional, takes several connections

Params:

- **`selected_layer`** (integer, at least 0; default `0`) Zero-based input index to route to the output.

## `camera_3d`

The viewpoint `render_3d` draws from, looking down its -Z. The first camera in a scene wins; without one, `render_3d` views from 5 units along +Z with a 40° field of view.

Category: scene. Output: scene.

Params:

- **`aperture_blades`** (integer, 0 or 3 to 16; default `0`) Blades of the aperture, which shape a blurred highlight: 0 is a circle, and 3 to 16 a polygon with that many sides.
- **`aperture_rotation`** (number; default `0`) Turn of the aperture polygon in degrees, clockwise. At 0 one corner points up.
- **`f_stop`** (number, at least 0; default `0`) Aperture of the lens as an f-number, which blurs what is nearer or farther than `focus_distance` as a camera does: lower is blurrier. The aperture is the focal length over this, for a full-frame (36 × 24 mm) camera with this `fov` and world units in metres. 0 is a pinhole, which keeps everything sharp. `render_3d`'s `dof_samples` sets how smooth the blur is. An orthographic projection ignores it.
- **`far`** (number, at least 0; default `1000`) Farthest distance drawn, in world units.
- **`focus_distance`** (number, at least 0; default `5`) Distance from the camera along its view, in world units, that stays sharp while `f_stop` is above 0.
- **`fov`** (number, 1 to 179; default `40`) Vertical field of view in degrees, with a perspective projection.
- **`look_at`** (boolean; default `false`) Aims the camera at `target`, ignoring its rotation.
- **`near`** (number, at least 0; default `0.05`) Nearest distance drawn, in world units.
- **`ortho_height`** (number, at least 0; default `4`) Height of the view in world units, with an orthographic projection.
- **`position`** ([number, number, number]; default `[0,0,5]`) Position in world units along X, Y and Z, in the parent's space.
- **`projection`** (`"perspective"` | `"orthographic"`; default `"perspective"`; literal only) How the scene is projected onto the image.
- **`rotation`** ([number, number, number]; default `[0,0,0]`) Rotation in degrees about X, Y and Z, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z.
- **`target`** ([number, number, number]; default `[0,0,0]`) Point along X, Y and Z the camera aims at while `look_at` is on, in its parent's space.

## `extrude_3d`

A 2D outline, a `path_2d`, `shape_2d` or `text_2d` wired into `geometry`, extruded into a solid: a front cap facing +Z, a back cap facing -Z and side walls, lit, single-sided and white unless a `material_3d` is wired into `material`. A `material_3d` wired into `side_material` covers the side walls and the bevel instead, leaving the caps to `material`. The geometry's pixel coordinates, after its own position, scale, rotation and anchor, become world X and Y at `units_per_pixel` units each, with Y flipped, since 2D Y points down and 3D Y up. Pixel (0, 0) is the origin that `placement` moves and turns the solid about, and nothing re-centres the solid on it: the geometry's `position` and `anchor` decide where it sits about that origin, so a `shape_2d` at `position` (0, 0) lies to the right of and below it on screen, and 100 pixels across it is 1 unit wide. The extrusion is centred on Z = 0. The outline is filled by the nonzero rule, as a `text_3d` glyph is, so holes of a path stay open whichever way they wind and overlapping subpaths join; open subpaths are closed by a straight segment. Curves are flattened to within 0.001 world units, so a larger or smaller `units_per_pixel` keeps them as smooth. An ellipse has as many sides as that takes, at least 16 and at most 256, and each corner of a rounded rectangle a quarter of as many for its own radius, at least 4 and at most 64. The flattening of a path or a text coarsens where it would pass 16384 points. A solid takes at most 256 contours, 16384 points, 262144 vertices and 786432 indices, and bevels fit outlines of at most 4096 points; more is a render error. An `offset_2d` in the geometry is not supported yet and fails the render. The mesh is built again only when the outline, `units_per_pixel` or the bevel change, or the `depth` of a bevelled one, so animating the placement, the material or a plain extrusion's depth costs no more than for a `shape_3d`.

Category: scene. Output: scene.

Inputs:

- `geometry`: geometry, required
- `material`: material, optional
- `side_material`: material, optional

Params:

- **`bevel_segments`** (integer, 0 to 16; default `4`) Steps of the bevel's quarter-round profile, up to 16: 1 is a flat 45° chamfer, and 0 is no bevel.
- **`bevel_size`** (number, 0 to 1000000; default `0`) How far the bevel rounds off the outline's edges in world units, in from the outline and in from the front and back, up to half of `depth`; 0 is none. The outline keeps its size where the sides meet the bevel. Where the outline is too thin or too tightly curved for the bevel it gets the widest one that fits.
- **`depth`** (number, 0 to 1000000; default `0.25`) Thickness along Z in world units, centred on Z = 0 before `placement`, so the front faces +Z at half of it. 0 is flat.
- **`matte`** (string; default `""`) The matte its visible coverage goes to, by a name `render_3d`'s `mattes` lists, for that render's `matte` output. Empty takes the matte of the nearest `merge_3d`, `instance_3d` or `particles_3d` holding it that names one, or none.
- **`position`** ([number, number, number]; default `[0,0,0]`) Position in world units along X, Y and Z, in the parent's space.
- **`rotation`** ([number, number, number]; default `[0,0,0]`) Rotation in degrees about X, Y and Z, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z.
- **`scale`** ([number, number, number]; default `[1,1,1]`) Scale multiplier along X, Y and Z, applied before the rotation.
- **`units_per_pixel`** (number, 0 to 1000000; default `0.01`) World units that one pixel of the geometry spans, so that at the default of 0.01 a 100 pixel outline is 1 unit across. The geometry's own position, scale and rotation apply before it. 0 draws nothing. At most 1000000.

## `image_plane_3d`

Shows a raster, such as text or video, on a flat rectangle facing +Z. With no `material_3d` wired into `material` it is unlit and double-sided, so it looks as it does in 2D while it faces the camera. A `material_3d` applies exactly as it is set, so a default one makes the plane lit and single-sided; set its `unlit` and `double_sided` to keep the plane as it looks unwired. A plane is drawn blended, ordered by its centre among blended objects, so its transparent parts show what is behind it. Planes that intersect, or overlap while crossing in depth, can show in the wrong order; layers separated in depth, and opaque shapes in front of or behind planes, are ordered correctly. `opaque` draws a plane that has no transparent pixels with the opaque objects instead. A source keeps its detail when it is shown at its own size or larger; shown smaller, it is filtered with mipmaps, trilinearly and anisotropically, before `render_3d`'s `supersample` averages it, unless `sampling` is `nearest`.

Category: scene. Output: scene.

Inputs:

- `source`: raster, required
- `material`: material, optional

Params:

- **`matte`** (string; default `""`) The matte its visible coverage goes to, by a name `render_3d`'s `mattes` lists, for that render's `matte` output. Empty takes the matte of the nearest `merge_3d`, `instance_3d` or `particles_3d` holding it that names one, or none.
- **`opaque`** (boolean; default `false`) Draws the plane with the opaque objects, writing depth, rather than blended. For a source with no transparent pixels, this orders the plane correctly against any geometry it intersects or crosses in depth. Alpha is then ignored: the colour's alpha, `opacity` and the source's alpha. A source pixel that is transparent shows its colour at full opacity, which is black for a fully transparent one, and a half-transparent one shows its colour undimmed. It casts a shadow over its whole rectangle. A shadow catcher is always drawn as one, so this has no effect on it.
- **`position`** ([number, number, number]; default `[0,0,0]`) Position in world units along X, Y and Z, in the parent's space.
- **`region`** ([region](#type-region); literal as a whole) Shows only this part of the source, `[x, y, width, height]` in the source's pixels from its top left, on a plane that covers just that part, so a plane showing a region is where it would be and as big as it would be with the whole source on it: it looks as a plane showing a `crop` of that region does, where `width` is still the width of the whole source, and `position`, `rotation` and `scale` pivot about the whole source's centre. Cut off at the source's edges as `crop` cuts its region, and a region with no pixel left shows nothing. Each of the four numbers takes an integer or an expression, which is truncated toward zero as `crop`'s are; the whole region cannot be an expression. Unset shows the whole source. Planes showing parts of one source share its texture and mip levels and draw together, so a region costs nothing beyond the plane, where a `crop` costs a raster the size of the source and a draw of its own. Sampling is kept inside the region, so what is outside it isn't meant to show. To keep it so under strong minification, the band along each edge of the region that is inside the source, and all of a narrow region, is sampled from a sharper mip level than its footprint, since a texel of a shared level can hold pixels from both sides of the edge: it can alias or shimmer there where a `crop` would be smooth, across the whole of a piece drawn much smaller than its pixels.
- **`rotation`** ([number, number, number]; default `[0,0,0]`) Rotation in degrees about X, Y and Z, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z.
- **`sampling`** (`"nearest"` | `"linear"`; default `"linear"`) `nearest` gives each pixel the one source texel under it at any size, for pixel art: magnified, texels stay hard-edged squares; shown smaller, a pixel picks one texel instead of averaging the ones it covers, so it aliases and shimmers where `linear` is smooth. `render_3d`'s `supersample` still averages its samples within each pixel.
- **`scale`** ([number, number, number]; default `[1,1,1]`) Scale multiplier along X, Y and Z, applied before the rotation.
- **`width`** (number, at least 0; default `1`) Width in world units, 1 being as wide as a default `shape_3d` box; the height follows the aspect ratio of the source's full display size.

## `instance_3d`

Draws its input scene `count` times, each copy placed by `position`, `rotation` and `scale` evaluated for that copy, where `instance` is the copy's index from 0 and `instance_count` is `count`: `position = vec3((instance % 10) * 1.5, 0, floor(instance / 10) * 1.5)` lays out a grid, and a ring, a spiral or a path follow from `sin`, `cos` and `path_point` of `instance / instance_count`. A copy is placed in the input scene's own space, so it turns and scales about the origin of the scene's own coordinates.

`tint` colours each copy: `tint = rgb(255 * instance / instance_count, 128, 255)` shifts the colour along the copies, and it multiplies the objects' base colours and emissive light, so copies of a white or textured object take the tint's colour. Its alpha is ignored.

Copies placed by hand are listed in `copies` instead, as literals: `copies = [{ "position": [0, 0, 0], "scale": [1, 2, 1], "tint": "#ff8040" }, { "position": [2, 0, 1], "rotation": [0, 45, 0] }]` places two. `count`, `position`, `rotation`, `scale` and `tint` must not be set beside a `copies` list that has copies, or `check` fails. A list is placed once, so a frame after the first does no work per copy.

Copies share the input's meshes, textures, materials and joint matrices on the GPU, so every copy of a skinned model plays the same animation at the same time. Opaque surfaces draw all their copies at once from placements and tints kept on the GPU, so a moving camera or parent costs nothing per copy, and neither does a frame when the params don't read the frame. Blended surfaces, and those showing a raster, are copied one by one, which costs more. Only the objects are copied: the input's lights and camera appear once, placed as they would be without the node, so copies don't multiply a scene's lighting. Shadows, fog and the environment treat a copy as any other object. An `instance_3d` may hold another, which multiplies their counts, up to 8 deep. A scene draws at most 100000 objects in all, counting each copy's objects, and a count that would exceed this fails the render. The node is static when its params don't read the frame and its scene is static.

Category: scene. Output: scene.

Inputs:

- `scene`: scene, required

Params:

- **`copies`** ([instanceCopies](#type-instancecopies); default `[]`; literal as a whole) Copies to place, each given literally as `{ position, rotation, scale, tint }` with any field left out taking the default of the param of that name: position and rotation 0, scale 1 and a white tint. The list can't hold expressions and holds at most 100000 copies. An empty list places none of its own. When it has copies, `count`, `position`, `rotation`, `scale` and `tint` must not be set, and `check` fails if they are.
- **`count`** (integer, 0 to 100000; default `1`) Copies to place, from 0 to 100000. 0 leaves the node's scene out entirely, lights and cameras too. Not set together with `copies`.
- **`matte`** (string; default `""`) The matte, by a name `render_3d`'s `mattes` lists, of every object inside it that names none of its own, for that render's `matte` output. Empty passes on the matte of the nearest `merge_3d`, `instance_3d` or `particles_3d` holding it that names one, or none.
- **`position`** ([number, number, number]; default `[0,0,0]`) Position in world units along X, Y and Z of each copy, in the scene's own space. Evaluated for every copy, and can read `instance` and `instance_count`.
- **`rotation`** ([number, number, number]; default `[0,0,0]`) Rotation in degrees about X, Y and Z of each copy, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z. Evaluated for every copy, and can read `instance` and `instance_count`.
- **`scale`** ([number, number, number]; default `[1,1,1]`) Scale multiplier along X, Y and Z of each copy, applied before the rotation. Evaluated for every copy, and can read `instance` and `instance_count`.
- **`tint`** ([color](#type-color); default `[255,255,255,255]`) Colour that multiplies the base colour of every object in each copy, texture and base colour map included, and the light they give off, so a glowing copy glows in its tint. White leaves a copy as it is. Evaluated for every copy, and can read `instance` and `instance_count`. Its alpha is ignored: a copy is opaque or blended exactly as its material makes it. Tints of nested `instance_3d` nodes multiply.

## `lathe_3d`

A 2D profile, a `path_2d`, `shape_2d` or `text_2d` wired into `geometry`, spun around the world Y axis into a solid of revolution, lit, single-sided and white unless a `material_3d` is wired into `material`. The geometry's pixel coordinates, after its own position, scale, rotation and anchor, become world units at `units_per_pixel` each: a point's X is its distance from the axis and its Y, flipped since 2D Y points down and 3D Y up, its height, so pixel (0, 0) is on the axis at height 0, which is the origin that `placement` moves and turns the solid about. Points left of the axis are put on it. Each contour becomes a strip of quads around the axis, shaded smoothly around it, and along the profile except at corners sharper than 30°, which stay hard. A closed contour makes a closed ring solid whose faces point out of the area it encloses, whichever way it winds. An open contour makes a surface whose front faces the right-hand side of the direction it is drawn in, and which is seen from both sides only if its material is `double_sided`. A point on the axis is a pole, where the surface closes to a point, such as the tip of a cone or the top of a dome; the quads there are triangles, so no triangle without area is left in the mesh, and a closed contour's edge along the axis draws nothing. Contours are spun separately, so one inside another is a separate solid and not a hole. A solid takes at most 256 contours, 16384 profile points, 262144 vertices and 786432 indices in all, which is the profile's vertices times the steps around; more is a render error. The mesh is built again only when the profile, `units_per_pixel`, `segments` or `sweep` change, so animating the placement or the material costs no more than for a `shape_3d`.

Category: scene. Output: scene.

Inputs:

- `geometry`: geometry, required
- `material`: material, optional

Params:

- **`matte`** (string; default `""`) The matte its visible coverage goes to, by a name `render_3d`'s `mattes` lists, for that render's `matte` output. Empty takes the matte of the nearest `merge_3d`, `instance_3d` or `particles_3d` holding it that names one, or none.
- **`position`** ([number, number, number]; default `[0,0,0]`) Position in world units along X, Y and Z, in the parent's space.
- **`rotation`** ([number, number, number]; default `[0,0,0]`) Rotation in degrees about X, Y and Z, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z.
- **`scale`** ([number, number, number]; default `[1,1,1]`) Scale multiplier along X, Y and Z, applied before the rotation.
- **`segments`** (integer, 3 to 512; default `48`) Steps around the axis for a whole turn, from 3 to 512; a `sweep` of less than 360° has proportionally fewer. The surface is shaded smoothly around the axis, so a few dozen look round.
- **`sweep`** (number, 0 to 360; default `360`) How far around the axis the profile turns, in degrees, from 0 to 360, starting on +X and turning towards -Z. Under 360 leaves an open wedge with no end caps; 0 draws nothing.
- **`units_per_pixel`** (number, 0 to 1000000; default `0.01`) World units that one pixel of the geometry spans, so that at the default of 0.01 a 100 pixel profile is 1 unit across. The geometry's own position, scale and rotation apply before it. 0 draws nothing. At most 1000000.

## `light_3d`

A light. A scene without any is lit by a default key light and ambient fill.

Category: scene. Output: scene.

Params:

- **`cast_shadows`** (boolean; default `false`) Casts shadows from objects that block it onto those behind them. A scene draws shadows for its first 8 lights that cast them, in the order its scene inputs are wired, and warns about the rest. A spot light's shadows reach 170° across at most.
- **`color`** ([color](#type-color); default `[255,255,255,255]`) Light colour.
- **`intensity`** (number, at least 0; default `3`) Unitless brightness multiplier; point and spot lights fall off with the square of distance.
- **`light`** (`"directional"` | `"point"` | `"spot"` | `"ambient"`; default `"directional"`; literal only) Kind of light.
- **`position`** ([number, number, number]; default `[0,0,0]`) Position in world units along X, Y and Z, in the parent's space.
- **`range`** (number, at least 0; default `0`) Distance past which a point or spot light has no effect; 0 is unlimited.
- **`rotation`** ([number, number, number]; default `[-45,30,0]`) Rotation in degrees about X, Y and Z, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z.
- **`shadow_distance`** (number, at least 0.01; default `50`) How far from the camera, along its view, a directional light's shadows reach, fading out over the last tenth. Its shadow map spreads over what the camera sees of the scene up to here, so a larger distance trades sharpness for reach; a scene the camera sees nearer keeps its full sharpness.
- **`shadow_softness`** (number, at least 0; default `0.02`) Width in world units over which shadow edges blur, up to 16 texels of the light's shadow map, which is up to 4096 texels across and shared among the shadow-casting lights. A wider blur costs no more to draw.
- **`spot_angle`** (number, 0 to 179; default `45`) Full angle of a spot light's cone in degrees.
- **`spot_softness`** (number, 0 to 1; default `0.2`) Fraction of a spot light's cone, from its edge, that fades out.

## `material_3d`

How a surface responds to light, for the 3D objects it is wired into through their `material` input. One `material_3d` can be wired to any number of objects, which then share its params, so changing it changes them all. Every param but `alpha_mode` takes an expression. Objects with no material wired in use a lit, single-sided white one; an `image_plane_3d` uses an unlit, double-sided one. A raster wired into `texture` shows on a `shape_3d`, multiplied by `color`, through the texture coordinates `shape_3d` describes, and on a `model_3d` through the model's first texture coordinates, lit and shadowed like the rest of the surface, and filtered as an image plane's source is unless `sampling` is `nearest`. Its alpha counts where the material blends or masks, through `opacity` or the colour's alpha. Wired into a `text_3d`, `extrude_3d` or `lathe_3d`, a material with a texture fails the render, unless it has a `projector`; an `image_plane_3d` shows its own source and fails with either.

A scene wired into `projector` projects the `texture` from its camera, chosen as `render_3d` would choose it, in place of texture coordinates, so it shows on any object but an image plane, `instance_3d` copies included. Each point of the surface takes the texel the projector sees it at: the texture fills the projector's view at the texture's own aspect ratio, with the camera's `fov` or `ortho_height`, `near` and `far`. Faces turned away from the projector, points outside its view and, with `projector_occlusion`, points it can't see show `color` alone. The projector stands where its own scene places it, whatever places the objects, at the frame being drawn, so a moving camera moves the projection: a plate projected onto geometry wants a still `camera_3d` of its own, apart from the camera the scene is drawn from. A `projector` without a `texture` fails `check`.

`alpha_mode` `mask` draws a cut-out card, such as a `text` raster on an `image_plane_3d` whose material is unlit and double-sided, with the opaque objects so it orders correctly where cards cross. As a glTF `MASK` material does, it shows only the texels that reach `alpha_cutoff`.

Category: scene. Output: material.

Inputs:

- `texture`: raster, optional
- `projector`: scene, optional

Params:

- **`alpha_cutoff`** (number, 0 to 1; default `0.5`) The alpha a texel needs to show when `alpha_mode` is `mask`. Not read otherwise.
- **`alpha_mode`** (`"blend"` | `"mask"`; default `"blend"`; literal only) `blend` draws the surface blended where its alpha is below 1. `mask` draws it with the opaque objects, so it writes depth and crossing masked surfaces order correctly: texels whose alpha, the colour's times `opacity` times the texture's or raster's, is below `alpha_cutoff` are discarded and the rest show at full opacity. Masked surfaces cast shadows shaped by the cut-out. It takes precedence over `opaque` on an `image_plane_3d`, and with `shadow_catcher` fails `check`.
- **`cast_shadows`** (boolean; default `true`) Blocks light from lights that cast shadows. A blended surface blocks it where its alpha is at least half. Unlit and glowing surfaces block it too, so a shape standing in for a light, such as a bulb around a point light, needs this off.
- **`color`** ([color](#type-color); default `[255,255,255,255]`) Base colour, which multiplies the `texture` on a shape or model and the raster on an image plane.
- **`double_sided`** (boolean; default `false`) Draws the back of each face too.
- **`emissive`** (number, at least 0; default `0`) Light the surface gives off on its own, as a multiple of its base colour.
- **`metallic`** (number, 0 to 1; default `0`) 0 is a dielectric such as plastic, 1 a bare metal.
- **`opacity`** (number, 0 to 1; default `1`) Opacity multiplier. With `alpha_mode` `blend`, anything below 1 is drawn blended, after opaque objects.
- **`projector_occlusion`** (boolean; default `true`) With a `projector` wired, surfaces the projector can't see, behind surfaces that cast shadows, show the colour alone.
- **`receive_shadows`** (boolean; default `true`) Darkens where shadows fall on it. An unlit surface shows them as `unlit_shadows` says.
- **`roughness`** (number, 0 to 1; default `0.5`) 0 is a mirror finish, 1 fully diffuse.
- **`sampling`** (`"nearest"` | `"linear"`; default `"linear"`) How a shape reads its `texture`, as `sampling` on `image_plane_3d`: `nearest` gives each pixel the one texel under it at any size, for pixel art.
- **`shadow_catcher`** (boolean; default `false`) Shows nothing but the shadows falling on it, as transparent black that darkens what the render is composited over by as much light as the shadows take away, times the colour's alpha, the opacity and, on an image plane, its raster's alpha, whatever `unlit` says. It shows none of its colours, hides what is behind it wherever that alpha isn't 0, and casts no shadows, so a ground plane catching a model's shadow can stand in for the floor of 2D footage behind it.
- **`unlit`** (boolean; default `false`) Shows the base colour as is, ignoring lights.
- **`unlit_shadows`** (number, 0 to 1; default `0`) How much an unlit surface darkens where shadows fall on it, from 0, which shows none, to 1, where a fully shadowed point is black. Lit surfaces ignore it, as do surfaces that don't receive shadows.

## `merge_3d`

Groups scenes into one, placed together by its transform.

Category: scene. Output: scene.

Inputs:

- `objects`: scene, optional, takes several connections

Params:

- **`matte`** (string; default `""`) The matte, by a name `render_3d`'s `mattes` lists, of every object inside it that names none of its own, for that render's `matte` output. Empty passes on the matte of the nearest `merge_3d`, `instance_3d` or `particles_3d` holding it that names one, or none.
- **`position`** ([number, number, number]; default `[0,0,0]`) Position in world units along X, Y and Z, in the parent's space.
- **`rotation`** ([number, number, number]; default `[0,0,0]`) Rotation in degrees about X, Y and Z, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z.
- **`scale`** ([number, number, number]; default `[1,1,1]`) Scale multiplier along X, Y and Z, applied before the rotation.
- **`visible`** (boolean; default `true`) Whether the merge and everything wired into it is in the scene. While false, nothing reached only through it is evaluated, drawn or decoded: objects, lights and cameras alike.

## `model_3d`

A glTF model: the default scene of a `.glb`, with its metallic-roughness materials and their `KHR_materials_sheen` layers, vertex colours, two sets of texture coordinates with `KHR_texture_transform`, skins, morph targets and animation clips. `variant` picks a `KHR_materials_variants` variant's materials. A raster wired into `texture` shows on the surfaces of the material `texture_material` names, such as a screen. With a scene wired into `projector` as well, the texture is projected onto those surfaces from the scene's camera instead, as a `material_3d`'s `projector` projects its texture, where faces turned away and points out of view show white; naming the model's only material projects a plate onto all of it. The model's own lights and a camera are added with `lights` and `camera`. Points, lines, and triangle strips and fans aren't drawn, with a `scene.model_primitives_skipped` warning.

A `material_3d` wired into `material` shades every primitive in place of the file's materials, so one model can be drawn unlit, tinted or as a shadow catcher, its `texture` showing through the model's first texture coordinates; `material_keep_color` keeps the file's colours under it. The surfaces `texture_material` names still show the `texture` input, and the model's `cast_shadows` and `receive_shadows` turn shadows off whatever the material says.

Category: scene. Output: scene.

Inputs:

- `texture`: raster, optional
- `projector`: scene, optional
- `material`: material, optional

Params:

- **`animation`** (string; default `""`) The animation clip to play, by its name or else its index; empty plays none. A model's clips are listed in the `animations` of its upload's `metadata` on a host that takes uploads, and by `modelInfo` in the browser bindings.
- **`animation_loop`** (boolean; default `true`) Plays the clip again from its start once it ends, rather than holding its last pose.
- **`animation_offset`** (number; default `0`) Seconds into the clip at the clip's first frame.
- **`animation_speed`** (number; default `1`) Playback speed multiplier.
- **`camera`** (string; default `""`) The model's camera to view the scene from, by its name or else its index, placed by the first node that places it, without that node's scale; empty uses none. It counts as a `camera_3d` at this node, so the first camera in the scene still wins. Its aspect ratio is the output's. A model's cameras are listed in the `cameras` of its upload's `metadata` on a host that takes uploads, and by `modelInfo` in the browser bindings.
- **`cast_shadows`** (boolean; default `true`) Blocks light from lights that cast shadows, in the posed shape and where masked or blended materials' alpha reaches their cutoff, or half for blended ones. Unlit and glowing materials block it too, so a model of a lamp around a light needs this off.
- **`lights`** (boolean; default `false`) Adds the model's own `KHR_lights_punctual` lights to the scene, where its nodes place them, as `light_3d` nodes there would light it: a directional light's intensity, in lux, and a point or spot light's, in candela, are `light_3d` intensities as they are, so a point light of intensity `I` lights a surface `d` metres away as a directional one of `I / d²` does. A spot light's cone fades from its inner angle out to its outer one. They cast no shadows, and a scene they light gets no default lights.
- **`material_keep_color`** (boolean; default `false`) With a `material` wired, keeps the model's own colours: each material's base colour, its base colour texture and its vertex colours, multiplied by the wired material's `opacity` and `texture`, and its alpha mode unless the wired material blends or masks. The rest comes from the wired material, such as `unlit` and the shadow flags, and its `emissive` is a multiple of each base colour. Off, the wired material's colour replaces them.
- **`matte`** (string; default `""`) The matte its visible coverage goes to, by a name `render_3d`'s `mattes` lists, for that render's `matte` output. Empty takes the matte of the nearest `merge_3d`, `instance_3d` or `particles_3d` holding it that names one, or none.
- **`position`** ([number, number, number]; default `[0,0,0]`) Position in world units along X, Y and Z, in the parent's space.
- **`projector_occlusion`** (boolean; default `true`) With a `projector` wired, the surfaces showing `texture` that the projector can't see, behind surfaces that cast shadows, show white.
- **`receive_shadows`** (boolean; default `true`) Darkens where shadows fall on its lit surfaces.
- **`rotation`** ([number, number, number]; default `[0,0,0]`) Rotation in degrees about X, Y and Z, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z.
- **`scale`** ([number, number, number]; default `[1,1,1]`) Scale multiplier along X, Y and Z, applied before the rotation.
- **`source`** (string; media: model; default `""`) A binary glTF (`.glb`) file with its buffers and images inside it: a path, or a name the host binds to a model.
- **`texture_material`** (string; default `""`) The material, by name, whose surfaces show the `texture` input instead, unlit. A model's materials are listed in the `materials` of its upload's `metadata` on a host that takes uploads, and by `modelInfo` in the browser bindings.
- **`variant`** (string; default `""`) The `KHR_materials_variants` variant, by name, whose materials its primitives take, such as another fabric for the same chair; empty takes the file's default materials. A name the model lacks draws those too, with a `scene.model_variant_unknown` warning listing the variants it has.

## `particles_3d`

Draws `count` copies of its `object` scene as particles, scattered over its `surface` scene: each is emitted from a point picked at random over the surface's triangles, as likely anywhere as anywhere else of the same area, then moves along a direction near the triangle's normal with `speed` and falls with `gravity`. Without a surface, particles are emitted from the node's origin along +Y. The surface isn't drawn; wire it into a `merge_3d` as well to show it. The defaults scatter all the particles at once and keep them still, which suits grass on a hill or rocks on a floor; a `rate`, `lifetime` and `speed` make it an emitter, such as sparks or snow.

A frame's particles depend only on the seed, the params, the surface and the time, which is the frame over the composition's frame rate, so any frame renders alone and the same, and a `motion_blur` blurs particles by their motion. Particles are placed on the GPU: a frame's CPU work doesn't grow with `count`, and each `particles_3d` counts once towards a scene's 100000 objects, however many particles it draws.

The surface is taken at rest: a skinned or morphed model emits from its vertices as they are stored, unposed, and an `instance_3d` in it emits from all its copies. Each object of the surface emits in proportion to its area in the world, so a flat plane or a flattened box still emits, and an `image_plane_3d` with a `region` emits from the part it shows. Emit points follow the surface where it is at the frame. A surface with no area emits nothing.

Particles are drawn as `instance_3d` copies are, sharing the object's meshes and materials, with its lights and camera left out. They are drawn at once, with no order among them, so the object must be opaque or masked: a blended surface, or one showing a raster such as an image plane, fails the render. Fade particles with `scale_over_life` rather than opacity. A `particles_3d` may sit under an `instance_3d` of `count` 1, which places it as a group would, but more copies of particles, particles of particles, and particles emitted from particles fail the render.

Category: scene. Output: scene.

Inputs:

- `surface`: scene, optional
- `object`: scene, required

Params:

- **`align_to_normal`** (boolean; default `false`) Turns each particle so that its +Y follows the normal of the surface where it was emitted. Off, particles keep the node's axes.
- **`count`** (integer, 0 to 100000; default `1000`) Particles, from 0 to 100000. Each is one copy of `object`. With `rate` above 0, they are slots that are born one after another and born again once all have been.
- **`gravity`** ([number, number, number]; default `[0,0,0]`) Acceleration in world units per second squared along X, Y and Z, in the node's own space: `[0, -9.8, 0]` makes particles fall. A particle is at `emit + velocity * age + gravity * age² / 2`.
- **`lifetime`** (number, at least 0; default `0`) Seconds a particle lives once born, after which it draws nothing until it is born again. 0 lives until it is born again, or forever when `rate` is 0. With `rate` above 0, a particle is born again every `count / rate` seconds, which cuts a longer lifetime short.
- **`matte`** (string; default `""`) The matte, by a name `render_3d`'s `mattes` lists, of every object inside it that names none of its own, for that render's `matte` output. Empty passes on the matte of the nearest `merge_3d`, `instance_3d` or `particles_3d` holding it that names one, or none.
- **`position`** ([number, number, number]; default `[0,0,0]`) Position in world units along X, Y and Z of the whole system in the parent's space: the surface, the particles and, without a surface, the point they are emitted from move with it.
- **`rate`** (number, at least 0; default `0`) Particles born per second: particle `k` is born `k / rate` seconds into the composition, and born again, somewhere new, every `count / rate` seconds after. 0 gives birth to all of them at once, at 0 seconds, and never again.
- **`rotation`** ([number, number, number]; default `[0,0,0]`) Rotation in degrees about X, Y and Z of the whole system, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z. It turns `gravity`, and the direction particles are emitted along without a surface, with the rest.
- **`rotation_jitter`** (number, 0 to 180; default `0`) Most degrees a particle turns about an axis picked at random, by an angle picked at random up to this. 180 turns particles every way.
- **`scale`** ([number, number]; default `[1,1]`) The smallest and largest uniform scale of a particle, each picked at random between them. Negative scales are taken as 0.
- **`scale_over_life`** ([number, number]; default `[1,1]`) The scale multiplier at a particle's birth and at the end of its `lifetime`, between which it moves in a straight line with its age. Fade particles out with an end of 0. With a `lifetime` of 0 the start applies throughout.
- **`seed`** (integer; default `0`) Picks an unrelated scatter: where each particle is emitted, and its direction, size and turn. The same seed gives the same particles at the same time.
- **`speed`** (number, at least 0; default `0`) World units per second a particle moves at, along its emit direction, from where it is emitted.
- **`spread`** (number, 0 to 180; default `0`) Degrees the emit direction may lean from the surface normal, or from +Y without a surface, at random within a cone: 0 emits along the normal and 180 every way.

## `render_3d`

Draws a 3D scene into a raster, with a transparent background unless it shows its environment map; or, by `output`, its depth or normals, for 2D effects such as fog, the mattes of its objects, or the light reaching its surfaces and their albedo, for a shader to restyle. Its `color`, `depth`, `normal`, `matte`, `light` and `albedo` outputs read each of them from the one render.

A matte selects objects after rendering without drawing the scene again: name the lettering `title` with its `matte` param, list `mattes: ["title"]`, and a `merge` whose `overlay` is the `color` output, whose `base` is a `blur` of it, and whose `mask` is the `matte` output with `mask_mode` `red` keeps the title sharp while the rest blurs. A matte's edges are antialiased with the colour's, by `supersample`, so they line up.

Category: scene. Output: raster.

Inputs:

- `scene`: scene, required

Outputs beside `output`, which a connection's `from_port` names:

- `color`: raster
- `depth`: raster
- `normal`: raster
- `matte`: raster
- `light`: raster
- `albedo`: raster

Params:

- **`depth_far`** (number, at least 0; default `0`) Distance from the camera, in world units, that `depth` output maps to 1, and past which it stays 1. 0 uses the camera's `far`, which spreads the 0 to 1 range thin over a scene much nearer than it.
- **`depth_near`** (number, at least 0; default `0`) Distance from the camera, in world units, that `depth` output maps to 0. 0 uses the camera's `near`.
- **`dof_samples`** (integer, 1 to 64; default `16`) Views through the camera's lens averaged for its depth of field, each a draw of the scene at the supersampled size: more is a smoother blur. Does nothing while the camera's `f_stop` is 0 or its projection is orthographic, and at 1. The `depth` and `normal` outputs are drawn from the centre of the lens, sharp.
- **`environment`** (number, at least 0; default `1`) Brightness of the light from all around that surfaces reflect and are lit by: the `environment_map` when one is set, and otherwise a built-in studio of softboxes. 0 turns it off.
- **`environment_background`** (boolean; default `false`) Shows the environment map behind the scene, through the exposure and tone mapping but not the fog, which makes the output opaque. Shadow catchers darken it.
- **`environment_background_blur`** (number, 0 to 1; default `0`) How blurred the background is, as a surface of this roughness reflects it: 0 is sharp.
- **`environment_map`** (string; media: environment; default `""`) An equirectangular Radiance `.hdr` or OpenEXR `.exr` file that lights the scene from all around in place of the studio: a path, or a name the host binds to an environment map. Its centre is the view along -Z, with +X to its right and +Y at its top, and it is stretched over the whole sphere whatever its aspect. Non-finite and negative pixels are read as black. While a map lights a scene without lights, it gets no default ones. Empty uses the studio.
- **`environment_rotation`** (number; default `0`) Turn of the environment map about +Y in degrees, as a yaw turns an object.
- **`exposure`** (number; default `0`) Exposure adjustment in stops before tone mapping.
- **`fog_color`** ([color](#type-color); default `[255,255,255,255]`) Colour surfaces fade to with distance.
- **`fog_density`** (number, at least 0; default `0`) How quickly surfaces fade into the fog: the fraction of their colour left after `d` world units is e^(-density * d). 0 turns fog off.
- **`height`** (integer, 0 to 4294967295; default `0`; literal only) Output height in pixels. Use 0 to match the composition height.
- **`mattes`** ([matteNames](#type-mattenames); default `[]`; literal as a whole) The matte names whose objects' coverage the `matte` output holds, in its red, green, blue and alpha channels in turn: at most 4, each listed once, or the render fails. Objects take a name from their `matte` param, or from the `merge_3d`, `instance_3d` or `particles_3d` holding them. A name no object takes leaves its channel 0, with a `scene.matte_unused` warning when the `matte` output is drawn. A connection with `matte` reads one by name into the `mask` of a `merge` or `lens_blur`, and sets its `mask_mode` to the name's channel, as `render.mattes.title` does in TypeScript.
- **`output`** (`"color"` | `"depth"` | `"normal"` | `"matte"` | `"light"` | `"albedo"`; default `"color"`; literal only) What the default `output` holds: the lit scene, its depth, its normals, its mattes, the light reaching it or its albedo. The `color`, `depth`, `normal`, `matte`, `light` and `albedo` outputs each hold one whatever this is, and one `render_3d` draws all that are read with one walk of the scene, the colour and mattes with one draw of it.
- **`supersample`** (integer, 1 to 4; default `2`) Renders this many times wider and taller, then averages down, to antialias edges. Shading costs about its square, soft shadows far less: the samples of a pixel share its shadow filter.
- **`tone_mapping`** (`"none"` | `"aces"` | `"agx"`; default `"none"`; literal only) How light brighter than white is brought into range.
- **`width`** (integer, 0 to 4294967295; default `0`; literal only) Output width in pixels. Use 0 to match the composition width.

## `shape_3d`

A primitive solid: box, sphere, plane, cylinder, torus or cone, centred on its position. Lit, single-sided and white unless a `material_3d` is wired into `material`. Its material's `texture` shows upright seen from outside: whole on each face of a box, the top and bottom faces upright to a camera on +Z tilted to look at them, and whole on a plane seen from above, its top edge towards -Z. A sphere, cylinder, cone or torus wraps it around Y, its left edge at -Z and running towards -X, so a camera on +Z sees its middle. A sphere maps it equirectangularly from the top pole to the bottom one, and a cylinder's or cone's side from top to bottom, with the circle inscribed in the texture on each cap, upright as on a box. A torus wraps the texture's height around its tube, from the inner equator over the top, so its middle row runs around the outer equator.

A box takes a material for each face from `top_material`, `bottom_material`, `left_material`, `right_material`, `front_material` and `back_material`, which are its +Y, -Y, -X, +X, +Z and -Z faces in its own axes before `rotation`; the front faces a camera looking down -Z. A face with none wired uses `material`, and each face shows its own material's texture. A face material wired into any other shape fails `check`, naming the input. The faces draw as one object each, merged where neighbours share a material, from the same mesh, so a box with face materials costs a draw for each run of faces, and under `instance_3d` each draws all its copies.

Category: scene. Output: scene.

Inputs:

- `material`: material, optional
- `top_material`: material, optional
- `bottom_material`: material, optional
- `left_material`: material, optional
- `right_material`: material, optional
- `front_material`: material, optional
- `back_material`: material, optional

Params:

- **`matte`** (string; default `""`) The matte its visible coverage goes to, by a name `render_3d`'s `mattes` lists, for that render's `matte` output. Empty takes the matte of the nearest `merge_3d`, `instance_3d` or `particles_3d` holding it that names one, or none.
- **`position`** ([number, number, number]; default `[0,0,0]`) Position in world units along X, Y and Z, in the parent's space.
- **`rotation`** ([number, number, number]; default `[0,0,0]`) Rotation in degrees about X, Y and Z, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z.
- **`scale`** ([number, number, number]; default `[1,1,1]`) Scale multiplier along X, Y and Z, applied before the rotation.
- **`shape`** (`"box"` | `"sphere"` | `"plane"` | `"cylinder"` | `"torus"` | `"cone"`; default `"box"`; literal only) Primitive to build.
- **`size`** ([number, number, number]; default `[1,1,1]`) Width, height and depth in world units, along X, Y and Z before the rotation.

## `text_3d`

Text from its font's outlines, extruded into a solid, lit, single-sided and white unless a `material_3d` is wired into `material`. A `material_3d` wired into `side_material` covers the side walls and the bevel instead, leaving the front and back faces to `material`. The text is shaped as a `text` node with the same font, size and layout shapes it, with its kerning, ligatures, font fallback and wrapping, and lies in the XY plane facing +Z, reading along +X, with `alignment_horizontal` and `alignment_vertical` choosing the point of its box at `position`. Its geometry is built again only when the text, font, layout or bevel change, or its size or depth do with a bevel, so animating its transform or material costs no more than for a `shape_3d`. One style covers the whole text: rich text spans, decorations, strokes and the `glyph_*` params of a `text` node have no counterpart.

Category: scene. Output: scene.

Inputs:

- `material`: material, optional
- `side_material`: material, optional

Params:

- **`alignment_horizontal`** (`"left"` | `"center"` | `"right"` | `"justify"`; default `"center"`; literal only) How lines align with each other, and which point of the text's box sits at `position`: its left edge, centre or right edge. Justified lines anchor at the left edge.
- **`alignment_vertical`** (`"top"` | `"middle"` | `"bottom"` | `"baseline"`; default `"middle"`; literal only) Which point of the text sits at `position` vertically: the top of its first line, its middle, or the bottom of its last line. `baseline`: the position is on the first line's baseline, so texts in different fonts line up.
- **`bevel_segments`** (integer, 0 to 16; default `4`) Steps of the bevel's quarter-round profile, up to 16: 1 is a flat 45° chamfer, and 0 is no bevel.
- **`bevel_size`** (number, 0 to 1000000; default `0`) How far the bevel rounds off each glyph's edges in world units, in from the outline and in from the front and back, up to half of `depth`; 0 is none. The outline keeps its size where the sides meet the bevel. A glyph whose strokes are too thin for the bevel gets the widest one that fits it, so at regular weights bevels past about 0.04 of the font size stop growing on most glyphs.
- **`content`** (string; default `"Text"`) Text to extrude, in one style. Line breaks start new lines. Whitespace is not drawn, and glyphs that their font draws from colour or bitmap tables, such as emoji, have no outline and are left out with a `font.no_outlines` warning. A node extrudes at most as many glyphs as the host's text glyph limit lets a `text` node draw, 16384 unless the host sets another, and at most 4000000 vertices and 12000000 indices; more is a render error. One glyph builds from an outline of at most 4096 commands, 64 contours and 8192 flattened points, and takes at most 262144 vertices and 786432 indices, and 3072 points where it is bevelled; a font with a glyph past any of these fails the render rather than the glyph being left out.
- **`depth`** (number, 0 to 1000000; default `0.25`) Thickness along Z in world units, centred on `position`, so the front faces +Z at half of it. 0 is flat.
- **`font_family`** (string; default `"Roboto"`) Font family name, which the host may bind to a font. A family no font answers to falls back as a `text` node's does.
- **`font_features`** ([fontFeatures](#type-fontfeatures); default `{}`; literal as a whole) OpenType features by four-character tag, such as `{ "tnum": 1, "liga": 0 }`. 0 turns a feature off, 1 turns it on and larger values select an alternate. Values take literals or expressions, but the whole map cannot be an expression.
- **`font_size`** (number, 0 to 1000000; default `1`) Font size in world units: the height of the font's em square, so capitals are about 0.7 of it tall. At 1, the default, a word is about as tall as a default `shape_3d` box is wide. 0 draws nothing, and so does anything under 0.000001. At most 1000000; `depth`, `bevel_size`, `max_width`, `letter_spacing` and `line_height` may be at most 100000 times it, and at most 1000000 themselves. A literal outside these ranges fails the check, and a value from an expression is clamped into them.
- **`font_style`** (`"normal"` | `"italic"` | `"oblique"`; default `"normal"`) Font style.
- **`font_weight`** (integer, 1 to 1000; default `400`) Font weight. Variable fonts render any value in their weight range. A literal outside 1 to 1000 fails the check, and a value from an expression is clamped into that range.
- **`letter_spacing`** (number, -1000000 to 1000000; default `0`) Extra space after every glyph in world units. Negative values tighten the text.
- **`line_height`** (number, 0 to 1000000; default `0`) Distance between lines in world units. Use 0 for 1.2 × the font size.
- **`matte`** (string; default `""`) The matte its visible coverage goes to, by a name `render_3d`'s `mattes` lists, for that render's `matte` output. Empty takes the matte of the nearest `merge_3d`, `instance_3d` or `particles_3d` holding it that names one, or none.
- **`max_width`** (number, 0 to 1000000; default `0`) Maximum line width in world units, at which lines wrap. Use 0 for automatic width.
- **`position`** ([number, number, number]; default `[0,0,0]`) Position in world units along X, Y and Z, in the parent's space.
- **`rotation`** ([number, number, number]; default `[0,0,0]`) Rotation in degrees about X, Y and Z, applied as yaw about Y, then pitch about the turned X, then roll about the turned Z.
- **`scale`** ([number, number, number]; default `[1,1,1]`) Scale multiplier along X, Y and Z, applied before the rotation.
- **`text_transform`** (`"none"` | `"uppercase"` | `"lowercase"` | `"capitalize"`; default `"none"`) Case applied to the text.

## `media_output`

Converts its source into the final composition output: sRGB-encoded and quantised once to the output's format. In a template it may read a scene instead, which the clips playing the template output.

Category: output. Output: raster.

Inputs:

- `source`: raster, required

## Types

### Type `castShadow`

Fields:

- **`color`** ([color](#type-color); default `[0,0,0,255]`) Shadow color.
- **`offset`** ([number, number]; default `[8,8]`) Offset of the shadow in the drawing's pixels. With no offset the shadow is a glow.
- **`opacity`** (number, 0 to 1; default `0.5`) Shadow opacity.
- **`radius`** (number, at least 0; default `8`) Softness in the drawing's pixels, matching the edge of a `shadow` node of the same radius.
- **`spread`** (number; default `0`) Pixels of the drawing the outline grows by before it softens, or shrinks by when negative.

No other fields.

### Type `clipProps`

Prop values a `clip` passes to its template, by prop name.

Value: map from names to [clipPropValue](#type-clippropvalue).

### Type `clipPropValue`

A value for a template prop: a literal of the prop's type, or an expression in the clip's time.

Value: number | string | [number, number] | [number, number, number] | [color](#type-color).

### Type `color`

Value: array of integer, 0 to 255, at least 3, at most 4 items | string hex colour, `#rrggbb` or `#rrggbbaa`.

### Type `colorCurve`

A smooth monotone curve through its points, whose `x` must increase. An empty curve is the identity.

Value: array of [colorCurvePoint](#type-colorcurvepoint), at most 16 items.

### Type `colorCurvePoint`

A point of a colour curve, `[x, y]`, each in 0..1. Each number takes a literal or an expression.

Value: [number, 0 to 1 | expression, number, 0 to 1 | expression].

### Type `colorCurves`

Tone curves on sRGB-encoded colour: `master` for all channels, then one per channel. A curve left out is the identity. The curves can't be expressions, but their numbers can.

Fields:

- **`blue`** ([colorCurve](#type-colorcurve); literal as a whole)
- **`green`** ([colorCurve](#type-colorcurve); literal as a whole)
- **`master`** ([colorCurve](#type-colorcurve); literal as a whole)
- **`red`** ([colorCurve](#type-colorcurve); literal as a whole)

No other fields.

### Type `dashPattern`

Lengths that a stroke alternately draws and skips, starting with a dash. Each takes a literal or an expression.

Value: array of (number, 0 to 1e+37 | expression), at most 16 items.

### Type `fontFeatures`

OpenType features by four-character tag. 0 turns a feature off, 1 turns it on and larger values select an alternate.

Value: map from names matching `^[\x20-\x7E]+$`, 4 characters to integer, 0 to 4294967295 | expression.

### Type `gradientPaint`

Fields:

- **`angle`** (number; default `0`) Start angle of a conic gradient in degrees.
- **`center`** ([number, number]; default `[0.5,0.5]`) Center of a radial or conic gradient.
- **`end`** ([number, number]; default `[1,0]`) End point of a linear gradient.
- **`focal`** ([number, number] | `null`) Focal point of a radial gradient, where the first stop's color sits. The gradient widens from it to the circle at `center` and `radius`, which gives an off-centre highlight. Defaults to `center`. A point on or outside that circle is moved to 99% of the way to it from `center`, along the same direction.
- **`interpolation`** (`"srgb"` | `"linear_srgb"` | `"linear"`; default `"srgb"`; literal only) Color space the stops blend in: `srgb` blends the sRGB-encoded stops, `linear_srgb` blends them in linear light.
- **`radius`** (number | [number, number]; default `[0.5,0.5]`) Horizontal and vertical radius of a radial gradient. A number, or an expression that gives one, sets both.
- **`spread`** (`"pad"` | `"repeat"` | `"reflect"`; default `"pad"`; literal only) How the gradient continues past its first and last stops.
- **`start`** ([number, number]; default `[0,0]`) Start point of a linear gradient.
- **`stops`** (required; array of [gradientStop](#type-gradientstop), at least 1, at most 8 items; literal as a whole) Colors along the gradient, sorted by offset. Required, with one to eight stops.
- **`type`** (required; `"linear_gradient"` | `"radial_gradient"` | `"conic_gradient"` | `"linear"` | `"radial"` | `"conic"`; literal only) Gradient shape. Required.
- **`units`** (`"object_bounding_box"` | `"user_space"` | `"userSpaceOnUse"`; default `"object_bounding_box"`; literal only) Whether points and radii are fractions of the shape's bounding box or pixels.

No other fields.

### Type `gradientStop`

A color at a point along a gradient: `{ offset, color }` or `[offset, color]`. The offset and color each take a literal or an expression.

Value: { color: [color](#type-color) | expression; offset: number | expression } | [number | expression, [color](#type-color) | expression].

### Type `instance2dCopies`

Copies an `instance_2d` places, each given literally. The list can't be an expression.

Value: array of [instance2dCopy](#type-instance2dcopy), at most 16384 items.

### Type `instance2dCopy`

One copy of an `instance_2d`: where it sits, how it is scaled and turned, its opacity and its tint. Fields left out take the defaults of the `instance_2d` params of the same names. Every value is a literal.

Fields:

- **`anchor`** ([number, number]; default `[0,0]`; literal as a whole)
- **`opacity`** (number; default `1`; literal only)
- **`position`** ([number, number]; default `[0,0]`; literal as a whole)
- **`rotation`** (number; default `0`; literal only)
- **`scale`** ([number, number]; default `[1,1]`; literal as a whole)
- **`tint`** ([color](#type-color); default `[255,255,255,255]`; literal as a whole)

No other fields.

### Type `instance2dData`

Numbers for the copies of an `instance_2d`, as named lists that its per-copy params read with `instance_data('name')`. Names are identifiers. Every number is a literal.

Value: map from names matching `^[A-Za-z_][A-Za-z0-9_]*$` to array of number, at most 100000 items.

### Type `instanceCopies`

Copies an `instance_3d` places, each given literally. The list can't be an expression.

Value: array of [instanceCopy](#type-instancecopy), at most 100000 items.

### Type `instanceCopy`

One copy of an `instance_3d`: where it sits, how it is scaled and turned, and its tint. Fields left out take the defaults of the `instance_3d` params of the same names. Every value is a literal.

Fields:

- **`position`** ([number, number, number]; default `[0,0,0]`; literal as a whole)
- **`rotation`** ([number, number, number]; default `[0,0,0]`; literal as a whole)
- **`scale`** ([number, number, number]; default `[1,1,1]`; literal as a whole)
- **`tint`** ([color](#type-color); default `[255,255,255]`; literal as a whole)

No other fields.

### Type `matteNames`

Matte names, one for each channel of a `render_3d`'s `matte` output in turn: red, green, blue and alpha. Each is a literal, listed once.

Value: array of string, at most 4 items, each listed once.

### Type `paint`

A solid color or a gradient.

Value: [color](#type-color) | [gradientPaint](#type-gradientpaint).

### Type `palette`

A list of solid sRGB colors. Each is a literal.

Value: array of [color](#type-color), at least 2, at most 16 items.

### Type `region`

A rectangle of pixels, `[x, y, width, height]`. Each number takes an integer or an expression.

Value: [integer | expression, integer | expression, integer | expression, integer | expression].

### Type `shaderUniformComponent`

Value: number | expression.

### Type `shaderUniforms`

Shader uniform values by field name, checked against the shader's uniform struct when the node compiles.

Value: map from names to [shaderUniformValue](#type-shaderuniformvalue).

### Type `shaderUniformValue`

A shader uniform field value: a number, a 2-4 component vector, an expression, or a hex colour for vec3<f32> and vec4<f32> fields. An array field takes an array of such values, one per element.

Value: number | array of [shaderUniformComponent](#type-shaderuniformcomponent), at least 2, at most 4 items | array of ([shaderUniformComponent](#type-shaderuniformcomponent) | string hex colour, `#rrggbb` or `#rrggbbaa` | array of [shaderUniformComponent](#type-shaderuniformcomponent), at least 3, at most 4 items) | string hex colour, `#rrggbb` or `#rrggbbaa` | expression.

### Type `shadows`

Shadows a shadow_2d casts beneath its drawing, the first lowest. Each field takes a literal or an expression.

Value: array of [castShadow](#type-castshadow), at most 8 items.

### Type `textContent`

Text to render: a string, or spans that each override the node's text style.

Value: string | array of [textSpan](#type-textspan).

### Type `textHighlight`

Fields:

- **`extent`** ([number, number]; default `[0,1]`) Start and end of the box along the text, as fractions of its width. An expression gives both as one `vec2`, not one per element.
- **`padding`** ([number, number]; default `[0,0]`) Horizontal and vertical padding around the text in pixels. An expression gives both as one `vec2`, not one per element.
- **`paint`** ([paint](#type-paint); default `[0,0,0,255]`) Box color.
- **`radius`** (number, at least 0; default `0`) Corner radius in pixels.

No other fields.

### Type `textLine`

Fields:

- **`extent`** ([number, number]; default `[0,1]`) Start and end of the line along the text, as fractions of its width. An expression gives both as one `vec2`, not one per element.
- **`offset`** (number) Line position in pixels below the baseline; negative values are above it. Absent uses the font's underline or strikethrough position.
- **`paint`** ([paint](#type-paint)) Line color. Absent uses the text color.
- **`style`** (`"solid"` | `"double"` | `"dotted"` | `"dashed"` | `"wavy"`; default `"solid"`) Line style.
- **`thickness`** (number, at least 0) Line thickness in pixels. Absent uses the font's.

No other fields.

### Type `textSpan`

Fields:

- **`baseline_shift`** (number) Pixels the span's glyphs and its own decorations sit above the baseline; negative values sit below it. The line keeps its height, so shifted text can overlap the lines around it.
- **`color`** ([paint](#type-paint)) Text color.
- **`font_family`** (string) Font family name.
- **`font_features`** ([fontFeatures](#type-fontfeatures); literal as a whole) OpenType features, merged over the node's: a feature set here wins and the others are kept. Within a word, the first span's features apply to all of it.
- **`font_size`** (number, 0 to 1000000) Font size in pixels. Where spans of one family, weight and style meet, a ligature or other cluster across the boundary takes the size of the span it starts in.
- **`font_style`** (`"normal"` | `"italic"` | `"oblique"`) Font style.
- **`font_weight`** (integer, 1 to 1000) Font weight. Variable fonts render any value in their weight range.
- **`highlight`** ([textHighlight](#type-texthighlight) | `null`; literal as a whole) Box behind the text. `null` turns off the node's highlight. Its fields take literals or expressions, but the whole highlight cannot be an expression.
- **`letter_spacing`** (number, -1000000 to 1000000) Extra space after every glyph in pixels. Negative values tighten the text.
- **`strikethrough`** ([textLine](#type-textline) | `null`; literal as a whole) Line through the text. `null` turns off the node's strikethrough. Its fields take literals or expressions, but the whole line cannot be an expression.
- **`stroke`** ([textStroke](#type-textstroke) | `null`; literal as a whole) Outline along the glyphs. `null` turns off the node's stroke. Its fields take literals or expressions, but the whole stroke cannot be an expression.
- **`text`** (required; string) Text of the span. Required.
- **`text_transform`** (`"none"` | `"uppercase"` | `"lowercase"` | `"capitalize"`) Case applied to the span's text.
- **`underline`** ([textLine](#type-textline) | `null`; literal as a whole) Line under the text. `null` turns off the node's underline. Its fields take literals or expressions, but the whole line cannot be an expression.

No other fields.

### Type `textStroke`

Fields:

- **`align`** (`"outside"` | `"center"`; default `"outside"`) Where the outline lies: behind the glyphs and outside their edge, or over them and centred on it.
- **`paint`** ([paint](#type-paint); default `[0,0,0,255]`) Outline color.
- **`width`** (number, at least 0; default `2`) Outline width in pixels.

No other fields.
