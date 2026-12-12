import type {
  AssetKind,
  AssetRefRecord,
  ClipProps,
  Color,
  CompositionTemplate,
  Timeline,
  Vec2,
  Vec3,
} from "@lumiscia/lumen-types";

import {
  clipDefinition,
  recordDefinition,
  registry,
  templateComposition,
  templateJSON,
  timelineJSON,
  unionAssets,
} from "./composition.js";
import { isAssetRef } from "./assets.js";
import { assetAlias } from "./asset-params.js";
import { grouped } from "./expression-core.js";
import { literal } from "./expression.js";
import { quote } from "./quote.js";
import type { Expr, Value } from "./expression.js";
import type {
  AnyCompositionDefinition,
  AssetPropDeclaration,
  AssetPropKind,
  ClipOptions,
  ClipValue,
  CompositionDefinition,
  CompositionDefinitionOptions,
  DefinitionAssets,
  NodeInput,
  NodeSource,
  PropDeclaration,
  PropDeclarations,
  PropReads,
  PropType,
  RootDefinitionOptions,
  SourceOutput,
  TemplateOutput,
} from "./types.js";

/**
 * Reads a template prop by name, as `prop('title')`. `prop.string(..)`, `prop.number(..)`,
 * `prop.color(..)`, `prop.vec2(..)` and `prop.vec3(..)` declare props for `defineComposition`,
 * with an optional default. `prop.asset(kind)` declares the name of a media file of that kind,
 * which the template's media sources read; it has no default, so every clip binds it.
 */
export const prop = Object.assign((name: string): Expr => readProp(name), {
  string: (defaultValue?: string) => declaration("string", defaultValue),
  number: (defaultValue?: number) => declaration("number", defaultValue),
  color: (defaultValue?: Color) => declaration("color", defaultValue),
  vec2: (defaultValue?: Vec2) => declaration("vec2", defaultValue),
  vec3: (defaultValue?: Vec3) => declaration("vec3", defaultValue),
  asset: <TKind extends AssetPropKind>(kind: TKind): AssetPropDeclaration<TKind> => ({
    type: "asset",
    kind,
  }),
});

function readProp<T extends Value = Value>(name: string): Expr<T> {
  return grouped<T>(`prop(${quote(name)})`);
}

function declaration<TType extends PropType>(
  type: TType,
  defaultValue: PropDeclaration<TType>["default"],
): PropDeclaration<TType> {
  return (
    defaultValue === undefined ? { type } : { type, default: defaultValue }
  ) as PropDeclaration<TType>;
}

const declarations = Symbol("declarations");

export type DefinedProps<TProps extends PropDeclarations> = PropReads<TProps> & {
  readonly [declarations]: TProps;
};

/** Typed reads for a template's root and the declarations to register with it. */
export function defineProps<TProps extends PropDeclarations>(props: TProps): DefinedProps<TProps> {
  const reads = Object.fromEntries(
    Object.keys(props).map((name) => [name, readProp(name)]),
  ) as PropReads<TProps>;
  return Object.assign(reads, { [declarations]: props });
}

/**
 * Define a raster or scene once. Each clip supplies its own timing and prop values. A clip in the
 * template may place only the definitions `compositions` lists.
 */
export function defineComposition<
  TProps extends PropDeclarations = Record<never, never>,
  TSource extends NodeSource<TemplateOutput> = NodeSource<"raster">,
  TAssets extends AssetRefRecord = Record<never, never>,
  const TDefinitions extends readonly AnyCompositionDefinition[] = readonly [],
>(
  options: RootDefinitionOptions<TProps, TSource, TAssets, TDefinitions>,
): CompositionDefinition<TProps, SourceOutput<TSource>, TAssets & DefinitionAssets<TDefinitions>>;
export function defineComposition<
  TProps extends PropDeclarations = Record<never, never>,
  TSource extends NodeSource<TemplateOutput> = NodeSource<"raster">,
  TAssets extends AssetRefRecord = Record<never, never>,
  const TDefinitions extends readonly AnyCompositionDefinition[] = readonly [],
>(
  options: CompositionDefinitionOptions<TProps, TSource, TAssets, TDefinitions>,
): CompositionDefinition<TProps, SourceOutput<TSource>, TAssets & DefinitionAssets<TDefinitions>>;
export function defineComposition<
  TProps extends PropDeclarations,
  TSource extends NodeSource<TemplateOutput>,
  TAssets extends AssetRefRecord,
  const TDefinitions extends readonly AnyCompositionDefinition[],
>(
  options:
    | CompositionDefinitionOptions<TProps, TSource, TAssets, TDefinitions>
    | RootDefinitionOptions<TProps, TSource, TAssets, TDefinitions>,
): CompositionDefinition<TProps, SourceOutput<TSource>, TAssets & DefinitionAssets<TDefinitions>> {
  const { name, compositions = [] } = options;
  const label = `\`timeline\` of composition \`${name}\``;
  const duration = options.timeline?.duration_frames ?? options.timeline?.duration_seconds;
  if (duration !== undefined && typeof duration !== "number") {
    throw new TypeError(
      `The ${label} takes its duration as a number; a template's duration cannot be an expression.`,
    );
  }
  const timeline =
    options.timeline === undefined ? undefined : timelineJSON(options.timeline, label);
  if (timeline !== undefined && timeline.duration_frames === undefined) {
    throw new TypeError(`The ${label} needs \`duration_frames\` or \`duration_seconds\`.`);
  }
  const size = options.render_settings;
  registry(compositions, [name]);
  const assets = unionAssets(options.assets, compositions, `\`${name}\``);

  if ((options.root === undefined) === (options.build === undefined)) {
    throw new TypeError("A template takes exactly one of `root` and `build`.");
  }
  const composition = templateComposition(name, compositions);
  let props: PropDeclarations;
  let root: TSource;
  if (options.build !== undefined) {
    props = options.props ?? {};
    root = options.build(composition, defineProps(props) as PropReads<TProps>);
  } else {
    if (typeof options.root === "number")
      throw new TypeError("A template root needs a node, not an id.");
    if (options.props && !(declarations in options.props)) {
      throw new TypeError("Pass props from `defineProps` with a template root.");
    }
    props = options.props?.[declarations] ?? {};
    root = options.root;
  }
  for (const clip of options.audio ?? []) composition.addAudio(clip);
  // A template's `media_output` may read a scene too.
  composition.addOutput(root as NodeSource<"raster">);

  const { audio, connections, nodes } = templateJSON(composition);
  const assetProps = Object.keys(props).filter((prop) => props[prop]?.type === "asset");
  const template: CompositionTemplate = {
    ...(size === undefined ? {} : { render_settings: { height: size.height, width: size.width } }),
    ...(timeline === undefined ? {} : { timeline: timeline as Timeline }),
    ...(Object.keys(props).length === 0 ? {} : { props }),
    ...(audio === undefined ? {} : { audio }),
    nodes,
    connections,
  };
  const clip = ({ id, props: values, ...timing }: ClipOptions<PropDeclarations> = {}) => {
    const bound = (values ?? {}) as Readonly<Record<string, unknown>>;
    const unbound = assetProps.find((prop) => bound[prop] === undefined || bound[prop] === "");
    if (unbound !== undefined) {
      throw new Error(
        `Asset prop \`${unbound}\` of \`${name}\` is not set; bind it to a media name or forward an asset prop.`,
      );
    }
    const node: NodeInput<"clip"> = {
      ...(id === undefined ? {} : { id }),
      type: "clip",
      params: {
        composition: name,
        ...timing,
        ...(values === undefined ? {} : { props: literalProps(values, props) }),
      },
    };
    // Non-enumerable, so it never reaches the JSON.
    Object.defineProperty(node, clipDefinition, { value: definition });
    return node as ClipValue;
  };
  const definition = Object.freeze({
    name,
    props,
    template,
    assets,
    compositions: Object.freeze(
      Object.fromEntries(compositions.map((listed) => [listed.name, listed])),
    ),
    clip,
  }) as unknown as CompositionDefinition<
    TProps,
    SourceOutput<TSource>,
    TAssets & DefinitionAssets<TDefinitions>
  >;
  recordDefinition(definition, composition);
  return definition;
}

/** Text starting with `=` is escaped as `==`. `addNode` lowers the expressions. */
function literalProps(values: object, props: PropDeclarations): ClipProps {
  return Object.fromEntries(
    Object.entries(values).map(([name, value]: [string, unknown]) => {
      if (isAssetRef(value)) {
        const prop = props[name];
        if (prop?.type !== "asset") throw new TypeError(`Prop ${name} does not take an asset.`);
        const kinds: readonly AssetKind[] =
          prop.kind === "audio" ? ["audio", "video"] : [prop.kind];
        return [name, assetAlias(value, kinds, `Prop ${name}`)];
      }
      return [name, typeof value === "string" ? literal(value) : value];
    }),
  ) as ClipProps;
}
