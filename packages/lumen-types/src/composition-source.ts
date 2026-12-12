import type { AssetRef } from "./assets.js";
import type { LumenComposition } from "./generated/schema.js";

/** A composition as JSON, or anything that turns into one with `toJSON()`, such as `Composition`. */
export type CompositionSource = LumenComposition | { toJSON(): LumenComposition };

/** Asset references by alias, such as what `defineAssets` returns. */
export type AssetRefRecord = { readonly [name: string]: AssetRef };

/**
 * The asset names a composition declared with `composition({ assets })`, or `string` for one that
 * declared none, such as JSON or a composition built without `assets`.
 */
export type DeclaredAssetName<Source> = Source extends {
  readonly assets: infer Refs extends AssetRefRecord;
}
  ? keyof Refs & string
  : string;

/**
 * A `Value` for each of the names `Name`, and for no other name. When `Name` is `string`, any names
 * at all.
 */
export type AssetNameRecord<Name extends string, Value> = string extends Name
  ? Readonly<Record<string, Value>>
  : { readonly [Key in Name]: Value };
