import { expressions as e, type Expr, type Num, type Vec3Value } from "@lumiscia/lumen-shared";

/** A point on a level circle round the origin, `angle` radians round from +Z. */
export function orbit(angle: Expr<number>, radius: number, height: Num): Expr<Vec3Value> {
  return e.vec3(e.sin(angle).mul(radius), height, e.cos(angle).mul(radius));
}
