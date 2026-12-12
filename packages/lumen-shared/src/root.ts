import { Composition } from "./composition.js";
import type { AudioClipOptions, CompositionOptions, NodeSource } from "./types.js";

export interface RootOptions extends Omit<CompositionOptions, "audio"> {
  readonly root: NodeSource<"raster"> & object;
  readonly audio?: readonly AudioClipOptions[];
}

/** Build a composition from its final raster and any audio placements. */
export function composition({ root, audio, ...options }: RootOptions): Composition {
  if (typeof root === "number")
    throw new TypeError("A new composition needs a root node, not an id.");
  const result = new Composition(options);
  for (const clip of audio ?? []) result.addAudio(clip);
  return result.addOutput(root);
}
