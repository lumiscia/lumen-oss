import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { LumenMediaError, toMediaError } from "../../src/media/errors.js";
import { openIndexedMedia } from "../../src/media/indexed-media.js";
import { DEFAULT_BLOB_CACHE_BYTES, DEFAULT_URL_CACHE_BYTES } from "../../src/media/source.js";
import type { MediaSourceDefaults } from "../../src/media/source.js";
import type { VideoSourceRegistration } from "../../src/media/types.js";
import { VideoSession, createVideoRegistration } from "../../src/media/video-session.js";
import { errorMediaFailure } from "../../src/session/errors.js";

vi.mock("../../src/media/indexed-media.js", async (original) => ({
  ...(await original<typeof import("../../src/media/indexed-media.js")>()),
  openIndexedMedia: vi.fn(),
}));

const MICROS = 100_000;
const PACKET_BYTES = 10;

type FakePacket = { frame: number; key: boolean };

/** Decode order for pictures 0..n with B-frames: I0 P3 B1 B2 I4 P7 B5 B6 … */
function reorderedPackets(frames: number): FakePacket[] {
  const packets: FakePacket[] = [];
  for (let gop = 0; gop < frames; gop += 4) {
    const order = [gop, gop + 3, gop + 1, gop + 2].filter((frame) => frame < frames);
    packets.push(...order.map((frame) => ({ frame, key: frame === gop })));
  }
  return packets;
}

/** A media index over `packets`, one picture each at 10 fps, with each packet 10 bytes long. */
function fakeIndex(packets: FakePacket[], { alpha = false } = {}) {
  const presentation = packets
    .map((_, index) => index)
    .sort((a, b) => packets[a]!.frame - packets[b]!.frame);
  return {
    alpha: () => alpha,
    codec: () => "avc1.64001f",
    colorMatrix: (): string | undefined => undefined,
    colorPrimaries: (): string | undefined => undefined,
    colorTransfer: (): string | undefined => undefined,
    config: () => new Uint8Array([1]),
    displayHeight: () => 90,
    displayWidth: () => 160,
    duration: () => packets.length * MICROS,
    fps: () => 10,
    frames: () => packets.length,
    free: vi.fn(),
    hasAudio: () => true,
    audioStart: () => 5,
    channels: () => 2,
    sampleRate: () => 48_000,
    unsupportedAudio: (): string | undefined => undefined,
    fullRange: (): boolean | undefined => undefined,
    height: () => 90,
    packetCount: () => packets.length,
    rotation: () => 0,
    previousSync(before: number) {
      for (let i = before - 1; i >= 0; i--) if (packets[i]!.key) return i;
      return undefined;
    },
    seekFrame(frame: number) {
      const target = presentation[frame];
      if (target === undefined) {
        return undefined;
      }
      let first = target;
      while (!(packets[first]!.key && packets[first]!.frame <= frame)) {
        first -= 1;
      }
      return Uint32Array.from([first, target]);
    },
    seekFrameAtRate(frame: number, rate: number) {
      return this.seekFrame(Math.floor((frame * 10) / rate));
    },
    width: () => 160,
    writeBatch(_audio: boolean, first: number, count: number) {
      return Float64Array.from(
        packets.slice(first, first + count).flatMap((packet, offset) => {
          const start = (first + offset) * PACKET_BYTES;
          const alphaRange = alpha ? [start + 8, start + 10] : [0, 0];
          return [
            start,
            start + 8,
            packet.frame * MICROS,
            MICROS,
            packet.key ? 1 : 0,
            ...alphaRange,
          ];
        }),
      );
    },
  };
}

class FakeVideoFrame {
  closed = false;
  readonly format = "I420";
  readonly codedWidth = 160;
  readonly codedHeight = 90;
  readonly displayWidth = 160;
  readonly displayHeight = 90;
  constructor(readonly timestamp: number) {
    frames.push(this);
  }
  clone() {
    return new FakeVideoFrame(this.timestamp);
  }
  close() {
    this.closed = true;
  }
}

/** Holds two pictures back for reordering, as an H.264 decoder can. */
class FakeVideoDecoder {
  static configs: VideoDecoderConfig[] = [];
  static decoded: number[] = [];
  static resets = 0;
  decodeQueueSize = 0;
  state = "configured";
  private held: number[] = [];
  private needsKey = true;
  constructor(private readonly init: { output(frame: FakeVideoFrame): void }) {}
  configure(config: VideoDecoderConfig) {
    FakeVideoDecoder.configs.push(config);
    this.needsKey = true;
  }
  decode(chunk: { type: string; timestamp: number }) {
    if (this.needsKey && chunk.type !== "key") {
      throw new Error("a key chunk is required");
    }
    this.needsKey = false;
    FakeVideoDecoder.decoded.push(chunk.timestamp / MICROS);
    this.held.push(chunk.timestamp);
    this.held.sort((a, b) => a - b);
    if (this.held.length > 2) {
      this.emit(1);
    }
  }
  async flush() {
    this.emit(this.held.length);
    this.needsKey = true;
  }
  reset() {
    FakeVideoDecoder.resets += 1;
    this.held = [];
    this.state = "unconfigured";
  }
  close() {
    this.state = "closed";
  }
  private emit(count: number) {
    const timestamps = this.held.splice(0, count);
    queueMicrotask(() => {
      for (const timestamp of timestamps) {
        this.init.output(new FakeVideoFrame(timestamp));
      }
    });
  }
  static async isConfigSupported(config: VideoDecoderConfig) {
    return { supported: config.codec.startsWith("avc1"), config };
  }
}

let frames: FakeVideoFrame[];
let reads: [number, number][];

function openWith(packets: FakePacket[], format: "mp4" | "webm" = "mp4", alpha = false) {
  const index = fakeIndex(packets, { alpha });
  vi.mocked(openIndexedMedia).mockResolvedValue({
    index: index as never,
    format,
    source: {
      size: packets.length * PACKET_BYTES,
      read: async (start: number, end: number) => {
        reads.push([start, end]);
        return new Uint8Array(end - start);
      },
    },
  });
  return index;
}

const defaults: MediaSourceDefaults = {
  blobCacheBytes: DEFAULT_BLOB_CACHE_BYTES,
  urlCacheBytes: DEFAULT_URL_CACHE_BYTES,
};

function createSession(options: Omit<VideoSourceRegistration, "source"> = {}) {
  return new VideoSession(
    "clip",
    createVideoRegistration("https://a.test/v.mp4", options),
    defaults,
  );
}

async function shownFrames(session: VideoSession, requested: number[]) {
  const decoded = await session.decodeFrames(requested);
  const shown = [...decoded].map(([frame, payload]) => [frame, payload.picture.timestamp / MICROS]);
  for (const payload of decoded.values()) {
    payload.picture.close();
  }
  return shown;
}

beforeEach(() => {
  frames = [];
  reads = [];
  FakeVideoDecoder.configs = [];
  FakeVideoDecoder.decoded = [];
  FakeVideoDecoder.resets = 0;
  vi.stubGlobal("VideoDecoder", FakeVideoDecoder);
  vi.stubGlobal(
    "EncodedVideoChunk",
    class {
      constructor(init: object) {
        Object.assign(this, init);
      }
    },
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.mocked(openIndexedMedia).mockReset();
});

describe("VideoSession decoding", () => {
  it("decodes reordered pictures in one pass and reads the file in one range", async () => {
    openWith(reorderedPackets(12));
    const session = createSession();

    expect(await shownFrames(session, [0, 1, 2])).toEqual([
      [0, 0],
      [1, 1],
      [2, 2],
    ]);
    expect(await shownFrames(session, [3, 5, 6])).toEqual([
      [3, 3],
      [5, 5],
      [6, 6],
    ]);

    expect(FakeVideoDecoder.decoded).toEqual([0, 3, 1, 2, 4, 7, 5, 6, 8]);
    expect(FakeVideoDecoder.resets).toBe(0);
    expect(reads).toEqual([[0, 118]]);
    session.dispose();
  });

  it("restarts at the key packet before a frame behind or well ahead of the last", async () => {
    openWith(reorderedPackets(12));
    const session = createSession();

    expect(await shownFrames(session, [6])).toEqual([[6, 6]]);
    FakeVideoDecoder.decoded = [];
    expect(await shownFrames(session, [1])).toEqual([[1, 1]]);
    expect(FakeVideoDecoder.decoded.slice(0, 3)).toEqual([0, 3, 1]);
    FakeVideoDecoder.decoded = [];
    expect(await shownFrames(session, [9])).toEqual([[9, 9]]);
    expect(FakeVideoDecoder.decoded[0]).toBe(8);
    expect(FakeVideoDecoder.resets).toBe(2);
    session.dispose();
  });

  it("drains the decoder for the last pictures", async () => {
    openWith(reorderedPackets(8));
    const session = createSession();

    expect(await shownFrames(session, [6, 7])).toEqual([
      [6, 6],
      [7, 7],
    ]);
    session.dispose();
  });

  it("shows a picture again for each frame it lasts at a faster requested rate", async () => {
    openWith(reorderedPackets(8));
    const session = createSession({ fps: 20 });

    expect(await shownFrames(session, [0, 1, 2, 3])).toEqual([
      [0, 0],
      [1, 0],
      [2, 1],
      [3, 1],
    ]);
    expect(FakeVideoDecoder.resets).toBe(0);
    const decoded = await session.decodeFrames([4, 5, 6]);
    const [first, again, next] = [...decoded.values()].map(({ picture }) => picture.identity);
    expect(first).toBe(again);
    expect(next).not.toBe(first);
    for (const payload of decoded.values()) payload.picture.close();
    session.dispose();
  });

  it("retries an AVC recovery point locally and keeps distant seeks fast", async () => {
    openWith(reorderedPackets(100));
    const session = createSession();
    const decode = vi.spyOn(FakeVideoDecoder.prototype, "decode").mockImplementationOnce(() => {
      throw new DOMException("Decoding error", "EncodingError");
    });
    try {
      expect(await shownFrames(session, [82, 83])).toEqual([
        [82, 82],
        [83, 83],
      ]);
      expect(FakeVideoDecoder.decoded[0]).toBe(76);
      FakeVideoDecoder.decoded = [];
      await shownFrames(session, [42]);
      expect(FakeVideoDecoder.decoded[0]).toBe(40);
      FakeVideoDecoder.decoded = [];
      await shownFrames(session, [82]);
      expect(FakeVideoDecoder.decoded[0]).toBe(76);
    } finally {
      decode.mockRestore();
      session.dispose();
    }
  });

  it("keeps each picture with its VP9 alpha picture when shown, shown again and seeked past", async () => {
    openWith(reorderedPackets(12), "webm", true);
    const session = createSession();
    const pairs = async (requested: number[]) => {
      const decoded = await session.decodeFrames(requested);
      const timestamps = [...decoded.values()].map(({ picture }) => [
        picture.color.timestamp / MICROS,
        picture.alpha?.timestamp === undefined ? null : picture.alpha.timestamp / MICROS,
      ]);
      for (const payload of decoded.values()) {
        payload.picture.close();
      }
      return timestamps;
    };

    expect(await pairs([5, 6])).toEqual([
      [5, 5],
      [6, 6],
    ]);
    expect(await pairs([6])).toEqual([[6, 6]]);
    expect(await pairs([1])).toEqual([[1, 1]]);
    expect(FakeVideoDecoder.resets).toBe(2);

    session.dispose();
    await vi.waitFor(() => expect(frames.every((frame) => frame.closed)).toBe(true));
  });

  it("frees the index and every held picture once disposed", async () => {
    const index = openWith(reorderedPackets(12));
    const session = createSession();
    await shownFrames(session, [0]);

    session.dispose();
    await vi.waitFor(() => expect(index.free).toHaveBeenCalledTimes(1));
    expect(frames.every((frame) => frame.closed)).toBe(true);
  });
});

describe("VideoSession audio index", () => {
  const signal = new AbortController().signal;

  it("answers from the index its pictures were set up with, without opening the file again", async () => {
    const index = openWith(reorderedPackets(4));
    const session = createSession({ track: 1 });
    const write = vi.spyOn(index, "writeBatch");
    const setup = session.loadMetadata();
    const abort = new AbortController();
    const cancelled = session.audioIndex(abort.signal);
    abort.abort();
    await expect(cancelled).rejects.toMatchObject({ name: "AbortError" });
    await setup;
    expect(write).not.toHaveBeenCalledWith(true, 0, 4);

    const audio = await session.audioIndex(signal);
    expect(audio).toMatchObject({
      channels: 2,
      codec: "avc1.64001f",
      sampleRate: 48_000,
      start: 5,
    });
    expect(audio?.packets).toHaveLength(4 * 7);
    expect(openIndexedMedia).toHaveBeenCalledTimes(1);
    expect(index.free).not.toHaveBeenCalled();
    session.dispose();
    await vi.waitFor(() => expect(index.free).toHaveBeenCalledTimes(1));
  });

  it("says the file has no audio track as a probe of its own would", async () => {
    const index = openWith(reorderedPackets(4));
    index.hasAudio = () => false;
    const session = createSession();
    await session.loadMetadata();

    await expect(session.audioIndex(signal)).rejects.toMatchObject({ code: "no_audio_track" });
    session.dispose();
  });

  it("names a sound track the index left out while the picture still plays", async () => {
    const index = openWith(reorderedPackets(4));
    index.hasAudio = () => false;
    index.unsupportedAudio = () => "WebM audio other than Opus";
    const session = createSession();
    await session.loadMetadata();
    const error = await session.audioIndex(signal).catch((e: unknown) => e);

    expect(error).toMatchObject({
      code: "track_not_decodable",
      found: "video",
      message: "unsupported audio track: WebM audio other than Opus",
    });
    expect(
      errorMediaFailure(
        toMediaError("decode_failed", "clip", "not loaded", error, { wanted: ["audio"] }),
      ),
    ).toMatchObject({
      code: "media.unsupported",
      found: "video",
      source: "clip",
      wanted: ["audio"],
    });
    session.dispose();
  });

  it("answers nothing when setup never started, failed, or the session was disposed", async () => {
    openWith(reorderedPackets(4));
    const unstarted = createSession();
    expect(await unstarted.audioIndex(signal)).toBeUndefined();
    expect(openIndexedMedia).not.toHaveBeenCalled();

    vi.mocked(openIndexedMedia).mockRejectedValueOnce(new Error("offline"));
    const failed = createSession();
    await expect(failed.loadMetadata()).rejects.toThrow("could not be opened");
    expect(await failed.audioIndex(signal)).toBeUndefined();
    expect(openIndexedMedia).toHaveBeenCalledTimes(1);

    const index = openWith(reorderedPackets(4));
    const disposed = createSession();
    await disposed.loadMetadata();
    disposed.dispose();
    expect(await disposed.audioIndex(signal)).toBeUndefined();

    await vi.waitFor(() => expect(index.free).toHaveBeenCalledTimes(1));
  });
});

describe("VideoSession container metadata", () => {
  async function firstPayload(session: VideoSession) {
    const payload = (await session.decodeFrames([0])).get(0)!;
    payload.picture.close();
    return payload;
  }

  it("gives the decoder and the engine complete colour tags and a pixel aspect ratio", async () => {
    const index = openWith(reorderedPackets(4));
    index.colorPrimaries = () => "smpte170m";
    index.colorTransfer = () => "smpte170m";
    index.colorMatrix = () => "smpte170m";
    index.fullRange = () => true;
    index.displayWidth = () => 213;
    const session = createSession();
    const colorSpace = {
      primaries: "smpte170m",
      transfer: "smpte170m",
      matrix: "smpte170m",
      fullRange: true,
    };

    expect(await session.loadMetadata()).toMatchObject({ width: 213, height: 90 });
    const payload = await firstPayload(session);
    expect(payload).toMatchObject({ width: 213, height: 90, sourceColorSpace: colorSpace });
    expect(FakeVideoDecoder.configs[0]).toMatchObject({
      codedWidth: 160,
      codedHeight: 90,
      colorSpace,
      displayAspectWidth: 213,
      displayAspectHeight: 90,
    });
    session.dispose();
  });

  it("leaves the bitstream's colour to the decoder when the container tags only part", async () => {
    const index = openWith(reorderedPackets(4));
    index.colorMatrix = () => "bt709";
    const session = createSession();

    const payload = await firstPayload(session);
    expect(payload).toMatchObject({
      width: 160,
      height: 90,
      sourceColorSpace: { matrix: "bt709" },
    });
    expect(FakeVideoDecoder.configs[0]).not.toHaveProperty("colorSpace");
    expect(FakeVideoDecoder.configs[0]).not.toHaveProperty("displayAspectWidth");
    session.dispose();
  });

  it("sends untagged square video as the decoder describes it", async () => {
    openWith(reorderedPackets(4));
    const session = createSession();

    const payload = await firstPayload(session);
    expect(payload).toMatchObject({ width: 160, height: 90 });
    expect(payload).not.toHaveProperty("sourceColorSpace");
    session.dispose();
  });
});

describe("VideoSession failures", () => {
  async function failure(options: Omit<VideoSourceRegistration, "source"> = {}) {
    const session = createSession(options);
    const error = await session.loadMetadata().catch((caught: unknown) => caught);
    session.dispose();
    expect(error).toBeInstanceOf(LumenMediaError);
    return errorMediaFailure(error);
  }

  it("refuses a file in a format its formats leave out", async () => {
    const index = openWith(reorderedPackets(4), "webm");
    expect(await failure({ formats: ["mp4"] })).toMatchObject({
      code: "media.unsupported",
      source: "clip",
      wanted: ["video"],
    });
    expect(index.free).toHaveBeenCalledTimes(1);
  });

  it("says a codec this browser doesn't decode is unsupported", async () => {
    const index = openWith(reorderedPackets(4));
    index.codec = () => "hvc1";
    expect(await failure()).toMatchObject({
      code: "media.unsupported",
      source: "clip",
      details: expect.stringContaining("hvc1"),
    });
  });

  it("says a missing track is not found", async () => {
    openWith(reorderedPackets(4));
    expect(await failure({ track: 2 })).toMatchObject({ code: "media.not_found" });
  });

  it("says an audio file is the wrong kind, and that it found audio", async () => {
    vi.mocked(openIndexedMedia).mockRejectedValueOnce(
      new LumenMediaError("no_video_track", "the file holds sound and no video track", {
        found: "audio",
      }),
    );
    expect(await failure()).toMatchObject({
      code: "media.wrong_kind",
      found: "audio",
      source: "clip",
      wanted: ["video"],
    });
  });

  it("opens the source again after a failed open", async () => {
    const session = createSession();
    vi.mocked(openIndexedMedia).mockRejectedValueOnce(new Error("offline"));
    await expect(session.loadMetadata()).rejects.toThrow("could not be opened");
    openWith(reorderedPackets(4));
    await expect(session.loadMetadata()).resolves.toMatchObject({ frameCount: 4 });
    expect(openIndexedMedia).toHaveBeenCalledTimes(2);
    session.dispose();
  });
});

describe("VideoSession disposal", () => {
  it("aborts opening straight away and fails what was waiting on it", async () => {
    let signal: AbortSignal | undefined;
    vi.mocked(openIndexedMedia).mockImplementation(
      (_input, _defaults, abort) =>
        new Promise((_resolve, reject) => {
          signal = abort;
          abort.addEventListener("abort", () => reject(abort.reason));
        }),
    );
    const session = createSession({ fps: 10 });
    const metadata = session.loadMetadata();
    const decode = session.decodeFrames([0]);
    await vi.waitFor(() => expect(signal).toBeDefined());

    session.dispose();

    expect(signal?.aborted).toBe(true);
    await expect(metadata).rejects.toThrow();
    await expect(decode).rejects.toThrow();
  });

  it("opens nothing once disposed", async () => {
    const session = createSession();
    session.dispose();

    await expect(session.loadMetadata()).rejects.toThrow();
    await expect(session.decodeFrames([0])).resolves.toEqual(new Map());
    expect(openIndexedMedia).not.toHaveBeenCalled();
  });
});
