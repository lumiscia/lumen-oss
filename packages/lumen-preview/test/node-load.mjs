import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { LumenPreviewController, loadLumenBindings } from "@lumiscia/lumen-preview/node";

const {
  LumenPreviewController: Controller,
  check,
  evaluate,
  mediaDependencies,
  modelInfo,
} = await loadLumenBindings();
assert.equal(Controller, LumenPreviewController);

const controller = new Controller();
controller.loadComposition(
  JSON.stringify({
    timeline: { fps: 30, duration_frames: 90 },
    render_settings: { width: 8, height: 4 },
    nodes: [
      { id: 1, type: "background", params: { width: 8, height: 4, paint: [0, 0, 0, 255] } },
      { id: 2, type: "media_output" },
    ],
    connections: [{ from_node: 1, from_port: "output", to_node: 2, to_port: "source" }],
  }),
);
assert.equal(controller.durationFrames(), 90);
assert.equal(controller.fps(), 30);
assert.equal(controller.width(), 8);

const diagnostics = check(
  JSON.stringify({
    timeline: { fps: 30, duration_frames: 90 },
    render_settings: { width: 8, height: 4 },
    nodes: [
      { id: 1, type: "text", params: { font_family: "Nope Sans" } },
      { id: 2, type: "media_output" },
    ],
    connections: [{ from_node: 1, from_port: "output", to_node: 2, to_port: "source" }],
  }),
);
assert.deepEqual(
  diagnostics.map(({ severity, code, path, node }) => ({ severity, code, path, node })),
  [{ severity: "warning", code: "font.fallback", path: "/nodes/0/params/font_family", node: 1 }],
);
assert.equal(check("{").at(0)?.code, "document.syntax");

const oversized = check(
  JSON.stringify({
    timeline: { fps: 30, duration_frames: 1 },
    render_settings: { width: 8, height: 4 },
    nodes: [
      { id: 1, type: "wgsl_shader", params: { shader: `fn cs_main() {}${" ".repeat(262130)}` } },
      { id: 2, type: "media_output" },
    ],
    connections: [{ from_node: 1, from_port: "output", to_node: 2, to_port: "source" }],
  }),
);
assert.deepEqual(
  oversized.map(({ code, path }) => ({ code, path })),
  [{ code: "node.invalid_param", path: "/nodes/0/params/shader" }],
);
assert.match(oversized[0].message, /262145 bytes; a shader is limited to 262144 bytes/);
assert.throws(
  () => controller.loadComposition("{"),
  (error) => error instanceof Error && error.diagnostics[0]?.code === "document.syntax",
);

const timed = {
  timeline: { fps: 30, duration_frames: 90 },
  render_settings: { width: 8, height: 4 },
  nodes: [
    { id: 1, type: "background", params: { width: 8, height: 4 } },
    { id: 2, type: "opacity", params: { opacity: "=frame / 60" } },
    { id: 3, type: "media_output" },
  ],
  connections: [
    { from_node: 1, from_port: "output", to_node: 2, to_port: "source" },
    { from_node: 2, from_port: "output", to_node: 3, to_port: "source" },
  ],
};
assert.equal(evaluate(timed, { node: 2, param: "opacity", frame: 30 }), 0.5);
assert.equal(evaluate(JSON.stringify(timed), { node: 2, param: "opacity", frame: 15 }), 0.25);
assert.throws(
  () => evaluate(timed, { node: 2, param: "blur", frame: 0 }),
  (error) => error instanceof Error && error.diagnostics[0]?.code === "node.unknown_param",
);

const inventory = mediaDependencies(
  JSON.stringify({
    timeline: { fps: 30, duration_frames: 90 },
    render_settings: { width: 8, height: 4 },
    assets: { "clip.mp4": "video", "song.mp3": "audio" },
    nodes: [
      { id: 1, type: "media_in", params: { source: "clip.mp4" } },
      { id: 2, type: "text", params: { font_family: "Display" } },
      { id: 3, type: "media_output" },
    ],
    connections: [{ from_node: 2, from_port: "output", to_node: 3, to_port: "source" }],
    audio: {
      tracks: [{ id: "t" }],
      clips: [
        { id: "a", source: "song.mp3", track_id: "t", start_seconds: 0, duration_seconds: 0.01 },
      ],
    },
  }),
);
assert.deepEqual(
  inventory.media.map(({ source, kinds }) => ({ source, kinds })),
  [
    { source: "clip.mp4", kinds: ["video"] },
    { source: "song.mp3", kinds: ["audio"] },
  ],
);
assert.deepEqual(inventory.media[0].uses[0].at, { type: "node", node: 1, param: "source" });
assert.deepEqual(inventory.assets, { "clip.mp4": "video", "song.mp3": "audio" });
assert.deepEqual(inventory.fonts, [
  { family: "Display", uses: [{ node: 2, param: "font_family" }] },
]);
assert.throws(
  () => mediaDependencies("{"),
  (error) => error instanceof Error && error.diagnostics[0]?.code === "document.syntax",
);

// Metadata is bound before the plan. Changing the samples changes the duration of the same graph.
const synced = JSON.stringify({
  timeline: { fps: 30, duration_frames: "=ceil(media_duration('song') * fps)" },
  render_settings: { width: 8, height: 4 },
  assets: { song: "audio" },
  audio: {
    tracks: [{ id: "music" }],
    clips: [
      {
        id: "a",
        source: "song",
        track_id: "music",
        start_seconds: 0,
        duration_seconds: "=media_duration('song')",
      },
    ],
  },
  nodes: [
    { id: 1, type: "background" },
    { id: 2, type: "opacity", params: { opacity: "=time / media_duration('song')" } },
    { id: 3, type: "media_output" },
  ],
  connections: [
    { from_node: 1, to_node: 2, to_port: "source" },
    { from_node: 2, to_node: 3, to_port: "source" },
  ],
});
assert.deepEqual(mediaDependencies(synced).timing, { song: ["audio"] });
assert.deepEqual(check(synced), []);
assert.throws(() => controller.loadComposition(synced), /metadata/);
for (const seconds of [2, 1]) {
  const pcm = new Float32Array(48_000 * seconds * 2).fill(0.25);
  controller.setAudioSource("song", pcm);
  controller.loadComposition(synced);
  assert.equal(controller.durationFrames(), 30 * seconds);
  assert.ok(controller.planAudio());
  const chunk = controller.mixAudio(new Float64Array([0, 4095, 4]), 4);
  assert.deepEqual([...chunk], Array(8).fill(0.25));
}
controller.removeAudioSource("song");
assert.throws(() => controller.loadComposition(synced), /metadata/);

// One composition is prepared, loads once, and is dropped by a later preparation, load or clear.
const wide = (width) =>
  JSON.stringify({
    timeline: { fps: 30, duration_frames: 90 },
    render_settings: { width, height: 4 },
    nodes: [
      { id: 1, type: "background" },
      { id: 2, type: "media_output" },
    ],
    connections: [{ from_node: 1, to_node: 2, to_port: "source" }],
  });
const notPrepared = /no composition is prepared/;
assert.deepEqual(controller.prepareComposition(wide(16)), mediaDependencies(wide(16)));
assert.deepEqual(controller.prepareComposition(wide(24)), mediaDependencies(wide(24)));
controller.loadPrepared();
assert.equal(controller.width(), 24);
assert.throws(() => controller.loadPrepared(), notPrepared);
controller.prepareComposition(wide(16));
assert.throws(() => controller.prepareComposition("{"), /./);
assert.throws(() => controller.loadPrepared(), notPrepared);
controller.prepareComposition(wide(16));
controller.loadComposition(wide(32));
assert.throws(() => controller.loadPrepared(), notPrepared);
controller.prepareComposition(wide(16));
controller.discardPrepared();
assert.throws(() => controller.loadPrepared(), notPrepared);
assert.deepEqual(controller.prepareComposition(synced), mediaDependencies(synced));
assert.throws(() => controller.loadPrepared(), /metadata/);
assert.throws(() => controller.loadPrepared(), notPrepared);
assert.equal(controller.width(), 32);
controller.setAudioSource("song", new Float32Array(48_000 * 2));
controller.prepareComposition(synced);
controller.loadPrepared();
assert.equal(controller.durationFrames(), 30);
controller.removeAudioSource("song");
controller.prepareComposition(wide(16));
controller.clear();
assert.throws(() => controller.loadPrepared(), notPrepared);
const picture = JSON.stringify({
  ...JSON.parse(synced),
  audio: undefined,
  assets: { shot: "video" },
  timeline: { fps: 60000 / 1001, duration_frames: "=ceil(media_duration('shot') * fps)" },
  nodes: [
    { id: 1, type: "media_in", params: { source: "shot" } },
    { id: 2, type: "media_output" },
  ],
  connections: [{ from_node: 1, to_node: 2, to_port: "source" }],
});
controller.setVideoMetadata("shot", 32, 18, 60, 60000 / 1001);
controller.loadComposition(picture);
assert.equal(controller.durationFrames(), 60);
controller.clear();

const grid = readFileSync(new URL("../../../crates/3d/tests/fixtures/grid.glb", import.meta.url));
const info = modelInfo(new Uint8Array(grid));
assert.equal(info.animations[0]?.name, "bend");
assert.ok(info.animations[0].duration > 0);
assert.equal(info.materials.length, 1);
assert.throws(() => modelInfo(new Uint8Array(8)), /the model could not be read/);

console.log("@lumiscia/lumen-preview/node loaded the web wasm build");
