import { lumenSchemaVersion, type LumenComposition } from "@lumiscia/lumen-types";
import { describe, expect, test } from "vitest";

import { Composition } from "../src/composition.js";
import {
  ceil,
  fps,
  frame,
  hex,
  key,
  keyframes,
  mediaDuration,
  progress,
  time,
  tween,
  uppercase,
  vec2,
  vec3,
  when,
} from "../src/expression.js";
import { nodes } from "../src/nodes.js";
import { defineComposition } from "../src/template.js";

describe("Composition schema version", () => {
  test("is written as the version the types were generated for", () => {
    expect(new Composition().toJSON().lumenSchemaVersion).toBe(lumenSchemaVersion);
  });
});

describe("Composition node IDs", () => {
  test("skips explicit IDs when allocating automatic IDs", () => {
    const composition = new Composition();

    const explicit = composition.addNode({ id: 1, type: "media_output" });
    const firstAutomatic = composition.addNode({ type: "media_output" });
    const secondAutomatic = composition.addNode({ type: "media_output" });

    expect([explicit.id, firstAutomatic.id, secondAutomatic.id]).toEqual([1, 0, 2]);
  });

  test.each([
    [
      "an explicit ID",
      (composition: Composition) => composition.addNode({ id: 4, type: "media_output" }).id,
    ],
    [
      "an automatic ID",
      (composition: Composition) => composition.addNode({ type: "media_output" }).id,
    ],
  ])("rejects an explicit ID already taken by %s", (_taken, addFirst) => {
    const composition = new Composition();
    const id = addFirst(composition);

    expect(() => composition.addNode({ id, type: "media_output" })).toThrow(
      `Node \`${id}\` already exists.`,
    );
    expect(composition.toJSON().nodes).toHaveLength(1);
  });

  test("a node value's automatic ID skips the explicit ID of the node reading it", () => {
    const composition = new Composition();
    const blur = composition.addNode({
      id: 0,
      type: "blur",
      inputs: { source: nodes.background() },
    });

    expect(blur.id).toBe(0);
    expect(composition.toJSON().connections).toEqual([
      { from_node: 1, to_node: 0, to_port: "source" },
    ]);
  });

  test("automatic IDs skip explicit IDs anywhere in the nodes one addNode adds", () => {
    const composition = new Composition();
    composition.addNode({
      type: "multimerge",
      inputs: {
        layers: [
          nodes.blur({ source: nodes.background() }),
          { id: 1, type: "opacity", inputs: { source: { id: 0, type: "text" } } },
        ],
      },
    });

    expect(composition.toJSON().nodes.map(({ id, type }) => [id, type])).toEqual([
      [2, "background"],
      [3, "blur"],
      [0, "text"],
      [1, "opacity"],
      [4, "multimerge"],
    ]);
  });

  test("an explicit ID repeated in one addNode throws and adds nothing", () => {
    const composition = new Composition();

    expect(() =>
      composition.addNode({
        type: "merge",
        inputs: {
          base: nodes.background(),
          overlay: { id: 0, type: "text" },
          mask: { id: 0, type: "text" },
        },
      }),
    ).toThrow("Node `0` already exists.");
    expect(composition.toJSON().nodes).toEqual([]);
    expect(composition.addNode({ type: "media_output" }).id).toBe(0);
  });
});

describe("Composition connections", () => {
  test("connects to the named target port, by node or by id", () => {
    const composition = new Composition();
    const background = composition.addNode({ type: "background" });
    const title = composition.addNode({ type: "text" });
    const merge = composition.addNode({ type: "merge" });

    composition.connect(background, merge, { to_port: "base" });
    composition.connect(title.id, merge.id, { to_port: "overlay" });

    expect(composition.toJSON().connections).toEqual([
      { from_node: 0, to_node: 2, to_port: "base" },
      { from_node: 1, to_node: 2, to_port: "overlay" },
    ]);
  });

  test("says what a hand-made reference is and what to pass instead", () => {
    const composition = new Composition();
    composition.addNode({ type: "background" });

    expect(() => composition.addNode({ type: "blur", inputs: { source: { id: 0 } } })).toThrow(
      "`{ id: 0 }` is not a node of this composition. Pass the node its `addNode` returned, or the bare id `0`.",
    );
    expect(() =>
      composition.addNode({ type: "blur", inputs: { source: { id: 0, type: "background" } } }),
    ).toThrow(
      'Node `0` already exists. The input `{ id: 0, type: "background" }` would add another, as an object this composition\'s `addNode` did not return is a node value, which adds a node. To read node `0`, pass the node `addNode` returned or the bare id `0`.',
    );
  });

  test("rejects handles of another composition but leaves ids to the engine", () => {
    const composition = new Composition();
    const output = composition.addNode({ type: "media_output" });
    const foreign = new Composition().addNode({ type: "background" });

    expect(() => composition.connect(foreign, output, { to_port: "source" })).toThrow(
      "not a node of this composition",
    );
    expect(composition.toJSON().connections).toEqual([]);

    composition.connect(4, 5, { to_port: "source" });
    expect(composition.toJSON().connections).toEqual([
      { from_node: 4, to_node: 5, to_port: "source" },
    ]);
  });
});

describe("Composition inputs", () => {
  test("connects in the order written, fanning one node out and filling a variadic port", () => {
    const composition = new Composition();
    const background = composition.addNode({ type: "background" });
    const title = composition.addNode({ type: "text" });
    const matte = composition.addNode({ type: "background" });
    const merge = composition.addNode({
      type: "merge",
      inputs: { base: background, overlay: title, mask: matte },
    });
    const blur = composition.addNode({ type: "blur", inputs: { source: merge } });
    const glow = composition.addNode({ type: "opacity", inputs: { source: merge } });
    const stack = composition.addNode({
      type: "multimerge",
      inputs: { layers: [blur, glow.id, title] },
    });

    expect(composition.toJSON().connections).toEqual([
      { from_node: 0, to_node: 3, to_port: "base" },
      { from_node: 1, to_node: 3, to_port: "overlay" },
      { from_node: 2, to_node: 3, to_port: "mask" },
      { from_node: 3, to_node: 4, to_port: "source" },
      { from_node: 3, to_node: 5, to_port: "source" },
      { from_node: 4, to_node: stack.id, to_port: "layers" },
      { from_node: 5, to_node: stack.id, to_port: "layers" },
      { from_node: 1, to_node: stack.id, to_port: "layers" },
    ]);
    expect(composition.toJSON().nodes.every((node) => !("inputs" in node))).toBe(true);
  });

  test("scene ports take bare ids as raster ports do", () => {
    const composition = new Composition();
    const box = composition.addNode({ type: "shape_3d" });
    const sphere = composition.addNode({ type: "shape_3d", params: { shape: "sphere" } });
    const group = composition.addNode({ type: "merge_3d", inputs: { objects: [box.id, sphere] } });
    const render = composition.addNode({ type: "render_3d", inputs: { scene: group.id } });

    expect(composition.toJSON().connections).toEqual([
      { from_node: box.id, to_node: group.id, to_port: "objects" },
      { from_node: sphere.id, to_node: group.id, to_port: "objects" },
      { from_node: group.id, to_node: render.id, to_port: "scene" },
    ]);
  });

  test("reads a named output with `from_port`, of a node or of a node value read once", () => {
    const composition = new Composition();
    const group = composition.addNode({ type: "merge_3d" });
    const render = composition.addNode({ type: "render_3d", inputs: { scene: group } });
    const { color, depth } = render.out;
    const fogged = composition.addNode({ type: "merge", inputs: { base: color, mask: depth } });
    const shaded = nodes.render_3d({ scene: group });
    const lit = composition.addNode({
      type: "merge",
      inputs: { base: shaded, mask: shaded.out.normal },
    });
    composition.connect(render, lit, { to_port: "overlay" });

    expect(composition.toJSON().connections).toEqual([
      { from_node: group.id, to_node: render.id, to_port: "scene" },
      { from_node: render.id, from_port: "color", to_node: fogged.id, to_port: "base" },
      { from_node: render.id, from_port: "depth", to_node: fogged.id, to_port: "mask" },
      { from_node: group.id, to_node: 3, to_port: "scene" },
      { from_node: 3, to_node: lit.id, to_port: "base" },
      { from_node: 3, from_port: "normal", to_node: lit.id, to_port: "mask" },
      { from_node: render.id, to_node: lit.id, to_port: "overlay" },
    ]);
  });

  test("`out` stays out of the composition's JSON", () => {
    const composition = new Composition();
    const shaded = nodes.render_3d({ scene: nodes.merge_3d() });
    const render = composition.addNode({ type: "merge", inputs: { base: shaded.out.color } });

    expect(Object.keys(shaded)).toEqual(["type", "inputs"]);
    expect(JSON.parse(JSON.stringify(composition)).nodes).toEqual([
      { id: 0, type: "merge_3d" },
      { id: 1, type: "render_3d" },
      { id: 2, type: "merge" },
    ]);
    expect("out" in render).toBe(false);
    expect(nodes.shape_3d()).not.toHaveProperty("out");
  });

  test("`connect` reads a named output of a node value its reader added", () => {
    const composition = new Composition();
    const render = nodes.render_3d({ scene: nodes.merge_3d({}) });
    const fogged = composition.addNode({ type: "merge", inputs: { base: render } });
    composition.connect(render.out.depth, fogged, { to_port: "mask" });

    expect(composition.toJSON().connections.at(-1)).toEqual({
      from_node: 1,
      from_port: "depth",
      to_node: fogged.id,
      to_port: "mask",
    });
    expect(() =>
      composition.connect(nodes.render_3d({ scene: 0 }).out.depth, fogged, { to_port: "overlay" }),
    ).toThrow("A `render_3d` node value is read before it is added to this composition.");
  });

  test("a matte read by name connects the packed `matte` output with its name", () => {
    const composition = new Composition();
    const render = nodes.render_3d({ scene: nodes.merge_3d({}), mattes: ["product", "floor"] });
    composition.addNode(
      nodes.merge({ base: render.out.color, overlay: render, mask: render.mattes.floor }),
    );
    const hero = composition.addNode({
      type: "render_3d",
      params: { mattes: ["hero"] },
      inputs: { scene: 0 },
    });
    const blur = composition.addNode({ type: "lens_blur", inputs: { source: hero } });
    composition.connect(hero.mattes.hero, blur, { to_port: "mask" });

    expect(composition.toJSON().connections.filter((c) => c.to_port === "mask")).toEqual([
      { from_node: 1, from_port: "matte", matte: "floor", to_node: 2, to_port: "mask" },
      { from_node: hero.id, from_port: "matte", matte: "hero", to_node: blur.id, to_port: "mask" },
    ]);
    expect(Object.keys(render.mattes)).toEqual(["product", "floor"]);
    expect(Object.keys(render)).not.toContain("mattes");
  });

  test("a spread variant of a node value is a second node, read through its own handle", () => {
    const composition = new Composition();
    const base = nodes.render_3d({ scene: nodes.merge_3d({}) });
    const variant = composition.addNode({ ...base, id: 5, params: { supersample: 2 } });
    composition.addNode({
      type: "merge",
      inputs: { base: variant.out.depth, mask: base.out.depth },
    });

    expect(composition.toJSON().connections.filter((c) => c.to_port !== "scene")).toEqual([
      { from_node: 5, from_port: "depth", to_node: 2, to_port: "base" },
      { from_node: 1, from_port: "depth", to_node: 2, to_port: "mask" },
    ]);
  });

  test("a failed addNode leaves the composition and the next automatic ID as they were", () => {
    const card = defineComposition({
      name: "atomic",
      build: (c) => c.addNode({ type: "background" }),
    });
    const composition = new Composition({ compositions: [card] });
    const foreign = new Composition().addNode({ type: "background" });
    const throwing = Object.defineProperty({}, "title", {
      enumerable: true,
      get: () => {
        throw new Error("boom");
      },
    });
    const before = JSON.stringify(composition);

    expect(() => composition.addNode({ type: "blur", inputs: { source: foreign } })).toThrow(
      "not a node of this composition",
    );
    expect(() =>
      composition.addNode({
        ...card.clip(),
        params: { composition: "atomic", props: throwing },
      }),
    ).toThrow("boom");

    expect(JSON.stringify(composition)).toBe(before);
    expect(composition.addNode({ type: "media_output" }).id).toBe(0);
  });
});

describe("Composition audio", () => {
  test("passes fractional seconds as written, and keeps track settings", () => {
    const composition = new Composition({ timeline: { fps: 24, duration_seconds: 5 } });

    composition.addAudioTrack({ id: "music", name: "Music", gain: 0.5, solo: true }).addAudio({
      source: "intro.wav",
      start_seconds: 0.5004,
      duration_seconds: 2.5,
      range_start_seconds: 1.25,
      range_end_seconds: 3.75,
      track_id: "music",
      gain: 0.8,
      id: "intro",
      name: "Intro",
    });

    expect(composition.toJSON().audio).toEqual({
      clips: [
        {
          duration_seconds: 2.5,
          id: "intro",
          name: "Intro",
          range_end_seconds: 3.75,
          range_start_seconds: 1.25,
          source: "intro.wav",
          start_seconds: 0.5004,
          track_id: "music",
          gain: 0.8,
        },
      ],
      tracks: [{ id: "music", name: "Music", solo: true, gain: 0.5 }],
    });
  });

  test("takes expression gains and fades in seconds", () => {
    const composition = new Composition({ timeline: { duration_seconds: 10 } });

    composition
      .addAudioTrack({ id: "music", gain: when(time.gte(2).and(time.lt(6)), 0.25, 1) })
      .addAudio({
        source: "music.mp3",
        start_seconds: 0,
        duration_seconds: 10,
        track_id: "music",
        fade_in_seconds: 1,
      })
      .addAudio({
        source: "voice.wav",
        start_seconds: 2,
        duration_seconds: 4,
        gain: tween(0, 1, 60, 15),
        fade_out_seconds: 0.5,
      });

    expect(composition.toJSON().audio).toEqual({
      clips: [
        {
          duration_seconds: 10,
          fade_in_seconds: 1,
          id: "music-clip-1",
          source: "music.mp3",
          start_seconds: 0,
          track_id: "music",
        },
        {
          duration_seconds: 4,
          fade_out_seconds: 0.5,
          id: "main-clip-1",
          source: "voice.wav",
          start_seconds: 2,
          track_id: "main",
          gain: "=tween(0, 1, 60, 15)",
        },
      ],
      tracks: [{ id: "music", gain: "=if(((time >= 2) && (time < 6)), 0.25, 1)" }, { id: "main" }],
    });
  });

  test("passes speed, reverse, a looped range and pan", () => {
    const composition = new Composition();

    composition.addAudio({
      source: "a.wav",
      start_seconds: 0,
      duration_seconds: 4,
      range_start_seconds: 0.5,
      range_end_seconds: 0.75,
      on_end: "loop",
      speed: 1.5,
      reverse: true,
      pan: -0.5,
    });

    expect(composition.toJSON().audio?.clips[0]).toEqual({
      duration_seconds: 4,
      id: "main-clip-1",
      on_end: "loop",
      pan: -0.5,
      range_end_seconds: 0.75,
      range_start_seconds: 0.5,
      reverse: true,
      source: "a.wav",
      speed: 1.5,
      start_seconds: 0,
      track_id: "main",
    });
  });

  test("passes fade curves, and crossfades from the clip before on the track", () => {
    const composition = new Composition();

    composition
      .addAudio({ source: "a.wav", start_seconds: 0, duration_seconds: 2, fade_out_seconds: 0.25 })
      .addAudio({ source: "v.wav", start_seconds: 0, duration_seconds: 4, track_id: "voice" })
      .addAudio({
        source: "b.wav",
        start_seconds: 1.5,
        duration_seconds: 2,
        crossfade_seconds: 0.5,
        fade_in_curve: "linear",
        fade_out_curve: "s_curve",
        fade_out_seconds: 1,
      });

    expect(composition.toJSON().audio?.clips).toEqual([
      {
        duration_seconds: 2,
        fade_out_curve: "linear",
        fade_out_seconds: 0.5,
        id: "main-clip-1",
        source: "a.wav",
        start_seconds: 0,
        track_id: "main",
      },
      {
        duration_seconds: 4,
        id: "voice-clip-1",
        source: "v.wav",
        start_seconds: 0,
        track_id: "voice",
      },
      {
        duration_seconds: 2,
        fade_in_curve: "linear",
        fade_in_seconds: 0.5,
        fade_out_curve: "s_curve",
        fade_out_seconds: 1,
        id: "main-clip-2",
        source: "b.wav",
        start_seconds: 1.5,
        track_id: "main",
      },
    ]);
    expect(() =>
      composition.addAudio({
        source: "c.wav",
        start_seconds: 0,
        duration_seconds: 1,
        track_id: "empty",
        crossfade_seconds: 0.5,
      }),
    ).toThrow("which has none");
    expect(() =>
      composition.addAudio({
        source: "c.wav",
        start_seconds: 0,
        duration_seconds: 1,
        crossfade_seconds: 0.5,
        fade_in_seconds: 0.5,
      }),
    ).toThrow("not both");
    expect(() =>
      // @ts-expect-error a clip plays a source or a composition
      composition.addAudio({
        source: "tone",
        start_seconds: 5,
        duration_seconds: 1,
        composition: "child",
      }),
    ).toThrow("a media `source` or a `composition`, not both");
  });

  test("declares the track a clip plays on, numbers default ids, and allows overlap", () => {
    const composition = new Composition();

    composition
      .addAudio({ source: "a.wav", start_seconds: 0, duration_seconds: 2 })
      .addAudio({ source: "b.wav", start_seconds: 1, duration_seconds: 2 })
      .addAudio({ source: "c.wav", start_seconds: 0, duration_seconds: 1, track_id: "voice" });

    const audio = composition.toJSON().audio;
    expect(audio?.tracks).toEqual([{ id: "main" }, { id: "voice" }]);
    expect(audio?.clips.map((clip) => clip.id)).toEqual([
      "main-clip-1",
      "main-clip-2",
      "voice-clip-1",
    ]);
    expect(() => composition.addAudioTrack({ id: "voice", muted: true })).toThrow(
      "Audio track `voice` already exists.",
    );
  });

  test("continues seeded tracks and skips ids taken anywhere in the timeline", () => {
    const clip = { source: "a.wav", start_seconds: 0, duration_seconds: 1 };
    const audio = {
      tracks: [{ id: "voice", muted: true }],
      clips: [
        { ...clip, track_id: "main", id: "main-clip-2", fade_out_curve: "linear" },
        { ...clip, track_id: "voice", id: "main-clip-3" },
      ],
    } as const;
    const composition = new Composition({ audio });
    const before = composition.toJSON().audio;

    expect(() => composition.addAudioTrack({ id: "voice" })).toThrow("already exists");
    composition
      .addAudio({ ...clip, crossfade_seconds: 0.25 })
      .addAudio({ ...clip, id: "main-clip-2" })
      .addAudio({ ...clip, track_id: "voice", id: "main-clip-5" })
      .addAudio(clip)
      .addAudio({ ...clip, track_id: "voice" });

    const after = composition.toJSON().audio;
    expect(before).toEqual(audio);
    expect(after?.tracks).toEqual([...audio.tracks, { id: "main" }]);
    expect(after?.clips[0]).toEqual({ ...audio.clips[0], fade_out_seconds: 0.25 });
    expect(after?.clips[1]).toEqual(audio.clips[1]);
    expect(after?.clips.map((entry) => entry.id)).toEqual([
      "main-clip-2",
      "main-clip-3",
      "main-clip-4",
      "main-clip-2",
      "main-clip-5",
      "main-clip-6",
      "voice-clip-3",
    ]);
  });

  test("a failed gain leaves tracks, crossfades and automatic ids untouched", () => {
    const composition = new Composition();
    const gain = new Composition().addNode(nodes.text()).props.opacity;
    const clip = { source: "a.wav", start_seconds: 0, duration_seconds: 1 };

    expect(() => composition.addAudioTrack({ id: "music", gain })).toThrow("not a node");
    expect(composition.toJSON().audio).toBeUndefined();
    composition.addAudioTrack({ id: "music" }).addAudio(clip);
    const before = composition.toJSON().audio;
    expect(() => composition.addAudio({ ...clip, gain, crossfade_seconds: 0.5 })).toThrow(
      "not a node",
    );
    expect(composition.toJSON().audio).toEqual(before);

    composition.addAudio({ ...clip, crossfade_seconds: 0.25 });
    expect(composition.toJSON().audio?.clips).toEqual([
      { ...clip, id: "main-clip-1", track_id: "main", fade_out_seconds: 0.25 },
      { ...clip, id: "main-clip-2", track_id: "main", fade_in_seconds: 0.25 },
    ]);
  });

  test("copies the audio it is constructed with", () => {
    const audio = {
      tracks: [{ id: "main" }],
      clips: [] as {
        id: string;
        source: string;
        track_id: string;
        start_seconds: number;
        duration_seconds: number;
      }[],
    };
    const composition = new Composition({ audio });

    audio.clips.push({
      id: "late",
      source: "a.wav",
      track_id: "main",
      start_seconds: 0,
      duration_seconds: 1,
    });
    composition.addAudio({ source: "b.wav", start_seconds: 0, duration_seconds: 1 });

    expect(composition.toJSON().audio?.clips.map((clip) => clip.id)).toEqual(["main-clip-1"]);
  });
});

describe("Composition timeline defaults", () => {
  test.each([
    ["defaults to 30 fps", { duration_seconds: 2 }, { duration_frames: 60, fps: 30 }],
    [
      "converts duration_seconds into the frames that cover it",
      { duration_seconds: 2.5, fps: 24 },
      { duration_frames: 60, fps: 24 },
    ],
    [
      "counts a duration a hair past a whole frame in floating point as that frame",
      { duration_seconds: 0.14, fps: 50 },
      { duration_frames: 7, fps: 50 },
    ],
    [
      "converts seconds at the exact rate an NTSC fps plays at, keeping the fps as written",
      { duration_seconds: 1001.001, fps: 29.97 },
      { duration_frames: 30_001, fps: 29.97 },
    ],
    [
      "writes duration_frames as it is",
      { duration_frames: 45, fps: 24 },
      { duration_frames: 45, fps: 24 },
    ],
    [
      "writes a frame expression as it is",
      { duration_frames: ceil(mediaDuration("intro").mul(fps)) },
      { duration_frames: "=ceil((media_duration('intro') * fps))", fps: 30 },
    ],
    [
      "turns a seconds expression into the frames that cover it",
      { duration_seconds: mediaDuration("intro").add(1) },
      { duration_frames: "=ceil(((media_duration('intro') + 1) * fps))", fps: 30 },
    ],
  ] as const)("%s", (_, timeline, expected) => {
    const composition = new Composition({ timeline });

    expect(composition.toJSON().timeline).toEqual(expected);
  });

  test.each([
    [
      "both duration_frames and duration_seconds",
      { duration_frames: 60, duration_seconds: 2 },
      "Pass either `duration_frames` or `duration_seconds` in `timeline`, not both.",
    ],
    [
      "a key the engine does not take",
      { durationFrames: 60 },
      "The `timeline` takes `duration_frames`, `duration_seconds` and `fps`, not `durationFrames`.",
    ],
    [
      "an fps that is no positive f32",
      { fps: 1e-50 },
      "`fps` in `timeline` must be a positive number from 1.4e-45 to 3.4e38, got 1e-50.",
    ],
    [
      "a fractional duration_frames",
      { duration_frames: 1.5 },
      "`duration_frames` in `timeline` must be a whole number of frames from 1 to 4294967295, got 1.5.",
    ],
    [
      "a duration_seconds that comes to no frames",
      { duration_seconds: 0 },
      "`duration_seconds` in `timeline` must come to a whole number of frames from 1 to 4294967295 at 30 fps, got 0 seconds, which is 0 frames.",
    ],
  ])("throws on %s", (_, timeline, message) => {
    expect(() => new Composition({ timeline: timeline as never })).toThrow(new TypeError(message));
  });
});

describe("Composition rich text", () => {
  test("lowers expressions nested in spans and decorations", () => {
    const composition = new Composition();

    composition.addNode({
      type: "text",
      params: {
        content: [
          { text: uppercase("x"), font_size: frame.mul(2), color: hex("#ffffff") },
          { text: "=literal", underline: { extent: vec2(0, progress(0, 30)) }, highlight: null },
        ],
        strikethrough: { offset: frame.sub(4), style: "dashed" },
      },
    });

    expect(composition.toJSON().nodes[0]?.params).toEqual({
      content: [
        { text: "=uppercase('x')", font_size: "=(frame * 2)", color: "=#ffffff" },
        { text: "=literal", underline: { extent: "=vec2(0, progress(0, 30))" }, highlight: null },
      ],
      strikethrough: { offset: "=(frame - 4)", style: "dashed" },
    });
  });
});

describe("Composition vector literals", () => {
  test("writes a vec2 or vec3 of plain numbers as a literal, and keeps it an expression inside one", () => {
    const composition = new Composition();

    composition.addNode({
      type: "camera_3d",
      params: {
        position: vec3(0, 0, 520),
        target: keyframes(frame, key(0, vec3(0, 0, 0)), key(30, vec3(1, 2, 3))),
      },
    });
    composition.addNode({
      type: "shape_2d",
      params: { position: vec2(4, 8), scale: vec2(frame, 1) },
    });

    expect(composition.toJSON().nodes.map((node) => node.params)).toEqual([
      {
        position: [0, 0, 520],
        target: "=keyframes(frame, key(0, vec3(0, 0, 0)), key(30, vec3(1, 2, 3)))",
      },
      { position: [4, 8], scale: "=vec2(frame, 1)" },
    ]);
    expect(vec3(0, 0, 520).toString()).toBe("=vec3(0, 0, 520)");
  });
});

describe("Composition render settings", () => {
  test("fills the canvas a partial render setting leaves out", () => {
    const composition = new Composition({ render_settings: { width: 1280 } });

    expect(composition.toJSON().render_settings).toEqual({ height: 1080, width: 1280 });
  });

  test("toJSON returns what JSON.stringify writes, so changing it leaves the composition as it was", () => {
    const at = new Date(0);
    const composition = new Composition({ metadata: { at, render: () => 1 } });
    composition.addNode({ type: "background", params: { paint: "#ff0000" } });
    const json = composition.toJSON() as { -readonly [K in keyof LumenComposition]: any };

    expect(json.metadata).toEqual({ at: at.toJSON() });
    json.nodes[0].params.paint = "#00ff00";
    json.timeline.fps = 60;
    json.render_settings.width = 10;

    expect(composition.toJSON()).toMatchObject({
      nodes: [{ params: { paint: "#ff0000" } }],
      render_settings: { width: 1920 },
      timeline: { fps: 30 },
    });
  });

  test("writes a blend space only when one is chosen", () => {
    expect(new Composition().toJSON()).not.toHaveProperty("blend_space");
    expect(new Composition({ blend_space: "srgb" }).toJSON().blend_space).toBe("srgb");
  });
});
