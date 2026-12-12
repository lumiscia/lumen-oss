import type {
  ClipProps,
  ColorCurves,
  DashPattern,
  FontFeatures,
  GradientPaint,
  Instance2dCopies,
  Instance2dData,
  InstanceCopies,
  NodeCategory,
  NodeKind,
  NodeParamKind,
  NodePortKind,
  Palette,
  ShaderUniforms,
  TextContent,
  TextHighlight,
  TextLine,
  TextStroke,
} from "./generated/meta.js";

/** What the schema says about one node kind: its ports, params and defaults. */
export interface NodeSpec {
  readonly kind: NodeKind;
  readonly name: string;
  readonly description: string;
  readonly category: NodeCategory;
  readonly inputs: readonly NodeInputPortSpec[];
  readonly outputs: readonly NodeOutputPortSpec[];
  readonly params: readonly NodeParamSpec[];
  readonly defaultParams: Readonly<Record<string, NodeLiteralValue>>;
}

export interface NodeInputPortSpec {
  readonly name: string;
  readonly kind: NodePortKind;
  readonly optional: boolean;
  readonly variadic: boolean;
}

export interface NodeOutputPortSpec {
  /** How to interpret a raster output's channels. */
  readonly semantic?: "color" | "depth" | "normal" | "packed_mattes" | "light" | "albedo";
  readonly name: string;
  readonly kind: NodePortKind;
}

export interface NodeParamSpec {
  readonly id: string;
  readonly name: string;
  readonly kind: NodeParamKind;
  readonly description: string;
  /** Whether an `=expression` may stand for the whole value. */
  readonly acceptsExpressions?: boolean;
  /** Only a name or a bare read of a template asset prop is valid. */
  readonly bindingOnly?: boolean;
  /** Result of a typed node.props read, absent for params without a matching expression type. */
  readonly readType?: "number" | "boolean" | "string" | "vec2" | "vec3" | "color";
  /** Absent for params that are unset unless given. */
  readonly defaultValue?: NodeLiteralValue;
  readonly enumOptions?: readonly NodeEnumOptionSpec[];
  readonly constraints?: ParamConstraintsSpec;
  /** The params a non-empty list in this one replaces, which can't be set beside it. */
  readonly replaces?: readonly string[];
}

export interface ParamConstraintsSpec {
  readonly min?: number;
  /** Whether `min` itself is refused: the value must be greater than it. */
  readonly exclusiveMin?: boolean;
  readonly max?: number;
  /** Values strictly between these two are refused. */
  readonly gap?: readonly [number, number];
  readonly step?: number;
  readonly format?: string;
  readonly multiline?: boolean;
  readonly recommendedRows?: number;
  readonly role?: string;
}

export interface NodeEnumOptionSpec {
  readonly name: string;
  readonly label: string;
  readonly value: number;
}

export type NodeLiteralValue =
  | boolean
  | number
  | string
  | GradientPaint
  | ShaderUniforms
  | ClipProps
  | TextContent
  | TextLine
  | TextHighlight
  | FontFeatures
  | TextStroke
  | ColorCurves
  | DashPattern
  | Palette
  | InstanceCopies
  | Instance2dCopies
  | Instance2dData
  | readonly [number, number]
  | readonly [number, number, number]
  | readonly [number, number, number, number]
  | readonly number[]
  | readonly string[];
