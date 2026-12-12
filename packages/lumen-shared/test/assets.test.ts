import type { AssetRef } from "@lumiscia/lumen-types";
import { describe, expect, expectTypeOf, test } from "vitest";

import { defineAssets, isAssetRef } from "../src/assets.js";

describe("defineAssets", () => {
  test("returns a typed reference for each alias, keeping its name and kind", () => {
    const assets = defineAssets({ interview: "video", logo: "image" });

    expect(assets).toEqual({
      interview: { type: "asset", name: "interview", kind: "video" },
      logo: { type: "asset", name: "logo", kind: "image" },
    });
    expect(Object.isFrozen(assets) && Object.isFrozen(assets.logo)).toBe(true);
    expectTypeOf(assets.interview).toEqualTypeOf<AssetRef<"interview", "video">>();
    expectTypeOf(assets.logo.kind).toEqualTypeOf<"image">();
    // @ts-expect-error only declared aliases have references
    void assets.music;
  });

  test("refuses an unknown kind or an empty alias", () => {
    for (const name of ["=frame", "asset:clip", "lumen:clip"]) {
      expect(() => defineAssets({ [name]: "image" })).toThrow(/plain asset name/);
    }
    // @ts-expect-error a kind must be an asset kind
    expect(() => defineAssets({ clip: "movie" })).toThrow(/unknown kind "movie"/);
    expect(() => defineAssets({ "": "image" })).toThrow(/must not be empty/);
  });

  test("isAssetRef tells references from source strings and other objects", () => {
    const { logo } = defineAssets({ logo: "image" });
    const values: unknown[] = [logo, "logo", "asset:m_1", { name: "logo" }, null];

    expect(values.map(isAssetRef)).toEqual([true, false, false, false, false]);
    const value: unknown = logo;
    if (isAssetRef(value)) {
      expectTypeOf(value.name).toEqualTypeOf<string>();
    }
  });
});
