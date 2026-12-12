import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { decodeStereo, pieceTimes, placeRuns, type AudioIndex } from "../src/audio-decode.js";

const RATE = 48_000;

/** An index of packets of sound, each `[time, duration]` in microseconds, one byte apiece. */
function audioIndex(
  packets: readonly (readonly [number, number])[],
  duration: number,
  { codec = "opus", sampleRate = RATE } = {},
): AudioIndex {
  return {
    codec,
    config: new Uint8Array([1, 2]),
    sampleRate,
    channels: 2,
    start: 0,
    duration,
    packets: Float64Array.from(
      packets.flatMap(([time, length], at) => [at, at + 1, time, length, 1, 0, 0]),
    ),
  };
}

/** The frames where the sound of `samples` starts and stops. */
function edges(samples: Float32Array): number[] {
  const found: number[] = [];
  for (let frame = 0; frame <= samples.length / 2; frame += 1) {
    const sounds = (samples[frame * 2] ?? 0) !== 0;
    if (sounds !== (found.length % 2 === 1)) {
      found.push(frame);
    }
  }
  return found;
}

/**
 * Decodes each chunk to its stated length of sound at 0.5, one chunk at a time. The first `trim`
 * frames are dropped, as a decoder that trims encoder padding does.
 */
class FakeDecoder extends EventTarget {
  static trim = 0;
  static instances: FakeDecoder[] = [];
  state: CodecState = "unconfigured";
  decodeQueueSize = 0;
  maxQueueSize = 0;
  #config: AudioDecoderConfig | null = null;
  #init: AudioDecoderInit;
  #trim = FakeDecoder.trim;
  #idle: Promise<void> = Promise.resolve();

  constructor(init: AudioDecoderInit) {
    super();
    this.#init = init;
    FakeDecoder.instances.push(this);
  }

  static async isConfigSupported(config: AudioDecoderConfig) {
    return { supported: true, config };
  }

  configure(config: AudioDecoderConfig) {
    this.#config = config;
    this.state = "configured";
  }

  decode(chunk: EncodedAudioChunk) {
    if (this.state !== "configured" || !this.#config) {
      throw new DOMException("not configured", "InvalidStateError");
    }
    const { numberOfChannels, sampleRate } = this.#config;
    this.decodeQueueSize += 1;
    this.maxQueueSize = Math.max(this.maxQueueSize, this.decodeQueueSize);
    this.#idle = this.#idle.then(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
      if (this.state === "closed") {
        return;
      }
      this.decodeQueueSize -= 1;
      this.dispatchEvent(new Event("dequeue"));
      const frames = Math.round(((chunk.duration ?? 0) * sampleRate) / 1e6);
      const trimmed = Math.min(frames, this.#trim);
      this.#trim -= trimmed;
      if (frames > trimmed) {
        this.#init.output(fakeAudioData(frames - trimmed, numberOfChannels, sampleRate));
      }
    });
  }

  async flush() {
    await this.#idle;
    if (this.state === "closed") {
      throw new DOMException("closed", "AbortError");
    }
  }

  close() {
    this.state = "closed";
  }
}

function fakeAudioData(numberOfFrames: number, numberOfChannels: number, sampleRate: number) {
  return {
    numberOfChannels,
    numberOfFrames,
    sampleRate,
    copyTo(destination: Float32Array, { frameCount = 0 }: AudioDataCopyToOptions) {
      destination.fill(0.5, 0, frameCount);
    },
    close() {},
  } as unknown as AudioData;
}

/** Resamples by decoding a WAV file, as a browser does, with every frame at 0.5. */
class ResamplingContext {
  async decodeAudioData(wav: ArrayBuffer) {
    const header = new DataView(wav);
    const frames = header.getUint32(40, true) / 8;
    const length = Math.round((frames * RATE) / header.getUint32(24, true));
    const channel = new Float32Array(length).fill(0.5);
    return { getChannelData: () => channel, length, numberOfChannels: 2 };
  }
}

describe("decodeStereo", () => {
  beforeEach(() => {
    FakeDecoder.trim = 0;
    FakeDecoder.instances = [];
    vi.stubGlobal("AudioDecoder", FakeDecoder);
    vi.stubGlobal(
      "EncodedAudioChunk",
      class {
        readonly duration: number;
        constructor(init: EncodedAudioChunkInit) {
          this.duration = init.duration ?? 0;
        }
      },
    );
    vi.stubGlobal(
      "AudioBuffer",
      class {
        readonly channels: Float32Array[];
        readonly length: number;
        readonly numberOfChannels: number;
        readonly sampleRate: number;
        constructor({ length, numberOfChannels, sampleRate }: AudioBufferOptions) {
          this.length = length;
          this.numberOfChannels = numberOfChannels ?? 1;
          this.sampleRate = sampleRate;
          this.channels = Array.from(
            { length: this.numberOfChannels },
            () => new Float32Array(length),
          );
        }
        getChannelData(channel: number) {
          return this.channels[channel];
        }
      },
    );
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  const file = new Blob([new Uint8Array(4096)]);
  const decode = (index: AudioIndex | null, signal = new AbortController().signal) =>
    decodeStereo(file, signal, async () => index);

  it("reports unsupported movie audio instead of losing the picture offset", async () => {
    vi.stubGlobal("AudioDecoder", undefined);
    await expect(decode(audioIndex([[0, 20_000]], 20_000))).rejects.toThrow("WebCodecs");
  });

  it("drops Opus pre-skip once, whether or not the decoder trims it", async () => {
    const opus = audioIndex(
      [
        [-6_500, 20_000],
        [13_500, 20_000],
        [33_500, 20_000],
      ],
      53_500,
    );
    expect(edges(await decode(opus))).toEqual([0, 2_568]);
    FakeDecoder.trim = 312;
    expect(edges(await decode(opus))).toEqual([0, 2_568]);
  });

  it("keeps an empty edit silent even when AAC priming has positive timestamps", async () => {
    const aac = audioIndex(
      [
        [20_000, 20_000],
        [40_000, 20_000],
      ],
      60_000,
      { codec: "mp4a.40.2" },
    );
    expect(edges(await decode({ ...aac, start: 45_000 }))).toEqual([2160, 2880]);
  });

  it("cuts sound outside an AAC edit and leaves silence across a gap", async () => {
    const aac = audioIndex(
      [
        [-10_000, 20_000],
        [10_000, 20_000],
        [30_000, 20_000],
        [100_000, 20_000],
        [120_000, 20_000],
      ],
      130_000,
      { codec: "mp4a.40.2" },
    );
    expect(edges(await decode(aac))).toEqual([0, 2_400, 4_800, 6_240]);
  });

  it("resamples long sound in chunks that meet exactly", async () => {
    vi.stubGlobal("OfflineAudioContext", ResamplingContext);
    const aac = audioIndex([[0, 21e6]], 21e6, { codec: "mp4a.40.2", sampleRate: 44_100 });
    expect(edges(await decode(aac))).toEqual([0, 21 * RATE]);
  });

  it("keeps few packets waiting in the decoder", async () => {
    const packets = Array.from({ length: 200 }, (_, at) => [at * 20_000, 20_000] as const);
    expect(edges(await decode(audioIndex(packets, 4e6)))).toEqual([0, 4 * RATE]);
    expect(FakeDecoder.instances[0]?.maxQueueSize).toBeLessThanOrEqual(16);
    expect(FakeDecoder.instances[0]?.state).toBe("closed");
  });

  it("stops decoding when aborted", async () => {
    const abort = new AbortController();
    const packets = Array.from({ length: 200 }, (_, at) => [at * 20_000, 20_000] as const);
    const decoding = decode(audioIndex(packets, 4e6), abort.signal);
    await vi.waitUntil(() => FakeDecoder.instances[0]?.state === "configured");
    abort.abort();
    await expect(decoding).rejects.toThrow(/abort/i);
    expect(FakeDecoder.instances[0]?.state).toBe("closed");
  });

  it("decodes sound with no index from its first sample", async () => {
    const channel = new Float32Array(100).fill(0.5);
    vi.stubGlobal(
      "OfflineAudioContext",
      class {
        async decodeAudioData() {
          return { getChannelData: () => channel, length: 100, numberOfChannels: 2 };
        }
      },
    );
    expect(edges(await decode(null))).toEqual([0, 100]);
  });
});

describe("pieceTimes", () => {
  const pieces = [
    { from: 0, to: 648 },
    { from: 648, to: 1608 },
  ];
  const packets = (...times: number[]) => times.map((time) => ({ time, duration: 960 }));

  it("starts a trimmed first piece later by what is missing, whatever follows it", () => {
    expect(pieceTimes(pieces, packets(-312, 648))).toEqual([0, 648]);
    const spaced = [{ time: 0, duration: 48_000 }, ...packets(48_000)];
    expect(pieceTimes(pieces, spaced)).toEqual([312, 48_000]);
  });

  it("leaves a first piece as long as its packet says", () => {
    const short = [{ time: 0, duration: 648 }, ...packets(48_000)];
    expect(pieceTimes(pieces, short)).toEqual([0, 48_000]);
  });

  it("matches from the end when the decoder swallows a packet", () => {
    expect(pieceTimes(pieces, packets(-960, 0, 960))).toEqual([312, 960]);
  });

  it("times only the first piece when the pieces aren't one to a packet", () => {
    expect(pieceTimes(pieces, packets(0))).toEqual([0]);
  });
});

describe("placeRuns", () => {
  const pieces = [0, 100, 200].map((from) => ({ from, to: from + 100 }));

  it("ignores jitter, so it makes no clicks", () => {
    expect(placeRuns(pieces, [0, 105, 198], 10)).toEqual([{ from: 0, to: 300, at: 0 }]);
  });

  it("drops what overlaps the sound before it", () => {
    expect(placeRuns(pieces, [0, 60, 160], 10)).toEqual([
      { from: 0, to: 100, at: 0 },
      { from: 140, to: 300, at: 100 },
    ]);
    expect(placeRuns(pieces, [0, 0, 100], 10)).toEqual([
      { from: 0, to: 100, at: 0 },
      { from: 200, to: 300, at: 100 },
    ]);
  });
});
