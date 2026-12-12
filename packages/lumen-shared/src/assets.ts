import type { AssetDeclarations, AssetKind, AssetRef, AssetRefs } from "@lumiscia/lumen-types";

import { grouped, type Expr } from "./expression-core.js";
import { fps } from "./generated/expressions.js";
import { quote } from "./quote.js";

export type DefinedAssets<D extends AssetDeclarations> = {
  readonly [K in keyof D & string]: AssetRefs<D>[K] &
    (D[K] extends "video" | "image"
      ? { readonly width: Expr<number>; readonly height: Expr<number> }
      : {}) &
    (D[K] extends "video" | "audio"
      ? { readonly durationSeconds: Expr<number>; readonly duration: Expr<number> }
      : {}) &
    (D[K] extends "video" ? { readonly fps: Expr<number>; readonly frames: Expr<number> } : {});
};

export function mediaDuration(name: string): Expr<number> {
  return grouped(`media_duration(${quote(name)})`);
}

function reference(name: string, kind: AssetKind): AssetRef {
  const ref = { type: "asset", name, kind } as const;
  const source = quote(name);
  // Only the identity travels through bindings and uploads.
  if (kind === "video" || kind === "image") {
    Object.defineProperties(ref, {
      width: { get: () => grouped(`media_width(${source})`) },
      height: { get: () => grouped(`media_height(${source})`) },
    });
  }
  if (kind === "video" || kind === "audio") {
    Object.defineProperties(ref, {
      durationSeconds: { get: () => mediaDuration(name) },
      duration: { get: () => mediaDuration(name).mul(fps) },
    });
  }
  if (kind === "video") {
    Object.defineProperties(ref, {
      fps: { get: () => grouped(`media_fps(${source})`) },
      frames: { get: () => grouped(`media_frames(${source})`) },
    });
  }
  return Object.freeze(ref);
}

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
): DefinedAssets<Declarations> {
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
    refs[name] = reference(name, kind);
  }
  return Object.freeze(refs) as DefinedAssets<Declarations>;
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
