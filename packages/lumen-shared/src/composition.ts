import {
  lumenSchemaVersion,
  type AssetRefRecord,
  type AudioClip,
  type AudioTrack,
  type CompositionNode,
  type Connection,
  type ExpressionString,
  type LumenComposition,
  type NodeInputPortName,
  type NodeKind,
} from "@lumiscia/lumen-types";

import { assetAlias, lowerAssetParams } from "./asset-params.js";
import { isAssetRef } from "./assets.js";
import { nodesRead, resolve } from "./expression-core.js";
import { Expr, ceil, fps as timelineFps, literal, type FunctionDefinition } from "./expression.js";
import { literalOf } from "./literal.js";
import { isNodeOutput, withAccessors } from "./output.js";
import type {
  AnyCompositionDefinition,
  AudioClipOptions,
  AudioClips,
  AudioInput,
  AudioTrackOptions,
  CompositionAudioOptions,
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
 * The definition whose `clip()` made a clip node value. `addNode` checks it against the definition
 * listed under its name; it registers nothing, and a spread copy keeps it.
 */
export const clipDefinition = Symbol("clipDefinition");

/** The audio clip options only a clip of a media file takes. */
const mediaAudioKeys = [
  "start_seconds",
  "duration_seconds",
  "range_start_seconds",
  "range_end_seconds",
  "speed",
  "reverse",
  "pan",
] as const;

/** The shader a `wgsl_shader` node input names, which `addNode` registers. Spreading keeps it. */
export const shaderDefinition = Symbol("shaderDefinition");

const shaderReference = "shader:";

/** The composition each node handle belongs to. */
const owners = new WeakMap<object, Composition>();

/** What a definition's template uses beside its graph, which registering it adds. */
interface Dependencies {
  readonly functions: readonly FunctionDefinition[];
  readonly shaders: readonly ShaderDefinition[];
}

/** The dependencies of each definition `defineComposition` made. */
const definitions = new WeakMap<AnyCompositionDefinition, Dependencies>();

let dependenciesOf: (composition: Composition) => Dependencies;

let serializeTemplate: (composition: Composition) => LumenComposition;

/**
 * The JSON of the composition a template's `build` filled. A shader it names may be one only its
 * root registers, which the root's `toJSON` checks.
 */
export function templateJSON(composition: Composition): LumenComposition {
  return serializeTemplate(composition);
}

let placing: (
  composition: Composition,
  owner: string,
  listed: readonly AnyCompositionDefinition[],
) => void;

/**
 * A composition for the graph of the template `owner`, whose clips may place only the
 * definitions it lists in `compositions`.
 */
export function templateComposition(
  owner: string,
  compositions: readonly AnyCompositionDefinition[],
): Composition {
  const composition = new Composition();
  placing(composition, owner, compositions);
  return composition;
}

function isClipList(audio: AudioInput): audio is AudioClips {
  return Array.isArray(audio);
}

/** Declare tracks before `build` and add the returned clips after it. */
export function addDeclarations(
  composition: Composition,
  functions: readonly FunctionDefinition[] = [],
  audio: AudioInput = [],
): AudioClips {
  for (const definition of functions) composition.addFunction(definition);
  if (isClipList(audio)) return audio;
  for (const track of audio.tracks ?? []) composition.addAudioTrack(track);
  return audio.clips ?? [];
}

/** Records `definition`, whose template `composition` built, so a composition can register it. */
export function recordDefinition(
  definition: AnyCompositionDefinition,
  composition: Composition,
): void {
  definitions.set(definition, dependenciesOf(composition));
}

/**
 * `listed` and every definition they list in turn, by name. `path` holds the names of the
 * definitions listing them.
 */
export function registry(
  listed: readonly AnyCompositionDefinition[],
  path: readonly string[] = [],
): Map<string, AnyCompositionDefinition> {
  const registered = new Map<string, AnyCompositionDefinition>();
  const visit = (definition: AnyCompositionDefinition, path: readonly string[]): void => {
    if (!definitions.has(definition)) {
      throw new TypeError("`compositions` takes definitions from `defineComposition`.");
    }
    const { name } = definition;
    if (path.includes(name)) {
      const loop = [...path.slice(path.indexOf(name)), name].map((step) => `\`${step}\``);
      throw new Error(
        `Composition \`${name}\` reaches itself through \`compositions\`: ${loop.join(" → ")}.`,
      );
    }
    const existing = registered.get(name);
    if (existing === definition) {
      return;
    }
    if (existing !== undefined) {
      throw new Error(`Two different compositions are named \`${name}\`.`);
    }
    registered.set(name, definition);
    for (const next of Object.values(definition.compositions)) {
      visit(next, [...path, name]);
    }
  };
  for (const definition of listed) {
    visit(definition, path);
  }
  return registered;
}

/**
 * A frozen record of `own`, each entry a reference under its own alias, and the assets of each
 * of `definitions`. One name declared as two kinds throws.
 */
export function unionAssets(
  own: AssetRefRecord | undefined,
  definitions: readonly AnyCompositionDefinition[],
  owner: string,
): AssetRefRecord {
  const declared: Record<string, AssetRefRecord[string]> = Object.create(null);
  const declarers: Record<string, string> = Object.create(null);
  const declare = (ref: AssetRefRecord[string], by: string): void => {
    const existing = declared[ref.name];
    if (existing !== undefined && existing.kind !== ref.kind) {
      throw new TypeError(
        `Asset "${ref.name}" is declared as ${existing.kind} by ${declarers[ref.name]} and as ${ref.kind} by ${by}.`,
      );
    }
    declared[ref.name] ??= ref;
    declarers[ref.name] ??= by;
  };
  for (const [key, ref] of Object.entries(own ?? {})) {
    if (!isAssetRef(ref)) {
      throw new TypeError(`\`assets.${key}\` must be a reference from \`defineAssets\`.`);
    }
    if (ref.name !== key) {
      throw new TypeError(
        `\`assets.${key}\` is the asset "${ref.name}"; declare it under its own name.`,
      );
    }
    declare(ref, owner);
  }
  for (const definition of definitions) {
    for (const ref of Object.values(definition.assets)) {
      declare(ref, `\`${definition.name}\``);
    }
  }
  return Object.freeze(declared);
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

class AudioTrackState {
  declared = false;
  count = 0;
  previous = -1;
  #nextNumber = 1;

  nextId(trackId: string, taken: ReadonlySet<string>): string {
    // IDs skipped on an earlier append stay taken, even if the count hasn't caught up.
    let number = Math.max(this.count + 1, this.#nextNumber);
    while (taken.has(`${trackId}-clip-${number}`)) {
      number += 1;
    }
    this.#nextNumber = number + 1;
    return `${trackId}-clip-${number}`;
  }
}

export class Composition<Assets extends AssetRefRecord = AssetRefRecord> {
  /**
   * The assets `assets` and the registered definitions declare, by name, which the JSON declares
   * in its `assets`.
   */
  readonly assets: Assets;
  /**
   * The definitions `compositions` lists and those they list in turn, by name, which the JSON
   * holds in its `compositions`.
   */
  readonly compositions: Readonly<Record<string, AnyCompositionDefinition>>;
  readonly #compositions: ReadonlyMap<string, AnyCompositionDefinition>;
  readonly #connections: Connection[] = [];
  readonly #functions = new Map<string, FunctionDefinition>();
  readonly #nodeIds = new Set<number>();
  readonly #nodes: CompositionNode[] = [];
  /** Shader sources by name. */
  readonly #shaders = new Map<string, string>();
  /** The node each node value became. */
  readonly #values = new WeakMap<object, CompositionNode>();
  #nextNodeId = 0;
  /** The template whose graph this is, or none for a root. */
  #owner: string | undefined;
  /** The definitions a clip may place, by name: those `compositions` lists. */
  #placeable: ReadonlyMap<string, AnyCompositionDefinition>;
  #audio: { clips: AudioClip[]; tracks: AudioTrack[] } | undefined;
  readonly #audioTracks = new Map<string, AudioTrackState>();
  readonly #audioClipIds = new Set<string>();
  #blendSpace: LumenComposition["blend_space"];
  #metadata: LumenComposition["metadata"] | undefined;
  #renderSettings: LumenComposition["render_settings"];
  #timeline: LumenComposition["timeline"];

  static {
    dependenciesOf = (composition) => ({
      functions: [...composition.#functions.values()],
      shaders: [...composition.#shaders].map(([name, source]) => ({ name, source })),
    });
    serializeTemplate = (composition) => composition.#serialize();
    placing = (composition, owner, listed) => {
      composition.#owner = owner;
      composition.#placeable = byName(listed);
    };
  }

  constructor(options: CompositionOptions<Assets> = {}) {
    const listed = options.compositions ?? [];
    this.#compositions = registry(listed);
    this.#placeable = byName(listed);
    for (const definition of this.#compositions.values()) {
      const { functions, shaders } = definitions.get(definition) as Dependencies;
      for (const fn of functions) {
        this.addFunction(fn);
      }
      for (const shader of shaders) {
        this.#addShader(shader);
      }
    }
    this.compositions = Object.freeze(Object.fromEntries(this.#compositions));
    this.assets = unionAssets(options.assets, listed, "the root") as Assets;
    this.#audio = options.audio && {
      ...options.audio,
      clips: options.audio.clips.map((clip) => ({ ...clip })),
      tracks: options.audio.tracks.map((track) => ({ ...track })),
    };
    if (this.#audio) {
      for (const { id } of this.#audio.tracks) {
        this.#audioTrack(id).declared = true;
      }
      for (const [index, clip] of this.#audio.clips.entries()) {
        const track = this.#audioTrack(clip.track_id);
        track.count += 1;
        track.previous = index;
        this.#audioClipIds.add(clip.id);
      }
    }
    this.#blendSpace = options.blend_space;
    this.#metadata = options.metadata;
    this.#renderSettings = renderSettings(options.render_settings);
    const { fps = defaultTimeline.fps, ...duration } = options.timeline ?? {};
    const timeline = timelineJSON({ fps, ...duration }, "`timeline`");
    this.#timeline = {
      duration_frames: timeline.duration_frames ?? defaultTimeline.duration_frames,
      fps,
    };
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
      [shaderDefinition]: shader,
      [clipDefinition]: made,
      inputs,
      ...input
    } = node as NodeInput & {
      readonly [shaderDefinition]?: ShaderDefinition;
      readonly [clipDefinition]?: AnyCompositionDefinition;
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
    if (input.type === "clip") {
      this.#checkPlacement(
        (input.params as { readonly composition?: unknown } | undefined)?.composition,
        made,
      );
    }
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
   * Throws unless a clip may place the composition `name`: one `compositions` lists, and, for a
   * clip `definition.clip()` made, that definition itself. An empty name plays the clip's `source`.
   */
  #checkPlacement(name: unknown, definition: AnyCompositionDefinition | undefined): void {
    if (typeof name !== "string" || name === "") {
      return;
    }
    const listed = this.#placeable.get(name);
    // A copy renamed to another composition is no longer a clip of its definition.
    const made = definition?.name === name ? definition : undefined;
    if (listed !== undefined && (made === undefined || made === listed)) {
      return;
    }
    const owner = this.#owner === undefined ? "the root" : `\`${this.#owner}\``;
    throw new Error(
      listed === undefined
        ? `A clip in ${owner} places composition \`${name}\`, which ${owner} does not list; add it to the \`compositions\` of ${owner}.`
        : `A clip in ${owner} places a composition \`${name}\` other than the one ${owner} lists under that name; list the definition the clip comes from instead.`,
    );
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

  #audioTrack(id: string): AudioTrackState {
    let track = this.#audioTracks.get(id);
    if (track === undefined) {
      track = new AudioTrackState();
      this.#audioTracks.set(id, track);
    }
    return track;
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
      to_port: options.to_port,
    });
    return this;
  }

  /**
   * Adds an audio clip: a media clip, timed in seconds, or the sound of a placed definition, as
   * `definition.place(options).audio` makes it. A `track_id` that isn't declared becomes a plain
   * track, so declare a track with `addAudioTrack` first to mute it or set its gain.
   */
  addAudio(options: AudioClipOptions | CompositionAudioOptions): this {
    const {
      track_id = defaultAudioTrackId,
      gain,
      fade_out_seconds,
      fade_in_curve,
      fade_out_curve,
      crossfade_seconds,
      id,
      name,
    } = options;
    if (options.composition !== undefined && options.source !== undefined) {
      throw new TypeError("An audio clip plays a media `source` or a `composition`, not both.");
    }
    const content =
      options.composition !== undefined
        ? this.#placedAudio(options as CompositionAudioOptions)
        : this.#mediaAudio(options as AudioClipOptions);
    const audio = this.#audio ?? { clips: [], tracks: [] };
    let fade_in_seconds = options.fade_in_seconds;
    let faded: AudioClip | undefined;
    if (crossfade_seconds !== undefined) {
      if (fade_in_seconds !== undefined) {
        throw new Error("An audio clip takes `crossfade_seconds` or `fade_in_seconds`, not both.");
      }
      const previous = audio.clips[this.#audioTracks.get(track_id)?.previous ?? -1];
      if (previous === undefined) {
        throw new Error(
          `An audio clip crossfades from the clip added before it on track \`${track_id}\`, which has none.`,
        );
      }
      fade_in_seconds = crossfade_seconds;
      faded = {
        ...previous,
        fade_out_seconds: crossfade_seconds,
        ...(fade_in_curve === undefined ? {} : { fade_out_curve: fade_in_curve }),
      };
    }

    const resolvedGain = gain === undefined ? undefined : this.#audioGain(gain);
    const track = this.#audioTrack(track_id);
    const clipId = id ?? track.nextId(track_id, this.#audioClipIds);

    if (faded !== undefined) {
      audio.clips[track.previous] = faded;
    }
    if (!track.declared) {
      audio.tracks.push({ id: track_id });
      track.declared = true;
    }
    track.count += 1;
    track.previous = audio.clips.length;
    this.#audioClipIds.add(clipId);
    audio.clips.push({
      ...content,
      ...(fade_in_seconds === undefined ? {} : { fade_in_seconds }),
      ...(fade_in_curve === undefined ? {} : { fade_in_curve }),
      ...(fade_out_seconds === undefined ? {} : { fade_out_seconds }),
      ...(fade_out_curve === undefined ? {} : { fade_out_curve }),
      id: clipId,
      ...(name === undefined ? {} : { name }),
      track_id,
      ...(resolvedGain === undefined ? {} : { gain: resolvedGain }),
    } as AudioClip);
    this.#audio = audio;
    return this;
  }

  #mediaAudio(options: AudioClipOptions): Record<string, unknown> {
    const { source, start_seconds, duration_seconds } = options;
    const { range_start_seconds, range_end_seconds, on_end, speed, reverse, pan } = options;
    return {
      source: isAssetRef(source)
        ? assetAlias(source, ["audio", "video"], "An audio clip")
        : typeof source === "string"
          ? literal(source)
          : source.toString(),
      start_seconds,
      duration_seconds: this.#lower(duration_seconds),
      ...(range_start_seconds === undefined ? {} : { range_start_seconds }),
      ...(range_end_seconds === undefined ? {} : { range_end_seconds }),
      ...(on_end === undefined ? {} : { on_end }),
      ...(speed === undefined ? {} : { speed }),
      ...(reverse === undefined ? {} : { reverse }),
      ...(pan === undefined ? {} : { pan }),
    };
  }

  /** The audio of a placed definition, which this composition must list as a clip of it would. */
  #placedAudio(options: CompositionAudioOptions): Record<string, unknown> {
    const { composition, props, on_end } = options;
    if (typeof composition !== "string" || composition === "") {
      throw new TypeError("An audio clip that places a composition needs its name.");
    }
    this.#checkPlacement(
      composition,
      (options as { readonly [clipDefinition]?: AnyCompositionDefinition })[clipDefinition],
    );
    const media = mediaAudioKeys.find((key) => options[key] !== undefined);
    if (media !== undefined) {
      throw new TypeError(
        `An audio clip that places a composition takes no \`${media}\`; it is timed in frames and plays as the template mixes it.`,
      );
    }
    const timing = {
      start_frame: options.start_frame,
      duration_frames: options.duration_frames,
      range_start_frame: options.range_start_frame,
      range_end_frame: options.range_end_frame,
    };
    return {
      composition,
      ...(this.#lower(
        Object.fromEntries(Object.entries(timing).filter(([, value]) => value !== undefined)),
      ) as object),
      ...(on_end === undefined ? {} : { on_end }),
      ...(props === undefined ? {} : { props: this.#lower(props) }),
    };
  }

  /** Declares an audio track with its name, mute, solo and gain. */
  addAudioTrack(options: AudioTrackOptions): this {
    const { id, name, muted, solo, gain } = options;
    if (this.#audioTracks.get(id)?.declared) {
      throw new Error(`Audio track \`${id}\` already exists.`);
    }

    const track = {
      id,
      ...(muted === undefined ? {} : { muted }),
      ...(name === undefined ? {} : { name }),
      ...(solo === undefined ? {} : { solo }),
      ...(gain === undefined ? {} : { gain: this.#audioGain(gain) }),
    };
    this.#audio ??= { clips: [], tracks: [] };
    this.#audio.tracks.push(track);
    this.#audioTrack(id).declared = true;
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
      ...(this.#audio !== undefined
        ? {
            audio: {
              ...this.#audio,
              clips: [...this.#audio.clips],
              tracks: [...this.#audio.tracks],
            },
          }
        : {}),
      ...(this.#metadata !== undefined ? { metadata: this.#metadata } : {}),
    };
  }
}

function byName(
  definitions: readonly AnyCompositionDefinition[],
): Map<string, AnyCompositionDefinition> {
  return new Map(definitions.map((definition) => [definition.name, definition]));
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

/**
 * `input` as a document's `timeline`, which `label` names in errors. Seconds need `fps` to become
 * the frames that cover them.
 */
export function timelineJSON(
  input: TimelineInput,
  label: string,
): { readonly duration_frames?: number | ExpressionString; readonly fps?: number } {
  const {
    duration_frames: durationFrames,
    duration_seconds: durationSeconds,
    fps,
    ...rest
  } = input;
  const unknown = Object.entries(rest).find(([, value]) => value !== undefined)?.[0];
  if (unknown !== undefined) {
    throw new TypeError(
      `The ${label} takes \`duration_frames\`, \`duration_seconds\` and \`fps\`, not \`${unknown}\`.`,
    );
  }
  if (durationFrames !== undefined && durationSeconds !== undefined) {
    throw new TypeError(
      `Pass either \`duration_frames\` or \`duration_seconds\` in ${label}, not both.`,
    );
  }
  if (fps !== undefined && !isFrameRate(fps)) {
    throw new TypeError(`\`fps\` in ${label} must be ${frameRates}, got ${fps}.`);
  }
  const rate = fps === undefined ? {} : { fps };
  if (durationFrames instanceof Expr) {
    return { duration_frames: durationFrames.toString(), ...rate };
  }
  if (durationSeconds instanceof Expr) {
    return { duration_frames: ceil(durationSeconds.mul(timelineFps)).toString(), ...rate };
  }
  if (durationSeconds === undefined) {
    if (durationFrames !== undefined && !isFrameCount(durationFrames)) {
      throw new TypeError(
        `\`duration_frames\` in ${label} must be ${frameCounts}, got ${durationFrames}.`,
      );
    }
    return durationFrames === undefined ? rate : { duration_frames: durationFrames, ...rate };
  }
  if (fps === undefined) {
    throw new TypeError(`The ${label} needs \`fps\` to turn \`duration_seconds\` into frames.`);
  }
  const frames = Math.ceil(durationSeconds * exactRate(fps) - frameSnap);
  if (!isFrameCount(frames)) {
    throw new TypeError(
      `\`duration_seconds\` in ${label} must come to ${frameCounts} at ${fps} fps, got ${durationSeconds} seconds, which is ${frames} frames.`,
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

function functionName(definition: FunctionDefinition): string {
  return definition.signature.slice(0, definition.signature.indexOf("("));
}
