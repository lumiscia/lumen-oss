import {
  nodeNamedOutputs,
  nodeSpecByKind,
  type NodeKind,
  type NodeParamKind,
} from "@lumiscia/lumen-types";

import { readNode, type Expr } from "./expression-core.js";
import type { TypedNode } from "./types.js";

/**
 * The param kinds `node(id, 'param')` reads as a value of the param's own type. An enum reads as
 * its index and a paint, text content or structured param as nothing, so they are left out.
 */
const readableKinds: ReadonlySet<NodeParamKind> = new Set([
  "bool",
  "color",
  "float",
  "int",
  "string",
  "vec2",
  "vec3",
]);

/** The params `props` reads, by node kind. */
const readableParams = new Map<string, readonly string[]>();

/** Each node's `props`, made when first read. */
const reads = new WeakMap<object, Readonly<Record<string, Expr>>>();

/**
 * Gives `node` an `out` holding each output its kind names beside `output`, as
 * `{ node, output }`, and `props`, holding `node(id, 'param')` for each param an expression can
 * read. Neither is enumerable, so spreading the node or writing it as JSON leaves them out.
 */
export function withAccessors<TNode extends { readonly type: string }>(node: TNode): TNode {
  Object.defineProperty(node, "props", { get: propsOf });
  if (!Object.hasOwn(nodeNamedOutputs, node.type)) {
    return node;
  }
  const names: readonly string[] = nodeNamedOutputs[node.type as keyof typeof nodeNamedOutputs];
  const out = Object.freeze(Object.fromEntries(names.map((output) => [output, { node, output }])));
  return Object.defineProperty(node, "out", { value: out });
}

function propsOf(this: { readonly type: string }): Readonly<Record<string, Expr>> {
  let props = reads.get(this);
  if (props === undefined) {
    props = Object.freeze(
      Object.fromEntries(paramsRead(this.type).map((param) => [param, readNode(this, param)])),
    );
    reads.set(this, props);
  }
  return props;
}

function paramsRead(type: string): readonly string[] {
  let params = readableParams.get(type);
  if (params === undefined) {
    const spec = Object.hasOwn(nodeSpecByKind, type) ? nodeSpecByKind[type as NodeKind] : undefined;
    params = (spec?.params ?? [])
      .filter((param) => readableKinds.has(param.kind))
      .map((param) => param.id);
    readableParams.set(type, params);
  }
  return params;
}

/** Whether `source` is one of a node's `out` outputs rather than a node. */
export function isNodeOutput(
  source: number | object,
): source is { readonly node: TypedNode; readonly output: string } {
  return typeof source !== "number" && "node" in source && "output" in source;
}
