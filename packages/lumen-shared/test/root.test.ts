import { expect, test } from "vitest";
import {
  Composition,
  composition,
  defineAssets,
  defineComposition,
  defineProps,
  fn,
  nodes as n,
  prop,
  tween,
  type Num,
} from "../src/index.js";

test("two placements share a template but have independent props and timing", () => {
  const props = defineProps({ title: prop.string("Untitled"), level: prop.number(1) });
  const card = defineComposition({
    name: "card",
    timeline: { duration_frames: 30 },
    props,
    root: n.text({ content: props.title }),
    audio: [{ source: "hit", start_seconds: 0, duration_seconds: 1, gain: props.level }],
  });
  const layers = [
    card.clip({ props: { title: "=Hello" } }),
    card.clip({ start_frame: 30, props: { title: "World", level: 0.5 } }),
  ];
  const root = n.multimerge({ layers });
  const music = { source: "theme", start_seconds: 0, duration_seconds: 2 };
  const timeline = { duration_frames: 60 };
  const compositions = [card];
  const film = composition({ compositions, root, timeline, audio: [music] }).toJSON();
  expect(film).toEqual(
    new Composition({ compositions, timeline }).addAudio(music).addOutput(root).toJSON(),
  );
  expect(Object.keys(film.compositions ?? {})).toEqual(["card"]);
  expect(film.compositions?.card).toMatchObject({
    props: {
      title: { type: "string", default: "Untitled" },
      level: { type: "number", default: 1 },
    },
    audio: { clips: [{ gain: "=prop('level')" }] },
  });
  expect(film.compositions?.card?.nodes[0]?.params).toEqual({ content: "=prop('title')" });
  expect(film.nodes.filter((node) => node.type === "clip").map((node) => node.params)).toEqual([
    { composition: "card", props: { title: "==Hello" } },
    { composition: "card", start_frame: 30, props: { title: "World", level: 0.5 } },
  ]);
});

test("a template can configure a track before applying its audio placements", () => {
  const card = defineComposition({
    name: "card",
    audio: [{ source: "hit", track_id: "music", start_seconds: 0, duration_seconds: 1 }],
    build(c) {
      c.addAudioTrack({ id: "music", gain: 0.5 });
      return n.background();
    },
  });
  expect(card.template.audio?.tracks).toEqual([{ id: "music", gain: 0.5 }]);
});

test("functions and audio tracks and clips match their imperative additions", () => {
  const fade = fn("fade(start)", (start: Num) => tween(0, 1, start, 10));
  const track = { id: "music", gain: 0.5 };
  const clip = { source: "theme", track_id: "music", start_seconds: 0, duration_seconds: 2 };
  const root = n.text({ opacity: fade(5) });
  const audio = { tracks: [track], clips: [clip] };
  expect(composition({ functions: [fade], audio, root }).toJSON()).toEqual(
    new Composition()
      .addFunction(fade)
      .addAudioTrack(track)
      .addAudio(clip)
      .addOutput(root)
      .toJSON(),
  );
  const card = defineComposition({
    name: "card",
    functions: [fade],
    audio: { tracks: [track] },
    build(c) {
      c.addAudio(clip);
      return root;
    },
  });
  expect(card.template.audio?.tracks).toEqual([track]);
  expect(composition({ compositions: [card], root: card.clip() }).toJSON().functions).toEqual({
    "fade(start)": "tween(0, 1, start, 10)",
  });
});

test("declared assets are in the JSON by name and kind, and keep their references", () => {
  const assets = defineAssets({ opening: "video", serif: "font" });
  const root = n.media_in({ source: assets.opening });
  const film = composition({ assets, root });
  expect(film.assets.opening).toBe(assets.opening);
  expect(Object.isFrozen(film.assets)).toBe(true);
  expect(film.toJSON()).toEqual({
    assets: { opening: "video", serif: "font" },
    ...composition({ root }).toJSON(),
  });
  expect(composition({ root }).toJSON()).not.toHaveProperty("assets");
  expect(Object.keys(composition({ root }).assets)).toEqual([]);
});

test("declared assets must be references under their own names", () => {
  const { opening } = defineAssets({ opening: "video" });
  const root = n.text();
  expect(() => composition({ assets: { closing: opening }, root })).toThrow(
    'is the asset "opening"',
  );
  expect(() => composition({ assets: { opening: "video" } as never, root })).toThrow(
    "must be a reference from `defineAssets`",
  );
});
