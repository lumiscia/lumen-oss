import { describe, expect, test } from "vitest";

import { defineAssets, defineProps, nodes as n, composition } from "../src/index.js";
import { Composition } from "../src/composition.js";
import { fn, fps, progress, sec, tween, type Num } from "../src/expression.js";
import { defineComposition, prop } from "../src/template.js";

const fadeIn = fn("fade_in(start)", (start: Num) => tween(0, 1, start, 10));

const titleCard = defineComposition({
  name: "title_card",
  render_settings: { width: 960, height: 360 },
  timeline: { fps: 24, duration_frames: 120 },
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
    const root = new Composition({ compositions: [titleCard] });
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

  test("carries the template's own audio", () => {
    const whoosh = defineComposition({
      name: "whoosh",
      timeline: { duration_frames: 30 },
      props: { level: prop.number(1) },
      build: (composition, { level }) => {
        composition.addAudio({
          source: "whoosh.wav",
          start_seconds: 0,
          duration_seconds: 0.5,
          gain: level,
        });
        return composition.addNode({ type: "background" });
      },
    });
    const root = new Composition({ compositions: [whoosh] });
    root.addNode(whoosh.clip());
    root.addNode(whoosh.clip({ start_frame: 30, reverse: true, props: { level: 0.5 } }));

    expect(root.toJSON().compositions?.whoosh?.audio).toEqual({
      clips: [
        {
          duration_seconds: 0.5,
          id: "main-clip-1",
          source: "whoosh.wav",
          start_seconds: 0,
          track_id: "main",
          gain: "=prop('level')",
        },
      ],
      tracks: [{ id: "main" }],
    });
  });

  test("places a template's picture and sound over the same frames", () => {
    const whoosh = defineComposition({
      name: "whoosh",
      timeline: { duration_frames: 30 },
      props: { level: prop.number(1) },
      audio: [{ source: "whoosh.wav", start_seconds: 0, duration_seconds: 0.5 }],
      build: () => n.background(),
    });
    const placed = whoosh.place({
      start_frame: 12,
      duration_frames: 24,
      range_end_frame: 20,
      on_end: "loop",
      props: { level: progress(0, 30) },
      track_id: "sfx",
      gain: 0.5,
      fade_out_seconds: 0.25,
    });
    const root = new Composition({ compositions: [whoosh] });
    root.addNode(placed.visual);
    root.addAudio(placed.audio);
    const json = root.toJSON();

    const clip = { composition: "whoosh", start_frame: 12, duration_frames: 24 };
    const range = { range_end_frame: 20, on_end: "loop", props: { level: "=progress(0, 30)" } };
    expect(json.nodes[0]?.params).toEqual({ ...clip, ...range });
    expect(json.audio).toEqual({
      clips: [
        { ...clip, ...range, fade_out_seconds: 0.25, gain: 0.5, id: "sfx-clip-1", track_id: "sfx" },
      ],
      tracks: [{ id: "sfx" }],
    });
    expect(whoosh.clip({ start_frame: 12 })).toEqual(whoosh.place({ start_frame: 12 }).visual);
    expect(placed.start_frame.toString()).toBe("=12");
    expect(placed.end_frame.toString()).toBe("=(12 + 24)");
    expect(placed.progress.toString()).toBe("=clamp(((frame - 12) / 24), 0, 1)");
    expect(placed.active.toString()).toBe("=((frame >= 12) && (frame < (12 + 24)))");
  });

  test("leaves end-dependent timing undefined when a placement runs to the parent's end", () => {
    const hit = defineComposition({ name: "hit", build: () => n.background() });
    for (const placed of [
      hit.place({ start_frame: sec(1) }),
      hit.place({ start_frame: sec(1), duration_frames: -1 }),
    ]) {
      expect(placed.active.toString()).toBe("=(frame >= 1s)");
      expect(placed.elapsed_frames.toString()).toBe("=(frame - 1s)");
      expect({ ...placed }).toMatchObject({
        duration_frames: undefined,
        end_frame: undefined,
        progress: undefined,
      });
    }
    const timed = hit.place({ start_frame: "=fps", duration_frames: fps.mul(2) });
    expect(timed.end_frame.toString()).toBe("=(fps + (fps * 2))");
  });

  test("reversed and ping-pong placements can be copied with their picture and no audio", () => {
    const hit = defineComposition({ name: "hit", build: () => n.background() });
    for (const options of [{ reverse: true }, { on_end: "ping_pong" }] as const) {
      const placed = hit.place(options);
      expect({ ...placed }).toMatchObject({ audio: undefined, visual: { params: options } });
      expect(placed.visual).toEqual(hit.clip(options));
      expect(JSON.parse(JSON.stringify(placed))).not.toHaveProperty("audio");
    }
  });

  test("checks a placement's sound against the definition listed under its name", () => {
    const hit = defineComposition({ name: "hit", build: () => n.background() });
    const other = defineComposition({ name: "hit", build: () => n.text() });
    const root = new Composition({ compositions: [hit] });
    expect(() => root.addAudio(other.place().audio)).toThrow("other than the one");
    expect(() => root.addAudio({ ...other.place().audio, gain: 0.5 })).toThrow(
      "other than the one",
    );
    const retimed = { ...hit.place().audio, speed: 2 };
    // @ts-expect-error a placed composition takes no media clip options
    expect(() => root.addAudio(retimed)).toThrow("takes no `speed`");
    expect(() => new Composition().addAudio(hit.place().audio)).toThrow("does not list");
    expect(() => root.addAudio({ composition: "" })).toThrow("needs its name");
    root.addAudio({ composition: "hit", start_frame: 3 });
    expect(root.toJSON().audio?.clips[0]).toEqual({
      composition: "hit",
      start_frame: 3,
      id: "main-clip-1",
      track_id: "main",
    });
  });

  test("lists a placement's sound in a definition's audio", () => {
    const hit = defineComposition({
      name: "hit",
      audio: [{ source: "hit.wav", start_seconds: 0, duration_seconds: 0.25 }],
      build: () => n.background(),
    });
    const placed = hit.place({ start_frame: 6 });
    const card = defineComposition({
      name: "card",
      compositions: [hit],
      audio: [placed.audio],
      root: placed.visual,
    });
    expect(card.template.audio?.clips).toEqual([
      { composition: "hit", start_frame: 6, id: "main-clip-1", track_id: "main" },
    ]);
  });

  test("registers the definitions a composition lists and those they list in turn", () => {
    const strip = defineComposition({
      name: "strip",
      compositions: [titleCard],
      build: (c) => c.addNode(titleCard.clip({ props: { title: "Nested" } })),
    });
    const root = composition({ compositions: [strip], root: strip.clip() });
    expect(Object.keys(root.toJSON().compositions ?? {})).toEqual(["strip", "title_card"]);
    expect(root.compositions).toEqual({ strip, title_card: titleCard });
    expect(Object.isFrozen(root.compositions)).toBe(true);
    expect(root.toJSON().functions).toEqual({ "fade_in(start)": "tween(0, 1, start, 10)" });
    expect(strip.template.timeline).toBeUndefined();

    const listed = composition({ compositions: [titleCard], root: n.background() });
    expect(Object.keys(listed.toJSON().compositions ?? {})).toEqual(["title_card"]);
  });

  test("exposes a definition's name, props, template, assets and compositions", () => {
    const assets = defineAssets({ logo: "image" });
    const props = defineProps({ title: prop.string("Untitled") });
    const card = defineComposition({
      name: "card",
      assets: { logo: assets.logo },
      compositions: [titleCard],
      props,
      root: n.merge({ base: n.media_in({ source: assets.logo }), overlay: titleCard.clip() }),
    });
    expect(card.name).toBe("card");
    expect(card.props).toEqual({ title: { type: "string", default: "Untitled" } });
    expect(card.template.nodes.map((node) => node.type)).toEqual([
      "media_in",
      "clip",
      "merge",
      "media_output",
    ]);
    expect(card.assets).toEqual({ logo: assets.logo });
    expect(card.compositions).toEqual({ title_card: titleCard });
    expect(Object.isFrozen(card)).toBe(true);
  });

  test("rejects a clip of a composition that the root or the definition does not list", () => {
    expect(() => composition({ root: titleCard.clip() })).toThrow(
      "A clip in the root places composition `title_card`, which the root does not list; add it to the `compositions` of the root.",
    );
    expect(() => new Composition().addNode(titleCard.clip())).toThrow("the root does not list");
    expect(() =>
      defineComposition({ name: "strip", build: (c) => c.addNode(titleCard.clip()) }),
    ).toThrow(
      "A clip in `strip` places composition `title_card`, which `strip` does not list; add it to the `compositions` of `strip`.",
    );
    expect(() => defineComposition({ name: "strip", root: titleCard.clip() })).toThrow(
      "which `strip` does not list",
    );
    const strip = defineComposition({
      name: "strip",
      compositions: [titleCard],
      root: titleCard.clip(),
    });
    // Listing `strip` registers `title_card`, but only `strip` lists it.
    expect(() =>
      composition({
        compositions: [strip],
        root: n.merge({ base: strip.clip(), overlay: titleCard.clip() }),
      }),
    ).toThrow("which the root does not list");
  });

  test("checks a clip against the definition that made it, not only its name", () => {
    const scene = defineComposition({ name: "card", root: n.shape_3d() });
    const raster = defineComposition({ name: "card", root: n.background() });
    expect(() => composition({ compositions: [scene], root: raster.clip() })).toThrow(
      "A clip in the root places a composition `card` other than the one the root lists under that name; list the definition the clip comes from instead.",
    );
    expect(() => composition({ compositions: [scene], root: { ...raster.clip(), id: 4 } })).toThrow(
      "other than the one",
    );
    const film = composition({ compositions: [raster], root: raster.clip() });
    expect(Object.getOwnPropertySymbols(film.toJSON().nodes[0])).toEqual([]);
    const outer = defineComposition({ name: "outer", compositions: [raster], root: raster.clip() });
    expect(Object.getOwnPropertySymbols(outer.template.nodes[0])).toEqual([]);
    // A clip written by hand names its composition and nothing else.
    expect(() =>
      composition({ compositions: [raster], root: n.clip({ composition: "card" }) }),
    ).not.toThrow();
  });

  test("takes a clip with an empty composition as a clip of its source", () => {
    const film = composition({ root: n.clip({ composition: "", source: n.background() }) });
    expect(film.toJSON().nodes.map((node) => node.type)).toEqual([
      "background",
      "clip",
      "media_output",
    ]);
  });

  test("rejects two definitions of one name and a definition that reaches itself", () => {
    const impostor = defineComposition({
      name: "title_card",
      build: (c) => c.addNode({ type: "background" }),
    });
    expect(() =>
      composition({ compositions: [titleCard, impostor], root: n.background() }),
    ).toThrow("Two different compositions are named `title_card`.");
    const strip = defineComposition({
      name: "strip",
      compositions: [impostor],
      root: n.background(),
    });
    expect(() => new Composition({ compositions: [titleCard, strip] })).toThrow(
      "Two different compositions are named `title_card`.",
    );

    const inner = defineComposition({ name: "loop", root: n.background() });
    const middle = defineComposition({
      name: "middle",
      compositions: [inner],
      root: n.background(),
    });
    expect(() =>
      defineComposition({ name: "loop", compositions: [middle], root: n.background() }),
    ).toThrow(
      "Composition `loop` reaches itself through `compositions`: `loop` → `middle` → `loop`.",
    );
    expect(() => composition({ compositions: [{ ...titleCard }], root: n.background() })).toThrow(
      "`compositions` takes definitions from `defineComposition`.",
    );
  });

  test("declares the assets of the root and of every registered definition", () => {
    const assets = defineAssets({ logo: "image", music: "audio", reel: "video" });
    const badge = defineComposition({
      name: "badge",
      assets: { logo: assets.logo },
      root: n.media_in({ source: assets.logo }),
    });
    const card = defineComposition({
      name: "card",
      assets: { reel: assets.reel },
      compositions: [badge],
      root: n.merge({ base: n.media_in({ source: assets.reel }), overlay: badge.clip() }),
    });
    expect(card.assets).toEqual({ reel: assets.reel, logo: assets.logo });
    const film = composition({
      assets: { music: assets.music, logo: assets.logo },
      compositions: [card],
      root: card.clip(),
    });
    expect(film.assets).toEqual({ music: assets.music, logo: assets.logo, reel: assets.reel });
    expect(film.toJSON().assets).toEqual({ music: "audio", logo: "image", reel: "video" });

    const other = defineAssets({ logo: "video" });
    expect(() => composition({ assets: other, compositions: [card], root: card.clip() })).toThrow(
      'Asset "logo" is declared as video by the root and as image by `card`.',
    );
    expect(() =>
      defineComposition({
        name: "deck",
        assets: other,
        compositions: [badge],
        root: n.background(),
      }),
    ).toThrow('Asset "logo" is declared as video by `deck` and as image by `badge`.');
  });

  test("takes the root's timeline and render_settings keys", () => {
    const ntsc = defineComposition({
      name: "ntsc",
      render_settings: { width: 640, height: 360 },
      timeline: { fps: 29.97, duration_seconds: 1001.001 },
      root: n.background(),
    });
    expect(ntsc.template.render_settings).toEqual({ width: 640, height: 360 });
    // The exact 30000/1001 rate makes 30000.03 frames; 29.97 would make 30000.
    expect(ntsc.template.timeline).toEqual({ duration_frames: 30_001, fps: 29.97 });
    const inherited = defineComposition({
      name: "inherited",
      timeline: { duration_frames: 45 },
      root: n.background(),
    });
    expect(inherited.template.timeline).toEqual({ duration_frames: 45 });

    expect(() =>
      defineComposition({ name: "x", timeline: { fps: 30 }, root: n.background() }),
    ).toThrow("The `timeline` of composition `x` needs `duration_frames` or `duration_seconds`.");
    expect(() =>
      defineComposition({ name: "x", timeline: { duration_seconds: 2 }, root: n.background() }),
    ).toThrow(
      "The `timeline` of composition `x` needs `fps` to turn `duration_seconds` into frames.",
    );
    for (const timeline of [
      { fps: 30, duration_frames: fps.mul(2) },
      { fps: 30, duration_seconds: fps.div(15) },
    ]) {
      expect(() =>
        defineComposition({ name: "x", timeline: timeline as never, root: n.background() }),
      ).toThrow(
        "The `timeline` of composition `x` takes its duration as a number; a template's duration cannot be an expression.",
      );
    }
    expect(() =>
      defineComposition({ name: "x", timeline: { duration_frames: 0 }, root: n.background() }),
    ).toThrow(
      "`duration_frames` in `timeline` of composition `x` must be a whole number of frames from 1 to 4294967295, got 0.",
    );
  });

  test("registers nothing when a template's function clashes with the composition's", () => {
    const clashing = fn("fade_in(start)", (start: Num) => start as never);
    expect(() => {
      const root = new Composition({ compositions: [titleCard] });
      root.addFunction(clashing);
    }).toThrow("Function `fade_in` already exists.");
  });

  test("binds a declared asset to a template root and keeps the alias in the clip", () => {
    const assets = defineAssets({ logo: "image", film: "video" });
    const props = defineProps({ mark: prop.asset("image") });
    const card = defineComposition({
      name: "card",
      props,
      root: n.media_in({ source: props.mark }),
    });
    const film = composition({
      compositions: [card],
      root: card.clip({ props: { mark: assets.logo } }),
    });
    expect(film.toJSON().nodes[0]?.params).toMatchObject({ props: { mark: "logo" } });
    // @ts-expect-error A video cannot bind an image prop.
    expect(() => card.clip({ props: { mark: assets.film } })).toThrow("image");
  });

  test("binds asset props by name or forwards them, and reads them as media sources", () => {
    const card = defineComposition({
      name: "card",
      props: { photo: prop.asset("image"), reel: prop.asset("video") },
      build: (c, { photo, reel }) => {
        c.addAudio({ source: reel, start_seconds: 0, duration_seconds: 1 });
        return c.addNode({ type: "media_in", params: { source: photo } });
      },
    });
    const deck = defineComposition({
      name: "deck",
      compositions: [card],
      props: { hero: prop.asset("image") },
      build: (c, { hero }) => c.addNode(card.clip({ props: { photo: hero, reel: "=intro.mp4" } })),
    });
    const root = new Composition({ compositions: [deck] });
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
    expect(json.compositions?.card?.audio?.clips[0]).toHaveProperty("source", "=prop('reel')");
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
