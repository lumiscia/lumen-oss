// The browser packet index in both wasm builds, against the committed fixtures in
// crates/media/tests/fixtures and the packets ffprobe read from them.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const fixtures = new URL("../../../crates/media/tests/fixtures/", import.meta.url);
const STRIDE = 7;

/** Indexes `bytes` reading at least `chunk` bytes at a time, as a host reading ranges would. */
function indexFile(MediaIndexer, bytes, chunk) {
  const reader = new MediaIndexer(bytes.length);
  let reads = 0;
  for (;;) {
    const start = reader.position();
    const end = start + Math.max(chunk, reader.needed());
    assert.ok(reader.needed() > 0 && start < bytes.length);
    reads += 1;
    if (reader.feed(bytes.subarray(start, end))) return { index: reader.finish(), reads };
  }
}

/** [pts in µs, size, pos, key] per packet, in file order. */
function probed(name, stream) {
  return readFileSync(new URL(`${name}.${stream}.csv`, fixtures), "utf8")
    .trim()
    .split("\n")
    .map((line) => {
      const [pts, size, pos, flags] = line.split(",");
      return [Math.round(Number(pts) * 1e6), Number(size), Number(pos), flags.startsWith("K")];
    });
}

const bt709 = ["bt709", "bt709", "bt709", false];
const untagged = [undefined, undefined, undefined, undefined];
const tvRange = [undefined, undefined, undefined, false];
const fourSeconds = { start: 0, duration: 4_000_000, channels: 1, sampleRate: 48_000 };
const aac = { ...fourSeconds, codec: "mp4a.40.2" };
const primedAac = { ...aac, first: -21_333 };
const opus = { ...fourSeconds, codec: "opus", first: -6_500 };
// frames, fps, coded and display size, rotation, colour, audio. A dropped frame holds the one
// before it.
const expected = {
  "avc.mp4": { frames: 120, fps: 30, size: [64, 36, 64, 36], color: untagged, audio: primedAac },
  "noedit.mp4": { frames: 120, fps: 30, size: [64, 36, 64, 36], color: untagged, audio: aac },
  // The sound starts half a second before the picture, which is the origin.
  "late.mp4": {
    frames: 120,
    fps: 30,
    size: [64, 36, 64, 36],
    color: untagged,
    audio: { ...aac, duration: 3_500_000 },
  },
  "open.mp4": { frames: 120, fps: 30, size: [64, 36, 64, 36], color: untagged },
  "vfr.mp4": {
    frames: 120,
    fps: 30,
    size: [64, 36, 64, 36],
    color: untagged,
    audio: primedAac,
    dropped: (frame) => frame % 20 === 10,
  },
  "rounded.mp4": {
    frames: 120,
    fps: 30,
    size: [64, 36, 64, 36],
    color: untagged,
    dropped: (frame) => frame % 20 === 10,
  },
  "rotated.mp4": {
    frames: 120,
    fps: 30,
    size: [64, 36, 64, 36],
    rotation: 270,
    color: untagged,
  },
  "ntsc.mp4": { frames: 60, fps: 30000 / 1001, size: [64, 36, 85, 36], color: bt709 },
  "vp9.webm": { frames: 120, fps: 30, size: [64, 36, 64, 36], color: bt709, audio: opus },
  "alpha.webm": {
    frames: 120,
    fps: 30,
    size: [32, 18, 32, 18],
    color: tvRange,
    audio: opus,
    alpha: true,
  },
  "long.webm": { frames: 1800, fps: 30, size: [64, 36, 64, 36], color: bt709 },
};

function checkPackets(name, packets, stream, origin) {
  const rows = probed(name, stream);
  assert.equal(packets.length, rows.length * STRIDE, `${name} ${stream} packet count`);
  const blockHeader = name.endsWith(".webm") ? 4 : 0;
  rows.forEach(([pts, size, pos, key], i) => {
    const [start, end, time, , sync] = packets.slice(i * STRIDE, (i + 1) * STRIDE);
    assert.deepEqual(
      [start, end - start],
      [pos + blockHeader, size],
      `${name} ${stream} packet ${i} range`,
    );
    if (stream === "v") {
      assert.ok(Math.abs(time - (pts - origin)) <= 1, `${name} packet ${i} time ${time}`);
      assert.equal(sync === 1, key, `${name} packet ${i} sync`);
    }
  });
}

function checkMovie(name, index, whole) {
  const want = expected[name];
  assert.equal(index.frames(), want.frames, name);
  assert.ok(Math.abs(index.fps() - want.fps) < 1e-5, name);
  assert.deepEqual(
    [index.width(), index.height(), index.displayWidth(), index.displayHeight()],
    want.size,
    name,
  );
  assert.equal(index.rotation(), want.rotation ?? 0, name);
  assert.deepEqual(
    [index.colorPrimaries(), index.colorTransfer(), index.colorMatrix(), index.fullRange()],
    want.color,
    name,
  );
  assert.equal(index.alpha(), want.alpha ?? false, name);
  assert.equal(index.codec(false).slice(0, 4), name.endsWith(".mp4") ? "avc1" : "vp09", name);

  const count = index.packetCount(false);
  const video = index.writeBatch(false, 0, count);
  assert.deepEqual(video, whole.writeBatch(false, 0, count), `${name} video against whole file`);
  // The index starts both tracks at the first picture; FFmpeg keeps the container's times.
  const origin = Math.min(...probed(name, "v").map(([pts]) => pts));
  checkPackets(name, video, "v", origin);
  for (let i = 0; i < count; i++) {
    const [alphaStart, alphaEnd] = video.slice(i * STRIDE + 5, (i + 1) * STRIDE);
    assert.equal(alphaEnd > alphaStart, want.alpha ?? false, `${name} packet ${i} alpha`);
  }
  assert.equal(index.writeBatch(false, count, 1).length, 0);

  for (let frame = 0; frame < want.frames; frame++) {
    const seek = index.seekFrame(frame);
    assert.deepEqual(seek, whole.seekFrame(frame), `${name} seek ${frame} against whole file`);
    const [first, target] = seek;
    assert.ok(first <= target && target < count, `${name} seek ${frame}`);
    assert.equal(video[first * STRIDE + 4], 1, `${name} seek ${frame} starts on a sync packet`);
    const shown = frame - (want.dropped?.(frame) ? 1 : 0);
    const time = (shown * 1e6) / want.fps;
    assert.ok(
      Math.abs(video[target * STRIDE + 2] - time) <= 1000,
      `${name} frame ${frame} shows ${video[target * STRIDE + 2]} µs, expected ${time}`,
    );
  }
  assert.equal(index.seekFrame(want.frames), undefined);

  assert.equal(index.hasAudio(), want.audio !== undefined, name);
  if (!want.audio) {
    assert.equal(index.channels(), 0);
    assert.throws(() => index.packetCount(true), /no audio track/);
    return;
  }
  const n = index.packetCount(true);
  const audio = index.writeBatch(true, 0, n);
  assert.deepEqual(audio, whole.writeBatch(true, 0, n), `${name} audio against whole file`);
  checkPackets(name, audio, "a", origin);
  assert.equal(index.codec(true), want.audio.codec, name);
  assert.equal(index.channels(), want.audio.channels, name);
  assert.equal(index.sampleRate(), want.audio.sampleRate, name);
  assert.equal(index.audioStart(), want.audio.start, name);
  assert.equal(index.duration(true), want.audio.duration, name);
  // WebM block times are whole milliseconds; the index counts Opus samples.
  const first = probed(name, "a")[0][0] - origin;
  const slack = name.endsWith(".webm") ? 1000 : 1;
  assert.ok(
    Math.abs(audio[2] - first) <= slack,
    `${name} first audio at ${audio[2]}, not ${first}`,
  );
  // AAC priming and Opus pre-skip come before the first sample.
  if (want.audio.first !== undefined) assert.equal(audio[2], want.audio.first, name);
}

for (const variant of ["lumen_wasm", "lumen_wasm_2d"]) {
  const { initSync, MediaIndexer } = await import(`../wasm/${variant}.js`);
  initSync({ module: readFileSync(new URL(`../wasm/${variant}_bg.wasm`, import.meta.url)) });

  assert.throws(() => new MediaIndexer(-1));
  assert.throws(() => new MediaIndexer(1.5));
  const bad = new MediaIndexer(16);
  assert.throws(() => bad.feed(new Uint8Array(3)), /expected at least/);
  assert.throws(() => bad.feed(new Uint8Array(16)));
  assert.throws(() => bad.feed(new Uint8Array(16)), /failed earlier/);
  assert.throws(() => bad.finish(), /not complete/);
  for (const name of ["avc.mp4", "vp9.webm"]) {
    const half = readFileSync(new URL(name, fixtures)).subarray(0, 6000);
    assert.throws(
      () => indexFile(MediaIndexer, half, half.length),
      /truncated|outside the file/,
      name,
    );
  }
  // src/media/indexed-media.ts turns these messages into `no_video_track` and
  // `unsupported_container`.
  for (const [name, message] of [
    ["sound.mp4", /^invalid media container: missing video track$/],
    ["sound.webm", /^invalid media container: missing video track$/],
    ["vp8.webm", /^unsupported media: /],
  ]) {
    const bytes = readFileSync(new URL(name, fixtures));
    assert.throws(() => indexFile(MediaIndexer, bytes, bytes.length), { message }, name);
  }

  for (const name of Object.keys(expected)) {
    const bytes = readFileSync(new URL(name, fixtures));
    const incremental = indexFile(MediaIndexer, bytes, 1024);
    const whole = indexFile(MediaIndexer, bytes, bytes.length);
    // The first read takes 4 KiB.
    if (bytes.length > 4096) assert.ok(incremental.reads > whole.reads, `${name} read in ranges`);
    try {
      checkMovie(name, incremental.index, whole.index);
    } finally {
      incremental.index.free();
      whole.index.free();
    }
  }
}

console.log("both wasm builds index the media fixtures as ffprobe does");
