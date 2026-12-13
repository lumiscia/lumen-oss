import type {
  AssetKind,
  AssetRef,
  AssetRefRecord,
  AudioFadeCurve,
  BlendSpace,
  Color,
  CompositionNodeInput,
  CompositionPropDeclaration,
  CompositionTemplate,
  ExpressionString,
  HexColor,
  LumenComposition,
  MatteNames,
  NodeInputPortKind,
  NodeInputPortName,
  NodeKind,
  NodeOutputKind,
  NodeOutputName,
  NodeOutputPortKind,
  NodeParamExclusions,
  NodePortKind,
  NodeRequiredInputPortName,
  NodeVariadicInputPortName,
  RenderSettings,
  TextContent,
  TextSpan,
  TextString,
  Vec2,
  Vec3,
  nodeInputPorts,
  nodeMediaSources,
} from "@lumiscia/lumen-types";

import type { Composition } from "./composition.js";
import type { DefinedProps } from "./template.js";
import type { Expr, FunctionDefinition, Vec3Value } from "./expression.js";

export interface CompositionOptions<Assets extends AssetRefRecord = AssetRefRecord> {
  /**
   * The assets the composition reads, as `defineAssets` returns them. Its JSON declares these and
   * those of every registered definition in `assets`. `render`, `check` and the preview then take
   * a binding for each of their names.
   */
  readonly assets?: Assets;
  readonly audio?: LumenComposition["audio"];
  /**
   * The space every blend, fade, blur and shadow works in: `linear` light, the default, or `srgb`
   * to match browsers and After Effects' default projects.
   */
  readonly blend_space?: BlendSpace;
  /**
   * The definitions the composition places. They register with the definitions they list in
   * turn, and their JSON is the composition's `compositions`.
   */
  readonly compositions?: readonly AnyCompositionDefinition[];
  readonly metadata?: LumenComposition["metadata"];
  readonly render_settings?: RenderSettingsInput;
  readonly timeline?: TimelineInput;
}

export type NodeInput<TKind extends NodeKind = NodeKind> = NodeInputByKind[TKind];

type NodeInputByKind = {
  readonly [TKind in NodeKind]: WithExpressionParams<TKind, CompositionNodeInput<TKind>> & {
    /** The nodes that feed the ports, connected in order. */
    readonly inputs?: NodeInputs<TKind>;
  };
};

/**
 * A port takes one node that outputs what the port takes; a variadic port such as `layers` takes
 * an array.
 */
type NodeInputs<TKind extends NodeKind> = [NodeInputPortName<TKind>] extends [never]
  ? undefined
  : NodePorts<TKind>;

type NodePorts<TKind extends NodeKind> = {
  readonly [TPort in NodeInputPortName<TKind>]?: PortSource<TKind, TPort>;
};

/** `NodePorts` with the ports a `TKind` node needs connected to render required. */
type ConnectedPorts<TKind extends NodeKind> = {
  readonly [
    TPort in NodeInputPortName<TKind> as TPort extends NodeRequiredInputPortName<TKind>
      ? TPort
      : never
  ]: PortSource<TKind, TPort>;
} & {
  readonly [
    TPort in NodeInputPortName<TKind> as TPort extends NodeRequiredInputPortName<TKind>
      ? never
      : TPort
  ]?: PortSource<TKind, TPort>;
};

type PortSource<TKind extends NodeKind, TPort extends NodeInputPortName<TKind>> =
  TPort extends NodeVariadicInputPortName<TKind>
    ? NodeSource<InputKind<TKind, TPort>> | readonly NodeSource<InputKind<TKind, TPort>>[]
    : NodeSource<InputKind<TKind, TPort>> | MatteSource<TKind, TPort>;

/**
 * What port `TPort` of a `TKind` node reads. A `time_remap` reads a raster or a scene, which it
 * outputs as it was given.
 */
export type InputKind<
  TKind extends NodeKind,
  TPort extends NodeInputPortName<TKind>,
> = TKind extends "time_remap" ? TemplateOutput : NodeInputPortKind<TKind, TPort>;

/** A matte read by name, which only the `mask` of a node kind with a `mask_mode` takes. */
export type MatteSource<TKind extends NodeKind, TPort> = TKind extends unknown
  ? TPort extends "mask"
    ? "mask_mode" extends keyof NodeParams<TKind>
      ? NodeMatteOf
      : never
    : never
  : never;

/**
 * A node value of kind `TKind` as `nodes` builds it, with the inputs its kind needs connected. A
 * port reads only such values, as a value's inputs are connected when it is added.
 */
type ConnectedNodeInput<TKind extends NodeKind = NodeKind> = ConnectedNodeInputByKind[TKind];

type ConnectedNodeInputByKind = {
  readonly [TKind in NodeKind]: [NodeRequiredInputPortName<TKind>] extends [never]
    ? NodeInput<TKind>
    : WithExpressionParams<TKind, CompositionNodeInput<TKind>> & {
        readonly inputs: ConnectedPorts<TKind>;
      };
};

/**
 * A node value whose `type` outputs `TOutput`, as `nodes` builds it. A `clip` outputs what its
 * template does, and a `time_remap` what its source does.
 */
export type NodeValue<TOutput extends NodePortKind = NodePortKind> =
  | ConnectedNodeInput<Exclude<NodeKindOutputting<TOutput>, "clip" | "time_remap">>
  | ClipValue<Extract<TOutput, TemplateOutput>>
  | TimeRemapValue<Extract<TOutput, TemplateOutput>>;

/**
 * A `time_remap` node value whose `source` outputs `TOutput`, which it outputs too: a raster, or
 * a scene for `merge_3d` and `render_3d`.
 */
export type TimeRemapValue<TOutput extends ClipOutput = TemplateOutput> =
  ConnectedNodeInput<"time_remap"> & ClipBrand<TOutput>;

/** A `time_remap` node of the composition, as `addNode` returned it, that outputs `TOutput`. */
export type TimeRemapReference<TOutput extends ClipOutput = TemplateOutput> = {
  readonly id: number;
  readonly type: "time_remap";
} & ClipBrand<TOutput>;

/**
 * The reference `addNode` returns for the time remap value `TRemap`: of the kind its `source`
 * outputs, or, where the source's type doesn't say, of the kind `TRemap` is typed as.
 */
export type TimeRemapReferenceTo<TRemap extends TimeRemapValue> = TRemap extends unknown
  ? TRemap extends {
      readonly inputs: { readonly source: infer TSource extends NodeSource<TemplateOutput> };
    }
    ? [TemplateOutput] extends [SourceOutput<TSource>]
      ? TRemap extends { readonly [templateOutput]: "scene" }
        ? TimeRemapReference<"scene">
        : TimeRemapReference<"raster">
      : TimeRemapReference<SourceOutput<TSource>>
    : TimeRemapReference<"unchecked">
  : never;

/** What a template outputs, which the clips playing it output too. */
export type TemplateOutput = "raster" | "scene";

/**
 * What the clips of a template output. `unchecked` is a template whose `build` returned a bare
 * node id, whose kind the types can't see, so its clips fit a raster or a scene input.
 */
type ClipOutput = TemplateOutput | "unchecked";

declare const templateOutput: unique symbol;

/**
 * A `clip` node value playing a template that outputs `TOutput`. A scene template's clip is a
 * scene node, for `merge_3d` and `render_3d`; any other clip outputs a raster.
 */
export type ClipValue<TOutput extends ClipOutput = TemplateOutput> = NodeInput<"clip"> &
  ClipBrand<TOutput>;

/**
 * A `clip` node of the composition, as `addNode` returned it, that outputs `TOutput`. A clip of a
 * template that may output either kind is a union of both, which fits neither kind of input.
 */
export type ClipReference<TOutput extends ClipOutput = TemplateOutput> = {
  readonly id: number;
  readonly type: "clip";
} & ClipBrand<TOutput>;

/** The reference `addNode` returns for the clip value `TClip`, of the kind `TClip` outputs. */
export type ClipReferenceTo<TClip extends ClipValue> = TClip extends unknown
  ? [TClip[typeof templateOutput]] extends [never]
    ? ClipReference<"unchecked">
    : TClip extends ClipValue<"scene">
      ? ClipReference<"scene">
      : ClipReference<"raster">
  : never;

/** The kind a clip or time remap passes through, which its reference carries. */
type ClipBrand<TOutput extends ClipOutput> = [TOutput] extends [never]
  ? never
  : [TOutput] extends ["unchecked"]
    ? { readonly [templateOutput]: never }
    : TOutput extends "scene"
      ? { readonly [templateOutput]: "scene" }
      : { readonly [templateOutput]?: "raster" };

/**
 * What a port reads: a node of the composition, or a node value, which becomes a node of the
 * composition when the node reading it is added. One value is one node, however many read it.
 * A node's `out` holds the outputs it names beside its default, as `render.out.depth`.
 */
export type NodeSource<TOutput extends NodePortKind = NodePortKind> =
  | NodeReference<TOutput>
  | NodeValue<TOutput>
  | NodeOutput<TOutput>;

/** A node of the composition as `addNode` returned it, or a node value, of kind `TKind`. */
export type TypedNode<TKind extends NodeKind = NodeKind> =
  | { readonly id: number; readonly type: TKind }
  | NodeInput<TKind>;

/** Output `TOutput` of `TNode`, a `TKind` node, as its `out` holds it. */
export interface NodeOutputOf<
  TKind extends NodeKind = NodeKind,
  TOutput extends NodeOutputName<TKind> = NodeOutputName<TKind>,
  TNode extends TypedNode<TKind> = TypedNode<TKind>,
> {
  readonly node: TNode;
  readonly output: TOutput;
  readonly matte?: never;
}

/**
 * The matte `TName` of `TNode`, a `render_3d` whose `mattes` lists it, as its `mattes` holds it.
 * It feeds the `mask` of a node with a `mask_mode`, such as `merge` or `lens_blur`, which then
 * reads the name's channel of the packed `matte` output.
 */
export interface NodeMatteOf<
  TName extends string = string,
  TNode extends TypedNode<"render_3d"> = TypedNode<"render_3d">,
> {
  readonly node: TNode;
  readonly output: "matte";
  readonly matte: TName;
}

/** The mattes of `TNode`, a `render_3d` whose `mattes` lists `TName`, by name. */
export type NodeMattes<TName extends string, TNode extends TypedNode<"render_3d">> = {
  readonly [TMatte in TName]: NodeMatteOf<TMatte, TNode>;
};

/** `TNode`, a `render_3d` whose `mattes` lists `TName`, with a `mattes` holding each one. */
export type WithMattes<TName extends string, TNode extends TypedNode<"render_3d">> = TNode & {
  readonly mattes: NodeMattes<TName, TNode>;
};

/**
 * The names a `render_3d` node input lists in `mattes`: those of a node value's `mattes`, or of a
 * literal `params.mattes`. A list whose names the types can't see gives any name.
 */
export type MatteNamesOf<TNode> = TNode extends { readonly mattes: infer TMattes }
  ? keyof TMattes & string
  : TNode extends { readonly params?: infer TParams }
    ? TParams extends { readonly mattes: infer TNames extends MatteNames }
      ? TNames[number]
      : "mattes" extends keyof NonNullable<TParams>
        ? string
        : never
    : never;

/**
 * A named output of any node kind, of any name, that outputs `TOutput`. A clip, which outputs
 * what its template does, names none.
 */
export type NodeOutput<TOutput extends NodePortKind = NodePortKind> = {
  readonly [TKind in Exclude<NodeKind, "clip">]: {
    readonly [TName in NodeOutputName<TKind>]: NodeOutputPortKind<TKind, TName> extends TOutput
      ? NodeOutputOf<TKind, TName>
      : never;
  }[NodeOutputName<TKind>];
}[Exclude<NodeKind, "clip">];

/** The outputs a node kind names beside its default `output`. */
type NamedOutputName<TKind extends NodeKind> = Exclude<NodeOutputName<TKind>, "output">;

/** The outputs of `TNode`, a `TKind` node, that its kind names beside `output`, by name. */
export type NodeOuts<TKind extends NodeKind, TNode extends TypedNode<TKind>> = {
  readonly [TName in NamedOutputName<TKind>]: NodeOutputOf<TKind, TName, TNode>;
};

/**
 * `TNode` with its `props`, and its `out` for a kind that names outputs beside `output`.
 */
export type WithOuts<TKind extends NodeKind, TNode extends TypedNode<TKind>> = TNode & {
  readonly props: NodeParamReads<TKind>;
} & ([NamedOutputName<TKind>] extends [never] ? unknown : { readonly out: NodeOuts<TKind, TNode> });

type NodeParams<TKind extends NodeKind> = NonNullable<CompositionNodeInput<TKind>["params"]>;

/**
 * The params of a `TKind` node that expressions can read, each as `node(id, 'param')` typed by
 * the param, as `title.props.font_size`. Paints, enums, text content and structured params are
 * left out, as the engine reads them as no value, an index or nothing.
 */
export type NodeParamReads<TKind extends NodeKind> = {
  readonly [
    TParam in keyof NodeParams<TKind> as [ReadExpr<NodeParams<TKind>[TParam]>] extends [never]
      ? never
      : TParam
  ]-?: ReadExpr<NodeParams<TKind>[TParam]>;
};

/** What reading a param of type `T` evaluates to, or `never` for one expressions can't read. */
type ReadExpr<T> =
  Exclude<T, ExpressionString | undefined> extends infer TValue
    ? [TValue] extends [never]
      ? never
      : [TValue] extends [boolean]
        ? Expr<boolean>
        : [TValue] extends [number]
          ? Expr<number>
          : [TValue] extends [Vec2]
            ? Expr<Vec2>
            : [TValue] extends [Vec3]
              ? Expr<Vec3Value>
              : [TValue] extends [Color]
                ? Expr<Color>
                : [TValue] extends [string]
                  ? string extends TValue
                    ? Expr<string>
                    : never
                  : never
    : never;

/**
 * A node's params and input ports by name in one object, as `nodes` takes them. The ports the
 * kind needs connected to render are required.
 */
export type NodeProps<TKind extends NodeKind> = NodeParamProps<TKind> &
  ([NodeInputPortName<TKind>] extends [never] ? unknown : ConnectedPorts<TKind>);

/** A kind without params has an open `Record<string, never>` there, which would take no ports. */
type NodeParamProps<TKind extends NodeKind> =
  NonNullable<NodeInput<TKind>["params"]> extends infer TParams
    ? string extends keyof TParams
      ? unknown
      : TKind extends keyof NodeParamExclusions
        ? TParams &
            (
              | { readonly [K in NodeParamExclusions[TKind]["list"]]?: readonly [] }
              | { readonly [K in NodeParamExclusions[TKind]["excludes"]]?: never }
            )
        : TParams
    : never;

/**
 * One function per node kind, named after its `type`. Each takes the node's params and input
 * ports in one object and returns the node value, without adding anything.
 */
export type NodeFunctions = {
  readonly [TKind in keyof typeof nodeInputPorts]: TKind extends "render_3d"
    ? Render3dFunction
    : TKind extends "time_remap"
      ? TimeRemapFunction
      : (
          ...props: Record<never, never> extends NodeProps<TKind>
            ? [props?: NodeProps<TKind>]
            : [props: NodeProps<TKind>]
        ) => WithOuts<TKind, ConnectedNodeInput<TKind>>;
};

/** `time_remap` outputs what its `source` does, as `n.time_remap({ source: scene, frame })`. */
type TimeRemapFunction = <TSource extends NodeSource<TemplateOutput>>(
  props: NodeParamProps<"time_remap"> & { readonly source: TSource },
) => TimeRemapValue<SourceOutput<TSource>> & {
  readonly inputs: { readonly source: TSource };
  readonly props: NodeParamReads<"time_remap">;
};

/**
 * `render_3d` keeps the names its `mattes` lists, so its `mattes` holds each one, as
 * `n.render_3d({ scene, mattes: ["product"] }).mattes.product`.
 */
type Render3dFunction = <const TMattes extends MatteNames = readonly []>(
  props: NodeProps<"render_3d"> & { readonly mattes?: TMattes },
) => WithMattes<TMattes[number], WithOuts<"render_3d", ConnectedNodeInput<"render_3d">>>;

/**
 * Lets each param that takes `=...` strings take an `Expr` of the matching type too, and each
 * param that reads media or a font take a reference to an asset of a kind it reads.
 */
type WithExpressionParams<
  TKind extends NodeKind,
  TNode extends { readonly params?: object },
> = Omit<TNode, "params"> & {
  readonly params?: {
    readonly [
      K in keyof NonNullable<TNode["params"]>
    ]: K extends keyof (typeof nodeMediaSources)[TKind]
      ? NonNullable<TNode["params"]>[K] | AssetParamInput<TKind, K>
      : ExpressionInput<NonNullable<TNode["params"]>[K]> | AssetParamInput<TKind, K>;
  };
};

/** The asset reference a `TKind` node's param `K` takes, if it reads media or a font. */
type AssetParamInput<TKind extends NodeKind, K> = K extends keyof (typeof nodeMediaSources)[TKind]
  ? (typeof nodeMediaSources)[TKind][K] extends { readonly kinds: readonly (infer TAsset)[] }
    ? AssetRef<string, TAsset & AssetKind> | AssetRead<TAsset & AssetPropKind>
    : never
  : K extends "font_family"
    ? AssetRef<string, "font">
    : never;

/**
 * `T`, where every field that takes `=...` strings, at any depth of objects and arrays, also
 * takes an `Expr` of the matching type. Use it to type a value built outside `addNode`:
 * `ExpressionInput<TextSpan>`.
 */
export type ExpressionInput<T> =
  | ([Extract<T, ExpressionString>] extends [never]
      ? never
      : ParamExpr<Exclude<T, ExpressionString | undefined>>)
  | NestedInput<T>;

type NestedInput<T> = T extends ExpressionString
  ? T
  : T extends TextSpan
    ? TextSpanInput
    : T extends object
      ? { [K in keyof T]: ExpressionInput<T[K]> }
      : T;

/** A number shows as text, so text takes a numeric expression as well as a string one. */
type TextExpr = Expr<string> | Expr<number>;

/** A span whose `text` also takes a numeric expression, and `font_family` a font asset. */
type TextSpanInput = {
  readonly [K in keyof TextSpan]: K extends "text"
    ? TextSpan[K] | TextExpr
    : K extends "font_family"
      ? ExpressionInput<TextSpan[K]> | AssetRef<string, "font">
      : ExpressionInput<TextSpan[K]>;
};

/** Whether `T` carries `TextString`'s brand, which any string is assignable to both ways. */
type IsTextString<T> = Exclude<keyof TextString, keyof string> extends keyof T ? true : false;

/** The `Expr` a param of type `T` takes. A vec3 param takes `vec3(..)`, never a colour. */
type ParamExpr<T> = [T] extends [boolean]
  ? Expr<boolean>
  : [T] extends [number]
    ? Expr<number>
    : [T] extends [Vec2]
      ? Expr<Vec2>
      : [T] extends [Vec3]
        ? Expr<Vec3Value>
        : [T] extends [string]
          ? IsTextString<T> extends true
            ? TextExpr
            : Expr<string>
          : [T] extends [TextContent]
            ? TextExpr
            : [T] extends [Color]
              ? Expr<Color>
              : MemberExpr<T>;

/** The `Expr`s a union such as `Paint` or `ShaderUniformValue` takes, one per kind of member. */
type MemberExpr<T> = T extends number
  ? Expr<number>
  : T extends readonly [unknown, unknown]
    ? Expr<Vec2>
    : T extends readonly unknown[] | `#${string}`
      ? Expr<Color>
      : T extends string
        ? Expr<string>
        : never;

/** The node kinds that output `TOutput`. */
type NodeKindOutputting<TOutput extends NodePortKind> = {
  readonly [TKind in NodeKind]: NodeOutputKind<TKind> extends TOutput ? TKind : never;
}[NodeKind];

/**
 * A node of the composition, by id or as `addNode` returned it. With `TOutput`, it is one for a
 * port that takes that kind: a node whose `type` outputs another kind doesn't fit. A bare id isn't
 * checked.
 */
export type NodeReference<TOutput extends NodePortKind = NodePortKind> =
  | number
  | {
      readonly id: number;
      readonly type?: Exclude<NodeKindOutputting<TOutput>, "clip" | "time_remap">;
    }
  | ClipReference<Extract<TOutput, TemplateOutput>>
  | TimeRemapReference<Extract<TOutput, TemplateOutput>>;

/**
 * What `connect` reads: a node of the composition, or one of its named outputs or those of a node
 * value already added to it.
 */
export type ConnectSource<TOutput extends NodePortKind = NodePortKind> =
  | NodeReference<TOutput>
  | NodeOutput<TOutput>;

/**
 * `to_port` is checked against the target's input ports, and the source against what that port
 * takes, when `connect` is given the node itself.
 */
export interface ConnectOptions<
  TKind extends NodeKind = NodeKind,
  TPort extends NodeInputPortName<TKind> = NodeInputPortName<TKind>,
> {
  readonly to_port: TPort;
}

export type Size = RenderSettings;

export type RenderSettingsInput = Partial<LumenComposition["render_settings"]>;

/**
 * A timeline: `fps` and its length as `duration_frames` or `duration_seconds`. Seconds become the
 * frames that cover them at `fps`. At the root either may be an expression, resolved when media
 * is bound; a template's `TemplateTimelineInput` takes numbers.
 */
export type TimelineInput<TDuration = number | Expr<number>> = { readonly fps?: number } & (
  | {
      readonly duration_frames?: TDuration;
      readonly duration_seconds?: never;
    }
  | {
      readonly duration_seconds?: TDuration;
      readonly duration_frames?: never;
    }
);

export type AudioClips = readonly (AudioClipOptions | CompositionAudioOptions)[];

/** A list of clips is shorthand for `{ clips }`. */
export type AudioInput =
  | AudioClips
  | { readonly tracks?: readonly AudioTrackOptions[]; readonly clips?: AudioClips };

/** A template's timeline, whose duration is a number. */
export type TemplateTimelineInput = TimelineInput<number>;

/**
 * A track declared with `addAudioTrack`. Gain scales every clip on the track; an expression is
 * evaluated in the time of the composition the track is in, as `when(time.gte(2), 0.25, 1)`.
 */
export interface AudioTrackOptions {
  readonly id: string;
  readonly name?: string;
  readonly muted?: boolean;
  readonly solo?: boolean;
  readonly gain?: number | Expr<number>;
}

/** Timing in the parent's frames. An open placement has no expressions that depend on its end. */
export interface PlayTiming<TEnd extends Expr<number> | undefined = Expr<number>> {
  readonly start_frame: Expr<number>;
  readonly end_frame: TEnd;
  readonly duration_frames: TEnd;
  /** Frames since the start, negative before it. */
  readonly elapsed_frames: Expr<number>;
  /** From 0 at the start to 1 at the end, held before and after. */
  readonly progress: TEnd;
  /** Whether the frame is from the start up to, not including, the end. */
  readonly active: Expr<boolean>;
}

/** How an audio clip of either kind mixes in: its track, gain and fades. */
export interface AudioMixOptions {
  /** The track to play on, declared as a plain track if it isn't one yet. Defaults to `main`. */
  readonly track_id?: string;
  /** A gain, or an expression evaluated in the time of the composition the clip is in. */
  readonly gain?: number | Expr<number>;
  /** Seconds the clip rises from silence over at its start, on `fade_in_curve`. */
  readonly fade_in_seconds?: number;
  /** Seconds the clip falls to silence over at its end, on `fade_out_curve`. */
  readonly fade_out_seconds?: number;
  /** The fade-in's shape, `equal_power` by default. */
  readonly fade_in_curve?: AudioFadeCurve;
  /** The fade-out's shape, `equal_power` by default. */
  readonly fade_out_curve?: AudioFadeCurve;
  /**
   * Crossfades into this clip from the clip added before it on its track: this clip fades in over
   * these seconds, and that clip fades out over them, both on `fade_in_curve`. Start this clip
   * that long before the other ends. Takes the place of `fade_in_seconds`.
   */
  readonly crossfade_seconds?: number;
}

/** A clip of a media file, with every time in seconds, which may be fractional. */
export interface AudioClipOptions extends AudioMixOptions {
  /** The media's name, or an audio or video asset. */
  readonly source: string | AssetRef<string, "audio" | "video"> | AssetRead<"audio" | "video">;
  /** Where the clip starts in the composition it is in, in seconds. */
  readonly start_seconds: number;
  readonly duration_seconds: number | Expr<number>;
  /** Seconds into the source where play starts, 0 by default. */
  readonly range_start_seconds?: number;
  /** Seconds into the source where the range ends. Without it the clip plays on through the source. */
  readonly range_end_seconds?: number;
  /** `hide`, silence once the range runs out, by default, or `loop`, which needs `range_end_seconds`. */
  readonly on_end?: "hide" | "loop";
  /** Source seconds played per second of the clip, 1 by default. Pitch follows speed. */
  readonly speed?: number;
  /** Plays the range backwards, or without one the source the clip covers. */
  readonly reverse?: boolean;
  /**
   * Equal-power stereo pan from -1, left, to 1, right, 0 by default. Panning one way folds the
   * other channel in, as the Web Audio stereo panner does.
   */
  readonly pan?: number;
  readonly id?: string;
  readonly name?: string;
  readonly composition?: never;
}

/**
 * The audio of a template, played where its frames are placed, with the timing a `clip` node of it
 * takes. `definition.place(options).audio` makes one for the definition.
 */
export type CompositionAudioOptions = Omit<
  NonNullable<NodeInput<"clip">["params"]>,
  "on_end" | "reverse"
> &
  AudioMixOptions & {
    readonly composition: string;
    readonly source?: never;
    readonly start_seconds?: undefined;
    readonly duration_seconds?: undefined;
    readonly range_start_seconds?: undefined;
    readonly range_end_seconds?: undefined;
    readonly speed?: undefined;
    readonly reverse?: undefined;
    readonly pan?: undefined;
    /** Silence once the range runs out, `hide` or `hold`, or the range again, `loop`. */
    readonly on_end?: "hide" | "hold" | "loop";
    readonly id?: string;
    readonly name?: string;
  };

/**
 * The element types of a uniform array. WGSL's uniform layout gives array elements a 16-byte
 * stride, so only vec3 and vec4 fit; pack scalars into a vec4.
 */
export type WgslArrayElement =
  | "vec3<f32>"
  | "vec3<i32>"
  | "vec3<u32>"
  | "vec4<f32>"
  | "vec4<i32>"
  | "vec4<u32>";

/**
 * A uniform field's WGSL type: a scalar, a vector, or a fixed-size array of vec3 or vec4 such as
 * `array<vec4<f32>, 4>`.
 */
export type WgslUniformType =
  | `array<${WgslArrayElement}, ${number}>`
  | "f32"
  | "i32"
  | "u32"
  | "vec2<f32>"
  | "vec2<i32>"
  | "vec2<u32>"
  | "vec3<f32>"
  | "vec3<i32>"
  | "vec3<u32>"
  | "vec4<f32>"
  | "vec4<i32>"
  | "vec4<u32>";

/** Uniform field names mapped to their WGSL types, in struct order. */
export type WgslUniforms = Readonly<Record<string, WgslUniformType>>;

type WgslComponent = number | ExpressionString | Expr<number>;

/**
 * The values a field of `TType` accepts. A vec2 field takes a whole expression and a vec3 field a
 * vec3 `Expr`; other vectors take components. `vec3<f32>`/`vec4<f32>` also take a hex colour
 * (`#rrggbb` for vec3) or a colour `Expr`. An array field takes a list of at most its length of
 * element values, each anything the element type takes; elements left out are zero.
 */
export type WgslUniformValue<TType extends WgslUniformType> =
  TType extends `array<${infer TElement}, ${number}>`
    ? TElement extends WgslUniformType
      ? readonly WgslUniformValue<TElement>[]
      : never
    : TType extends `vec2<${string}>`
      ? readonly [WgslComponent, WgslComponent] | ExpressionString | Expr<Vec2>
      : TType extends `vec3<${infer TScalar}>`
        ?
            | readonly [WgslComponent, WgslComponent, WgslComponent]
            | Expr<Vec3Value>
            | (TScalar extends "f32" ? HexColor | Expr<Color> : never)
        : TType extends `vec4<${infer TScalar}>`
          ?
              | readonly [WgslComponent, WgslComponent, WgslComponent, WgslComponent]
              | (TScalar extends "f32" ? HexColor | Expr<Color> : never)
          : WgslComponent;

export type WgslUniformValues<TUniforms extends WgslUniforms> = [keyof TUniforms] extends [never]
  ? Readonly<Record<string, never>>
  : { readonly [TName in keyof TUniforms]?: WgslUniformValue<TUniforms[TName]> };

export interface WgslShaderOptions<TUniforms extends WgslUniforms> {
  /**
   * Letters, digits and `_`, not starting with a digit. With a name, nodes use the shader as
   * `shader:<name>`, and adding one puts the source in the composition's `shaders` once.
   */
  readonly name?: string;
  readonly uniforms?: TUniforms;
  /**
   * WGSL source that reads `uniforms.<name>`; the struct and its binding are appended. Its entry
   * point must be `@compute @workgroup_size(8, 8, 1) fn cs_main(...)`.
   */
  readonly shader: string;
}

export interface WgslShader<TUniforms extends WgslUniforms> {
  /** The full shader source: `shader`, then the generated `Uniforms` struct and binding. */
  readonly source: string;
  /**
   * The `wgsl_shader` node running this shader, with `values` as its uniforms and `inputs` as the
   * nodes feeding its `source` and `camera` ports. Pass `inputs` here, not by spreading `params`
   * into `n.wgsl_shader`, which drops the registration of a named shader. With no `source` the
   * shader runs over the composition's canvas.
   */
  readonly node: (
    values?: WgslUniformValues<TUniforms>,
    inputs?: NodeInput<"wgsl_shader">["inputs"],
  ) => NodeInput<"wgsl_shader">;
}

/** The value types a template prop can declare. */
export type PropType = CompositionPropDeclaration["type"];

/**
 * A template prop, declared with `prop.string(..)`, `prop.number(..)`, `prop.color(..)`,
 * `prop.vec2(..)`, `prop.vec3(..)` or `prop.asset(..)`.
 */
export type PropDeclaration<TType extends PropType = PropType> = Extract<
  CompositionPropDeclaration,
  { readonly type: TType }
>;

/** The kinds of media an asset prop can hold. */
export type AssetPropKind = PropDeclaration<"asset">["kind"];

/** An asset prop holding `TKind` media, declared with `prop.asset(..)`. It has no default. */
export interface AssetPropDeclaration<TKind extends AssetPropKind = AssetPropKind> {
  readonly type: "asset";
  readonly kind: TKind;
  readonly default?: never;
}

declare const assetKind: unique symbol;

/**
 * A read of an asset prop holding `TKind` media, as a bare `=prop('name')`. A media source in the
 * template reads it, and a clip of another template can forward it to an asset prop of the same
 * kind.
 */
export type AssetRead<TKind extends AssetPropKind = AssetPropKind> = Expr<string> & {
  readonly [assetKind]: TKind;
};

type ValuePropType = Exclude<PropType, "asset">;

type PropValueByType = {
  readonly [TType in ValuePropType]: NonNullable<PropDeclaration<TType>["default"]>;
};

export type PropDeclarations = Readonly<
  Record<
    string,
    { [TType in ValuePropType]: PropDeclaration<TType> }[ValuePropType] | AssetPropDeclaration
  >
>;

/** The `Expr` that reads a prop declared as `TProp`. */
type PropRead<TProp> =
  TProp extends AssetPropDeclaration<infer TKind>
    ? AssetRead<TKind>
    : TProp extends PropDeclaration<infer TType extends ValuePropType>
      ? ParamExpr<PropValueByType[TType]>
      : never;

/** A typed `prop('name')` read for each declared prop. */
export type PropReads<TProps extends PropDeclarations> = {
  readonly [TName in keyof TProps]: PropRead<TProps[TName]>;
};

/** The names of the asset props in `TProps`, which every clip binds. */
type AssetPropName<TProps extends PropDeclarations> = {
  [TName in keyof TProps]: TProps[TName] extends AssetPropDeclaration ? TName : never;
}[keyof TProps];

/** The kinds of asset a prop of `TKind` binds: its own, and a video for its sound. */
type PropAssetKind<TKind extends AssetKind> = TKind | (TKind extends "audio" ? "video" : never);

/**
 * Prop values for a clip. Strings are literal text; pass an `Expr` for an expression. Each asset
 * prop is required: the name of its media, a declared asset it binds, or a forwarded read of an
 * asset prop of the same kind.
 */
export type ClipPropInputs<TProps extends PropDeclarations> = [keyof TProps] extends [never]
  ? Readonly<Record<string, never>>
  : {
      readonly [TName in Exclude<keyof TProps, AssetPropName<TProps>>]?: TProps[TName] extends {
        readonly type: infer TType extends ValuePropType;
      }
        ? PropValueByType[TType] | ParamExpr<PropValueByType[TType]>
        : never;
    } & {
      readonly [TName in AssetPropName<TProps>]: TProps[TName] extends AssetPropDeclaration<
        infer TKind
      >
        ? string | AssetRead<TKind> | AssetRef<string, PropAssetKind<TKind>>
        : never;
    };

/**
 * What a template whose `build` returns `TSource` outputs: either kind when `TSource` may be
 * either, so its clips fit neither kind of input.
 */
export type SourceOutput<TSource extends NodeSource<TemplateOutput>> = [TSource] extends [number]
  ? "unchecked"
  : [TSource] extends [NodeSource<"raster">]
    ? "raster"
    : [TSource] extends [NodeSource<"scene">]
      ? "scene"
      : TemplateOutput;

interface TemplateSettings<
  TAssets extends AssetRefRecord,
  TDefinitions extends readonly AnyCompositionDefinition[],
> {
  /** The template's key in `compositions`. */
  readonly name: string;
  /** The assets the template reads directly, which the root that registers it declares. */
  readonly assets?: TAssets;
  /** The definitions the template places, which register with it. */
  readonly compositions?: TDefinitions;
  /** Defaults to the size of the composition the template is placed in. */
  readonly render_settings?: Size;
  /**
   * Defaults to the timeline of the composition the template is placed in, and `fps` to its fps.
   * `duration_seconds` needs `fps`.
   */
  readonly timeline?: TemplateTimelineInput;
  /** Registered on the root together with this definition. */
  readonly functions?: readonly FunctionDefinition[];
  readonly audio?: AudioInput;
}

export interface CompositionDefinitionOptions<
  TProps extends PropDeclarations,
  TSource extends NodeSource<TemplateOutput> = NodeSource<"raster">,
  TAssets extends AssetRefRecord = AssetRefRecord,
  TDefinitions extends readonly AnyCompositionDefinition[] = readonly AnyCompositionDefinition[],
> extends TemplateSettings<TAssets, TDefinitions> {
  readonly props?: TProps;
  readonly root?: never;
  /** Returns the template's raster or scene, optionally adding nodes to its own graph. */
  readonly build: (composition: Composition, props: PropReads<TProps>) => TSource;
}

export interface RootDefinitionOptions<
  TProps extends PropDeclarations,
  TSource extends NodeSource<TemplateOutput> = NodeSource<"raster">,
  TAssets extends AssetRefRecord = AssetRefRecord,
  TDefinitions extends readonly AnyCompositionDefinition[] = readonly AnyCompositionDefinition[],
> extends TemplateSettings<TAssets, TDefinitions> {
  readonly props?: DefinedProps<TProps>;
  readonly root: Exclude<TSource, number>;
  readonly build?: never;
}

/** Where a clip plays its template. `start` and `duration` count the parent's frames. */
export type ClipOptions<TProps extends PropDeclarations> = Omit<
  NonNullable<NodeInput<"clip">["params"]>,
  "composition" | "props"
> & { readonly id?: number } & ([AssetPropName<TProps>] extends [never]
    ? { readonly props?: ClipPropInputs<TProps> }
    : { readonly props: ClipPropInputs<TProps> });

/** Where `place` plays a template's picture and sound: a clip's options and how its audio mixes. */
export type PlaceOptions<TProps extends PropDeclarations> = ClipOptions<TProps> & AudioMixOptions;

type PlaceArgs<TProps extends PropDeclarations> = [AssetPropName<TProps>] extends [never]
  ? [options?: PlaceOptions<TProps> | undefined]
  : [options: PlaceOptions<TProps>];

type Option<T, K extends PropertyKey> = K extends keyof T ? T[K] : undefined;

// Route extra keys through the non-generic overload so object literals still get typo checks.
type KnownOptions<TProps extends PropDeclarations, T> = keyof T extends keyof PlaceOptions<TProps>
  ? keyof Option<T, "props"> extends keyof TProps
    ? unknown
    : never
  : never;

type PlacementAudio<T> = T extends undefined
  ? CompositionAudioOptions
  : T extends { reverse: true } | { on_end: "ping_pong" }
    ? undefined
    : true extends Option<T, "reverse">
      ? CompositionAudioOptions | undefined
      : "ping_pong" extends Option<T, "on_end">
        ? CompositionAudioOptions | undefined
        : CompositionAudioOptions;

type PlacementTiming<TDuration> = TDuration extends undefined | -1
  ? PlayTiming<undefined>
  : -1 extends TDuration
    ? PlayTiming | PlayTiming<undefined>
    : PlayTiming;

/** A placed template. An open duration leaves its end, duration and progress undefined. */
export interface Placement<TOutput extends ClipOutput = "raster"> extends PlayTiming<
  Expr<number> | undefined
> {
  /** The silent clip node that shows the template's picture. */
  readonly visual: ClipValue<TOutput>;
  /** The template's audio clip, undefined for reverse or ping-pong playback. */
  readonly audio: CompositionAudioOptions | undefined;
}

type Placed<TOutput extends ClipOutput, T> = T extends unknown
  ? PlacementTiming<Option<T, "duration_frames">> & {
      readonly visual: ClipValue<TOutput>;
      readonly audio: PlacementAudio<T>;
    }
  : never;

/** A definition as `compositions` lists it, whatever its props and output. */
export interface AnyCompositionDefinition<TAssets extends AssetRefRecord = AssetRefRecord> {
  /** The template's key in `compositions`. */
  readonly name: string;
  readonly props: PropDeclarations;
  readonly template: CompositionTemplate;
  /** The assets the template and the definitions it lists read, by name. */
  readonly assets: TAssets;
  /** The definitions the template lists, by name. */
  readonly compositions: Readonly<Record<string, AnyCompositionDefinition>>;
}

export interface CompositionDefinition<
  TProps extends PropDeclarations = PropDeclarations,
  TOutput extends ClipOutput = "raster",
  TAssets extends AssetRefRecord = AssetRefRecord,
> extends AnyCompositionDefinition<TAssets> {
  readonly props: TProps;
  /**
   * A `clip` node playing the template, which outputs what the template does. The composition or
   * definition it is added to must list this definition in `compositions`. A template with asset
   * props needs the options that bind them.
   */
  readonly clip: (
    ...options: [AssetPropName<TProps>] extends [never]
      ? [options?: ClipOptions<TProps>]
      : [options: ClipOptions<TProps>]
  ) => ClipValue<TOutput>;
  /**
   * Place the template's picture and, for forward playback, its sound.
   * `clip(options)` is `place(options).visual`.
   */
  readonly place: {
    <const TArgs extends PlaceArgs<TProps>>(
      ...options: TArgs & KnownOptions<TProps, TArgs[0]>
    ): Placed<TOutput, TArgs[0]>;
    (...options: PlaceArgs<TProps>): Placement<TOutput>;
  };
}

type Intersection<T> = (T extends unknown ? (value: T) => void : never) extends (
  value: infer TAll,
) => void
  ? TAll
  : never;

/** The assets of every definition in `TDefinitions`, by name. */
export type DefinitionAssets<TDefinitions extends readonly AnyCompositionDefinition[]> =
  Intersection<TDefinitions[number]["assets"]> extends infer TAssets extends AssetRefRecord
    ? TAssets
    : Record<never, never>;
