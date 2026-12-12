import { describe, expect, test } from "vitest";

import { defineAssets } from "../src/assets.js";
import { Composition } from "../src/composition.js";
import { nodes } from "../src/nodes.js";

const assets = defineAssets({
  clip: "video",
  font: "font",
  grade: "lut",
  logo: "image",
  music: "audio",
});

describe("asset references in node params", () => {
  test("lower to their alias, a media_in's kind taken from the reference", () => {
    const composition = new Composition();
    composition.addNode(nodes.media_in({ source: assets.clip }));
    composition.addNode({ type: "media_in", params: { source: assets.logo, kind: "image" } });
    composition.addNode(nodes.media_in({ source: "plain.mp4", kind: "video" }));
    composition.addNode({ type: "color_grade", params: { lut_source: assets.grade } });
    composition.addNode(
      nodes.text({
        content: [{ text: "Hi", font_family: assets.font }, { text: "!" }],
        font_family: assets.font,
      }),
    );

    expect(composition.toJSON().nodes.map((node) => node.params)).toEqual([
      { source: "clip", kind: "video" },
      { source: "logo", kind: "image" },
      { source: "plain.mp4", kind: "video" },
      { lut_source: "grade" },
      { content: [{ text: "Hi", font_family: "font" }, { text: "!" }], font_family: "font" },
    ]);
  });

  test("refuse an asset of a kind the param doesn't read, or a kind that disagrees", () => {
    const composition = new Composition();
    // @ts-expect-error a media_in reads images and videos
    expect(() => composition.addNode(nodes.media_in({ source: assets.music }))).toThrow(
      '`media_in` param `source` takes image or video assets, but asset "music" is audio.',
    );
    expect(() =>
      composition.addNode(nodes.media_in({ source: assets.clip, kind: "image" })),
    ).toThrow('`media_in` param `kind` is "image", but asset "clip" is video.');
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

describe("asset references as audio clip sources", () => {
  test("take an audio or video asset, or a source string", () => {
    const composition = new Composition()
      .addAudio({ source: assets.music, startSeconds: 0, durationSeconds: 1 })
      .addAudio({ source: assets.clip, startSeconds: 1, durationSeconds: 1 })
      .addAudio({ source: "voice.wav", startSeconds: 2, durationSeconds: 1 });

    expect(composition.toJSON().audio?.clips.map((clip) => clip.source_id)).toEqual([
      "music",
      "clip",
      "voice.wav",
    ]);
    expect(() =>
      // @ts-expect-error an audio clip plays audio or a video's sound
      composition.addAudio({ source: assets.logo, startSeconds: 0, durationSeconds: 1 }),
    ).toThrow('An audio clip takes audio or video assets, but asset "logo" is image.');
  });
});
