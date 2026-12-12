import type { AssetRefRecord } from "@lumiscia/lumen-types";

import { Composition } from "./composition.js";
import type { AudioClipOptions, CompositionOptions, NodeSource } from "./types.js";

export interface RootOptions<Assets extends AssetRefRecord = AssetRefRecord> extends Omit<
  CompositionOptions<Assets>,
  "audio"
> {
  readonly root: NodeSource<"raster"> & object;
  readonly audio?: readonly AudioClipOptions[];
}

/**
 * Build a composition from its final raster and any audio placements. With `assets`, the result
 * keeps their names, so `render`, `check` and the preview ask for a binding for each.
 */
export function composition<Assets extends AssetRefRecord = AssetRefRecord>({
  root,
  audio,
  ...options
}: RootOptions<Assets>): Composition<Assets> {
  if (typeof root === "number")
    throw new TypeError("A new composition needs a root node, not an id.");
  const result = new Composition<Assets>(options);
  for (const clip of audio ?? []) result.addAudio(clip);
  return result.addOutput(root);
}
