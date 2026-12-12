// Run after crates/media/tests/fixtures/generate.sh and LUMEN_WASM_DEMUX=1 just wasm-bindings-debug.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

function indexFile(MediaIndexer, bytes, chunk) {
  const reader = new MediaIndexer(bytes.length);
  for (;;) {
    const start = reader.position();
    const end = start + Math.max(chunk, reader.needed());
    assert.ok(reader.needed() > 0 && start < bytes.length);
    if (reader.feed(bytes.subarray(start, end))) return reader.finish();
  }
}

const fixtures = new URL("../../../crates/media/tests/fixtures/generated/", import.meta.url);
const names = [
  "avc.mp4",
  "vfr.mp4",
  "rounded.mp4",
  "short.mp4",
  "rotated.mp4",
  "vp9.webm",
  "alpha.webm",
  "long.webm",
];
for (const variant of ["lumen_wasm", "lumen_wasm_2d"]) {
  const { initSync, MediaIndexer } = await import(`../wasm/${variant}.js`);
  initSync({ module: readFileSync(new URL(`../wasm/${variant}_bg.wasm`, import.meta.url)) });
  assert.throws(() => new MediaIndexer(-1));
  const bad = new MediaIndexer(16);
  assert.throws(() => bad.feed(new Uint8Array(3)), /expected at least/);
  assert.throws(() => bad.feed(new Uint8Array(16)));
  assert.throws(() => bad.feed(new Uint8Array(16)), /failed earlier/);
  bad.free();

  for (const name of names) {
    const bytes = readFileSync(new URL(name, fixtures));
    const index = indexFile(MediaIndexer, bytes, 4096);
    const whole = indexFile(MediaIndexer, bytes, bytes.length);
    try {
      if (name !== "short.mp4") {
        assert.equal(index.frames(), name === "long.webm" ? 1800 : 120, name);
        assert.ok(Math.abs(index.fps() - 30) < 1e-5);
      }
      assert.equal(index.rotation(), name === "rotated.mp4" ? 270 : 0);
      assert.equal(index.alpha(), name === "alpha.webm");
      const count = index.packetCount(false);
      for (let frame = 0; frame < index.frames(); frame++) {
        const [first, target] = index.seekFrame(frame);
        assert.ok(first <= target && target < count);
        assert.equal(index.writeBatch(false, first, 1)[4], 1);
      }
      assert.equal(index.seekFrame(index.frames()), undefined);
      if (index.hasAudio()) {
        assert.equal(index.seekAudio(-1), undefined);
        assert.ok(index.seekAudio(0));
      }
      for (const audio of index.hasAudio() ? [false, true] : [false]) {
        const n = index.packetCount(audio);
        const packets = index.writeBatch(audio, 0, n);
        assert.equal(packets.length, 7 * n);
        assert.deepEqual(packets, whole.writeBatch(audio, 0, n));
        assert.equal(index.writeBatch(audio, n, 1).length, 0);
      }
    } finally {
      index.free();
      whole.free();
    }
  }
}
