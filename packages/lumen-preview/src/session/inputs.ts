import type { LumenComposition } from "@lumiscia/lumen-types";

import {
  previewInputKey,
  samePreviewMediaInput,
  type PreviewInput,
  type PreviewMediaEntry,
} from "../media/dependencies.js";
import { checkMediaFormats } from "../media/formats.js";
import type { MediaSourceInput } from "../media/index.js";
import type {
  LumenPreviewAssets,
  LumenPreviewComposition,
  LumenPreviewFonts,
  LumenPreviewMedia,
  LumenPreviewMediaEntry,
} from "./types.js";

/** Everything a load needs, ready to compare against the last one and send to the worker. */
export interface ResolvedPreviewInputs {
  compositionJson: string | null;
  /** `media`, `fonts` and `assets`, by `previewInputKey`. */
  inputs: ReadonlyMap<string, PreviewInput>;
}

export function resolvePreviewInputs(
  composition: LumenPreviewComposition | null | undefined,
  media: LumenPreviewMedia = {},
  fonts: LumenPreviewFonts = {},
  assets: LumenPreviewAssets = {},
): ResolvedPreviewInputs {
  for (const name of Object.keys(assets)) {
    checkAssetName(name, media, fonts);
  }
  const inputs: PreviewInput[] = [
    ...resolveMedia("media", media),
    ...Object.entries(fonts).map(([name, source]): PreviewInput => ({
      name,
      role: "font",
      source: absoluteSource(source),
    })),
    ...resolveMedia("asset", assets),
  ];
  return {
    compositionJson: serializeComposition(composition),
    inputs: new Map(inputs.map((input) => [previewInputKey(input), input])),
  };
}

function resolveMedia(role: "asset" | "media", media: LumenPreviewMedia): PreviewInput[] {
  return Object.entries(media).map(([name, value]) => {
    const entry = mediaEntry(value);
    checkMediaFormats(name, entry.formats);
    return { ...entry, name, role, source: absoluteSource(entry.source) };
  });
}

/**
 * Refuses a name no host binds, with the engine's `binding_name_problem` message, or one another
 * input already passes.
 */
function checkAssetName(name: string, media: LumenPreviewMedia, fonts: LumenPreviewFonts): void {
  if (name.trim() === "") {
    throw new Error("a bound name must not be empty");
  }
  if (/^(?:=|asset:|lumen:)/.test(name)) {
    throw new Error(`\`${name}\` can't be bound: use a plain source name`);
  }
  for (const [input, entries] of [
    ["media", media],
    ["fonts", fonts],
  ] as const) {
    if (Object.hasOwn(entries, name)) {
      throw new Error(`\`${name}\` is in both \`assets\` and \`${input}\`: pass it in one`);
    }
  }
}

export function sameMediaEntry(left: PreviewMediaEntry, right: PreviewMediaEntry): boolean {
  return left.kind === right.kind && samePreviewMediaInput(left, right);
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

function mediaEntry(value: LumenPreviewMedia[string]): LumenPreviewMediaEntry {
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
