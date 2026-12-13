import type { AssetRefRecord } from "@lumiscia/lumen-types";

import { Composition, addDeclarations } from "./composition.js";
import type { FunctionDefinition } from "./expression.js";
import type {
  AnyCompositionDefinition,
  AudioInput,
  CompositionOptions,
  DefinitionAssets,
  NodeSource,
} from "./types.js";

export interface RootOptions<
  Assets extends AssetRefRecord = AssetRefRecord,
  TDefinitions extends readonly AnyCompositionDefinition[] = readonly AnyCompositionDefinition[],
> extends Omit<CompositionOptions<Assets>, "audio" | "compositions"> {
  readonly root: Exclude<NodeSource<"raster">, number>;
  /** Expression functions created with `fn`. */
  readonly functions?: readonly FunctionDefinition[];
  readonly audio?: AudioInput;
  /**
   * The definitions the composition places. They register with the definitions they list in
   * turn, and their assets join `assets`.
   */
  readonly compositions?: TDefinitions;
}

/**
 * Build a composition from its final raster and any audio placements. The result keeps the names
 * of `assets` and of the assets its definitions declare, so `render`, `check` and the preview ask
 * for a binding for each.
 */
export function composition<
  Assets extends AssetRefRecord = Record<never, never>,
  const TDefinitions extends readonly AnyCompositionDefinition[] = readonly [],
>({
  root,
  functions,
  audio,
  ...options
}: RootOptions<Assets, TDefinitions>): Composition<Assets & DefinitionAssets<TDefinitions>> {
  if (typeof root === "number")
    throw new TypeError("A new composition needs a root node, not an id.");
  const result = new Composition(options as CompositionOptions) as Composition<
    Assets & DefinitionAssets<TDefinitions>
  >;
  for (const clip of addDeclarations(result, functions, audio)) result.addAudio(clip);
  return result.addOutput(root);
}
