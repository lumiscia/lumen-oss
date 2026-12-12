import type { Color, Vec2 } from "@lumiscia/lumen-types";

import { expressions as e, type Expr, type Vec3Value } from "../src/index.js";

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
void [mixed, point, lifted, width, eased, picked];

// @ts-expect-error builtins keep the engine's snake_case names
void e.textWidth;
// @ts-expect-error `out_expo` takes a number
e.out_expo("fast");
