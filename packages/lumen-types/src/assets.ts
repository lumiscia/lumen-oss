import type { AssetKind } from "./generated/runtime.js";

/** The assets a composition reads, each alias with the kind of asset it must be. */
export type AssetDeclarations = { readonly [name: string]: AssetKind };

/** A typed reference to a declared asset. Nodes read it as the alias `name`. */
export interface AssetRef<Name extends string = string, Kind extends AssetKind = AssetKind> {
  readonly type: "asset";
  readonly name: Name;
  readonly kind: Kind;
}

/** A reference for each declared alias, under the same key. */
export type AssetRefs<Declarations extends AssetDeclarations> = {
  readonly [Name in keyof Declarations & string]: AssetRef<Name, Declarations[Name]>;
};
