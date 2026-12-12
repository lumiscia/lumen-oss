import type { AssetDeclarations, AssetKind, AssetRef, AssetRefs } from "@lumiscia/lumen-types";

const assetKinds = {
  audio: true,
  environment: true,
  font: true,
  image: true,
  lut: true,
  model: true,
  video: true,
} satisfies Record<AssetKind, true>;

/**
 * Declares the assets a composition reads and returns a typed reference for each alias:
 * `defineAssets({ interview: "video" }).interview` is `{ type: "asset", name: "interview", kind: "video" }`.
 */
export function defineAssets<const Declarations extends AssetDeclarations>(
  declarations: Declarations,
): AssetRefs<Declarations> {
  const refs: Record<string, AssetRef> = Object.create(null);
  for (const [name, kind] of Object.entries(declarations)) {
    if (name.trim() === "") {
      throw new TypeError("An asset alias must not be empty.");
    }
    if (/^(?:=|asset:|lumen:)/.test(name)) {
      throw new TypeError(`Expected a plain asset name, got "${name}".`);
    }
    if (!Object.hasOwn(assetKinds, kind)) {
      throw new TypeError(`Asset "${name}" has unknown kind ${JSON.stringify(kind)}.`);
    }
    refs[name] = Object.freeze({ type: "asset", name, kind });
  }
  return Object.freeze(refs) as AssetRefs<Declarations>;
}

/** Whether a value is a reference `defineAssets` made, or one shaped like it. */
export function isAssetRef(value: unknown): value is AssetRef {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const { type, name, kind } = value as Partial<Record<keyof AssetRef, unknown>>;
  return (
    type === "asset" &&
    typeof name === "string" &&
    typeof kind === "string" &&
    Object.hasOwn(assetKinds, kind)
  );
}
