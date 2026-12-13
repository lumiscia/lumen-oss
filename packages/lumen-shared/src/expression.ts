import {
  easingNames,
  type AssetRef,
  type Color,
  type EasingName,
  type Vec2,
  type Vec3,
} from "@lumiscia/lumen-types";

import { assetAlias } from "./asset-params.js";
import { isAssetRef } from "./assets.js";
import {
  Expr,
  binary,
  formatNumber,
  grouped,
  join,
  joinAll,
  list,
  lower,
  maxExpressionNodes,
  numberNodes,
  operand,
  readNode,
  type AnyArg,
  type Arg,
  type Condition,
  type EasingArg,
  type Key,
  type KeyValue,
  type Num,
  type Source,
  type Value,
  type Vec3Value,
} from "./expression-core.js";
import {
  ease as applyEasing,
  frame,
  key,
  keyframes as keyframesOf,
  textHeight as measureHeight,
  textWidth as measureWidth,
  tween,
  vec3,
} from "./generated/expressions.js";
import { quote } from "./quote.js";
import type { NodeInput, NodeReference, TypedNode } from "./types.js";

export * from "./generated/expressions.js";
export type {
  AnyArg,
  Arg,
  Condition,
  Easing,
  EasingArg,
  Key,
  KeyValue,
  Num,
  Value,
  Vec3Value,
} from "./expression-core.js";
export { Expr } from "./expression-core.js";

type CamelCase<S extends string> = S extends `${infer Head}_${infer Tail}`
  ? `${Head}${Capitalize<CamelCase<Tail>>}`
  : S;

function camelCase(name: string): string {
  return name.replace(/_([a-z])/g, (_, char: string) => char.toUpperCase());
}

/**
 * `ease(easing, t)` applies an easing to progress `t`. Its properties are the easing names, such
 * as `ease.outExpo` for `'out_expo'`.
 */
export const ease = Object.assign(
  applyEasing,
  Object.fromEntries(easingNames.map((name) => [camelCase(name), name])) as {
    readonly [N in EasingName as CamelCase<N>]: N;
  },
);

/** `value` as a number expression. An expression is returned as it is. */
export function num(value: Num): Expr<number> {
  return value instanceof Expr ? value : grouped(formatNumber(value));
}

/** Pass the keys individually or as one non-empty array after the optional easing. */
export const keyframes = ((t: Num, ...rest: readonly unknown[]): Expr => {
  const build = keyframesOf as (...args: readonly unknown[]) => Expr;
  const index = rest.findIndex(Array.isArray);
  if (index === -1) return build(t, ...rest);
  if (index > 1 || index !== rest.length - 1) {
    throw new TypeError("Pass keyframes as individual keys or one array, not both.");
  }
  const keys = rest[index] as readonly unknown[];
  if (!keys.length) throw new RangeError("keyframes needs at least one key.");
  return index === 0 ? build(t, ...keys) : build(t, rest[0], ...keys);
}) as {
  <T extends KeyValue>(t: Num, keys: readonly Expr<Key<T>>[]): Expr<T>;
  <T extends KeyValue>(t: Num, ease: EasingArg, keys: readonly Expr<Key<T>>[]): Expr<T>;
} & typeof keyframesOf;

/**
 * `then` when `condition` is true, otherwise `otherwise`, which lower to `if(..)`. Only the chosen
 * branch is evaluated. The branches share a type, as in `when(frame.gte(30), hex("#ffffff"), [0, 0, 0])`.
 */
export function when(condition: Condition, then: Num, otherwise: Num): Expr<number>;
export function when(condition: Condition, then: Arg<Vec2>, otherwise: Arg<Vec2>): Expr<Vec2>;
export function when(
  condition: Condition,
  then: Arg<Vec3Value>,
  otherwise: Arg<Vec3Value>,
): Expr<Vec3Value>;
export function when(condition: Condition, then: Arg<Color>, otherwise: Arg<Color>): Expr<Color>;
export function when(condition: Condition, then: Arg<string>, otherwise: Arg<string>): Expr<string>;
export function when(condition: Condition, then: AnyArg, otherwise: AnyArg): Expr {
  return grouped(join("if(", list([condition, then, otherwise].map(lower)), ")"));
}

/**
 * The value of another node's param, as in `node(title, "font_size")`. The engine decides the
 * type when it reads the param, so it takes the type of the param it is in, or the one you give,
 * as in `node<number>(..)`, like `expr`. `target` is a bare id, a node `addNode` returned, or a
 * node value, which the composition adds when it adds the node whose params read it. A node's
 * `props` hold these reads typed, as `title.props.font_size`.
 */
export function node<T extends Value = never>(
  target: NodeReference | NodeInput,
  property: string,
): Expr<T> {
  const id = typeof target === "number" ? target : (target as { readonly id?: number }).id;
  if (id !== undefined && (!Number.isSafeInteger(id) || id < 0)) {
    throw new RangeError(`\`node\` expects an unsigned integer id, got ${id}.`);
  }
  // Plain ID references may include a type hint. Builder values and handles retain identity.
  if (
    typeof target === "number" ||
    (id !== undefined && !("props" in target) && !("params" in target) && !("inputs" in target))
  ) {
    return grouped<T>(`node(${id}, ${quote(property)})`);
  }
  return readNode<T>(target, property);
}

/** A node `textWidth` and `textHeight` measure with all its params. */
export type MeasuredText = TypedNode<"text" | "text_2d">;

/** The measuring builtins' params, with a font asset allowed as `fontFamily`. */
type FontAssetParams<P extends readonly unknown[]> = {
  [I in keyof P]: I extends "3" ? P[I] | AssetRef<string, "font"> : P[I];
};

type Measure<F extends (...args: never[]) => Expr<number>> = F &
  ((...args: FontAssetParams<Parameters<F>>) => Expr<number>) &
  ((node: MeasuredText) => Expr<number>);

const measuredKinds: ReadonlySet<string> = new Set(["text", "text_2d"]);

function measured(
  name: string,
  measure: (...args: readonly never[]) => Expr<number>,
): (...args: readonly unknown[]) => Expr<number> {
  return (...args: unknown[]) => {
    const [text] = args;
    if (
      typeof text === "object" &&
      text !== null &&
      !Array.isArray(text) &&
      !(text instanceof Expr)
    ) {
      const { type } = text as { readonly type?: unknown };
      if (type !== undefined && !measuredKinds.has(type as string)) {
        throw new TypeError(
          `\`${name}\` measures a \`text\` or \`text_2d\` node, not a \`${String(type)}\`.`,
        );
      }
      if (args.length > 1) {
        throw new TypeError(
          `\`${name}\` of a node takes no other arguments; it uses the node's params.`,
        );
      }
    }
    if (isAssetRef(args[3])) {
      args[3] = assetAlias(args[3], ["font"], `\`${name}\` font family`);
    }
    return (measure as (...args: readonly unknown[]) => Expr<number>)(...args);
  };
}

/**
 * Laid-out width of a string as a `text` node with these params draws it, or of a `text` or
 * `text_2d` node with all its params: `textWidth(title)` is `text_width(node(id))`. The font
 * family may be a font asset, which is read by its alias.
 */
export const textWidth = measured("textWidth", measureWidth) as Measure<typeof measureWidth>;

/**
 * Laid-out height of a string as a `text` node with these params draws it, or of a `text` or
 * `text_2d` node with all its params: `textHeight(title)` is `text_height(node(id))`. The font
 * family may be a font asset, which is read by its alias.
 */
export const textHeight = measured("textHeight", measureHeight) as Measure<typeof measureHeight>;

/** The frames `sampledKeys` samples: `start`, then every `step` frames, and always `end`. */
export interface SampledKeysOptions {
  readonly start: number;
  readonly end: number;
  readonly step: number;
}

/**
 * Samples `sample` from frame `start` every `step` frames, and at `end`, into one `smooth`
 * `keyframes` track on `frame`, so a smooth curve needs a key every few frames rather than one per
 * frame. `sample` returns a number, a vec2 or a vec3, as in
 * `sampledKeys((f) => Math.sin(f / 20), { start: 0, end: 120, step: 5 })`. Values are rounded to
 * 5 decimals.
 */
export function sampledKeys<T extends number | Vec2 | Vec3>(
  sample: (frame: number) => T,
  { start, end, step }: SampledKeysOptions,
): Expr<T extends number ? number : T extends Vec2 ? Vec2 : Vec3Value> {
  if (!Number.isFinite(start) || !Number.isFinite(end) || end < start) {
    throw new RangeError(`\`sampledKeys\` needs finite frames with start <= end.`);
  }
  if (!Number.isFinite(step) || step <= 0) {
    throw new RangeError(`\`sampledKeys\` expects a positive step, got ${step}.`);
  }
  const tooLarge = new RangeError(
    `\`sampledKeys\` from frame ${start} to ${end} every ${step} frames would build an expression of more than the engine's limit of ${maxExpressionNodes} nodes. Use a larger \`step\`.`,
  );
  // Each key is at least `key`, its frame and its value.
  if (3 + 3 * Math.floor((end - start) / step) > maxExpressionNodes) {
    throw tooLarge;
  }
  const frames = [start];
  for (let at = start + step; at < end; at = start + frames.length * step) {
    frames.push(at);
  }
  if (end > start) {
    frames.push(end);
  }
  // `keyframes`, `frame` and `'smooth'`, then each key.
  let nodes = 3;
  const keys = frames.map((at) => {
    const value = sample(at);
    const rounded = typeof value === "number" ? round5(value) : value.map(round5);
    nodes +=
      1 +
      numberNodes(at) +
      (typeof rounded === "number"
        ? numberNodes(rounded)
        : rounded.reduce((sum, component) => sum + numberNodes(component), 1));
    return sampledKey(at, rounded);
  });
  if (nodes > maxExpressionNodes) {
    throw tooLarge;
  }
  return keyframes(frame, "smooth", keys) as Expr<never>;
}

function sampledKey(at: number, value: number | readonly number[]): Expr<Key> {
  if (typeof value === "number") {
    return key(at, value);
  }
  const [x, y, z] = value;
  return value.length === 2 ? key(at, [x!, y!]) : key(at, vec3(x!, y!, z!));
}

function round5(value: number): number {
  return Math.round(value * 1e5) / 1e5;
}

/** `seconds` as a `1.5s` literal, which the evaluator converts to frames. */
export function sec(seconds: number): Expr<number> {
  return grouped(`${formatNumber(seconds)}s`);
}

/** `milliseconds` as a `300ms` literal, which the evaluator converts to frames. */
export function ms(milliseconds: number): Expr<number> {
  return grouped(`${formatNumber(milliseconds)}ms`);
}

/** A `#rrggbb` or `#rrggbbaa` colour literal. */
export function hex(color: `#${string}`): Expr<Color> {
  if (!/^#(?:[\da-f]{6}|[\da-f]{8})$/i.test(color)) {
    throw new TypeError(`Invalid colour \`${color}\`; use #rrggbb or #rrggbbaa.`);
  }
  return grouped(color);
}

/**
 * Text an expression reads as itself. A string starting with `=` is an expression, so it is
 * escaped as `==`.
 */
export function literal(text: string): string {
  return text.startsWith("=") ? `=${text}` : text;
}

/**
 * What `expr` interpolates: expressions, `true` and `false`, the literals builtins take, and
 * nodes, which read as `node(id)`.
 */
export type ExprPart = AnyArg | boolean | TypedNode;

/**
 * A raw expression, such as `expr("text_width(node(3))")`, for forms the helpers don't cover.
 * `source` has no leading `=`. It takes the type of the param it is in, or the one you give, as
 * in `expr<number>(..)`. Given neither, as in `const x = expr("frame")`, it fits any param, and
 * only the engine checks its type.
 *
 * As a template tag, each interpolated value is lowered like a builtin argument, so built
 * expressions need no `=` stripped: ``expr<Vec2>`vec2(0, ${lift})` ``. Numbers, strings and
 * tuples are formatted and quoted, and a raw expression is bracketed where it meets an operator.
 * The text between interpolations is taken as written, so a backslash reaches the engine as a
 * backslash: ``expr`uppercase('it\'s')` `` keeps its `\'`. Only `` \` `` and `\${` lose theirs.
 */
export function expr<T extends Value = never>(source: string): Expr<T>;
export function expr<T extends Value = never>(
  strings: TemplateStringsArray,
  ...parts: readonly ExprPart[]
): Expr<T>;
export function expr<T extends Value = never>(
  source: string | TemplateStringsArray,
  ...parts: readonly ExprPart[]
): Expr<T> {
  const chunks =
    typeof source === "string"
      ? [source]
      : source.raw.map((chunk) => chunk.replace(/\\(`|\$\{)/g, "$1"));
  if (chunks[0]?.startsWith("=")) {
    throw new TypeError("`expr` takes the expression without its leading `=`.");
  }
  return new Expr<T>(
    joinAll(
      chunks.flatMap((chunk, index) =>
        index === 0 ? [chunk] : [interpolated(parts[index - 1]), chunk],
      ),
    ),
  );
}

function interpolated(part: unknown): string | Source {
  if (typeof part === "boolean") {
    return String(part);
  }
  if (part instanceof Expr || typeof part === "number" || typeof part === "string") {
    return operand(part);
  }
  if (
    Array.isArray(part) &&
    part.every((member) => member instanceof Expr || typeof member === "number")
  ) {
    return lower(part as unknown as AnyArg);
  }
  if (typeof part === "object" && part !== null && !Array.isArray(part) && "type" in part) {
    return lower(part as TypedNode);
  }
  throw new TypeError(`\`expr\` cannot interpolate ${part === null ? "null" : typeof part}.`);
}

export type FunctionSignature = `${string}(${string})`;

/** An entry of a composition's `functions`. */
export interface FunctionDefinition {
  readonly signature: FunctionSignature;
  readonly body: string;
}

export interface ExprFunction<
  A extends readonly AnyArg[],
  R extends Value,
> extends FunctionDefinition {
  (...args: A): Expr<R>;
}

const identifier = "[A-Za-z_][A-Za-z0-9_]*";

/** A name and a comma-separated list of parameter names, like the composition schema's pattern. */
const signaturePattern = new RegExp(
  `^\\s*(${identifier})\\s*\\(\\s*(${identifier}(?:\\s*,\\s*${identifier})*)?\\s*\\)\\s*$`,
);

/** Rejects implementations whose parameters can't hold the expressions `fn` passes them. */
type CheckedSignature<A extends readonly unknown[]> = false extends {
  [I in keyof A]: Expr<never> extends A[I] ? true : false;
}[number]
  ? "fn parameters must accept expressions, such as `Num`"
  : FunctionSignature;

/**
 * Defines a composition function such as `rise(start)`. The implementation runs once, with each
 * parameter bound to its name, to build the body. Register it with `Composition.addFunction`.
 */
export function fn<A extends readonly AnyArg[], R extends Value>(
  signature: CheckedSignature<A>,
  impl: (...params: A) => Expr<R>,
): ExprFunction<A, R> {
  const match = signaturePattern.exec(signature);
  if (match === null) {
    throw new TypeError(
      `Invalid function signature \`${signature}\`; expected \`name(a, b)\` with identifiers for the name and parameters.`,
    );
  }
  const [, name = "", declared = ""] = match;
  const params = declared.trim() === "" ? [] : declared.split(",").map((param) => param.trim());
  if (impl.length !== params.length) {
    throw new TypeError(
      `\`${name}\` declares ${params.length} parameters, but its implementation takes ${impl.length}.`,
    );
  }
  const body = impl(...(params.map((param) => grouped(param)) as unknown as A));
  const callable = (...args: A) => grouped<R>(join(`${name}(`, list(args.map(lower)), ")"));
  return Object.assign(callable, {
    signature: `${name}(${params.join(", ")})` as const,
    body: body.toString().slice(1),
  });
}

export interface Move<T extends number | Vec2 | Vec3Value> {
  readonly by: Arg<T>;
  readonly start: Num;
  readonly duration: Num;
  readonly ease?: EasingArg;
}

/** `base` plus `by * tween(0, 1, ..)` per move, so moves can overlap. */
export function moves(base: Num, steps: readonly Move<number>[]): Expr<number>;
export function moves(base: Arg<Vec2>, steps: readonly Move<Vec2>[]): Expr<Vec2>;
export function moves(base: Arg<Vec3Value>, steps: readonly Move<Vec3Value>[]): Expr<Vec3Value>;
export function moves(
  base: Num | Arg<Vec2> | Arg<Vec3Value>,
  steps: readonly Move<number>[] | readonly Move<Vec2>[] | readonly Move<Vec3Value>[],
): Expr {
  const initial = base instanceof Expr ? base : grouped(lower(base));
  const untypedTween = tween as (...args: readonly AnyArg[]) => Expr;
  return steps.reduce<Expr>((sum, { by, start, duration, ease }) => {
    const eased = untypedTween(0, 1, start, duration, ...(ease === undefined ? [] : [ease]));
    return binary(sum, "+", binary(by, "*", eased));
  }, initial);
}
