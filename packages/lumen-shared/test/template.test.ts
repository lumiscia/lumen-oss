import { describe, expect, test } from "vitest";

import { defineAssets, defineProps, nodes as n, composition } from "../src/index.js";
import { Composition } from "../src/composition.js";
import { fn, progress, sec, tween, type Num } from "../src/expression.js";
import { defineComposition, prop } from "../src/template.js";

const fadeIn = fn("fade_in(start)", (start: Num) => tween(0, 1, start, 10));

const titleCard = defineComposition({
  name: "title_card",
  size: { width: 960, height: 360 },
  fps: 24,
  duration: 120,
  props: { title: prop.string("Untitled"), index: prop.number(1), accent: prop.color() },
  build(c, p) {
    c.addFunction(fadeIn);
    return c.addNode({
      type: "text",
      params: { content: p.title, color: p.accent, opacity: fadeIn(p.index.mul(4)) },
    });
  },
});

describe("defineComposition", () => {
  test("emits the template and a clip per use with its own timing and props", () => {
    const root = new Composition();
    root.addNode(titleCard.clip({ start_frame: 10, props: { title: "Shapes", index: 2 } }));
    root.addNode({
      ...titleCard.clip({
        start_frame: sec(1),
        range_end_frame: 60,
        on_end: "hold",
        props: { title: "=not an expression", accent: "#22d3ee", index: progress(0, 30) },
      }),
      id: 7,
    });
    const json = root.toJSON();

    expect(json.compositions).toEqual({
      title_card: {
        render_settings: { height: 360, width: 960 },
        timeline: { duration_frames: 120, fps: 24 },
        props: {
          title: { type: "string", default: "Untitled" },
          index: { type: "number", default: 1 },
          accent: { type: "color" },
        },
        nodes: [
          {
            id: 0,
            type: "text",
            params: {
              content: "=prop('title')",
              color: "=prop('accent')",
              opacity: "=fade_in((prop('index') * 4))",
            },
          },
          { id: 1, type: "media_output" },
        ],
        connections: [{ from_node: 0, to_node: 1, to_port: "source" }],
      },
    });
    expect(json.functions).toEqual({ "fade_in(start)": "tween(0, 1, start, 10)" });
    expect(json.nodes).toEqual([
      {
        id: 0,
        type: "clip",
        params: {
          composition: "title_card",
          start_frame: 10,
          props: { title: "Shapes", index: 2 },
        },
      },
      {
        id: 7,
        type: "clip",
        params: {
          composition: "title_card",
          start_frame: "=1s",
          range_end_frame: 60,
          on_end: "hold",
          props: {
            title: "==not an expression",
            accent: "#22d3ee",
            index: "=progress(0, 30)",
          },
        },
      },
    ]);
  });

  test("carries the template's own audio, which each clip plays in its own time", () => {
    const whoosh = defineComposition({
      name: "whoosh",
      duration: 30,
      props: { level: prop.number(1) },
      build: (composition, { level }) => {
        composition.addAudio({
          source: "whoosh.wav",
          startSeconds: 0,
          durationSeconds: 0.5,
          gain: level,
        });
        return composition.addNode({ type: "background" });
      },
    });
    const root = new Composition();
    root.addNode(whoosh.clip());
    root.addNode(whoosh.clip({ start_frame: 30, reverse: true, props: { level: 0.5 } }));

    expect(root.toJSON().compositions?.whoosh?.audio).toEqual({
      clips: [
        {
          duration_ms: 500,
          id: "main-clip-1",
          source_id: "whoosh.wav",
          start_ms: 0,
          track_id: "main",
          gain: "=prop('level')",
        },
      ],
      tracks: [{ id: "main" }],
    });
  });

  test("registers nested templates and rejects a second template of the same name", () => {
    const strip = defineComposition({
      name: "strip",
      build: (c) => c.addNode(titleCard.clip({ props: { title: "Nested" } })),
    });
    const root = new Composition();
    root.addNode(strip.clip());
    expect(Object.keys(root.toJSON().compositions ?? {})).toEqual(["strip", "title_card"]);
    expect(strip.template.timeline).toBeUndefined();

    const impostor = defineComposition({
      name: "title_card",
      build: (c) => c.addNode({ type: "background" }),
    });
    expect(() => root.addNode(impostor.clip())).toThrow("Composition `title_card` already exists.");
    expect(() => defineComposition({ name: "x", fps: 30, build: () => 0 })).toThrow(
      "Composition `x` sets `fps` without a `duration`.",
    );
    expect(() => defineComposition({ name: "x", duration: 0, build: () => 0 })).toThrow(
      "Composition `x`'s `duration` must be a whole number of frames from 1 to 4294967295, got 0.",
    );
  });

  test("registers nothing when a template's function clashes with the composition's", () => {
    const root = new Composition().addFunction(
      fn("fade_in(start)", (start: Num) => start as never),
    );

    expect(() => root.addNode(titleCard.clip())).toThrow("Function `fade_in` already exists.");
    expect(root.toJSON().compositions).toBeUndefined();
  });

  test("binds a declared asset to a template root and keeps the alias in the clip", () => {
    const assets = defineAssets({ logo: "image", film: "video" });
    const props = defineProps({ mark: prop.asset("image") });
    const card = defineComposition({
      name: "card",
      props,
      root: n.media_in({ kind: "image", source: props.mark }),
    });
    const film = composition({ root: card.clip({ props: { mark: assets.logo } }) });
    expect(film.toJSON().nodes[0]?.params).toMatchObject({ props: { mark: "logo" } });
    // @ts-expect-error A video cannot bind an image prop.
    expect(() => card.clip({ props: { mark: assets.film } })).toThrow("image");
  });

  test("binds asset props by name or forwards them, and reads them as media sources", () => {
    const card = defineComposition({
      name: "card",
      props: { photo: prop.asset("image"), reel: prop.asset("video") },
      build: (c, { photo, reel }) => {
        c.addAudio({ source: reel, startSeconds: 0, durationSeconds: 1 });
        return c.addNode({ type: "media_in", params: { source: photo } });
      },
    });
    const deck = defineComposition({
      name: "deck",
      props: { hero: prop.asset("image") },
      build: (c, { hero }) => c.addNode(card.clip({ props: { photo: hero, reel: "=intro.mp4" } })),
    });
    const root = new Composition();
    root.addNode(deck.clip({ props: { hero: "hero.png" } }));
    const json = root.toJSON();

    expect(json.compositions?.card?.props).toEqual({
      photo: { type: "asset", kind: "image" },
      reel: { type: "asset", kind: "video" },
    });
    expect(json.compositions?.card?.nodes[0]).toEqual({
      id: 0,
      type: "media_in",
      params: { source: "=prop('photo')" },
    });
    expect(json.compositions?.card?.audio?.clips[0]?.source_id).toBe("=prop('reel')");
    expect(json.compositions?.deck?.nodes[0]).toMatchObject({
      params: { composition: "card", props: { photo: "=prop('hero')", reel: "==intro.mp4" } },
    });
    expect(json.nodes[0]).toMatchObject({ params: { props: { hero: "hero.png" } } });

    const clip = card.clip as (options?: object) => unknown;
    expect(() => clip()).toThrow("Asset prop `photo` of `card` is not set");
    expect(() => clip({ props: { photo: "a.png", reel: "" } })).toThrow(
      "Asset prop `reel` of `card` is not set",
    );
  });
});
