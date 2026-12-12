import { nodeNamedOutputs, nodeSpecByKind, type NodeKind } from "@lumiscia/lumen-types";

import { readNode, type Expr } from "./expression-core.js";
import type { NodeMatteOf, TypedNode } from "./types.js";

/** The params `props` reads, by node kind. */
const readableParams = new Map<string, readonly string[]>();

/** Each node's `props`, made when first read. */
const reads = new WeakMap<object, Readonly<Record<string, Expr>>>();

/**
 * Gives `node` an `out` holding each output its kind names beside `output`, as
 * `{ node, output }`, `props`, holding `node(id, 'param')` for each param an expression can
 * read, and for a `render_3d`, `mattes`, holding each name its `mattes` param lists as
 * `{ node, output: "matte", matte }`. None is enumerable, so spreading the node or writing it as
 * JSON leaves them out.
 */
export function withAccessors<TNode extends { readonly type: string }>(node: TNode): TNode {
  Object.defineProperty(node, "props", { get: propsOf });
  if (node.type === "render_3d") {
    Object.defineProperty(node, "mattes", { get: mattesOf });
  }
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

function mattesOf(this: TypedNode<"render_3d">): Readonly<Record<string, NodeMatteOf>> {
  const names: unknown = "params" in this ? this.params?.mattes : undefined;
  return Object.freeze(
    Object.fromEntries(
      (Array.isArray(names) ? names : [])
        .filter((name): name is string => typeof name === "string")
        .map((matte): [string, NodeMatteOf] => [matte, { node: this, output: "matte", matte }]),
    ),
  );
}

function paramsRead(type: string): readonly string[] {
  let params = readableParams.get(type);
  if (params === undefined) {
    const spec = Object.hasOwn(nodeSpecByKind, type) ? nodeSpecByKind[type as NodeKind] : undefined;
    params = (spec?.params ?? [])
      .filter((param) => param.readType !== undefined)
      .map((param) => param.id);
    readableParams.set(type, params);
  }
  return params;
}

/** Whether `source` is one of a node's `out` outputs rather than a node. */
export function isNodeOutput(source: number | object): source is {
  readonly node: TypedNode;
  readonly output: string;
  readonly matte?: string;
} {
  return typeof source !== "number" && "node" in source && "output" in source;
}
