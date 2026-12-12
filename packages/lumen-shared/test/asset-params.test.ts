import { describe, expect, test } from "vitest";

import { defineAssets } from "../src/assets.js";
import { Composition } from "../src/composition.js";
import { defineComposition, prop } from "../src/template.js";
import { nodes } from "../src/nodes.js";

const assets = defineAssets({
  clip: "video",
  font: "font",
  grade: "lut",
  logo: "image",
  music: "audio",
});

describe("asset references in node params", () => {
  test("lower to their alias", () => {
    const composition = new Composition();
    composition.addNode(nodes.media_in({ source: assets.clip }));
    composition.addNode({ type: "media_in", params: { source: assets.logo } });
    composition.addNode(nodes.media_in({ source: "plain.mp4" }));
    composition.addNode({ type: "color_grade", params: { lut_source: assets.grade } });
    composition.addNode(
      nodes.text({
        content: [{ text: "Hi", font_family: assets.font }, { text: "!" }],
        font_family: assets.font,
      }),
    );

    expect(composition.toJSON().nodes.map((node) => node.params)).toEqual([
      { source: "clip" },
      { source: "logo" },
      { source: "plain.mp4" },
      { lut_source: "grade" },
      { content: [{ text: "Hi", font_family: "font" }, { text: "!" }], font_family: "font" },
    ]);
  });

  test("refuse an asset of a kind the param doesn't read", () => {
    const composition = new Composition();
    // @ts-expect-error a media_in reads images and videos
    expect(() => composition.addNode(nodes.media_in({ source: assets.music }))).toThrow(
      '`media_in` param `source` takes image or video assets, but asset "music" is audio.',
    );

    // @ts-expect-error a font family reads fonts
    expect(() => composition.addNode(nodes.text_2d({ font_family: assets.logo }))).toThrow(
      /takes font assets, but asset "logo" is image/,
    );
    // @ts-expect-error opacity reads no asset
    expect(() => composition.addNode(nodes.opacity({ source: 0, opacity: assets.logo }))).toThrow(
      `Asset "logo" is in a param that doesn't read assets.`,
    );
    expect(composition.toJSON().nodes).toEqual([]);
  });
});

describe("asset references as clip props", () => {
  test("bind an asset of the prop's kind, or a video to an audio prop", () => {
    const card = defineComposition({
      name: "card",
      props: { music: prop.asset("audio"), photo: prop.asset("image") },
      build: (c, { music, photo }) => {
        c.addAudio({ source: music, start_seconds: 0, duration_seconds: 1 });
        return c.addNode({ type: "media_in", params: { source: photo } });
      },
    });
    const composition = new Composition({ compositions: [card] });
    composition.addNode(card.clip({ props: { music: assets.clip, photo: assets.logo } }));

    expect(composition.toJSON().nodes[0]).toMatchObject({
      params: { props: { music: "clip", photo: "logo" } },
    });
    expect(() =>
      // @ts-expect-error an image prop binds images
      card.clip({ props: { music: assets.music, photo: assets.clip } }),
    ).toThrow('Prop photo takes image assets, but asset "clip" is video.');
  });
});

describe("asset references as audio clip sources", () => {
  test("take an audio or video asset, or a source string", () => {
    const composition = new Composition()
      .addAudio({ source: assets.music, start_seconds: 0, duration_seconds: 1 })
      .addAudio({ source: assets.clip, start_seconds: 1, duration_seconds: 1 })
      .addAudio({ source: "voice.wav", start_seconds: 2, duration_seconds: 1 });

    expect(
      composition.toJSON().audio?.clips.map((clip) => ("source" in clip ? clip.source : "")),
    ).toEqual(["music", "clip", "voice.wav"]);
    expect(() =>
      // @ts-expect-error an audio clip plays audio or a video's sound
      composition.addAudio({ source: assets.logo, start_seconds: 0, duration_seconds: 1 }),
    ).toThrow('An audio clip takes audio or video assets, but asset "logo" is image.');
  });
});
