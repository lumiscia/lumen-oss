import { vi } from "vitest";

import type { AudioIndexProbe } from "../../src/audio-decode.js";

type FakeRange = { endMs: number; loop: boolean; startMs: number };

export const audio = {
  clockRunning: false,
  instances: [] as {
    loadAudioTimeline: ReturnType<typeof vi.fn>;
    loadSource: FakeAudioEngine["loadSource"];
    options: {
      mixer: { postMessage(message: unknown, transfer?: Transferable[]): void };
      onClockChange: () => void;
      workletUrl?: unknown;
    };
    pause: ReturnType<typeof vi.fn>;
    play: ReturnType<typeof vi.fn>;
    receiveChunk: ReturnType<typeof vi.fn>;
    removeSource: ReturnType<typeof vi.fn>;
    seekMs: ReturnType<typeof vi.fn>;
    setRange: ReturnType<typeof vi.fn>;
    setRate: ReturnType<typeof vi.fn>;
    setVolume: ReturnType<typeof vi.fn>;
  }[],
  playing: false,
  positionMs: 0,
};

// Follows the engine: an identical timeline is left playing, only a timeline with sound plays, and the position
// wraps round the range, or round the whole timeline when it has none.
export class FakeAudioEngine {
  range: FakeRange | null = null;
  timeline: { durationFrames: number; fps: number } | null = null;
  timelineKey: string | null = null;
  loadAudioTimeline = vi.fn(
    (revision: number | null, length: { durationFrames: number; fps: number }) => {
      const key = revision === null ? null : JSON.stringify([revision, length]);
      if (key === this.timelineKey) {
        return false;
      }
      this.timelineKey = key;
      this.timeline = revision === null ? null : length;
      audio.playing = false;
      audio.positionMs = 0;
      return true;
    },
  );
  play = vi.fn((ms?: number) => {
    audio.positionMs = this.wrap(ms ?? audio.positionMs);
    audio.playing = this.timeline !== null;
  });
  constructor(
    readonly options: {
      mixer: { postMessage(message: unknown, transfer?: Transferable[]): void };
      onClockChange: () => void;
    },
  ) {
    audio.instances.push(this);
  }
  currentTimeMs = () => this.wrap(audio.positionMs);
  dispose() {}
  isClockRunning = () => audio.clockRunning;
  isPlaying = () => audio.playing;
  pause = vi.fn(() => {
    audio.playing = false;
  });
  seekMs = vi.fn((ms: number) => {
    audio.positionMs = this.wrap(ms);
  });
  setRange = vi.fn((range: FakeRange | null) => {
    this.range = range;
  });
  setRate: ReturnType<typeof vi.fn> = vi.fn();
  setVolume: ReturnType<typeof vi.fn> = vi.fn();
  loadSource = vi.fn(async (_id: string, _input: unknown, _probe?: AudioIndexProbe) => {});
  receiveChunk: ReturnType<typeof vi.fn> = vi.fn();
  removeSource: ReturnType<typeof vi.fn> = vi.fn();
  wrap(ms: number) {
    const durationMs = this.timeline
      ? (this.timeline.durationFrames * 1_000) / this.timeline.fps
      : 0;
    const range =
      this.range ?? (durationMs > 0 ? { endMs: durationMs, loop: true, startMs: 0 } : null);
    if (!range) {
      return ms;
    }
    const length = range.endMs - range.startMs;
    return range.loop
      ? range.startMs + ((((ms - range.startMs) % length) + length) % length)
      : Math.min(Math.max(ms, range.startMs), range.endMs);
  }
}
