import type { Color, Vec2 } from "@lumiscia/lumen-types";

import { defineAssets, expressions as e, type Expr, type Vec3Value } from "../src/index.js";

// Overloads survive the engine names.
const mixed: Expr<Color> = e.lerp(e.hex("#000000"), e.hex("#ffffff"), 0.5);
const point: Expr<Vec2> = e.tween([0, 0], [100, 0], 0, 30, "out_expo");
const lifted: Expr<Vec3Value> = e.keyframes(
  e.frame,
  e.key(0, e.vec3(0, 0, 0)),
  e.key(30, e.vec3(0, 1, 0)),
);
const width: Expr<number> = e.text_width("Hi", 64);
const eased: Expr<number> = e.in_out_cubic(e.progress(0, 30));
const picked: Expr<string> = e.when(e.frame.gte(30), "after", "before");
const keys = [0, 30].map((t) => e.key(t, [t, t]));
const listed: Expr<Vec2> = e.keyframes(e.frame, keys);
const smoothed: Expr<Vec2> = e.keyframes(e.frame, "smooth", keys);
const numeric: Expr<number> = e.num(1);
const assets = defineAssets({ Inter: "font", clip: "video" });
const fontWidth: Expr<number> = e.text_width("Hi", 64, 0, assets.Inter);
const fontHeight: Expr<number> = e.text_height("Hi", 64, 0, assets.Inter);
void [mixed, point, lifted, width, eased, picked, listed, smoothed, numeric, fontWidth, fontHeight];

// @ts-expect-error keys are arguments or one array, not both
e.keyframes(e.frame, keys, e.key(60, [2, 2]));
// @ts-expect-error every key in the array holds the same kind of value
e.keyframes(e.frame, [e.key(0, 0), e.key(30, [1, 1])]);
// @ts-expect-error `num` takes a number
e.num("1");
// @ts-expect-error a measure's font is a font asset
e.text_width("Hi", 64, 0, assets.clip);

// @ts-expect-error builtins keep the engine's snake_case names
void e.textWidth;
// @ts-expect-error `out_expo` takes a number
e.out_expo("fast");
