import type { LumenComposition } from "@lumiscia/lumen-types";

import type { PreviewInput } from "../media/dependencies.js";
import { checkMediaFormats } from "../media/formats.js";
import type { MediaSourceInput } from "../media/index.js";
import type {
  LumenPreviewAssetEntry,
  LumenPreviewAssets,
  LumenPreviewComposition,
} from "./types.js";

/** Everything a load needs, ready to compare against the last one and send to the worker. */
export interface ResolvedPreviewInputs {
  compositionJson: string | null;
  /** `assets`, by name. */
  inputs: ReadonlyMap<string, PreviewInput>;
}

export function resolvePreviewInputs(
  composition: LumenPreviewComposition | null | undefined,
  assets: LumenPreviewAssets = {},
): ResolvedPreviewInputs {
  const inputs = Object.entries(assets).map(([name, value]): [string, PreviewInput] => {
    const { fps, formats, source, track } = assetEntry(value);
    checkMediaFormats(name, formats);
    return [
      name,
      {
        name,
        source: absoluteSource(source),
        ...(fps !== undefined && { fps }),
        ...(formats !== undefined && { formats }),
        ...(track !== undefined && { track }),
      },
    ];
  });
  return { compositionJson: serializeComposition(composition), inputs: new Map(inputs) };
}

function serializeComposition(
  composition: LumenPreviewComposition | null | undefined,
): string | null {
  return composition ? compositionJson(composition) : null;
}

export function compositionJson(composition: LumenPreviewComposition): string {
  return JSON.stringify(compositionDocument(composition));
}

function compositionDocument(composition: LumenPreviewComposition): LumenComposition {
  return "toJSON" in composition && typeof composition.toJSON === "function"
    ? composition.toJSON()
    : (composition as LumenComposition);
}

function assetEntry(value: LumenPreviewAssets[string]): LumenPreviewAssetEntry {
  return typeof value === "object" && "source" in value ? value : { source: value };
}

/** A worker resolves relative URLs against its own script, which is rarely where the page meant. */
function absoluteSource(source: MediaSourceInput): MediaSourceInput {
  if (typeof source === "string" || source instanceof URL) {
    return absoluteUrl(source);
  }
  if (typeof source === "object" && "kind" in source && source.kind === "url") {
    return typeof source.url === "string" || source.url instanceof URL
      ? { ...source, url: absoluteUrl(source.url) }
      : source;
  }
  return source;
}

export function absoluteUrl(url: string | URL): string {
  return new URL(url, globalThis.document.baseURI).href;
}
