import type { MediaInventory, MediaSourceKind } from "@lumiscia/lumen-types";
import { describe, expect, it } from "vitest";

import {
  bindInputs,
  previewDependencies,
  type PreviewInventory,
  type PreviewMediaEntry,
} from "../../src/media/dependencies.js";
// lumen-server checks these sources against its media root.
import rulesSource from "../../../../crates/engine/tests/fixtures/source-rules.json?raw";

type Rules = { cases: { source: string; provided: boolean; code: string | null }[] };

const rules = JSON.parse(rulesSource) as Rules;

function inventory(media: { source: string; kinds: MediaSourceKind[] }[]): MediaInventory {
  return {
    fonts: [],
    media: media.map(({ kinds, source }) => ({
      kinds,
      source,
      uses: [{ at: { node: 1, param: "source", type: "node" }, kinds }],
    })),
  };
}

const entries = (media: Record<string, PreviewMediaEntry>) => new Map(Object.entries(media));

describe("previewDependencies", () => {
  it("reads any source it has an entry for, and fails the others as not found", () => {
    for (const { source } of rules.cases) {
      for (const provided of [true, false]) {
        const media = entries(provided ? { [source]: { source: "https://a.test/file" } } : {});
        const [dependency] = previewDependencies(
          inventory([{ kinds: ["model"], source }]),
          media,
          new Map(),
        );
        const failure = dependency && "failure" in dependency.load ? dependency.load.failure : null;
        expect(failure?.code ?? null, source).toBe(provided ? null : "media.not_found");
      }
    }
    const [remote] = previewDependencies(
      inventory([{ kinds: ["image"], source: "https://cdn.test/a.png" }]),
      new Map(),
      new Map(),
    );
    expect(remote?.load).toMatchObject({
      failure: { details: expect.stringContaining("remote media sources aren't read") },
    });
  });

  it("names where a missing source is used and what it is read as", () => {
    const [dependency] = previewDependencies(
      inventory([{ kinds: ["environment"], source: "sky.hdr" }]),
      new Map(),
      new Map(),
    );

    expect(dependency).toMatchObject({
      key: "environment:sky.hdr",
      load: {
        failure: {
          at: { node: 1, param: "source", type: "node" },
          code: "media.not_found",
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
        { kinds: ["video"], source: "intro", uses: [] },
      ],
      assets: { film: "video", intro: "video" },
    } as const satisfies PreviewInventory;
    const keys = previewDependencies(
      film,
      entries({ film: { source: "https://a.test/film.mp4" }, intro: { source: "intro.mp4" } }),
      new Map(),
    ).map(({ key }) => key);

    expect(keys).toEqual(["audio:film", "video:film", "video:intro"]);

    const sound = previewDependencies(
      film,
      entries({ film: { kind: "audio", source: "film.wav" }, intro: { source: "intro.mp4" } }),
      new Map(),
    ).find(({ key }) => key === "video:film");
    expect(sound?.load).toMatchObject({
      failure: { code: "media.wrong_kind", found: "audio", wanted: ["video"] },
    });
  });

  it("loads a source read as video and as audio once for each, and nothing unnamed", () => {
    const dependencies = previewDependencies(
      inventory([{ kinds: ["video", "audio"], source: "clip.mp4" }]),
      entries({ "clip.mp4": { source: "https://a.test/clip.mp4" }, unused: { source: "x" } }),
      new Map([["Inter", "https://a.test/inter.ttf"]]),
    );

    expect(dependencies.map(({ key }) => key)).toEqual([
      "video:clip.mp4",
      "audio:clip.mp4",
      "font:Inter",
    ]);
  });

  it("fails an entry whose kind the composition doesn't read it as", () => {
    const [dependency] = previewDependencies(
      inventory([{ kinds: ["model"], source: "fox" }]),
      entries({ fox: { kind: "image", source: "fox.png" } }),
      new Map(),
    );

    expect(dependency?.load).toMatchObject({
      failure: { code: "media.wrong_kind", found: "image", wanted: ["model"] },
    });
  });
});

describe("bindInputs", () => {
  it("binds an asset the composition uses as a font family as a font, and any other as media", () => {
    const used = {
      ...inventory([{ kinds: ["image"], source: "Brand" }]),
      fonts: [
        { family: "Brand", uses: [] },
        { family: "Body", uses: [] },
      ],
    };
    const { fonts, media } = bindInputs(used, [
      { name: "clip", role: "media", source: "https://a.test/clip" },
      { name: "Inter", role: "font", source: "https://a.test/inter.ttf" },
      // A name may be both media and a font.
      { name: "Inter", role: "media", source: "https://a.test/inter.png" },
      { name: "Body", role: "asset", source: "https://a.test/body.ttf" },
      { name: "Brand", role: "asset", source: "https://a.test/brand" },
      { kind: "image", name: "logo", role: "asset", source: "https://a.test/logo" },
    ]);

    expect(Object.fromEntries(fonts)).toEqual({
      Body: "https://a.test/body.ttf",
      Brand: "https://a.test/brand",
      Inter: "https://a.test/inter.ttf",
    });
    expect([...media.keys()]).toEqual(["clip", "Inter", "Brand", "logo"]);
  });

  it("binds a declared asset as its declared kind, whether or not a literal family names it", () => {
    const declared = {
      ...inventory([]),
      fonts: [{ family: "Brand", uses: [] }],
      assets: { Brand: "image", Title: "font" },
    } satisfies PreviewInventory;
    const { fonts, media } = bindInputs(declared, [
      { name: "Brand", role: "asset", source: "https://a.test/brand.png" },
      { name: "Title", role: "asset", source: "https://a.test/title.ttf" },
    ]);

    expect([...fonts.keys()]).toEqual(["Title"]);
    expect([...media.keys()]).toEqual(["Brand"]);
  });
});
