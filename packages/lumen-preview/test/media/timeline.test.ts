import { describe, expect, it, vi } from "vitest";

import { createVideoTimeline, type VideoTimelineIndex } from "../../src/media/timeline.js";

/** An index of `frames` pictures at `fps`, each its own key packet. */
function fakeIndex(fps: number, frames: number, overrides: Partial<VideoTimelineIndex> = {}) {
  return {
    codec: () => "avc1.64001f",
    displayHeight: () => 90,
    displayWidth: () => 160,
    duration: () => (frames / fps) * 1_000_000,
    fps: () => fps,
    frames: () => frames,
    rotation: () => 0,
    seekFrame: vi.fn((frame: number) =>
      frame < frames ? Uint32Array.from([frame, frame]) : undefined,
    ),
    seekFrameAtRate(frame: number, rate: number) {
      return this.seekFrame(Math.floor((frame * fps) / rate));
    },
    ...overrides,
  } satisfies VideoTimelineIndex;
}

const options = { mimeType: "video/mp4", streamId: "clip" };

describe("createVideoTimeline", () => {
  it("numbers frames as the index does at the stream's own rate", () => {
    const index = fakeIndex(25, 50);
    const timeline = createVideoTimeline({ ...options, fps: null, index });

    expect(timeline.metadata).toMatchObject({
      width: 160,
      height: 90,
      duration: 2,
      fps: 25,
      frameCount: 50,
      firstTimestamp: 0,
      codec: "avc1.64001f",
    });
    expect(timeline.seekFrame(7)).toEqual({ first: 7, target: 7 });
    expect(index.seekFrame).toHaveBeenCalledWith(7);
  });

  it("shows the picture on screen at each frame of a requested rate", () => {
    const index = fakeIndex(25, 50);
    const timeline = createVideoTimeline({ ...options, fps: 10, index });

    expect(timeline.metadata).toMatchObject({ fps: 10, frameCount: 20 });
    expect([0, 1, 2, 19].map((frame) => timeline.seekFrame(frame).target)).toEqual([0, 2, 5, 47]);
  });

  it("shows a picture for each frame it lasts at a faster requested rate", () => {
    const timeline = createVideoTimeline({ ...options, fps: 60, index: fakeIndex(30, 30) });

    expect(timeline.metadata.frameCount).toBe(60);
    expect([0, 1, 2, 3, 59].map((frame) => timeline.seekFrame(frame).target)).toEqual([
      0, 0, 1, 1, 29,
    ]);
  });

  it("swaps a sideways picture's size", () => {
    const index = fakeIndex(30, 30, { rotation: () => 90 });
    const timeline = createVideoTimeline({ ...options, fps: null, index });

    expect(timeline.metadata).toMatchObject({ width: 90, height: 160 });
  });

  it("sizes a picture with non-square pixels by its display size, then turns it", () => {
    const index = fakeIndex(30, 30, { displayWidth: () => 213, rotation: () => 270 });
    const timeline = createVideoTimeline({ ...options, fps: null, index });

    expect(timeline.metadata).toMatchObject({ width: 90, height: 213 });
  });

  it("refuses frames outside the video", () => {
    const timeline = createVideoTimeline({ ...options, fps: null, index: fakeIndex(30, 30) });

    expect(() => timeline.seekFrame(30)).toThrow("frame 30 is out of range (30 frames)");
    expect(() => timeline.seekFrame(1.5)).toThrow("out of range");
  });

  it("fails for a track without frames", () => {
    expect(() => createVideoTimeline({ ...options, fps: null, index: fakeIndex(30, 0) })).toThrow(
      'video source "clip": video track has no frames',
    );
  });
});
