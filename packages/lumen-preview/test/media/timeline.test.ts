import { MP4, MPEG_TS, type InputFormat, type InputVideoTrack } from "mediabunny";
import { describe, expect, it, vi } from "vitest";

import { createVideoTimeline } from "../../src/media/timeline.js";

vi.mock("mediabunny", async (importOriginal) => ({
  ...(await importOriginal<typeof import("mediabunny")>()),
  EncodedPacketSink: class {
    constructor(private readonly track: { packets: { timestamp: number }[] }) {}
    async getFirstPacket() {
      return this.track.packets[0] ?? null;
    }
    async getKeyPacket() {
      return this.track.packets[0];
    }
    async *packets() {
      yield* this.track.packets;
    }
  },
}));

function fakeTrack(
  averagePacketRate: number,
  packetTimes: readonly number[] = [0],
  end = 2,
  format: InputFormat = MP4,
) {
  const computePacketStats = vi.fn(async () => ({
    averageBitrate: 0,
    averagePacketRate,
    packetCount: 100,
  }));
  const track = {
    computeDuration: async () => end,
    computeFrameRateMetrics: async () => ({
      frameRateIsConstant: true,
      underlyingFrameRate: Math.round(averagePacketRate),
    }),
    computePacketStats,
    displayHeight: 90,
    displayWidth: 160,
    getCodecParameterString: async () => "avc1",
    getTimeResolution: async () => 1000,
    id: 1,
    input: { getFormat: async () => format },
    number: 1,
    packets: packetTimes.map((timestamp) => ({ timestamp })),
  } as unknown as InputVideoTrack;
  return { computePacketStats, track };
}

function withFrameRate<T extends { track: InputVideoTrack }>(
  fake: T,
  frameRateIsConstant: boolean,
  underlyingFrameRate: number | null,
): T {
  Object.assign(fake.track, {
    computeFrameRateMetrics: async () => ({ frameRateIsConstant, underlyingFrameRate }),
  });
  return fake;
}

/** Video on a `rate` fps grid with every 20th slot dropped: 300 samples over 315 slots. */
function droppedFrameClip(rate: number, timescale: number) {
  const kept = Array.from({ length: 315 }, (_, slot) => slot).filter((slot) => slot % 20 !== 19);
  const times = kept.map((slot) => Math.round((slot / rate) * timescale) / timescale);
  const end = 315 / rate;
  const fake = withFrameRate(fakeTrack(kept.length / end, times, end), false, rate);
  Object.assign(fake.track, { getTimeResolution: async () => timescale });
  return { ...fake, kept, times };
}

const options = { mimeType: "video/mp4", streamId: "clip" };

describe("createVideoTimeline", () => {
  it("numbers frames at the stream's rate when no fps is requested", async () => {
    const { track } = fakeTrack(25);
    const timeline = await createVideoTimeline({ ...options, fps: null, track });

    expect(timeline.metadata).toMatchObject({ fps: 25, frameCount: 50 });
    expect(timeline.timestampForFrame(5)).toBeCloseTo(0.202);
  });

  it("uses a requested fps without reading any packets", async () => {
    const { computePacketStats, track } = fakeTrack(25);
    const timeline = await createVideoTimeline({ ...options, fps: 10, track });

    expect(timeline.metadata).toMatchObject({ fps: 10, frameCount: 20 });
    expect(timeline.timestampForFrame(5)).toBeCloseTo(0.502);
    expect(computePacketStats).not.toHaveBeenCalled();
  });

  it.each([0, Number.POSITIVE_INFINITY, Number.NaN])(
    "fails rather than guessing when the stream's rate is %s",
    async (rate) => {
      const { track } = fakeTrack(rate);
      await expect(createVideoTimeline({ ...options, fps: null, track })).rejects.toThrow(
        'video source "clip": unable to determine stream frame rate',
      );
    },
  );

  it("counts frames from a late picture's first, whose times a container rounds", async () => {
    const times = Array.from({ length: 90 }, (_, frame) => Math.round(500 + frame / 0.03) / 1000);
    const { track } = fakeTrack(29.9967, times, 3.5);
    const timeline = await createVideoTimeline({ ...options, fps: null, track });

    expect(timeline.metadata).toMatchObject({
      duration: 3,
      firstTimestamp: 0.5,
      fps: 30,
      frameCount: 90,
    });
    const started = times.map(
      (_, frame) => times.filter((time) => time <= timeline.timestampForFrame(frame)).length,
    );
    expect(started).toEqual(times.map((_, frame) => frame + 1));
  });

  it("keeps an average rate that rounding doesn't explain", async () => {
    const { track } = fakeTrack(29.9);
    const timeline = await createVideoTimeline({ ...options, fps: null, track });

    expect(timeline.metadata.fps).toBe(29.9);
  });

  it.each([
    [15360, 30, 315],
    [90, 30, 315],
    // Native rejects a rate that is the time base's inverse.
    [30, 200 / 7, 300],
    // Gaps of 2 and 4 ticks are within native's tolerance of each other, so native calls them even.
    [60, 200 / 7, 300],
  ])(
    "reads #771's dropped-frame clip at a 1/%i time base as native does",
    async (timescale, fps, frameCount) => {
      const { track } = droppedFrameClip(30, timescale);
      const timeline = await createVideoTimeline({ ...options, fps: null, track });

      expect(timeline.metadata.fps).toBeCloseTo(fps, 9);
      expect(timeline.metadata.frameCount).toBe(frameCount);
    },
  );

  it("shows each dropped slot's frame as the sample before it", async () => {
    const { kept, times, track } = droppedFrameClip(30, 15360);
    const timeline = await createVideoTimeline({ ...options, fps: null, track });

    const frames = Array.from({ length: 315 }, (_, frame) => frame);
    const started = frames.map(
      (frame) => times.filter((time) => time <= timeline.timestampForFrame(frame)).length,
    );
    expect(started).toEqual(frames.map((frame) => kept.filter((slot) => slot <= frame).length));
  });

  it("keeps the average rate of a variable-rate clip with no regular grid", async () => {
    const { track } = withFrameRate(fakeTrack(27.4), false, null);
    const timeline = await createVideoTimeline({ ...options, fps: null, track });

    expect(timeline.metadata.fps).toBe(27.4);
  });

  it("keeps a constant 29.97 fps clip at exactly 30000/1001", async () => {
    const { track } = withFrameRate(fakeTrack(29.97), true, 30000 / 1001);
    const timeline = await createVideoTimeline({ ...options, fps: null, track });

    expect(timeline.metadata.fps).toBe(30000 / 1001);
  });

  it("reads a dropped-frame 29.97 fps clip at exactly 30000/1001", async () => {
    const { track } = droppedFrameClip(30000 / 1001, 30000);
    const timeline = await createVideoTimeline({ ...options, fps: null, track });

    expect(timeline.metadata.fps).toBe(30000 / 1001);
  });

  it("starts at the first picture an edit list shows", async () => {
    const { track } = fakeTrack(25, [-0.05, 0.03, -0.01, 0.07]);
    const timeline = await createVideoTimeline({ ...options, fps: null, track });

    expect(timeline.metadata.firstTimestamp).toBe(0.03);
  });

  it("keeps a negative start that no edit list made", async () => {
    const { track } = fakeTrack(10, [-0.6, -0.5], 0.4, MPEG_TS);
    const timeline = await createVideoTimeline({ ...options, fps: null, track });

    expect(timeline.metadata).toMatchObject({ firstTimestamp: -0.6, frameCount: 10 });
  });
});
