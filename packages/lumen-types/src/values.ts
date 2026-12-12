export type ExpressionString = `=${string}`;
// The intersection keeps `string` from absorbing the expression member, so consumers can tell
// an expression-capable string param from a constant one.
export type ExpressionValue<T> = T | (ExpressionString & {});
declare const textString: unique symbol;
/**
 * A string param whose expression's value shows as text, so a numeric expression fits too. Any
 * string is a `TextString`; the optional brand only lets the builder tell these params apart.
 */
export type TextString = string & { readonly [textString]?: never };
/**
 * A `#rrggbb` or `#rrggbbaa` colour, the only forms the engine reads. The type can't count the
 * digits, so `"#fff"` compiles but fails the engine's check; `hex()` throws on it.
 */
export type HexColor = `#${string}`;
export type Vec2 = readonly [number, number];
/**
 * A literal `[x, y, z]`. Expression helpers take `vec3(x, y, z)` instead, an `Expr<Vec3Value>`, since
 * a three-number tuple there is `rgb(..)`.
 */
export type Vec3 = readonly [number, number, number];
export type Color =
  | readonly [number, number, number]
  | readonly [number, number, number, number]
  | HexColor;
