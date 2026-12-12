import {
  lumenSchemaVersion,
  type AssetRefRecord,
  type CompositionNode,
  type CompositionTemplate,
  type Connection,
  type ExpressionString,
  type LumenComposition,
  type NodeInputPortName,
  type NodeKind,
} from "@lumiscia/lumen-types";

import { assetAlias, lowerAssetParams } from "./asset-params.js";
import { isAssetRef } from "./assets.js";
import { nodesRead, resolve } from "./expression-core.js";
import { Expr, literal, round, type FunctionDefinition } from "./expression.js";
import { literalOf } from "./literal.js";
import { isNodeOutput, withAccessors } from "./output.js";
import type {
  AudioClipOptions,
  AudioTrackOptions,
  ClipValue,
  ClipReferenceTo,
  CompositionOptions,
  ConnectOptions,
  ConnectSource,
  InputKind,
  MatteNamesOf,
  MatteSource,
  NodeInput,
  NodeReference,
  NodeSource,
  RenderSettingsInput,
  TimelineInput,
  TimeRemapReferenceTo,
  TimeRemapValue,
  WithMattes,
  WithOuts,
} from "./types.js";

const defaultRenderSettings = {
  height: 1080,
  width: 1920,
} satisfies LumenComposition["render_settings"];

const defaultAudioTrackId = "main";

const defaultTimeline = {
  duration_frames: 1,
  fps: 30,
} satisfies LumenComposition["timeline"];

/** A named shader's source, which the composition's `shaders` holds. */
export interface ShaderDefinition {
  readonly name: string;
  readonly source: string;
}

/**
 * A template with the nested templates, functions and shaders its `build` needed, as of its
 * definition.
 */
export interface ClipTemplate {
  readonly name: string;
  readonly template: CompositionTemplate;
  readonly compositions: readonly ClipTemplate[];
  readonly functions: readonly FunctionDefinition[];
  readonly shaders: readonly ShaderDefinition[];
}

/** The template a clip node input plays, which `addNode` registers. Spreading the input keeps it. */
export const clipTemplate = Symbol("clipTemplate");

/** The shader a `wgsl_shader` node input names, which `addNode` registers. Spreading keeps it. */
export const shaderDefinition = Symbol("shaderDefinition");

const shaderReference = "shader:";

/** The composition each node handle belongs to. */
const owners = new WeakMap<object, Composition>();

let dependenciesOf: (
  composition: Composition,
) => Pick<ClipTemplate, "compositions" | "functions" | "shaders">;

let serializeTemplate: (composition: Composition) => LumenComposition;

/**
 * The JSON of the composition a template's `build` filled. A shader it names may be one only its
 * root registers, which the root's `toJSON` checks.
 */
export function templateJSON(composition: Composition): LumenComposition {
  return serializeTemplate(composition);
}

/**
 * Every node or node value `node` reads: through its ports in port order, then through its
 * params' expressions in param order.
 */
function readsOf(node: NodeInput): NodeSource[] {
  const inputs = (node.inputs ?? {}) as Readonly<
    Record<string, NodeSource | readonly NodeSource[]>
  >;
  const reads = Object.values(inputs).flat().map(sourceNode);
  // Params are plain data, so a stack of the objects and arrays still to look in finds every
  // expression in them.
  const pending: unknown[] = [node.params];
  while (pending.length > 0) {
    const value = pending.pop();
    if (value instanceof Expr) {
      reads.push(...(nodesRead(value) as NodeSource[]));
      continue;
    }
    const members = Array.isArray(value) ? value : isPlainObject(value) ? Object.values(value) : [];
    for (let index = members.length - 1; index >= 0; index -= 1) {
      pending.push(members[index]);
    }
  }
  return reads;
}

/** The node `source` reads, whichever of its outputs that is. */
function sourceNode(source: NodeSource): NodeSource {
  return isNodeOutput(source) ? (source.node as NodeSource) : source;
}

/**
 * The `from_port` of a connection reading `source`, which the default `output` needs none of,
 * and the `matte` of one reading a matte by name.
 */
function fromPort(source: NodeSource): Pick<Connection, "from_port" | "matte"> {
  if (!isNodeOutput(source) || source.output === "output") {
    return {};
  }
  return source.matte === undefined
    ? { from_port: source.output }
    : { from_port: source.output, matte: source.matte };
}

/** Captures what `composition`, a template's built nodes, has registered so far. */
export function captureClipTemplate(
  name: string,
  template: CompositionTemplate,
  composition: Composition,
): ClipTemplate {
  return { name, template, ...dependenciesOf(composition) };
}

export class Composition<Assets extends AssetRefRecord = AssetRefRecord> {
  /** The assets `assets` declared, by alias, which the JSON declares in its `assets`. */
  readonly assets: Assets;
  readonly #compositions = new Map<string, ClipTemplate>();
  readonly #connections: Connection[] = [];
  readonly #functions = new Map<string, FunctionDefinition>();
  readonly #nodeIds = new Set<number>();
  readonly #nodes: CompositionNode[] = [];
  /** Shader sources by name. */
  readonly #shaders = new Map<string, string>();
  /** The node each node value became. */
  readonly #values = new WeakMap<object, CompositionNode>();
  #nextNodeId = 0;
  #audio: LumenComposition["audio"];
  #blendSpace: LumenComposition["blend_space"];
  #metadata: LumenComposition["metadata"] | undefined;
  #renderSettings: LumenComposition["render_settings"];
  #timeline: LumenComposition["timeline"];

  static {
    dependenciesOf = (composition) => ({
      compositions: [...composition.#compositions.values()],
      functions: [...composition.#functions.values()],
      shaders: [...composition.#shaders].map(([name, source]) => ({ name, source })),
    });
    serializeTemplate = (composition) => composition.#serialize();
  }

  constructor(options: CompositionOptions<Assets> = {}) {
    this.assets = declaredAssets(options.assets) as Assets;
    this.#audio = options.audio && {
      ...options.audio,
      clips: options.audio.clips.map((clip) => ({ ...clip })),
      tracks: options.audio.tracks.map((track) => ({ ...track })),
    };
    this.#blendSpace = options.blendSpace;
    this.#metadata = options.metadata;
    this.#renderSettings = renderSettings(options.renderSettings);
    this.#timeline = timeline(options.timeline);
  }

  /**
   * Adds a node. `inputs` connects nodes to its ports in order, as `connect` would after it; a
   * variadic port such as `layers` takes an array. An input may be a node value, added before
   * this node and after the values it reads in turn. A value read by several inputs is one node.
   * `node` itself is always added, so adding the same object twice makes two nodes. A spread copy
   * of a node value, such as `{ ...render, params }`, is a new node description without outputs of
   * its own: read its outputs from the node `addNode` returns for it. A clip
   * returns a reference that outputs what its template does. A reference has the `out` of a node
   * value of its kind, and a `render_3d`'s has the `mattes` its `mattes` param lists.
   */
  addNode<TClip extends ClipValue>(node: TClip): CompositionNode<"clip"> & ClipReferenceTo<TClip>;
  addNode<TRemap extends TimeRemapValue>(
    node: TRemap,
  ): WithOuts<"time_remap", CompositionNode<"time_remap">> & TimeRemapReferenceTo<TRemap>;
  addNode<const TNode extends NodeInput<"render_3d"> & { readonly type: "render_3d" }>(
    node: TNode,
  ): WithMattes<MatteNamesOf<TNode>, WithOuts<"render_3d", CompositionNode<"render_3d">>>;
  addNode<TKind extends NodeKind>(
    node: NodeInput<TKind> & { readonly type: TKind },
  ): TKind extends NodeKind ? WithOuts<TKind, CompositionNode<TKind>> : never;
  addNode(node: NodeInput & { readonly type: NodeKind }): CompositionNode {
    const nodes = this.#nodes.length;
    const connections = this.#connections.length;
    const nextNodeId = this.#nextNodeId;
    const compositions = this.#compositions.size;
    const functions = this.#functions.size;
    const shaders = this.#shaders.size;
    try {
      return this.#add(node);
    } catch (error) {
      // A failed addition leaves the composition as it was, nested values included.
      for (const added of this.#nodes.splice(nodes)) {
        this.#nodeIds.delete(added.id);
        owners.delete(added);
      }
      this.#connections.length = connections;
      this.#nextNodeId = nextNodeId;
      for (const name of [...this.#compositions.keys()].slice(compositions)) {
        this.#compositions.delete(name);
      }
      for (const name of [...this.#functions.keys()].slice(functions)) {
        this.#functions.delete(name);
      }
      for (const name of [...this.#shaders.keys()].slice(shaders)) {
        this.#shaders.delete(name);
      }
      throw error;
    }
  }

  /** Adds a `media_output` that shows `source`, a node or a node value. */
  addOutput(source: NodeSource<"raster">): this {
    this.addNode({ type: "media_output", inputs: { source } });
    return this;
  }

  /**
   * Adds `root` after the node values it reads, each of those once however many inputs read it.
   * `root` itself is always a new node.
   */
  #add(root: NodeInput): CompositionNode {
    const reserved = this.#explicitIds(root);
    // Values whose inputs are being added. Meeting one again means it reads itself.
    const reading = new Set<NodeInput>();
    const stack: { readonly node: NodeInput; expanded: boolean }[] = [
      { node: root, expanded: false },
    ];
    let added: CompositionNode | undefined;
    for (let top = stack.at(-1); top !== undefined; top = stack.at(-1)) {
      const { node } = top;
      if (top.expanded) {
        stack.pop();
        reading.delete(node);
        added = this.#addResolved(node, node !== root, reserved);
        continue;
      }
      if (node !== root && this.#valueNode(node) !== undefined) {
        stack.pop();
        continue;
      }
      if (reading.has(node)) {
        throw new Error(
          `A \`${node.type}\` node value reads itself through its inputs or expressions.`,
        );
      }
      reading.add(node);
      top.expanded = true;
      const values = readsOf(node).filter((source) => this.#isValue(source));
      for (const value of values.reverse()) {
        stack.push({ node: value as NodeInput, expanded: false });
      }
    }
    return added as CompositionNode;
  }

  /** The explicit ids of `root` and of the node values it reads that are yet to be added. */
  #explicitIds(root: NodeInput): Set<number> {
    const ids = new Set<number>();
    const seen = new Set<NodeInput>();
    const pending = [root];
    for (let node = pending.pop(); node !== undefined; node = pending.pop()) {
      if (seen.has(node) || (node !== root && this.#valueNode(node) !== undefined)) {
        continue;
      }
      seen.add(node);
      if (node.id !== undefined) {
        ids.add(node.id);
      }
      for (const source of readsOf(node)) {
        if (this.#isValue(source)) {
          pending.push(source as NodeInput);
        }
      }
    }
    return ids;
  }

  /**
   * Adds `node`, whose node values have all been added; `asInput` when another node reads it. An
   * automatic id skips the `reserved` ids that nodes of the same addition ask for.
   */
  #addResolved(node: NodeInput, asInput: boolean, reserved: ReadonlySet<number>): CompositionNode {
    const {
      [clipTemplate]: template,
      [shaderDefinition]: shader,
      inputs,
      ...input
    } = node as NodeInput & {
      readonly [clipTemplate]?: ClipTemplate;
      readonly [shaderDefinition]?: ShaderDefinition;
    };
    const sources = Object.entries(
      (inputs ?? {}) as Readonly<Record<string, NodeSource | readonly NodeSource[]>>,
    ).map(([toPort, from]) => ({
      toPort,
      fromNodes: [from].flat().map((source) => ({
        from_node: this.#sourceId(sourceNode(source)),
        ...fromPort(source),
      })),
    }));

    const id = input.id ?? this.#nextFreeNodeId(reserved);
    if (this.#nodeIds.has(id)) {
      throw new Error(
        asInput
          ? `Node \`${id}\` already exists. The input ${written(node)} would add another, as an object this composition's \`addNode\` did not return is a node value, which adds a node. To read node \`${id}\`, pass the node \`addNode\` returned or the bare id \`${id}\`.`
          : `Node \`${id}\` already exists.`,
      );
    }
    const addTemplate = template === undefined ? undefined : this.#planTemplate(template);
    if (shader !== undefined) {
      this.#addShader(shader);
    }
    const nextNode = withAccessors({
      ...input,
      id,
      ...(input.params === undefined
        ? {}
        : { params: this.#lower(lowerAssetParams(input.type, input.params)) }),
    } as CompositionNode);

    // Everything that can throw is above, so a failed addition adds nothing for this node.
    addTemplate?.();
    this.#nodeIds.add(id);
    if (input.id === undefined) {
      this.#nextNodeId = id + 1;
    }
    this.#nodes.push(nextNode);
    owners.set(nextNode, this);
    if (this.#valueNode(node) === undefined) {
      this.#values.set(node, nextNode);
    }
    for (const { toPort, fromNodes } of sources) {
      for (const fromNode of fromNodes) {
        this.#connections.push({ ...fromNode, to_node: id, to_port: toPort });
      }
    }
    return nextNode;
  }

  /** The node of this composition that the node value `value` became. */
  #valueNode(value: NodeInput): CompositionNode | undefined {
    const node = this.#values.get(value);
    return node !== undefined && owners.get(node) === this ? node : undefined;
  }

  /** Whether `source` is a node value rather than an id, a node of a composition or an output. */
  #isValue(source: NodeSource): boolean {
    return (
      typeof source !== "number" && !owners.has(source) && "type" in source && !isNodeOutput(source)
    );
  }

  /** The id of a node of this composition, or of the node an added node value became. */
  #sourceId(source: NodeSource): number {
    if (!this.#isValue(source)) {
      return this.#ownedNodeId(source as NodeReference);
    }
    const node = this.#valueNode(source as NodeInput);
    if (node === undefined) {
      throw new Error(
        `A \`${(source as NodeInput).type}\` node value is read before it is added to this composition.`,
      );
    }
    return node.id;
  }

  /**
   * Checks that `template` fits, registers its shaders and returns the function that registers
   * its compositions and functions.
   */
  #planTemplate(template: ClipTemplate): () => void {
    const added = new Map<string, ClipTemplate>();
    for (const next of [template, ...template.compositions]) {
      const existing = this.#compositions.get(next.name) ?? added.get(next.name);
      if (existing === next) {
        continue;
      }
      if (existing !== undefined) {
        throw new Error(`Composition \`${next.name}\` already exists.`);
      }
      added.set(next.name, next);
    }
    const functions = template.functions.filter((definition) => this.#isNewFunction(definition));
    for (const shader of template.shaders) {
      this.#addShader(shader);
    }

    return () => {
      for (const [name, next] of added) {
        this.#compositions.set(name, next);
      }
      for (const definition of functions) {
        this.#functions.set(functionName(definition), definition);
      }
    };
  }

  /**
   * Registers `shader`. A different source by a name already registered throws. `addNode` removes
   * the shaders a failed addition registered.
   */
  #addShader({ name, source }: ShaderDefinition): void {
    const existing = this.#shaders.get(name);
    if (existing !== undefined && existing !== source) {
      throw new Error(`Shader \`${name}\` already exists with another source.`);
    }
    this.#shaders.set(name, source);
  }

  #nextFreeNodeId(reserved: ReadonlySet<number>): number {
    let id = this.#nextNodeId;
    while (this.#nodeIds.has(id) || reserved.has(id)) {
      id += 1;
    }
    return id;
  }

  /**
   * The id an expression reads `node` by: a node of this composition, or the one an added node
   * value became.
   */
  #readId = (node: object): number => this.#sourceId(node as NodeSource);

  /**
   * `value` with every `Expr` in its plain objects and arrays turned into its `=...` string, or
   * into the literal a `vec2(..)` or `vec3(..)` of plain numbers stands for.
   */
  #lower(value: unknown): unknown {
    if (isAssetRef(value)) {
      throw new TypeError(`Asset "${value.name}" is in a param that doesn't read assets.`);
    }
    if (value instanceof Expr) {
      return literalOf(value) ?? resolve(value, this.#readId);
    }
    if (Array.isArray(value)) {
      return value.map((entry) => this.#lower(entry));
    }
    if (isPlainObject(value)) {
      return Object.fromEntries(
        Object.entries(value).map(([key, entry]) => [key, this.#lower(entry)]),
      );
    }
    return value;
  }

  /** A gain may read nodes of this composition, and node values it has added. */
  #audioGain(gain: number | Expr<number>): number | ExpressionString {
    return gain instanceof Expr ? resolve(gain, this.#readId) : gain;
  }

  /** A node handle must come from this composition. Ids are the engine's to check. */
  #ownedNodeId(node: number | { readonly id: number }): number {
    if (typeof node !== "number" && owners.get(node) !== this) {
      throw new Error(
        `${written(node)} is not a node of this composition. Pass the node its \`addNode\` returned, or the bare id \`${node.id}\`.`,
      );
    }
    return nodeId(node);
  }

  /** Adds a function from `fn` to the composition's `functions`. */
  addFunction(definition: FunctionDefinition): this {
    if (this.#isNewFunction(definition)) {
      this.#functions.set(functionName(definition), definition);
    }
    return this;
  }

  /** Whether `definition` is yet to be added. A different function by the same name throws. */
  #isNewFunction(definition: FunctionDefinition): boolean {
    const name = functionName(definition);
    const existing = this.#functions.get(name);
    if (existing !== undefined && existing !== definition) {
      throw new Error(`Function \`${name}\` already exists.`);
    }
    return existing === undefined;
  }

  /**
   * Connects `from`, a node of this composition or one of its outputs or those of a node value
   * added to it, to a port of `to`.
   */
  connect<
    TKind extends NodeKind,
    TPort extends NodeInputPortName<TKind> = NodeInputPortName<TKind>,
  >(
    from:
      | ConnectSource<InputKind<NoInfer<TKind>, NoInfer<TPort>>>
      | MatteSource<NoInfer<TKind>, NoInfer<TPort>>,
    to: number | { readonly id: number; readonly type?: TKind },
    options: ConnectOptions<NoInfer<TKind>, TPort>,
  ): this {
    const source = from as ConnectSource;
    this.#connections.push({
      from_node: this.#sourceId(sourceNode(source)),
      ...fromPort(source),
      to_node: this.#ownedNodeId(to),
      to_port: options.toPort,
    });
    return this;
  }

  /**
   * Adds an audio clip, with times in seconds. A `trackId` that isn't declared becomes a plain
   * track, so declare a track with `addAudioTrack` first to mute it or set its gain.
   */
  addAudio(options: AudioClipOptions): this {
    const {
      source,
      startSeconds,
      durationSeconds,
      offsetSeconds,
      gain,
      fadeOutSeconds,
      fadeInCurve,
      fadeOutCurve,
      crossfadeSeconds,
      speed,
      reverse,
      loopSeconds,
      pan,
      id,
      name,
    } = options;
    const trackId = options.trackId ?? defaultAudioTrackId;
    const audio = this.#audio ?? { clips: [], tracks: [] };
    let clips = audio.clips;
    let fadeInSeconds = options.fadeInSeconds;
    if (crossfadeSeconds !== undefined) {
      if (fadeInSeconds !== undefined) {
        throw new Error("An audio clip takes `crossfadeSeconds` or `fadeInSeconds`, not both.");
      }
      const previous = clips.map((clip) => clip.track_id).lastIndexOf(trackId);
      if (previous === -1) {
        throw new Error(
          `An audio clip crossfades from the clip added before it on track \`${trackId}\`, which has none.`,
        );
      }
      fadeInSeconds = crossfadeSeconds;
      clips = clips.map((clip, index) =>
        index === previous
          ? {
              ...clip,
              fade_out_ms: milliseconds(crossfadeSeconds),
              ...(fadeInCurve === undefined ? {} : { fade_out_curve: fadeInCurve }),
            }
          : clip,
      );
    }
    const taken = new Set(audio.clips.map((clip) => clip.id));
    let number = audio.clips.filter((clip) => clip.track_id === trackId).length + 1;
    while (taken.has(`${trackId}-clip-${number}`)) {
      number += 1;
    }
    this.#audio = {
      ...audio,
      clips: [
        ...clips,
        {
          duration_ms:
            durationSeconds instanceof Expr
              ? round(durationSeconds.mul(1000)).toString()
              : milliseconds(durationSeconds),
          ...(fadeInSeconds === undefined ? {} : { fade_in_ms: milliseconds(fadeInSeconds) }),
          ...(fadeInCurve === undefined ? {} : { fade_in_curve: fadeInCurve }),
          ...(fadeOutSeconds === undefined ? {} : { fade_out_ms: milliseconds(fadeOutSeconds) }),
          ...(fadeOutCurve === undefined ? {} : { fade_out_curve: fadeOutCurve }),
          id: id ?? `${trackId}-clip-${number}`,
          ...(loopSeconds === undefined ? {} : { loop_ms: milliseconds(loopSeconds) }),
          ...(pan === undefined ? {} : { pan }),
          ...(reverse === undefined ? {} : { reverse }),
          ...(name === undefined ? {} : { name }),
          source_id: isAssetRef(source)
            ? assetAlias(source, ["audio", "video"], "An audio clip")
            : typeof source === "string"
              ? literal(source)
              : source.toString(),
          ...(offsetSeconds === undefined ? {} : { source_start_ms: milliseconds(offsetSeconds) }),
          ...(speed === undefined ? {} : { speed }),
          start_ms: milliseconds(startSeconds),
          track_id: trackId,
          ...(gain === undefined ? {} : { gain: this.#audioGain(gain) }),
        },
      ],
      tracks: audio.tracks.some((track) => track.id === trackId)
        ? audio.tracks
        : [...audio.tracks, { id: trackId }],
    };
    return this;
  }

  /** Declares an audio track with its name, mute, solo and gain. */
  addAudioTrack(options: AudioTrackOptions): this {
    const { id, name, muted, solo, gain } = options;
    const audio = this.#audio ?? { clips: [], tracks: [] };
    if (audio.tracks.some((track) => track.id === id)) {
      throw new Error(`Audio track \`${id}\` already exists.`);
    }

    this.#audio = {
      ...audio,
      tracks: [
        ...audio.tracks,
        {
          id,
          ...(muted === undefined ? {} : { muted }),
          ...(name === undefined ? {} : { name }),
          ...(solo === undefined ? {} : { solo }),
          ...(gain === undefined ? {} : { gain: this.#audioGain(gain) }),
        },
      ],
    };
    return this;
  }

  /**
   * The composition's JSON, declaring the assets `assets` holds. Throws when a `wgsl_shader` names
   * a shader that no node added defines.
   */
  toJSON(): LumenComposition {
    const graphs = [this.#nodes, ...[...this.#compositions.values()].map((t) => t.template.nodes)];
    for (const node of graphs.flat()) {
      const shader = node.type === "wgsl_shader" ? node.params?.shader : undefined;
      const name =
        typeof shader === "string" && shader.startsWith(shaderReference)
          ? shader.slice(shaderReference.length)
          : undefined;
      if (name !== undefined && !this.#shaders.has(name)) {
        throw new Error(
          `Node \`${node.id}\` uses shader \`${name}\`, which no \`wgslShader({ name })\` node added defines.`,
        );
      }
    }
    const assets = Object.values(this.assets).map((ref) => [ref.name, ref.kind]);
    const json = this.#serialize();
    return JSON.parse(
      JSON.stringify(assets.length > 0 ? { assets: Object.fromEntries(assets), ...json } : json),
    ) as LumenComposition;
  }

  #serialize(): LumenComposition {
    return {
      ...(this.#compositions.size > 0
        ? {
            compositions: Object.fromEntries(
              [...this.#compositions.values()].map(({ name, template }) => [name, template]),
            ),
          }
        : {}),
      connections: [...this.#connections],
      lumenSchemaVersion,
      ...(this.#functions.size > 0
        ? {
            functions: Object.fromEntries(
              [...this.#functions.values()].map(({ signature, body }) => [signature, body]),
            ),
          }
        : {}),
      nodes: [...this.#nodes],
      render_settings: this.#renderSettings,
      ...(this.#blendSpace !== undefined ? { blend_space: this.#blendSpace } : {}),
      ...(this.#shaders.size > 0 ? { shaders: Object.fromEntries(this.#shaders) } : {}),
      timeline: this.#timeline,
      ...(this.#audio !== undefined ? { audio: this.#audio } : {}),
      ...(this.#metadata !== undefined ? { metadata: this.#metadata } : {}),
    };
  }
}

/** A frozen copy of `assets`, each entry a reference under its own alias. */
function declaredAssets(assets: AssetRefRecord | undefined): AssetRefRecord {
  const declared: Record<string, AssetRefRecord[string]> = Object.create(null);
  for (const [key, ref] of Object.entries(assets ?? {})) {
    if (!isAssetRef(ref)) {
      throw new TypeError(`\`assets.${key}\` must be a reference from \`defineAssets\`.`);
    }
    if (ref.name !== key) {
      throw new TypeError(
        `\`assets.${key}\` is the asset "${ref.name}"; declare it under its own name.`,
      );
    }
    declared[key] = ref;
  }
  return Object.freeze(declared);
}

function isPlainObject(value: unknown): value is object {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const prototype = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

/** A node reference as an error shows it, as `{ id: 0, type: "background" }`. */
function written(node: { readonly id?: number; readonly type?: string }): string {
  const type = node.type === undefined ? "" : `, type: "${node.type}"`;
  return `\`{ id: ${node.id}${type} }\``;
}

function nodeId(node: number | { readonly id: number }): number {
  return typeof node === "number" ? node : node.id;
}

function renderSettings(
  input: RenderSettingsInput | undefined,
): LumenComposition["render_settings"] {
  return {
    ...defaultRenderSettings,
    ...input,
  };
}

/**
 * How far past a whole frame `durationSeconds * fps` may land and still be that frame. Float
 * rounding misses by far less, as 0.14 s at 50 fps comes to 7.000000000000001, and no real
 * duration is meant to end this close past a frame. The engine uses the same tolerance.
 */
const frameSnap = 1e-9;

/**
 * The rate the engine plays `fps` at: the exact `n / 1001` of an NTSC rate such as 29.97, which
 * one within 1.5 millionths of it stands for, or `fps` as it is.
 */
function exactRate(fps: number): number {
  if (Number.isInteger(fps)) {
    return fps;
  }
  const ntsc = (Math.round(fps * 1.001) * 1000) / 1001;
  return Math.abs(fps - ntsc) <= ntsc * 1.5e-6 ? ntsc : fps;
}

function timeline(input: TimelineInput = {}): LumenComposition["timeline"] {
  if ("duration_frames" in input) {
    throw new TypeError("Pass `durationFrames` in `timeline`, not `duration_frames`.");
  }
  const { durationFrames, durationSeconds, duration, fps = defaultTimeline.fps, ...rest } = input;
  const unknown = Object.entries(rest).find(([, value]) => value !== undefined)?.[0];
  if (unknown !== undefined) {
    throw new TypeError(
      `\`timeline\` takes \`durationFrames\`, \`durationSeconds\` and \`fps\`, not \`${unknown}\`.`,
    );
  }
  if (durationFrames !== undefined && durationSeconds !== undefined) {
    throw new TypeError(
      "Pass either `durationFrames` or `durationSeconds` in `timeline`, not both.",
    );
  }
  if (!isFrameRate(fps)) {
    throw new TypeError(`\`fps\` in \`timeline\` must be ${frameRates}, got ${fps}.`);
  }
  if (duration !== undefined) {
    if (
      !(duration instanceof Expr) ||
      durationFrames !== undefined ||
      durationSeconds !== undefined
    ) {
      throw new TypeError("Pass duration as a frame expression on its own.");
    }
    return { duration_frames: duration.toString(), fps };
  }
  const frames =
    durationSeconds === undefined
      ? (durationFrames ?? defaultTimeline.duration_frames)
      : Math.ceil(durationSeconds * exactRate(fps) - frameSnap);
  if (!isFrameCount(frames)) {
    throw new TypeError(
      durationSeconds === undefined
        ? `\`durationFrames\` in \`timeline\` must be ${frameCounts}, got ${frames}.`
        : `\`durationSeconds\` in \`timeline\` must come to ${frameCounts} at ${fps} fps, got ${durationSeconds} seconds, which is ${frames} frames.`,
    );
  }
  return { duration_frames: frames, fps };
}

const maxFrameCount = 4_294_967_295;
export const frameCounts = `a whole number of frames from 1 to ${maxFrameCount}`;
export const frameRates = "a positive number from 1.4e-45 to 3.4e38";

/** Whether the engine takes `frames` as a timeline's `duration_frames`. */
export function isFrameCount(frames: unknown): boolean {
  return Number.isInteger(frames) && (frames as number) >= 1 && (frames as number) <= maxFrameCount;
}

/** Whether the engine takes `fps` as a timeline's rate: a number that is a positive `f32`. */
export function isFrameRate(fps: unknown): boolean {
  return typeof fps === "number" && Math.fround(fps) > 0 && fps <= 3.4028234663852886e38;
}

/** Audio times are whole milliseconds on the wire, whatever the composition's fps. */
function milliseconds(seconds: number): number {
  return Math.round(seconds * 1_000);
}

function functionName(definition: FunctionDefinition): string {
  return definition.signature.slice(0, definition.signature.indexOf("("));
}
