import { expect, test } from "vitest";
import {
  Composition,
  composition,
  defineComposition,
  defineProps,
  nodes as n,
  prop,
} from "../src/index.js";

test("two placements share a template but have independent props and timing", () => {
  const props = defineProps({ title: prop.string("Untitled"), level: prop.number(1) });
  const card = defineComposition({
    name: "card",
    duration: 30,
    props,
    root: n.text({ content: props.title }),
    audio: [{ source: "hit", startSeconds: 0, durationSeconds: 1, gain: props.level }],
  });
  const layers = [
    card.clip({ props: { title: "=Hello" } }),
    card.clip({ start: 30, props: { title: "World", level: 0.5 } }),
  ];
  const root = n.multimerge({ layers });
  const music = { source: "theme", startSeconds: 0, durationSeconds: 2 };
  const timeline = { durationFrames: 60 };
  const film = composition({ root, timeline, audio: [music] }).toJSON();
  expect(film).toEqual(new Composition({ timeline }).addAudio(music).addOutput(root).toJSON());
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
    { composition: "card", start: 30, props: { title: "World", level: 0.5 } },
  ]);
});

test("a template can configure a track before applying its audio placements", () => {
  const card = defineComposition({
    name: "card",
    audio: [{ source: "hit", trackId: "music", startSeconds: 0, durationSeconds: 1 }],
    build(c) {
      c.addAudioTrack({ id: "music", gain: 0.5 });
      return n.background();
    },
  });
  expect(card.template.audio?.tracks).toEqual([{ id: "music", gain: 0.5 }]);
});
