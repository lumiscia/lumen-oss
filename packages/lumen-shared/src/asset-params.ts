import {
  nodeMediaSources,
  type AssetKind,
  type AssetRef,
  type MediaSourceParam,
  type NodeKind,
} from "@lumiscia/lumen-types";

import { isAssetRef } from "./assets.js";

/** What a param that reads an asset takes: the kinds it accepts and the param picking one. */
interface AssetParam {
  readonly kinds: readonly AssetKind[];
  readonly selectedBy?: string;
}

const fontFamily: AssetParam = { kinds: ["font"] };

/**
 * `params` of a `type` node with each asset reference in a param that reads media or a font,
 * a span's `font_family` included, as its alias. A param that picks the media kind, such as
 * `media_in`'s `kind`, takes the reference's kind when left out.
 */
export function lowerAssetParams(
  type: NodeKind,
  params: Readonly<Record<string, unknown>>,
): Record<string, unknown> {
  const sources: Readonly<Record<string, MediaSourceParam>> = nodeMediaSources[type];
  if (
    !("font_family" in params) &&
    !Array.isArray(params.content) &&
    Object.keys(sources).length === 0
  ) {
    return params;
  }
  const lowered = { ...params };
  for (const [name, value] of Object.entries(params)) {
    const param = Object.hasOwn(sources, name)
      ? sources[name]
      : name === "font_family"
        ? fontFamily
        : undefined;
    if (param === undefined || !isAssetRef(value)) {
      continue;
    }
    lowered[name] = assetAlias(value, param.kinds, `\`${type}\` param \`${name}\``);
    if (param.selectedBy !== undefined) {
      selectKind(lowered, param.selectedBy, value, type);
    }
  }
  if (Array.isArray(params.content)) {
    lowered.content = params.content.map((span: unknown, index) => {
      const font = isSpan(span) ? span.font_family : undefined;
      return isAssetRef(font)
        ? {
            ...(span as object),
            font_family: assetAlias(font, fontFamily.kinds, `\`${type}\` span ${index} font`),
          }
        : span;
    });
  }
  return lowered;
}

/** The alias of `ref`, which `what` reads and which must be one of `kinds`. */
export function assetAlias(ref: AssetRef, kinds: readonly AssetKind[], what: string): string {
  if (!kinds.includes(ref.kind)) {
    throw new TypeError(
      `${what} takes ${kindList(kinds)} assets, but asset "${ref.name}" is ${ref.kind}.`,
    );
  }
  return ref.name;
}

/** Sets the param picking the media kind to `ref`'s kind, or checks that it already is. */
function selectKind(
  params: Record<string, unknown>,
  selectedBy: string,
  ref: AssetRef,
  type: NodeKind,
): void {
  const selected = params[selectedBy];
  if (selected === undefined) {
    params[selectedBy] = ref.kind;
  } else if (typeof selected === "string" && !selected.startsWith("=") && selected !== ref.kind) {
    throw new TypeError(
      `\`${type}\` param \`${selectedBy}\` is "${selected}", but asset "${ref.name}" is ${ref.kind}.`,
    );
  }
}

function isSpan(value: unknown): value is { readonly font_family?: unknown } {
  return typeof value === "object" && value !== null;
}

function kindList(kinds: readonly AssetKind[]): string {
  return kinds.length < 2 ? kinds.join("") : `${kinds.slice(0, -1).join(", ")} or ${kinds.at(-1)}`;
}
