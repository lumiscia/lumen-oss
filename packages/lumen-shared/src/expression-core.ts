import type {
  Color,
  EasingName,
  ExpressionBuiltinName,
  ExpressionString,
  Vec2,
} from "@lumiscia/lumen-types";

import { builtinArity } from "./generated/arity.js";
import { setLiteral } from "./literal.js";
import { quote } from "./quote.js";

// The part of the expression API that `generated/expressions.ts` builds on. It must not import that
// file, which is evaluated after this one.

declare const valueType: unique symbol;
declare const easingType: unique symbol;
declare const keyType: unique symbol;
declare const vec3Type: unique symbol;

/** A type an expression can evaluate to. Params take all but `boolean`, `Easing` and `Key`. */
export type Value = boolean | number | Vec2 | Vec3Value | Color | string | Easing | Key;

/**
 * What `vec3(..)` evaluates to. It is its own type rather than the `Vec3` tuple, which is also an
 * RGB `Color`, so vec3 and colour expressions don't mix.
 */
export interface Vec3Value {
  readonly [vec3Type]: true;
}

/** What `cubicBezier` evaluates to. `ease`, `tween`, `key` and `keyframes` take it; params don't. */
export interface Easing {
  readonly [easingType]: true;
}

/** An easing name such as `ease.outExpo`, or an easing such as `cubicBezier(..)`. */
export type EasingArg = EasingName | Expr<Easing> | Expr<string>;

/**
 * Strings that are path data interpolate when their commands match; any other string keys only
 * with the `hold` easing.
 */
export type KeyValue = number | Vec2 | Vec3Value | Color | string;

/** What `key` evaluates to: a keyframe holding a `T`. Only `keyframes` takes it. */
export interface Key<T extends KeyValue = KeyValue> {
  readonly [keyType]: T;
}

export type Num = number | Expr<number>;

/** What `when`, `and` and `or` test. The engine counts a number as true unless it is 0. */
export type Condition = Expr<boolean> | Expr<number>;

/**
 * An expression, or a literal of the same type. Tuples lower to `vec2(..)`, `rgb(..)` or
 * `rgba(..)`, so a vec3 has no tuple form; write `vec3(x, y, z)`.
 */
export type Arg<T extends Value> =
  | Expr<T>
  | ([T] extends [number]
      ? number
      : [T] extends [Vec2]
        ? readonly [Num, Num]
        : [T] extends [Color]
          ? readonly [Num, Num, Num] | readonly [Num, Num, Num, Num]
          : [T] extends [string]
            ? string
            : never);

export type AnyArg = Expr | Arg<number> | Arg<Vec2> | Arg<Color> | Arg<string>;

/**
 * A node an expression reads, as `node(id)` or, with `property`, `node(id, 'property')`. The id is
 * left open until the composition the expression is added to resolves `node`, so a node value
 * reads the node it becomes there.
 */
interface NodeRead {
  readonly node: object;
  readonly property?: string;
}

/** An expression's source: text, and the nodes it reads where their ids go. */
export type Source = readonly (string | NodeRead)[];

let sourceOf: (expression: Expr) => Source;

/**
 * An expression that evaluates to `T`. Arithmetic follows the evaluator: numbers combine freely,
 * vec2 and vec3 values add and subtract with their own kind and scale by numbers or their own
 * kind, and colours have no arithmetic. Comparisons and logic evaluate to `boolean`, which `when`
 * branches on.
 */
export class Expr<T extends Value = Value> {
  declare readonly [valueType]: T;
  readonly #source: Source;

  static {
    sourceOf = (expression) => expression.#source;
  }

  constructor(source: string | Source) {
    this.#source = typeof source === "string" ? [source] : source;
  }

  add(this: Expr<number>, other: Num): Expr<number>;
  add(this: Expr<Vec2>, other: Arg<Vec2>): Expr<Vec2>;
  add(this: Expr<Vec3Value>, other: Arg<Vec3Value>): Expr<Vec3Value>;
  add(other: AnyArg): Expr {
    return binary(this, "+", other);
  }

  sub(this: Expr<number>, other: Num): Expr<number>;
  sub(this: Expr<Vec2>, other: Arg<Vec2>): Expr<Vec2>;
  sub(this: Expr<Vec3Value>, other: Arg<Vec3Value>): Expr<Vec3Value>;
  sub(other: AnyArg): Expr {
    return binary(this, "-", other);
  }

  mul(this: Expr<number>, other: Num): Expr<number>;
  mul(this: Expr<number>, other: Arg<Vec2>): Expr<Vec2>;
  mul(this: Expr<Vec2>, other: Num | Arg<Vec2>): Expr<Vec2>;
  mul(this: Expr<number>, other: Arg<Vec3Value>): Expr<Vec3Value>;
  mul(this: Expr<Vec3Value>, other: Num | Arg<Vec3Value>): Expr<Vec3Value>;
  mul(other: AnyArg): Expr {
    return binary(this, "*", other);
  }

  div(this: Expr<number>, other: Num): Expr<number>;
  div(this: Expr<number>, other: Arg<Vec2>): Expr<Vec2>;
  div(this: Expr<Vec2>, other: Num | Arg<Vec2>): Expr<Vec2>;
  div(this: Expr<number>, other: Arg<Vec3Value>): Expr<Vec3Value>;
  div(this: Expr<Vec3Value>, other: Num | Arg<Vec3Value>): Expr<Vec3Value>;
  div(other: AnyArg): Expr {
    return binary(this, "/", other);
  }

  oneMinus(this: Expr<number>): Expr<number> {
    return binary(1, "-", this);
  }

  clamp(this: Expr<number>, min: Num, max: Num): Expr<number> {
    return call("clamp", [this, min, max]);
  }

  gt(this: Expr<number>, other: Num): Expr<boolean> {
    return binary(this, ">", other);
  }

  gte(this: Expr<number>, other: Num): Expr<boolean> {
    return binary(this, ">=", other);
  }

  lt(this: Expr<number>, other: Num): Expr<boolean> {
    return binary(this, "<", other);
  }

  lte(this: Expr<number>, other: Num): Expr<boolean> {
    return binary(this, "<=", other);
  }

  /** Values of different types are never equal, so both sides must share a type. */
  eq(this: Expr<number>, other: Num): Expr<boolean>;
  eq(this: Expr<boolean>, other: Expr<boolean>): Expr<boolean>;
  eq(this: Expr<Vec2>, other: Arg<Vec2>): Expr<boolean>;
  eq(this: Expr<Vec3Value>, other: Arg<Vec3Value>): Expr<boolean>;
  eq(this: Expr<Color>, other: Arg<Color>): Expr<boolean>;
  eq(this: Expr<string>, other: Arg<string>): Expr<boolean>;
  eq(other: AnyArg): Expr<boolean> {
    return binary(this, "==", other);
  }

  /** Values of different types are never equal, so both sides must share a type. */
  neq(this: Expr<number>, other: Num): Expr<boolean>;
  neq(this: Expr<boolean>, other: Expr<boolean>): Expr<boolean>;
  neq(this: Expr<Vec2>, other: Arg<Vec2>): Expr<boolean>;
  neq(this: Expr<Vec3Value>, other: Arg<Vec3Value>): Expr<boolean>;
  neq(this: Expr<Color>, other: Arg<Color>): Expr<boolean>;
  neq(this: Expr<string>, other: Arg<string>): Expr<boolean>;
  neq(other: AnyArg): Expr<boolean> {
    return binary(this, "!=", other);
  }

  /** Skips evaluating `other` when this is false. */
  and(this: Expr<boolean>, other: Condition): Expr<boolean> {
    return binary(this, "&&", other);
  }

  /** Skips evaluating `other` when this is true. */
  or(this: Expr<boolean>, other: Condition): Expr<boolean> {
    return binary(this, "||", other);
  }

  not(this: Expr<boolean>): Expr<boolean> {
    return grouped(join("(!", operand(this), ")"));
  }

  /**
   * The `=...` string. A node it reads is written by its `id`, so a node value without one throws:
   * its id is only known once a composition adds it.
   */
  toString(): ExpressionString {
    return resolve(this, standaloneId);
  }

  toJSON(): ExpressionString {
    return this.toString();
  }
}

/** The operator and unbracketed source of each `binary` result, so a run of it prints flat. */
const runs = new WeakMap<Expr, { readonly operator: string; readonly source: Source }>();

/**
 * `(lhs operator rhs)`. When `lhs` is itself `operator`'s result, its brackets are dropped, as
 * `(a + b + c)`: operators group to the left, so the meaning is the same, and a long run doesn't
 * nest a bracket per operand.
 */
export function binary<T extends Value>(lhs: AnyArg, operator: string, rhs: AnyArg): Expr<T> {
  const run = lhs instanceof Expr ? runs.get(lhs) : undefined;
  const left = run?.operator === operator ? run.source : operand(lhs);
  const source = join(left, ` ${operator} `, operand(rhs));
  const expression = grouped<T>(join("(", source, ")"));
  runs.set(expression, { operator, source });
  return expression;
}

const groupedExpressions = new WeakSet<Expr>();

/**
 * An expression whose source is a single operand: an identifier, number, unit literal, call or
 * fully bracketed operation. Any other `Expr` has a source of unknown precedence.
 */
export function grouped<T extends Value = Value>(source: string | Source): Expr<T> {
  const expression = new Expr<T>(source);
  groupedExpressions.add(expression);
  return expression;
}

/** `value` as one side of an operator, bracketed where its own operators could regroup. */
export function operand(value: AnyArg): Source {
  const source = lower(value);
  return value instanceof Expr && !groupedExpressions.has(value) ? join("(", source, ")") : source;
}

const tupleBuiltins: Readonly<Record<number, string>> = { 2: "vec2", 3: "rgb", 4: "rgba" };

/** A node of a composition or a node value, which an expression reads as `node(id)`. */
export type NodeTarget = { readonly id: number } | { readonly type: string };

/** `value` as an argument. A node is read as `node(id)`. */
export function lower(value: AnyArg | NodeTarget): Source {
  if (value instanceof Expr) {
    return sourceOf(value);
  }
  if (typeof value === "number") {
    return [formatNumber(value)];
  }
  if (typeof value === "string") {
    return [quote(value)];
  }
  if (!Array.isArray(value)) {
    return [{ node: value }];
  }
  const builtin = tupleBuiltins[value.length];
  if (builtin === undefined) {
    throw new TypeError(`Cannot use a ${value.length}-element array as an expression value.`);
  }
  return join(`${builtin}(`, list((value as readonly AnyArg[]).map(lower)), ")");
}

/** `node(id, 'property')`, or `node(id)` without a property, for `target`. */
export function readNode<T extends Value = never>(target: NodeTarget, property?: string): Expr<T> {
  return grouped<T>([property === undefined ? { node: target } : { node: target, property }]);
}

/** The pieces as one source, with adjacent text merged. */
export function join(...pieces: readonly (string | Source)[]): Source {
  return joinAll(pieces);
}

/** `join` for a list too long to spread into arguments. */
export function joinAll(pieces: readonly (string | Source)[]): Source {
  const source: (string | NodeRead)[] = [];
  for (const part of pieces.flat()) {
    const last = source.length - 1;
    if (typeof part === "string" && typeof source[last] === "string") {
      source[last] += part;
    } else if (part !== "") {
      source.push(part);
    }
  }
  return source;
}

/** The sources separated by `, `. */
export function list(sources: readonly Source[]): Source {
  return joinAll(sources.flatMap((source, index) => (index === 0 ? [source] : [", ", source])));
}

/** The nodes `expression` reads, in order, each once. */
export function nodesRead(expression: Expr): object[] {
  const nodes = new Set<object>();
  for (const part of sourceOf(expression)) {
    if (typeof part !== "string") {
      nodes.add(part.node);
    }
  }
  return [...nodes];
}

/** `expression` as an `=...` string, with each node it reads written by the id `id` gives it. */
export function resolve(expression: Expr, id: (node: object) => number): ExpressionString {
  let text = "=";
  for (const part of sourceOf(expression)) {
    if (typeof part === "string") {
      text += part;
    } else {
      const property = part.property === undefined ? "" : `, ${quote(part.property)}`;
      text += `node(${id(part.node)}${property})`;
    }
  }
  return text as ExpressionString;
}

/** The id a node read is written with outside a composition: the node's own. */
function standaloneId(node: object): number {
  const { id, type } = node as { readonly id?: unknown; readonly type?: unknown };
  if (typeof id !== "number") {
    throw new Error(
      `This expression reads a \`${String(type)}\` node value, which has no id until a composition adds it. Use the expression in a node's params, or give the value an \`id\`.`,
    );
  }
  return id;
}

/** The shortest decimal or exponent form that round-trips. */
export function formatNumber(value: number): string {
  if (!Number.isFinite(value)) {
    throw new RangeError(`Expressions cannot contain \`${value}\`.`);
  }
  return Object.is(value, -0) ? "-0" : String(value);
}

/** The engine's limit on the nodes one expression parses into (`MAX_EXPANDED_NODES`). */
export const maxExpressionNodes = 10_000;

/** The nodes the engine parses a formatted number into: a negative one negates its magnitude. */
export function numberNodes(value: number): number {
  return value < 0 || Object.is(value, -0) ? 2 : 1;
}

/** The expression `name(args)`, with trailing `undefined` arguments dropped. */
export function call<T extends Value = Value>(
  name: ExpressionBuiltinName,
  given: readonly (AnyArg | undefined)[],
): Expr<T> {
  const [minArgs, maxArgs] = builtinArity[name];
  let end = given.length;
  while (end > 0 && given[end - 1] === undefined) {
    end -= 1;
  }
  const args = given.slice(0, end);
  if (args.includes(undefined)) {
    throw new TypeError(`\`${name}\` cannot skip an optional argument before a later one.`);
  }
  if (args.length < minArgs || (maxArgs !== null && args.length > maxArgs)) {
    const expected =
      maxArgs === null
        ? `at least ${minArgs}`
        : maxArgs === minArgs
          ? minArgs
          : `${minArgs} to ${maxArgs}`;
    throw new TypeError(`\`${name}\` expects ${expected} arguments, got ${args.length}.`);
  }
  const expr = grouped<T>(join(`${name}(`, list((args as readonly AnyArg[]).map(lower)), ")"));
  const numbers = args.filter((arg): arg is number => typeof arg === "number");
  if ((name === "vec2" || name === "vec3") && numbers.length === args.length) {
    setLiteral(expr, numbers);
  }
  return expr;
}
