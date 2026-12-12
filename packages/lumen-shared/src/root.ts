import { Composition } from "./composition.js";
import type { AudioClipOptions, CompositionOptions, NodeSource } from "./types.js";

export interface RootOptions extends Omit<CompositionOptions, "audio"> {
  readonly root: NodeSource<"raster">;
  readonly audio?: readonly AudioClipOptions[];
}

/** Build a composition from its final raster and any audio placements. */
export function composition({ root, audio, ...options }: RootOptions): Composition {
  const result = new Composition(options);
  for (const clip of audio ?? []) result.addAudio(clip);
  return result.addOutput(root);
}
