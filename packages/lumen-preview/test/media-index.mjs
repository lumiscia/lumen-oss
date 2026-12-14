// The browser packet index in both wasm builds, against the committed fixtures in
// crates/media/tests/fixtures and the packets ffprobe read from them.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { LumenMediaError } from "../dist/media/errors.js";
import { openIndexedMedia, probeAudio } from "../dist/media/indexed-media.js";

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

/** [pts in seconds, size, pos, key, discard] per packet, in file order. */
function probed(name, stream) {
  return readFileSync(new URL(`${name}.${stream}.csv`, fixtures), "utf8")
    .trim()
    .split("\n")
    .map((line) => {
      const [pts, size, pos, flags] = line.split(",");
      return [Number(pts), Number(size), Number(pos), flags[0] === "K", flags[1] === "D"];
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
// before it. Video ticks are 1/15360 s in MP4 and 1 ms in WebM unless `timescale` says
// otherwise; audio ticks are samples.
const expected = {
  // The cut keeps pictures at 9, 76 and 142 ms; a frame between them holds the earlier one.
  "short.mp4": {
    frames: 5,
    fps: 30,
    size: [64, 36, 64, 36],
    color: untagged,
    audio: { ...aac, duration: 14_000 },
    shows: [8_984, 8_984, 75_651, 75_651, 142_318],
  },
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
    timescale: 16_000,
  },
  "rotated.mp4": {
    frames: 120,
    fps: 30,
    size: [64, 36, 64, 36],
    rotation: 270,
    color: untagged,
  },
  "ntsc.mp4": {
    frames: 60,
    fps: 30000 / 1001,
    size: [64, 36, 85, 36],
    color: bt709,
    timescale: 30_000,
  },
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
  // The first second of vp9.webm with Vorbis sound.
  "vorbis.webm": { frames: 30, fps: 30, size: [64, 36, 64, 36], color: bt709 },
};

/** Rounds half away from zero, as the index does. */
const round = (value) => Math.sign(value) * Math.round(Math.abs(value));

/**
 * Compares every packet's byte range, sync flag and time. `origin` is the picture start in
 * ffprobe's seconds, `lead` the ticks the index puts before it that FFmpeg does not, and
 * `timescale` the track's ticks per second.
 */
function checkPackets(name, packets, stream, origin, lead, timescale) {
  const rows = probed(name, stream);
  assert.equal(packets.length, rows.length * STRIDE, `${name} ${stream} packet count`);
  const blockHeader = name.endsWith(".webm") ? 4 : 0;
  // ffprobe prints whole microseconds, which snap back to the track's ticks.
  const ticks = (seconds) => Math.round(seconds * timescale);
  rows.forEach(([pts, size, pos, key], i) => {
    const [start, end, time, , sync] = packets.slice(i * STRIDE, (i + 1) * STRIDE);
    assert.deepEqual(
      [start, end - start],
      [pos + blockHeader, size],
      `${name} ${stream} packet ${i} range`,
    );
    assert.equal(sync === 1, key, `${name} ${stream} packet ${i} sync`);
    if (name.endsWith(".webm") && stream === "a") {
      // WebM keeps whole milliseconds, and FFmpeg rounded each Opus time (20k - 6.5 ms) half
      // away from zero.
      assert.equal(round(time / 1000) * 1000, round((pts - origin) * 1e6), `${name} a ${i}`);
    } else {
      const exact = ((ticks(pts) - ticks(origin) + lead) * 1e6) / timescale;
      assert.equal(time, round(exact), `${name} ${stream} packet ${i}`);
    }
  });
}

function checkMovie(name, index, whole, bytes) {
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
  assert.equal(count, whole.packetCount(false), `${name} video packets against whole file`);
  const video = index.writeBatch(false, 0, count);
  assert.deepEqual(video, whole.writeBatch(false, 0, count), `${name} video against whole file`);
  // long.webm is fifteen copies of the VP9 video, remuxed without audio.
  const reference = name === "long.webm" ? "vp9.webm" : name;
  const rows = probed(reference, "v");
  const origin = Math.min(...rows.filter(([, , , , discard]) => !discard).map(([pts]) => pts));
  if (name === "long.webm") {
    const original = readFileSync(new URL(reference, fixtures));
    assert.equal(count, rows.length * 15, `${name} video packet count`);
    let previousEnd = 0;
    for (let i = 0; i < count; i++) {
      const [pts, size, pos, key] = rows[i % rows.length];
      const [start, end, time, , sync] = video.subarray(i * STRIDE);
      const packet = `${name} video packet ${i}`;
      assert.ok(start >= previousEnd && end > start && end <= bytes.length, `${packet} range`);
      previousEnd = end;
      assert.deepEqual(
        bytes.subarray(start, end),
        original.subarray(pos + 4, pos + 4 + size),
        `${packet} payload`,
      );
      const expectedTime = round((pts - origin + 4 * Math.floor(i / rows.length)) * 1e6);
      assert.equal(time, expectedTime, `${packet} timestamp`);
      assert.equal(sync === 1, key, `${packet} sync`);
    }
  } else {
    // FFmpeg moves the first picture of the short edit to zero, leaving sound where it is.
    const lead = name === "short.mp4" ? 138 : 0;
    checkPackets(
      name,
      video,
      "v",
      origin,
      lead,
      want.timescale ?? (name.endsWith(".mp4") ? 15360 : 1000),
    );
  }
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
    const time = want.shows?.[frame] ?? (shown * 1e6) / want.fps;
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
  assert.equal(n, whole.packetCount(true), `${name} audio packets against whole file`);
  const audio = index.writeBatch(true, 0, n);
  assert.deepEqual(audio, whole.writeBatch(true, 0, n), `${name} audio against whole file`);
  checkPackets(name, audio, "a", origin, 0, want.audio.sampleRate);
  assert.equal(index.codec(true), want.audio.codec, name);
  assert.equal(index.channels(), want.audio.channels, name);
  assert.equal(index.sampleRate(), want.audio.sampleRate, name);
  assert.equal(index.audioStart(), want.audio.start, name);
  assert.equal(index.duration(true), want.audio.duration, name);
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
  // The indexer's errors as the preview reports them.
  const defaults = { MediaIndexer, blobCacheBytes: 1 << 20, urlCacheBytes: 1 << 20 };
  const wav = new Uint8Array(64);
  wav.set(new TextEncoder().encode("RIFF\x38\x00\x00\x00WAVEfmt "));
  for (const [name, code, found] of [
    ["sound.mp4", "no_video_track", "audio"],
    ["sound.webm", "no_video_track", "audio"],
    ["tone.wav", "no_video_track", "audio"],
    ["vp8.webm", "unsupported_container", undefined],
  ]) {
    const bytes = name === "tone.wav" ? wav : readFileSync(new URL(name, fixtures));
    await assert.rejects(
      openIndexedMedia(bytes, defaults, new AbortController().signal),
      (error) => error instanceof LumenMediaError && error.code === code && error.found === found,
      name,
    );
  }
  // Movie sound without a picture is left to Web Audio; a picture without sound is the wrong kind.
  const probe = (name) =>
    probeAudio(
      new Blob([readFileSync(new URL(name, fixtures))]),
      MediaIndexer,
      new AbortController().signal,
    );
  assert.equal(await probe("sound.mp4"), null);
  await assert.rejects(
    probe("rotated.mp4"),
    (error) =>
      error instanceof LumenMediaError &&
      error.code === "no_audio_track" &&
      error.found === "video",
  );
  // The picture of vorbis.webm plays; asking for its sound names the track the index left out.
  await assert.rejects(
    probe("vorbis.webm"),
    (error) =>
      error instanceof LumenMediaError &&
      error.code === "track_not_decodable" &&
      error.found === "video" &&
      error.message === "unsupported audio track: WebM audio other than Opus",
  );

  for (const name of Object.keys(expected)) {
    const bytes = readFileSync(new URL(name, fixtures));
    const incremental = indexFile(MediaIndexer, bytes, 1024);
    const whole = indexFile(MediaIndexer, bytes, bytes.length);
    // The first read takes 4 KiB.
    if (bytes.length > 4096) assert.ok(incremental.reads > whole.reads, `${name} read in ranges`);
    try {
      checkMovie(name, incremental.index, whole.index, bytes);
    } finally {
      incremental.index.free();
      whole.index.free();
    }
  }
}

console.log("both wasm builds index the media fixtures as ffprobe does");
