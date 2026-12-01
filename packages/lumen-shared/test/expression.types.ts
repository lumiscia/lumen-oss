import type { Color, Vec2 } from "@lumiscia/lumen-types";

import {
  Composition,
  concat,
  cubicBezier,
  ease,
  fn,
  format,
  frame,
  hex,
  key,
  keyframes,
  lerp,
  moves,
  node,
  rgb,
  spring,
  textWidth,
  lowercase,
  round,
  tween,
  vec2,
  vec3,
  when,
  type Expr,
  type Num,
  type Vec3Value,
} from "../src/index.js";

const color: Expr<Color> = hex("#ff0000");
const point: Expr<Vec2> = vec2(frame, 0);
const number: Expr<number> = frame.add(1);

// Valid calls.
const scalar: Expr<number> = tween(0, 1, 0, 12, ease.outExpo);
const position: Expr<Vec2> = tween([0, 0], point, 0, 12);
const tint: Expr<Color> = lerp(color, [255, 0, 0], 0.5);
const slid: Expr<Vec2> = moves(point, [{ by: [10, 0], start: 0, duration: 10 }]);
const rise = fn("rise(start)", (start: Num) => tween(0, 1, start, 12));
const composition = new Composition().addFunction(rise);
composition.addNode({ type: "path_2d", params: { position: point } });
composition.addNode({ type: "stroke_2d", params: { paint: color, width: number } });
const bezier = cubicBezier([0.4, 0], [0.2, 1]);
const keyed: Expr<number> = keyframes(frame, key(0, 0), key(30, 1, bezier));
const eased: Expr<Vec2> = keyframes(frame, ease.outExpo, key(0, [0, 0]), key(30, point, "hold"));
const readout: Expr<string> = keyframes(frame, ease.hold, key(0, "ten"), key(30, "hundred"));
const curve: Expr<number> = ease(bezier, 0.5);
const bent: Expr<number> = tween(0, 1, 0, 12, bezier);
void [scalar, position, tint, slid, composition, spring(1), rgb(1, 2, 3)];
void [keyed, eased, readout, curve, bent];

const spot: Expr<Vec3Value> = vec3(frame, 0, 1);
const flown: Expr<Vec3Value> = tween(spot, vec3(0, 0, 100), 0, 12, ease.outExpo)
  .mul(2)
  .add(spot);
const tracked: Expr<Vec3Value> = keyframes(frame, key(0, spot), key(30, vec3(1, 2, 3)));
void [flown, tracked];

// @ts-expect-error vec2 and vec3 values don't combine
point.add(spot);

// @ts-expect-error a vec3 expression is not a colour
const vec3AsColor: Expr<Color> = vec3(1, 2, 3);

// @ts-expect-error a colour expression is not a vec3
const colorAsVec3: Expr<Vec3Value> = rgb(1, 2, 3);
void [vec3AsColor, colorAsVec3];

// @ts-expect-error `lerp` can't mix a vec3 and a colour
lerp(vec3(1, 2, 3), rgb(1, 2, 3), 0.5);

// @ts-expect-error a three-number tuple lowers to `rgb(..)`, so it is a colour
lerp([0, 0, 0], spot, 0.5);

// @ts-expect-error vec3 and colour keys don't share a track
keyframes(frame, key(0, vec3(1, 2, 3)), key(10, rgb(1, 2, 3)));

new Composition().addNode({
  type: "fill_2d",
  // @ts-expect-error a vec3 expression can't paint
  params: { paint: spot },
});

// @ts-expect-error every key holds the same kind of value
keyframes(frame, key(0, 0), key(30, point));

// @ts-expect-error `keyframes` needs at least one key
keyframes(frame, ease.outExpo);

// @ts-expect-error `cubicBezier` takes two vec2 handles
cubicBezier(0.4, 0, 0.2, 1, 0.5);

// @ts-expect-error an unknown easing name
tween(0, 1, 0, 12, "bounce");

new Composition().addNode({
  type: "opacity",
  // @ts-expect-error an easing is not a param value
  params: { opacity: bezier },
});

new Composition().addNode({
  type: "opacity",
  // @ts-expect-error a key is not a param value
  params: { opacity: key(0, 1) },
});

// @ts-expect-error numbers and colours don't combine
number.add(color);

// @ts-expect-error colours have no arithmetic
color.add(color);

// @ts-expect-error `from` and `to` must share a kind
tween(0, color, 0, 12);

// @ts-expect-error a number is not a colour
rgb(1, 2, 3).add(number);

new Composition().addNode({
  type: "fill_2d",
  // @ts-expect-error a non-colour expression can't paint
  params: { paint: number },
});

new Composition().addNode({
  type: "path_2d",
  // @ts-expect-error a number expression can't be a vec2
  params: { position: number },
});

new Composition().addNode({
  type: "shape_2d",
  // @ts-expect-error constant string params don't take expressions
  params: { geometry_kind: lowercase("ELLIPSE") },
});

new Composition().addNode({
  type: "text",
  params: { content: lowercase("HELLO") },
});

const label: Expr<string> = concat("frame ", format(frame, 0, 4, "0"), " / ", 1200, frame.div(7));
const decimals: Expr<string> = format(frame.div(7), 2);
const padded: Expr<string> = format(frame, 0, 4, "0");
const bare: Expr<string> = format(frame);

new Composition().addNode({
  type: "text",
  params: {
    content: label,
    font_family: concat("Inter", ""),
  },
});

new Composition().addNode({
  type: "text",
  params: { content: [{ text: decimals }, { text: padded }, { text: bare }] },
});

new Composition().addNode({
  type: "text",
  params: {
    // A number shows as text, so a numeric expression is content and span text.
    content: frame.div(7),
  },
});

new Composition().addNode({
  type: "text",
  params: { content: [{ text: round(frame.mul(3.7)) }, { text: "x" }] },
});

new Composition().addNode({
  type: "text",
  params: {
    // @ts-expect-error content takes text or a number, not a vec2
    content: point,
  },
});

new Composition().addNode({
  type: "text",
  // @ts-expect-error only `content` and span text take a numeric expression
  params: { font_family: frame },
});

// @ts-expect-error `concat` joins strings and numbers, not vec2 values
concat("a", point);

// @ts-expect-error `concat` needs at least one part
concat();

// @ts-expect-error `format` formats a number, not a string
format("1");

// @ts-expect-error `format` pads with a string
format(1, 0, 4, 0);

// @ts-expect-error `format` takes four arguments at most
format(1, 0, 4, "0", 1);

// Trailing and optional-variable `undefined` is fine.
const stiffness: number | undefined = undefined as number | undefined;
void [
  textWidth("a", undefined, undefined, undefined),
  textWidth("a", 12, undefined),
  spring(0, undefined, undefined),
  spring(0, stiffness),
  tween(0, 1, 0, 12, undefined),
];

// Conditions.
const visible: Expr<boolean> = frame.gte(10).and(frame.lt(20)).or(frame.eq(30)).not();
const shown: Expr<number> = when(visible, 1, 0);
const flash: Expr<Color> = when(frame.gt(1), color, [0, 0, 0]);
const moved: Expr<Vec2> = when(visible, point, [0, 0]);
const read: Expr<number> = node<number>(3, "opacity");
const cooked: Expr<boolean> = point.eq([1, 2]);
void [shown, flash, moved, read, cooked, when(frame, "a", "b")];
composition.addNode({ type: "opacity", params: { opacity: node(3, "opacity") } });

// @ts-expect-error a boolean is not a number
frame.add(visible);

// @ts-expect-error a boolean is not a number param
composition.addNode({ type: "opacity", params: { opacity: visible } });

// A boolean param takes a comparison, never a number expression.
composition.addNode({ type: "merge_3d", params: { visible: frame.gte(108) } });
composition.addNode({ type: "merge_2d", params: { clip_invert: visible } });
composition.addNode({ type: "pixel_sort", params: { reverse: frame.lt(4) } });

// @ts-expect-error a number expression is not a boolean param
composition.addNode({ type: "merge_3d", params: { visible: frame } });

// @ts-expect-error comparisons take numbers
point.gt(1);

// @ts-expect-error a number is not a boolean
frame.and(visible);

// @ts-expect-error a number is never equal to a colour
number.eq(color);

// @ts-expect-error a number is never equal to a boolean
number.eq(visible);

// @ts-expect-error the branches of `when` share a type
when(visible, 1, color);

// @ts-expect-error a colour is not a condition
when(color, 1, 0);

// @ts-expect-error only booleans can be negated
number.not();
