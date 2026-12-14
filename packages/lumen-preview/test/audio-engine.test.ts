import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { OpenedAudio } from "../src/audio-decode.js";
import { AUDIO_STALL_TIMEOUT_MS, LumenAudioEngine, playbackPieces } from "../src/audio-engine.js";

import { LUMEN_AUDIO_SAMPLE_RATE } from "../src/audio-protocol.js";
import { errorMediaFailure } from "../src/media/errors.js";

// What `openAudio` gives the next source loaded, in place of decoding it.
const opening = vi.hoisted(() => ({ next: null as OpenedAudio | null }));
vi.mock("../src/audio-decode.js", async (original) => {
  const actual = await original<typeof import("../src/audio-decode.js")>();
  return {
    ...actual,
    openAudio: (...args: Parameters<typeof actual.openAudio>) => {
      const next = opening.next;
      opening.next = null;
      return next ? Promise.resolve(next) : actual.openAudio(...args);
    },
  };
});

type Posted = {
  end?: number;
  failure?: unknown;
  frames?: number;
  generation?: number;
  holdFrames?: number;
  id?: string;
  pieces?: Float64Array;
  rate?: number;
  range?: unknown;
  request?: number;
  start?: number;
  startSample?: number;
  type: string;
};

type FakeGain = {
  connected: boolean;
  gain: { setTargetAtTime: ReturnType<typeof vi.fn>; value: number };
};

type Fakes = ReturnType<typeof installFakes>;

function installFakes() {
  const fakes = {
    addModule: (): Promise<void> => Promise.resolve(),
    contexts: [] as {
      closed: boolean;
      currentTime: number;
      onstatechange: (() => void) | null;
      state: string;
    }[],
    decoded: [] as number[],
    gains: [] as FakeGain[],
    decodeError: null as Error | null,
    decodeGates: new Map<number, Promise<void>>(),
    nodes: [] as { connected: boolean; onmessage: (message: unknown) => void; posted: Posted[] }[],
    mixer: {
      posted: [] as Posted[],
      postMessage(message: Posted) {
        fakes.mixer.posted.push(message);
      },
    },
  };

  vi.stubGlobal("location", { origin: "https://app.test" });

  vi.stubGlobal("origin", "https://app.test");
  vi.stubGlobal("document", { baseURI: "https://app.test/" });
  vi.stubGlobal(
    "AudioContext",
    class {
      audioWorklet = { addModule: () => fakes.addModule() };
      closed = false;
      currentTime = 0;
      destination = {};
      onstatechange: (() => void) | null = null;
      state = "running";
      constructor() {
        fakes.contexts.push(this);
      }
      close = async () => {
        this.closed = true;
      };
      createGain = () => {
        const gain: FakeGain & { connect(): void; disconnect(): void } = {
          connect: () => {
            gain.connected = true;
          },
          connected: false,
          disconnect: () => {
            gain.connected = false;
          },
          gain: { setTargetAtTime: vi.fn(), value: 1 },
        };
        fakes.gains.push(gain);
        return gain;
      };
      resume = async () => {};
    },
  );
  vi.stubGlobal(
    "AudioWorkletNode",
    class {
      connected = false;
      posted: Posted[] = [];
      port = {
        onmessage: null as ((event: { data: unknown }) => void) | null,
        postMessage: (message: Posted) => this.posted.push(message),
      };
      onmessage = (data: unknown) => this.port.onmessage?.({ data });
      constructor() {
        fakes.nodes.push(this);
      }
      connect() {
        this.connected = true;
      }
      disconnect() {
        this.connected = false;
      }
    },
  );
  vi.stubGlobal(
    "OfflineAudioContext",
    class {
      decodeAudioData = async (bytes: ArrayBuffer) => {
        const marker = new Uint8Array(bytes)[0] ?? 0;
        await fakes.decodeGates.get(marker);
        if (marker === 0) {
          throw new DOMException("Unable to decode audio data", "EncodingError");
        }
        fakes.decoded.push(marker);
        const channel = new Float32Array(4).fill(marker / 10);
        return {
          length: channel.length,
          numberOfChannels: 2,
          sampleRate: LUMEN_AUDIO_SAMPLE_RATE,
          getChannelData: () => channel,
        };
      };
    },
  );
  return fakes;
}

let fakes: Fakes;

function createEngine(): LumenAudioEngine {
  return new LumenAudioEngine({ mixer: fakes.mixer, workletUrl: "worklet.js" });
}

const LENGTH = { durationFrames: 240, fps: 24 };

const revisions = new Map<string, number>();

/** The revision of a plan of a clip of each source, the same for the same sources. */
function timeline(...sourceIds: string[]): number | null {
  if (sourceIds.length === 0) {
    return null;
  }
  const key = sourceIds.join();
  const revision = revisions.get(key) ?? revisions.size + 1;
  revisions.set(key, revision);
  return revision;
}

function postedOfType(posted: readonly Posted[] | undefined, type: string): Posted[] {
  return (posted ?? []).filter((message) => message.type === type);
}

async function settled(fakes: Fakes): Promise<void> {
  await vi.waitFor(() => expect(fakes.nodes.length).toBeGreaterThan(0));
  await vi.waitFor(() =>
    expect(postedOfType(fakes.nodes[0]?.posted, "play").length).toBeGreaterThan(0),
  );
}

describe("LumenAudioEngine", () => {
  beforeEach(() => {
    fakes = installFakes();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("touches no Web Audio or worker for a composition without clips", async () => {
    const engine = createEngine();

    for (const revision of [null, timeline()]) {
      engine.loadAudioTimeline(revision, LENGTH);
      engine.play(0);
    }

    expect(engine.isPlaying()).toBe(false);
    expect(fakes.contexts).toEqual([]);
    expect(fakes.mixer.posted).toEqual([]);
  });

  it("never starts when paused while the worklet is loading", async () => {
    let finishLoading = () => {};
    fakes.addModule = () => new Promise((resolve) => (finishLoading = resolve));
    const engine = createEngine();
    engine.loadAudioTimeline(timeline("a"), LENGTH);

    engine.play(500);
    engine.pause();
    finishLoading();
    await vi.waitFor(() => expect(fakes.nodes).toHaveLength(1));
    await Promise.resolve();

    expect(engine.isPlaying()).toBe(false);
    expect(engine.currentTimeMs()).toBe(500);
    expect(postedOfType(fakes.nodes[0]?.posted, "play")).toEqual([]);
  });

  it("creates nothing when disposed while the worklet is loading", async () => {
    let finishLoading = () => {};
    fakes.addModule = () => new Promise((resolve) => (finishLoading = resolve));
    const engine = createEngine();
    engine.loadAudioTimeline(timeline("a"), LENGTH);

    engine.play(0);
    engine.dispose();
    finishLoading();
    await new Promise((resolve) => setTimeout(resolve));

    expect(fakes.nodes).toEqual([]);
    expect(fakes.contexts).toHaveLength(1);
    expect(fakes.contexts[0]?.closed).toBe(true);
    expect(fakes.mixer.posted).toEqual([]);

    engine.play(0);
    await engine.loadSource("a", new Uint8Array([1]));
    expect(engine.isPlaying()).toBe(false);
    expect(fakes.contexts).toHaveLength(1);
    expect(fakes.decoded).toEqual([]);
  });

  it("reports a worklet that fails to load, and tries it again on the next play", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    fakes.addModule = () => Promise.reject(new Error("blocked"));
    const onError = vi.fn();
    const engine = new LumenAudioEngine({
      onError,
      mixer: fakes.mixer,
      workletUrl: "worklet.js",
    });
    engine.loadAudioTimeline(timeline("a"), LENGTH);

    engine.play(0);
    await vi.waitFor(() =>
      expect(onError).toHaveBeenCalledWith(expect.stringContaining("blocked")),
    );
    expect(engine.isPlaying()).toBe(false);

    fakes.addModule = () => Promise.resolve();
    engine.play(0);
    await settled(fakes);
    expect(engine.isPlaying()).toBe(true);
  });

  it("reports an AudioContext the browser refuses, and stops playing so the video clock leads", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    vi.stubGlobal(
      "AudioContext",
      class {
        constructor() {
          throw new DOMException("no audio output", "NotSupportedError");
        }
      },
    );
    const onError = vi.fn();
    const engine = new LumenAudioEngine({
      onError,
      mixer: fakes.mixer,
      workletUrl: "worklet.js",
    });
    engine.loadAudioTimeline(timeline("a"), LENGTH);

    engine.play(0);
    await vi.waitFor(() => expect(onError).toHaveBeenCalledOnce());
    expect(onError).toHaveBeenCalledWith(expect.stringContaining("no audio output"));
    expect(engine.isPlaying()).toBe(false);
    expect(engine.isClockRunning()).toBe(false);
  });

  it("reports a worklet processor that fails, and builds a new one on the next play", async () => {
    const onError = vi.fn();
    const engine = new LumenAudioEngine({
      onError,
      mixer: fakes.mixer,
      workletUrl: "worklet.js",
    });
    engine.loadAudioTimeline(timeline("a"), LENGTH);
    engine.play(0);
    await settled(fakes);

    const failed = fakes.nodes[0] as unknown as {
      connected: boolean;
      onprocessorerror: () => void;
    };
    failed.onprocessorerror();
    failed.onprocessorerror();
    expect(onError).toHaveBeenCalledOnce();
    expect(engine.isPlaying()).toBe(false);
    expect(failed.connected).toBe(false);

    engine.play(0);
    await vi.waitFor(() => expect(postedOfType(fakes.nodes[1]?.posted, "play")).toHaveLength(1));
  });

  it("replaces a source's samples with each load, and drops them when it is removed", async () => {
    vi.stubGlobal("fetch", async () => new Response(new Uint8Array([3])));
    const engine = createEngine();
    engine.loadAudioTimeline(timeline("a"), LENGTH);

    await engine.loadSource("a", new Uint8Array([1]));
    await engine.loadSource("a", new Uint8Array([2]));
    await engine.loadSource("a", { kind: "url", url: "https://a.test/song.wav" });
    expect(fakes.decoded).toEqual([1, 2, 3]);
    expect(postedOfType(fakes.mixer.posted, "set-audio-source")).toHaveLength(3);

    engine.removeSource("a");
    engine.removeSource("a");
    expect(postedOfType(fakes.mixer.posted, "remove-audio-source")).toEqual([
      { id: "a", type: "remove-audio-source" },
    ]);
  });

  it("mixes again from the playhead when a source changes during playback", async () => {
    const engine = createEngine();
    engine.loadAudioTimeline(timeline("a"), LENGTH);
    engine.play(500);
    await settled(fakes);
    const requests = postedOfType(fakes.mixer.posted, "mix-audio").length;

    await engine.loadSource("a", new Uint8Array([1]));
    await vi.waitFor(() => expect(postedOfType(fakes.nodes[0]?.posted, "play")).toHaveLength(2));

    expect(postedOfType(fakes.nodes[0]?.posted, "play")[1]?.startSample).toBe(24_000);
    expect(postedOfType(fakes.mixer.posted, "mix-audio").length).toBeGreaterThan(requests);
  });

  it("fails a source it can't fetch or decode as media, and loads it when tried again", async () => {
    vi.stubGlobal("fetch", async () => new Response(null, { status: 503 }));
    const engine = createEngine();
    engine.loadAudioTimeline(timeline("offline", "corrupt", "music"), LENGTH);
    const offline = { kind: "url", url: "https://a.test/offline.wav" } as const;
    const failure = (load: Promise<unknown>) =>
      load.then(
        () => null,
        (error: unknown) => errorMediaFailure(error),
      );

    expect(await failure(engine.loadSource("offline", offline))).toMatchObject({
      code: "media.not_found",
      source: "offline",
      wanted: ["audio"],
    });
    expect(await failure(engine.loadSource("corrupt", new Uint8Array([0])))).toMatchObject({
      code: "media.decode",
      source: "corrupt",
    });
    await engine.loadSource("music", new Uint8Array([1]));
    expect(fakes.decoded).toEqual([1]);

    vi.stubGlobal("fetch", async () => new Response(new Uint8Array([2])));
    await engine.loadSource("offline", offline);
    expect(fakes.decoded).toEqual([1, 2]);
  });

  it("stops mixing the old audio when a replacement fails to load", async () => {
    const engine = createEngine();
    engine.loadAudioTimeline(timeline("a"), LENGTH);
    await engine.loadSource("a", new Uint8Array([1]));

    await expect(engine.loadSource("a", new Uint8Array([0]))).rejects.toThrow('audio source "a"');

    expect(postedOfType(fakes.mixer.posted, "remove-audio-source")).toHaveLength(1);
  });

  describe("when a source is replaced or removed while loading", () => {
    function gate(marker: number) {
      let release = () => {};
      fakes.decodeGates.set(marker, new Promise((resolve) => (release = resolve)));
      return release;
    }
    const setSources = () => postedOfType(fakes.mixer.posted, "set-audio-source");
    const plays = () => postedOfType(fakes.nodes[0]?.posted, "play");

    it("publishes only the latest source, whichever decode finishes first", async () => {
      const engine = createEngine();
      engine.loadAudioTimeline(timeline("a"), LENGTH);
      engine.play(0);
      await settled(fakes);
      const releaseOld = gate(1);
      const releaseNew = gate(2);

      const obsolete = engine.loadSource("a", new Uint8Array([1]));
      const current = engine.loadSource("a", new Uint8Array([2]));
      await vi.waitFor(() => expect(fakes.decodeGates.size).toBe(2));
      const playsBefore = plays().length;

      releaseOld();
      await obsolete;
      await new Promise((resolve) => setTimeout(resolve));
      expect(setSources()).toEqual([]);
      expect(plays()).toHaveLength(playsBefore);

      releaseNew();
      await current;
      expect(setSources()).toHaveLength(1);
      expect(plays()).toHaveLength(playsBefore + 1);
    });

    it("aborts a superseded fetch and doesn't wait for it", async () => {
      let signal: AbortSignal | undefined;
      vi.stubGlobal("fetch", (_url: string, init: RequestInit) => {
        signal = init.signal ?? undefined;
        return new Promise(() => {});
      });
      const engine = createEngine();
      engine.loadAudioTimeline(timeline("a"), LENGTH);

      void engine.loadSource("a", "https://a.test/hung.wav");
      await vi.waitFor(() => expect(signal).toBeDefined());
      expect(signal?.aborted).toBe(false);

      await engine.loadSource("a", new Uint8Array([2]));

      expect(signal?.aborted).toBe(true);
      expect(fakes.decoded).toEqual([2]);
      expect(setSources()).toHaveLength(1);
    });

    it("ignores the failure of a superseded source", async () => {
      const engine = createEngine();
      engine.loadAudioTimeline(timeline("a"), LENGTH);
      const releaseBad = gate(0);

      const obsolete = engine.loadSource("a", new Uint8Array([0]));
      await engine.loadSource("a", new Uint8Array([2]));
      releaseBad();

      await expect(obsolete).resolves.toBeUndefined();
      expect(postedOfType(fakes.mixer.posted, "remove-audio-source")).toEqual([]);
      expect(setSources()).toHaveLength(1);
    });

    it("resolves a load still fetching once the engine is disposed", async () => {
      vi.stubGlobal(
        "fetch",
        (_url: string, init: RequestInit) =>
          new Promise((_resolve, reject) => {
            init.signal?.addEventListener("abort", () =>
              reject(new DOMException("Aborted", "AbortError")),
            );
          }),
      );
      const engine = createEngine();
      engine.loadAudioTimeline(timeline("stalled"), LENGTH);
      const stalled = engine.loadSource("stalled", "https://a.test/stalled.wav");
      await new Promise((resolve) => setTimeout(resolve));

      engine.dispose();

      await expect(stalled).resolves.toBeUndefined();
    });

    it("publishes nothing for a source removed before its decode finished", async () => {
      const engine = createEngine();
      engine.loadAudioTimeline(timeline("a"), LENGTH);
      const release = gate(1);

      const obsolete = engine.loadSource("a", new Uint8Array([1]));
      engine.removeSource("a");
      release();
      await obsolete;

      expect(setSources()).toEqual([]);
      expect(postedOfType(fakes.mixer.posted, "remove-audio-source")).toEqual([]);
    });
  });

  it("keeps playing through an identical timeline, and stops and parks at 0 for a new one", async () => {
    const engine = createEngine();
    const revision = timeline("a");
    expect(engine.loadAudioTimeline(revision, LENGTH)).toBe(true);
    engine.play(500);
    await settled(fakes);
    const node = fakes.nodes[0];
    expect(postedOfType(node?.posted, "pause")).toHaveLength(0);

    expect(engine.loadAudioTimeline(revision, LENGTH)).toBe(false);
    expect(engine.isPlaying()).toBe(true);
    expect(postedOfType(node?.posted, "pause")).toHaveLength(0);

    expect(engine.loadAudioTimeline(timeline("a", "b"), LENGTH)).toBe(true);
    expect(engine.isPlaying()).toBe(false);
    expect(engine.currentTimeMs()).toBe(0);
    expect(engine.loadAudioTimeline(revision, { ...LENGTH, durationFrames: 120 })).toBe(true);
  });

  it("follows the worklet's position, holding through a stall", async () => {
    const engine = createEngine();
    engine.loadAudioTimeline(timeline("a"), LENGTH);
    engine.play(500);
    const context = fakes.contexts[0];
    if (!context) throw new Error("no context");
    await settled(fakes);
    const generation = postedOfType(fakes.nodes[0]?.posted, "play")[0]?.generation;
    const report = (contextTime: number, seconds: number, stalled: boolean) =>
      fakes.nodes[0]?.onmessage({
        contextTime,
        currentSample: seconds * LUMEN_AUDIO_SAMPLE_RATE,
        generation,
        rateRevision: 0,
        stalled,
        type: "position",
      });

    context.currentTime = 5;
    expect(engine.currentTimeMs()).toBe(500);

    report(5, 0.5, false);
    context.currentTime = 5.25;
    expect(engine.currentTimeMs()).toBeCloseTo(750);

    report(5.25, 0.75, true);
    context.currentTime = 7;
    expect(engine.currentTimeMs()).toBeCloseTo(750);

    report(7, 0.75, false);
    context.currentTime = 7.1;
    expect(engine.currentTimeMs()).toBeCloseTo(850);
  });

  it("reports whether the position is moving, and calls out when that changes", async () => {
    const onClockChange = vi.fn();
    const engine = new LumenAudioEngine({
      onClockChange,
      mixer: fakes.mixer,
      workletUrl: "worklet.js",
    });
    engine.loadAudioTimeline(timeline("a"), LENGTH);
    engine.play(0);
    await settled(fakes);
    const context = fakes.contexts[0];
    if (!context) throw new Error("no context");
    const generation = postedOfType(fakes.nodes[0]?.posted, "play")[0]?.generation;
    const report = (stalled: boolean) =>
      fakes.nodes[0]?.onmessage({
        contextTime: context.currentTime,
        currentSample: 0,
        generation,
        rateRevision: 0,
        stalled,
        type: "position",
      });
    expect(engine.isClockRunning()).toBe(false);

    report(false);
    expect(engine.isClockRunning()).toBe(true);
    expect(onClockChange).toHaveBeenCalledTimes(1);

    report(true);
    expect(engine.isClockRunning()).toBe(false);
    expect(onClockChange).toHaveBeenCalledTimes(2);

    report(false);
    context.state = "suspended";
    context.onstatechange?.();
    expect(engine.isClockRunning()).toBe(false);
    expect(onClockChange).toHaveBeenCalledTimes(4);
  });

  describe("when audio stops arriving", () => {
    async function playStalled(onError: () => void, onClockChange = vi.fn()) {
      const engine = new LumenAudioEngine({
        onClockChange,
        onError,
        mixer: fakes.mixer,
        workletUrl: "worklet.js",
      });
      engine.loadAudioTimeline(timeline("a"), LENGTH);
      engine.play(0);
      await settled(fakes);
      const generation = postedOfType(fakes.nodes[0]?.posted, "play")[0]?.generation;
      const report = (stalled: boolean) =>
        fakes.nodes[0]?.onmessage({
          contextTime: 0,
          currentSample: 0,
          generation,
          rateRevision: 0,
          stalled,
          type: "position",
        });
      return { engine, onClockChange, report };
    }

    beforeEach(() => {
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
    });

    afterEach(() => {
      vi.useRealTimers();
    });

    it("reports once after the timeout and moves the position without audio", async () => {
      const onError = vi.fn();
      const { engine, onClockChange, report } = await playStalled(onError);
      report(false);
      report(true);
      report(true);
      expect(engine.isClockRunning()).toBe(false);

      vi.advanceTimersByTime(AUDIO_STALL_TIMEOUT_MS - 1);
      expect(onError).not.toHaveBeenCalled();
      vi.advanceTimersByTime(1);
      expect(onError).toHaveBeenCalledTimes(1);
      expect(onClockChange).toHaveBeenCalledTimes(3);
      expect(engine.isPlaying()).toBe(true);
      expect(engine.isClockRunning()).toBe(true);

      const before = engine.currentTimeMs();
      vi.advanceTimersByTime(500);
      expect(engine.currentTimeMs()).toBeCloseTo(before + 500);

      report(false);
      vi.advanceTimersByTime(AUDIO_STALL_TIMEOUT_MS * 2);
      expect(onError).toHaveBeenCalledTimes(1);
      expect(engine.isClockRunning()).toBe(true);
    });

    it("reports nothing when the underrun recovers inside the timeout", async () => {
      const onError = vi.fn();
      const { engine, report } = await playStalled(onError);
      report(true);
      vi.advanceTimersByTime(AUDIO_STALL_TIMEOUT_MS - 1);
      report(false);
      vi.advanceTimersByTime(AUDIO_STALL_TIMEOUT_MS * 2);

      expect(onError).not.toHaveBeenCalled();
      expect(engine.isClockRunning()).toBe(true);
    });

    it("reports nothing when playback pauses during the stall", async () => {
      const onError = vi.fn();
      const { engine, report } = await playStalled(onError);
      report(true);
      engine.pause();
      vi.advanceTimersByTime(AUDIO_STALL_TIMEOUT_MS * 2);

      expect(onError).not.toHaveBeenCalled();
    });

    it("does not count a suspended context as a stall", async () => {
      const onError = vi.fn();
      const { report } = await playStalled(onError);
      report(true);
      const context = fakes.contexts[0];
      if (!context) throw new Error("no context");
      vi.advanceTimersByTime(AUDIO_STALL_TIMEOUT_MS - 1);
      context.state = "suspended";
      context.onstatechange?.();
      vi.advanceTimersByTime(AUDIO_STALL_TIMEOUT_MS * 2);
      expect(onError).not.toHaveBeenCalled();

      context.state = "running";
      context.onstatechange?.();
      vi.advanceTimersByTime(AUDIO_STALL_TIMEOUT_MS - 1);
      expect(onError).not.toHaveBeenCalled();
      vi.advanceTimersByTime(1);
      expect(onError).toHaveBeenCalledTimes(1);
    });

    it("keeps audio off when a source arrives after giving up, until the next play", async () => {
      const onError = vi.fn();
      const { engine, report } = await playStalled(onError);
      const plays = () => postedOfType(fakes.nodes[0]?.posted, "play");
      report(true);
      vi.advanceTimersByTime(AUDIO_STALL_TIMEOUT_MS);
      expect(plays()).toHaveLength(1);

      await engine.loadSource("a", new Uint8Array([1]));
      expect(plays()).toHaveLength(1);

      engine.pause();
      engine.play();
      await vi.waitFor(() => expect(plays()).toHaveLength(2));
    });

    it("keeps the position when the range changes after giving up", async () => {
      const { engine, report } = await playStalled(vi.fn());
      report(true);
      vi.advanceTimersByTime(AUDIO_STALL_TIMEOUT_MS);

      engine.setRange({ endMs: 10_000, loop: true, startMs: 0 });
      vi.advanceTimersByTime(25_000);
      expect(engine.currentTimeMs()).toBeCloseTo(5_000);

      engine.setRange({ endMs: 6_000, loop: true, startMs: 0 });
      expect(engine.currentTimeMs()).toBeCloseTo(5_000);
      vi.advanceTimersByTime(2_000);
      expect(engine.currentTimeMs()).toBeCloseTo(1_000);
    });
  });

  it("keeps a spent budget when a source change restarts the mix", async () => {
    const now = vi.spyOn(performance, "now").mockReturnValue(1_000);
    const onClockChange = vi.fn();
    const engine = new LumenAudioEngine({
      onClockChange,
      mixer: fakes.mixer,
      workletUrl: "worklet.js",
    });
    engine.loadAudioTimeline(timeline("a"), LENGTH);
    await engine.loadSource("a", new Uint8Array([1]));
    engine.play(0);
    await settled(fakes);
    const plays = () => postedOfType(fakes.nodes[0]?.posted, "play");
    expect(plays()[0]?.holdFrames).toBe(LUMEN_AUDIO_SAMPLE_RATE);

    now.mockReturnValue(5_000);
    await engine.loadSource("a", new Uint8Array([2]));
    await vi.waitFor(() => expect(plays()).toHaveLength(2));
    expect(plays()[1]?.holdFrames).toBe(0);
    expect(engine.isClockRunning()).toBe(true);
    now.mockRestore();
  });

  describe("a movie's sound, decoded by window", () => {
    type Decoding = {
      end: number;
      fail(error: Error): void;
      finish(): void;
      signal: AbortSignal;
      start: number;
    };
    const MINUTES = 50 * 60 * LUMEN_AUDIO_SAMPLE_RATE;
    let decodes: Decoding[];

    beforeEach(() => {
      decodes = [];
      opening.next = {
        frames: MINUTES,
        decode: (start, end, signal) =>
          new Promise((resolve, reject) => {
            const finish = () => resolve(new Float32Array((end - start) * 2));
            decodes.push({ end, fail: reject, finish, signal, start });
          }),
      };
    });

    const ask = (request: number, ...pairs: number[]) => ({
      id: "movie",
      request,
      type: "audio-windows" as const,
      windows: Float64Array.from(pairs),
    });
    const added = () =>
      postedOfType(fakes.mixer.posted, "add-audio-window").map(({ start, end }) => [start, end]);
    const open = async (engine: LumenAudioEngine) => {
      await engine.loadSource("movie", new Uint8Array([1]), undefined, true);
      expect(postedOfType(fakes.mixer.posted, "open-audio-source")).toEqual([
        { frames: MINUTES, id: "movie", type: "open-audio-source" },
      ]);
      expect(decodes).toEqual([]);
    };

    it("opens with its length, decodes what the worker asks for one window at a time, and stops what it no longer asks for", async () => {
      const engine = createEngine();
      await open(engine);

      engine.receiveWindows(ask(1, 0, 480_000, 960_000, 1_440_000));
      await vi.waitFor(() => expect(decodes).toHaveLength(1));
      decodes[0]?.finish();
      await vi.waitFor(() => expect(decodes).toHaveLength(2));
      expect(added()).toEqual([[0, 480_000]]);

      engine.receiveWindows(ask(2, 2_000_000, 2_480_000));
      expect(decodes[1]?.signal.aborted).toBe(true);
      decodes[1]?.finish();
      await vi.waitFor(() => expect(decodes).toHaveLength(3));
      decodes[2]?.finish();
      await vi.waitFor(() => expect(added()).toHaveLength(2));
      expect(decodes.map(({ start }) => start)).toEqual([0, 960_000, 2_000_000]);
      expect(added()).toEqual([
        [0, 480_000],
        [2_000_000, 2_480_000],
      ]);
    });

    it("tells the worker a window failed under its newest ask, and decodes it again when asked", async () => {
      const engine = createEngine();
      await open(engine);
      engine.receiveWindows(ask(1, 0, 480_000));
      await vi.waitFor(() => expect(decodes).toHaveLength(1));
      engine.receiveWindows(ask(2, 0, 480_000));

      decodes[0]?.fail(new Error("bad packet"));
      const failed = () => postedOfType(fakes.mixer.posted, "audio-window-failed");
      await vi.waitFor(() => expect(failed()).toHaveLength(1));
      expect(failed()[0]).toMatchObject({
        failure: { source: "movie", wanted: ["audio"] },
        id: "movie",
        request: 2,
      });
      expect(decodes).toHaveLength(1);

      engine.receiveWindows(ask(3, 0, 480_000));
      await vi.waitFor(() => expect(decodes).toHaveLength(2));
      decodes[1]?.finish();
      await vi.waitFor(() => expect(added()).toEqual([[0, 480_000]]));
    });

    it("stops decoding and publishes nothing once the source is removed", async () => {
      const engine = createEngine();
      await open(engine);
      engine.receiveWindows(ask(1, 0, 480_000));
      await vi.waitFor(() => expect(decodes).toHaveLength(1));

      engine.removeSource("movie");
      decodes[0]?.finish();
      await new Promise((resolve) => setTimeout(resolve));
      expect(decodes[0]?.signal.aborted).toBe(true);
      expect(added()).toEqual([]);
      expect(postedOfType(fakes.mixer.posted, "remove-audio-source")).toHaveLength(1);
    });
  });

  it("passes the mixer's chunks to the worklet, and drops them and worklet reports from before a pause", async () => {
    const engine = createEngine();
    engine.loadAudioTimeline(timeline("a"), LENGTH);
    engine.play(0);
    await settled(fakes);
    const generation = postedOfType(fakes.nodes[0]?.posted, "play")[0]?.generation ?? -1;
    const chunk = {
      channelCount: 2,
      frames: 1,
      generation,
      sampleRate: LUMEN_AUDIO_SAMPLE_RATE,
      samples: new Float32Array(2),
      startSample: 0,
      type: "chunk" as const,
    };
    engine.receiveChunk(chunk);
    expect(postedOfType(fakes.nodes[0]?.posted, "chunk")).toEqual([chunk]);

    engine.pause();
    engine.receiveChunk({ ...chunk, samples: new Float32Array(2) });
    fakes.nodes[0]?.onmessage({
      contextTime: 1,
      currentSample: 48_000,
      generation,
      rateRevision: 0,
      stalled: false,
      type: "position",
    });

    expect(postedOfType(fakes.nodes[0]?.posted, "chunk")).toHaveLength(1);
    expect(engine.currentTimeMs()).toBe(0);
  });

  it("requests each chunk once as the playhead moves", async () => {
    const engine = createEngine();
    engine.loadAudioTimeline(timeline("a"), LENGTH);
    engine.play(0);
    await settled(fakes);
    const generation = postedOfType(fakes.nodes[0]?.posted, "play")[0]?.generation;
    const requested = () =>
      postedOfType(fakes.mixer.posted, "mix-audio").map((message) => message.startSample);
    const before = requested();
    expect(before.at(0)).toBe(0);
    expect(before.at(-1)).toBe(96_000);

    fakes.nodes[0]?.onmessage({
      contextTime: 1,
      currentSample: 24_000,
      generation,
      rateRevision: 0,
      stalled: false,
      type: "position",
    });

    expect(requested().slice(before.length)).toEqual([108_000, 120_000]);
  });

  describe("rate, range and volume", () => {
    async function playing(fromMs = 0) {
      const engine = createEngine();
      engine.loadAudioTimeline(timeline("a"), LENGTH);
      return { engine, ...(await start(engine, fromMs)) };
    }

    async function start(engine: LumenAudioEngine, fromMs: number) {
      engine.play(fromMs);
      await settled(fakes);
      const node = fakes.nodes[0];
      const context = fakes.contexts[0];
      if (!node || !context) throw new Error("not playing");
      const generation = postedOfType(node.posted, "play")[0]?.generation;
      const report = (contextTime: number, seconds: number, rateRevision: number) =>
        node.onmessage({
          contextTime,
          currentSample: seconds * LUMEN_AUDIO_SAMPLE_RATE,
          generation,
          rateRevision,
          stalled: false,
          type: "position",
        });
      return { context, node, report };
    }

    it("starts at the rate it was given, and asks the mixer for the extra audio it needs", async () => {
      const engine = createEngine();
      engine.loadAudioTimeline(timeline("a"), LENGTH);
      engine.setRate(4);
      const { node } = await start(engine, 0);

      expect(postedOfType(node.posted, "play")[0]).toMatchObject({ rate: 4, rateRevision: 1 });
      const requested = postedOfType(fakes.mixer.posted, "mix-audio").map(
        (message) => message.startSample,
      );
      expect(requested.at(-1)).toBe(384_000);
    });

    it("carries on from the same position at a new rate, ignoring reports from the old one", async () => {
      const { context, engine, node, report } = await playing();
      report(0, 0, 0);
      context.currentTime = 1;
      expect(engine.currentTimeMs()).toBeCloseTo(1_000);

      engine.setRate(2);
      expect(postedOfType(node.posted, "rate")).toEqual([
        { rate: 2, rateRevision: 1, type: "rate" },
      ]);
      expect(engine.currentTimeMs()).toBeCloseTo(1_000);
      context.currentTime = 2;
      expect(engine.currentTimeMs()).toBeCloseTo(3_000);

      report(1.5, 1.5, 0);
      expect(engine.currentTimeMs()).toBeCloseTo(3_000);
      report(2, 3, 1);
      context.currentTime = 2.5;
      expect(engine.currentTimeMs()).toBeCloseTo(4_000);
      expect(postedOfType(node.posted, "pause")).toHaveLength(0);
    });

    it("sends a rate change made before the first report, and follows the reports that answer it", async () => {
      const engine = createEngine();
      engine.loadAudioTimeline(timeline("a"), LENGTH);
      engine.play(0);
      await settled(fakes);
      const node = fakes.nodes[0];
      if (!node) throw new Error("not playing");
      const generation = postedOfType(node.posted, "play")[0]?.generation;
      const report = (rateRevision: number, seconds: number) =>
        node.onmessage({
          contextTime: 0,
          currentSample: seconds * LUMEN_AUDIO_SAMPLE_RATE,
          generation,
          rateRevision,
          stalled: false,
          type: "position",
        });

      engine.setRate(2);
      expect(postedOfType(node.posted, "rate")).toEqual([
        { rate: 2, rateRevision: 1, type: "rate" },
      ]);

      report(0, 0);
      expect(engine.isClockRunning()).toBe(false);
      report(1, 0.25);
      expect(engine.currentTimeMs()).toBeCloseTo(250);
      expect(engine.isClockRunning()).toBe(true);
    });

    it("tells apart reports from before a rate that returned to its old value", async () => {
      const { context, engine, report } = await playing();
      report(0, 0, 0);
      engine.setRate(2);
      engine.setRate(1);

      context.currentTime = 1;
      report(0.5, 5, 0);
      expect(engine.currentTimeMs()).not.toBeCloseTo(5_000);
      report(1, 1, 2);
      expect(engine.currentTimeMs()).toBeCloseTo(1_000);
    });

    it("wraps a looping range at its end and stays inside one that doesn't loop", async () => {
      const engine = createEngine();
      engine.loadAudioTimeline(timeline("a"), LENGTH);
      engine.setRange({ endMs: 4_000, loop: true, startMs: 2_000 });
      const { context, node, report } = await start(engine, 1_000);
      expect(engine.currentTimeMs()).toBe(3_000);
      // Playback at 4 s plays the range again from 2 s.
      const chunk = postedOfType(fakes.mixer.posted, "mix-audio").find(
        ({ startSample }) => startSample === 192_000,
      );
      expect(Array.from(chunk?.pieces ?? [])).toEqual([0, 96_000, 12_000]);

      report(5, 3.5, 1);
      context.currentTime = 6.5;
      expect(engine.currentTimeMs()).toBeCloseTo(3_000);

      engine.setRange({ endMs: 4_000, loop: false, startMs: 2_000 });
      await vi.waitFor(() => expect(postedOfType(node.posted, "play")).toHaveLength(2));
      expect(engine.currentTimeMs()).toBeCloseTo(3_000);
      engine.seekMs(9_000);
      expect(engine.currentTimeMs()).toBe(4_000);
      engine.seekMs(500);
      expect(engine.currentTimeMs()).toBe(2_000);
    });

    it("leaves playback alone when the range is the same", async () => {
      const engine = createEngine();
      engine.loadAudioTimeline(timeline("a"), LENGTH);
      engine.setRange({ endMs: 4_000, loop: true, startMs: 2_000 });
      const { node } = await start(engine, 2_500);

      engine.setRange({ endMs: 4_000, loop: true, startMs: 2_000 });
      expect(postedOfType(node.posted, "play")).toHaveLength(1);
    });

    it("sets the level without clicks, and mutes without losing the volume", async () => {
      const engine = createEngine();
      engine.setVolume(0.5, false);
      engine.loadAudioTimeline(timeline("a"), LENGTH);
      const { context } = await start(engine, 0);
      const gain = fakes.gains[0];
      if (!gain) throw new Error("no gain node");
      expect(gain.connected).toBe(true);
      expect(gain.gain.value).toBe(0.5);

      context.currentTime = 3;
      engine.setVolume(0.5, true);
      expect(gain.gain.setTargetAtTime).toHaveBeenLastCalledWith(0, 3, expect.any(Number));
      engine.setVolume(0.5, false);
      expect(gain.gain.setTargetAtTime).toHaveBeenLastCalledWith(0.5, 3, expect.any(Number));
      engine.setVolume(0.25, false);
      expect(gain.gain.setTargetAtTime).toHaveBeenLastCalledWith(0.25, 3, expect.any(Number));
      expect(gain.gain.value).toBe(0.5);

      engine.dispose();
      expect(gain.connected).toBe(false);
    });

    it("starts muted when asked to, before any audio exists", async () => {
      const engine = createEngine();
      engine.setVolume(0.8, true);
      engine.loadAudioTimeline(timeline("a"), LENGTH);
      await start(engine, 0);
      expect(fakes.gains[0]?.gain.value).toBe(0);
    });
  });
});

describe("playbackPieces", () => {
  const pieces = (...args: Parameters<typeof playbackPieces>) =>
    Array.from(playbackPieces(...args));
  // One second: 48_000 samples.
  const second = { durationFrames: 10, fps: 10 };

  it("loops the whole timeline without a range", () => {
    expect(pieces(second, null, 47_990, 20)).toEqual([0, 47_990, 10, 10, 0, 10]);
    expect(pieces(second, null, 3 * 48_000 + 5, 20)).toEqual([0, 5, 20]);
  });

  it("keeps fractional loop lengths in phase across repetitions", () => {
    const fractional = { durationFrames: 3, fps: 29.97 };
    const loopSamples = (3 / 29.97) * 48_000;
    expect(pieces(fractional, null, Math.floor(3_000 * loopSamples), 100)).toEqual(
      pieces(fractional, null, 0, 100),
    );
  });

  it("loops a timeline below one frame per second after durationFrames / fps seconds", () => {
    const slow = { durationFrames: 5, fps: 0.5 };
    expect(pieces(slow, null, 580_000, 64)).toEqual([0, 100_000, 64]);
    expect(pieces(slow, null, 340_000, 64)).toEqual([0, 340_000, 64]);
  });

  describe("over a range", () => {
    // Samples 4_800 to 9_600.
    const range = { endMs: 200, loop: true, startMs: 100 };
    const once = { ...range, loop: false };

    it("repeats a looping range from its start, joining its end to its start", () => {
      expect(pieces(second, range, 4_800 + 4_800 + 1_000, 256)).toEqual([0, 5_800, 256]);
      expect(pieces(second, range, 9_500, 256)).toEqual([0, 9_500, 100, 100, 4_800, 156]);
    });

    it("plays a range that doesn't loop from where it begins until its end", () => {
      expect(pieces(second, once, 4_700, 256)).toEqual([100, 4_800, 156]);
      expect(pieces(second, once, 6_000, 256)).toEqual([0, 6_000, 256]);
      expect(pieces(second, once, 9_500, 256)).toEqual([0, 9_500, 100]);
      expect(pieces(second, once, 20_000, 256)).toEqual([]);
    });
  });
});
