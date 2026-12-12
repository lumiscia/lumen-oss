import type { AssetRef } from "./assets.js";
import type { AssetKind } from "./generated/runtime.js";
import type { LumenComposition } from "./generated/schema.js";

/** A composition as JSON, or anything that turns into one with `toJSON()`, such as `Composition`. */
export type CompositionSource = LumenComposition | { toJSON(): LumenComposition };

/** Asset references by alias, such as what `defineAssets` returns. */
export type AssetRefRecord = { readonly [name: string]: AssetRef };

/**
 * The asset names a composition from `composition()` declares as one of the kinds `Kind`: those of
 * its `assets` and of its definitions. `string` for a source whose names are not typed, such as
 * JSON or `new Composition()` without `assets`.
 */
export type DeclaredAssetName<Source, Kind extends AssetKind = AssetKind> = Source extends {
  readonly assets: infer Refs extends AssetRefRecord;
}
  ? { [Name in keyof Refs & string]: Refs[Name]["kind"] extends Kind ? Name : never }[keyof Refs &
      string]
  : string;

/**
 * A `Value` for each of the names `Name`, and for no other name. When `Name` is `string`, any names
 * at all.
 */
export type AssetNameRecord<Name extends string, Value> = string extends Name
  ? Readonly<Record<string, Value>>
  : { readonly [Key in Name]: Value };
