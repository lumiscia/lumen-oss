import type { AssetKind } from "@lumiscia/lumen-types";
import { describe, expect, it } from "vitest";

import {
  previewDependencies,
  type PreviewInventory,
  type PreviewMediaInput,
} from "../../src/media/dependencies.js";
// lumen-server checks these sources against its media root.
import rulesSource from "../../../../crates/engine/tests/fixtures/source-rules.json?raw";

type Rules = { cases: { source: string; provided: boolean; code: string | null }[] };

const rules = JSON.parse(rulesSource) as Rules;

/** A composition reading each source as its declared kind, at node 1's `source`. */
function inventory(assets: Record<string, AssetKind>): PreviewInventory {
  return {
    assets,
    fonts: [],
    media: Object.entries(assets)
      .filter(([, kind]) => kind !== "font")
      .map(([source, kind]) => ({
        kinds: [kind],
        source,
        uses: [{ at: { node: 1, param: "source", type: "node" }, kinds: [kind] }],
      })),
  };
}

const bound = (assets: Record<string, PreviewMediaInput>) => new Map(Object.entries(assets));

describe("previewDependencies", () => {
  it("reads any declared source it has a binding for, and fails the others as not found", () => {
    for (const { source } of rules.cases) {
      for (const provided of [true, false]) {
        const assets = bound(provided ? { [source]: { source: "https://a.test/file" } } : {});
        const [dependency] = previewDependencies(inventory({ [source]: "model" }), assets);
        const failure = dependency && "failure" in dependency.load ? dependency.load.failure : null;
        expect(failure?.code ?? null, source).toBe(provided ? null : "media.not_found");
      }
    }
    const [remote] = previewDependencies(
      inventory({ "https://cdn.test/a.png": "image" }),
      new Map(),
    );
    expect(remote?.load).toMatchObject({
      failure: { details: expect.stringContaining("remote media sources aren't read") },
    });
  });

  it("names where an unbound asset is used and what it is read as", () => {
    const [dependency] = previewDependencies(inventory({ "sky.hdr": "environment" }), new Map());

    expect(dependency).toMatchObject({
      key: "environment:sky.hdr",
      load: {
        failure: {
          at: { node: 1, param: "source", type: "node" },
          code: "media.not_found",
          details: "`assets` has no entry by this name",
          source: "sky.hdr",
          wanted: ["environment"],
        },
      },
    });
  });

  it("loads a declared asset as its kind whatever reads it", () => {
    const film = {
      fonts: [],
      media: [
        {
          kinds: ["audio"],
          source: "film",
          uses: [
            {
              at: { type: "audioClip", clip: "a", track: "t", index: 0 },
              kinds: ["audio"],
            },
          ],
        },
      ],
      assets: { film: "video", intro: "video" },
    } as const satisfies PreviewInventory;
    const keys = previewDependencies(
      film,
      bound({ film: { source: "https://a.test/film.mp4" }, intro: { source: "intro.mp4" } }),
    ).map(({ key }) => key);

    expect(keys).toEqual(["audio:film", "video:film", "video:intro"]);
  });

  it("loads a declared font whether or not a family names it, and fails it unbound", () => {
    const declared = { ...inventory({ Title: "font" }), fonts: [{ family: "Body", uses: [] }] };
    const [font] = previewDependencies(declared, bound({ Title: { source: "title.ttf" } }));
    expect(font).toMatchObject({ key: "font:Title", load: { input: { source: "title.ttf" } } });

    const [unbound] = previewDependencies(declared, new Map());
    expect(unbound?.load).toMatchObject({
      failure: { code: "media.not_found", source: "Title", wanted: ["font"] },
    });
  });

  it("refuses bindings of names the composition doesn't declare, in one error", () => {
    const assets = bound({
      clip: { source: "clip.mp4" },
      Inter: { source: "inter.ttf" },
      logo: { source: "logo.png" },
    });

    expect(() => previewDependencies(inventory({ clip: "video" }), assets)).toThrow(
      "`assets` binds `Inter`, `logo`, which the composition doesn't declare",
    );
  });
});
