import {
  BufferTarget,
  EncodedAudioPacketSource,
  EncodedPacket,
  EncodedPacketSink,
  EncodedVideoPacketSource,
  MkvOutputFormat,
  Output,
} from "mediabunny";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { decodeStereo, pieceTimes, placeRuns } from "../src/audio-decode.js";
import { matroskaCodecDelay } from "../src/media/matroska.js";

const RATE = 48_000;

/**
 * A Matroska file with a picture from `pictureStart` and a packet of stereo sound of 0.5 at each of
 * `times`, `seconds` long.
 */
async function movie(
  pictureStart: number,
  times: readonly number[],
  seconds: number | readonly number[],
  sampleRate = RATE,
) {
  const target = new BufferTarget();
  const output = new Output({ format: new MkvOutputFormat(), target });
  const video = new EncodedVideoPacketSource("vp8");
  const audio = new EncodedAudioPacketSource("pcm-f32");
  output.addVideoTrack(video);
  output.addAudioTrack(audio);
  await output.start();
  const packet = new EncodedPacket(new Uint8Array(8), "key", pictureStart, 0.1);
  await video.add(packet, {
    decoderConfig: { codec: "vp8", codedHeight: 2, codedWidth: 2 },
  });
  for (const [index, timestamp] of times.entries()) {
    const length = typeof seconds === "number" ? seconds : (seconds[index] ?? 0);
    const data = new Float32Array(Math.round(length * sampleRate) * 2).fill(0.5);
    await audio.add(new EncodedPacket(new Uint8Array(data.buffer), "key", timestamp, length), {
      decoderConfig: { codec: "pcm-f32", numberOfChannels: 2, sampleRate },
    });
  }
  await output.finalize();
  return new Blob([target.buffer as ArrayBuffer]);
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

describe("decodeStereo", () => {
  beforeEach(() => {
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

  const decode = (blob: Blob) => decodeStereo(blob, new AbortController().signal);

  it("leaves silence before late sound and across a gap", async () => {
    const samples = await decode(await movie(0, [0.5, 1.5], 0.5));
    expect(edges(samples)).toEqual([24_000, 48_000, 72_000, 96_000]);
  });

  it("drops the sound before a late picture", async () => {
    const samples = await decode(await movie(0.25, [0, 1], 0.5));
    expect(edges(samples)).toEqual([0, 12_000, 36_000, 60_000]);
  });

  it("keeps a short first packet of untrimmed sound at its time", async () => {
    const samples = await decode(await movie(0, [0, 1], [0.1, 0.5]));
    expect(edges(samples)).toEqual([0, 4_800, 48_000, 72_000]);
  });

  it("decodes a file with no picture packets as sound alone", async () => {
    vi.spyOn(EncodedPacketSink.prototype, "getFirstPacket").mockResolvedValue(null);
    const channel = new Float32Array(100).fill(0.5);
    vi.stubGlobal(
      "OfflineAudioContext",
      class {
        async decodeAudioData() {
          return { getChannelData: () => channel, length: 100, numberOfChannels: 2 };
        }
      },
    );
    const samples = await decode(await movie(0, [1], 0.5));
    expect(edges(samples)).toEqual([0, 100]);
  });

  it("resamples long sound in chunks that meet exactly", async () => {
    vi.stubGlobal(
      "OfflineAudioContext",
      class {
        async decodeAudioData(wav: ArrayBuffer) {
          const header = new DataView(wav);
          const frames = header.getUint32(40, true) / 8;
          const length = Math.round((frames * RATE) / header.getUint32(24, true));
          const channel = new Float32Array(length).fill(0.5);
          return { getChannelData: () => channel, length, numberOfChannels: 2 };
        }
      },
    );
    const samples = await decode(await movie(0, [0], 21, 44_100));
    expect(edges(samples)).toEqual([0, 21 * RATE]);
  });
});

describe("pieceTimes", () => {
  const pieces = [
    { from: 0, to: 648 },
    { from: 648, to: 1608 },
  ];
  const packets = (...times: number[]) => times.map((time) => ({ time, duration: 960 }));

  it("starts a trimmed first piece later by what is missing, whatever follows it", () => {
    expect(pieceTimes(pieces, packets(-312, 648), true)).toEqual([0, 648]);
    const spaced = [{ time: 0, duration: 48_000 }, ...packets(48_000)];
    expect(pieceTimes(pieces, spaced, true)).toEqual([312, 48_000]);
  });

  it("leaves a first piece as long as its packet says", () => {
    const short = [{ time: 0, duration: 648 }, ...packets(48_000)];
    expect(pieceTimes(pieces, short, true)).toEqual([0, 48_000]);
  });

  it("matches from the end when the decoder swallows a packet", () => {
    expect(pieceTimes(pieces, packets(-960, 0, 960), true)).toEqual([312, 960]);
  });

  it("times only the first piece when the pieces aren't one to a packet", () => {
    expect(pieceTimes(pieces, packets(0), true)).toEqual([0]);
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

describe("matroskaCodecDelay", () => {
  const element = (id: number[], content: number[]) => [...id, 0x80 | content.length, ...content];
  const file = new Blob([
    Uint8Array.from([
      ...element([0x1a, 0x45, 0xdf, 0xa3], []),
      0x18,
      0x53,
      0x80,
      0x67,
      0x01,
      0xff,
      0xff,
      0xff,
      0xff,
      0xff,
      0xff,
      0xff,
      ...element([0xec], [0]),
      ...element(
        [0x16, 0x54, 0xae, 0x6b],
        [
          ...element([0xae], element([0xd7], [1])),
          ...element(
            [0xae],
            [...element([0xd7], [2]), ...element([0x56, 0xaa], [0x63, 0x2e, 0xa0])],
          ),
        ],
      ),
    ]),
  ]);

  it("reads the track's encoder padding in seconds", async () => {
    expect(await matroskaCodecDelay(file, 2)).toBe(0.0065);
    expect(await matroskaCodecDelay(file, 1)).toBe(0);
    expect(await matroskaCodecDelay(new Blob(["not a media file"]), 2)).toBe(0);
  });
});
