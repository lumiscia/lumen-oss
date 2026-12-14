import type { AssetKind, MediaFailure } from "@lumiscia/lumen-types";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { probeAudio } from "../src/media/indexed-media.js";
import type { PreviewInventory, PreviewInput } from "../src/media/dependencies.js";
import type { FileMediaKind } from "../src/media/types.js";
import type { LumenPreviewBindings } from "../src/runtime.js";
import {
  createLumenPreviewWorkerHost,
  type LumenPreviewEngineCall,
  type LumenPreviewWorkerCommand,
  type LumenPreviewWorkerEvent,
} from "../src/worker-host.js";

function deferred<T = void>() {
  let resolve: (value: T) => void = () => {};
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

const video = vi.hoisted(() => ({
  audioIndex: vi.fn<() => Promise<unknown>>(),
  sharedAudio: vi.fn<() => Promise<unknown>>(),
  disposed: 0,
  /** Holds back every frame decode until it resolves, when set. */
  frames: null as Promise<void> | null,
  metadata: new Map<string, Promise<void>>(),
  opened: 0,
}));

// Opening a video and decoding its frames wait for the test.
vi.mock("../src/media/video-session.js", async (original) => ({
  ...(await original<typeof import("../src/media/video-session.js")>()),
  VideoSession: class {
    constructor(readonly streamId: string) {
      video.opened += 1;
    }
    audioIndex = video.audioIndex;
    sharedAudio = video.sharedAudio;
    async loadMetadata() {
      await video.metadata.get(this.streamId);
      return { fps: 30, frameCount: 30, height: 1, width: 1 };
    }
    async decodeFrames() {
      await video.frames;
      return new Map();
    }
    dispose() {
      video.disposed += 1;
    }
  },
}));

vi.mock("../src/media/indexed-media.js", async (original) => {
  const actual = await original<typeof import("../src/media/indexed-media.js")>();
  return { ...actual, probeAudio: vi.fn(actual.probeAudio) };
});

const calls: string[] = [];
/** The compositions whose preparations were discarded. */
const discarded: string[] = [];
const drawn: string[] = [];
const shown: number[] = [];
let gpuReady = deferred();
/** Files the fake wasm store refuses, as it refuses one that isn't a model or a LUT. */
const corruptFiles = new Set<string>();
/** What the next draw fails with. */
let renderFailure: Error | null = null;
/** Makes loading a composition trap, as a Rust panic does in the wasm engine. */
let loadTraps = false;
/** The windows of an open audio source each composition's sound plays. */
const windowsOf = new Map<string, [number, number][]>();
/** Starts the worker on wasm from before audio sources were held by window. */
let legacyAudio = false;
/** Sources each composition's frames need video frames of. */
const framesOf = new Map<string, string[]>();
let testCanvas = { height: 0, width: 0 };
/** What the wasm store holds, by kind. */
const stored: Record<"environment" | "image" | "lut" | "model" | "video", Set<string>> = {
  environment: new Set(),
  image: new Set(),
  lut: new Set(),
  model: new Set(),
  video: new Set(),
};

/** Draws whichever composition is loaded once its GPU device is ready, as the wasm controller does. */
class FakeController {
  #composition: string | null = null;
  #frame = 0;
  #scale = 1;
  audioSources = new Map<string, Float32Array>();
  planAudio() {
    return undefined;
  }
  /** Plays each source's first sample at each frame its pieces cover, to show what it was given. */
  mixAudio(pieces: Float64Array, frames: number) {
    const output = new Float32Array(frames * 2);
    for (let at = 0; at < pieces.length; at += 3) {
      for (
        let frame = pieces[at] ?? 0;
        frame < (pieces[at] ?? 0) + (pieces[at + 2] ?? 0);
        frame++
      ) {
        for (const samples of this.audioSources.values()) {
          output[frame * 2] = (output[frame * 2] ?? 0) + (samples[0] ?? 0);
        }
      }
    }
    return output;
  }
  removeAudioSource(id: string) {
    this.audioSources.delete(id);
  }
  setAudioSource(id: string, samples: Float32Array) {
    this.audioSources.set(id, samples);
  }
  /** The windows of each open audio source held, by `start:end`. */
  heldWindows = new Map<string, Set<string>>();
  constructor() {
    if (legacyAudio) {
      Object.assign(this, { addAudioWindow: null, audioWindows: null, openAudioSource: null });
    }
  }
  openAudioSource(id: string) {
    this.heldWindows.set(id, new Set());
  }
  addAudioWindow(id: string, start: number, end: number) {
    const wanted = this.audioWindows(id).join().includes(`${start},${end}`);
    if (wanted) this.heldWindows.get(id)?.add(`${start}:${end}`);
    return wanted;
  }
  /** Those of the loaded composition's windows that an open source doesn't hold. */
  audioWindows(id: string) {
    const held = this.heldWindows.get(id);
    const wanted = (held && windowsOf.get(this.#composition ?? "")) || [];
    return Float64Array.from(wanted.filter(([start, end]) => !held?.has(`${start}:${end}`)).flat());
  }
  clear() {
    this.#prepared = null;
    for (const ids of Object.values(stored)) {
      ids.clear();
    }
  }
  durationFrames() {
    return 30;
  }
  fps() {
    return 30;
  }
  planFrames() {
    const videos = (framesOf.get(this.#composition ?? "") ?? []).map((streamId) => ({
      frames: [this.#frame],
      streamId,
    }));
    return JSON.stringify({ ahead: [], now: { images: [], videos } });
  }
  hasFile(kind: FileMediaKind, id: string) {
    return stored[kind].has(id);
  }
  hasImage(id: string) {
    return stored.image.has(id);
  }
  height() {
    return this.#composition === "B" ? 2 : 1;
  }
  removeFile(kind: FileMediaKind, id: string) {
    stored[kind].delete(id);
  }
  removeFontFamily() {}
  removeImageSource(id: string) {
    stored.image.delete(id);
  }
  removeVideoSource(id: string) {
    stored.video.delete(id);
  }
  setFile(kind: FileMediaKind, id: string) {
    if (corruptFiles.has(id)) {
      const what = { environment: "an environment map", lut: "a LUT", model: "a model" }[kind];
      throw Object.assign(new Error(`${id}: not ${what}`), {
        media: { code: "media.decode", details: `not ${what}`, source: id, wanted: [kind] },
      });
    }
    calls.push(`${kind} ${id}`);
    stored[kind].add(id);
  }
  setFont() {}
  setFrame(frame: number) {
    this.#frame = frame;
  }
  setImage(id: string) {
    calls.push(`image ${id}`);
    stored.image.add(id);
  }
  setLogLevel() {}
  setLookahead() {}
  setPlaybackRange() {}
  clearPlaybackRange() {}
  setRenderScale(scale: number) {
    this.#scale = scale;
  }
  outputHeight() {
    return Math.ceil(this.height() * this.#scale);
  }
  outputWidth() {
    return Math.ceil(this.width() * this.#scale);
  }
  setVideoFrameCacheBytes() {}
  setVideoMetadata(id: string) {
    calls.push(`video ${id}`);
    stored.video.add(id);
  }
  width() {
    return this.#composition === "B" ? 2 : 1;
  }
  /** The one composition prepared, as the wasm controller holds it. */
  #prepared: string | null = null;
  prepareComposition(json: string) {
    calls.push(`inventory ${json}`);
    this.#prepared = json;
    return inventories.get(json) ?? { fonts: [], media: [] };
  }
  discardPrepared() {
    if (this.#prepared !== null) discarded.push(this.#prepared);
    this.#prepared = null;
  }
  loadPrepared() {
    const json = this.#prepared;
    this.#prepared = null;
    if (json === null) {
      throw new Error("no composition is prepared");
    }
    if (loadTraps) {
      throw new WebAssembly.RuntimeError("unreachable");
    }
    calls.push(`load ${json}`);
    this.#composition = json;
  }
  async renderNow() {
    await gpuReady.promise;
    if (renderFailure) {
      throw renderFailure;
    }
    drawn.push(this.#composition ?? "nothing");
    shown.push(this.#frame);
  }
}

const missingNode = {
  code: "render.missing_node",
  message: "there is no node 9",
  path: "/nodes",
  severity: "error",
};

/** What the engine lists each test composition needing, by its JSON. */
const inventories = new Map<string, PreviewInventory>();

/** Declares each source as its kind, and reads it as that kind at node 1's `source`. */
function needs(json: string, assets: [source: string, kind: AssetKind][]) {
  inventories.set(json, {
    assets: Object.fromEntries(assets),
    fonts: [],
    media: assets
      .filter(([, kind]) => kind !== "font")
      .map(([source, kind]) => ({
        kinds: [kind],
        source,
        uses: [{ at: { node: 1, param: "source", type: "node" }, kinds: [kind] }],
      })),
  });
}

const sent: LumenPreviewWorkerEvent[] = [];
let receive: (data: LumenPreviewWorkerCommand) => void = () => {};

function load(loadId: number, compositionJson: string, media: (string | PreviewInput)[] = []) {
  const changed = media.map((input) =>
    typeof input === "string" ? { name: input, source: `https://a.test/${input}` } : input,
  );
  receive({
    changed,
    clock: { atEpochMs: 0, originMs: 0, rate: 0 },
    compositionJson,
    names: changed.map((input) => input.name),
    loadId,
    type: "load",
  });
}

/** Lets queued promise work and zero-delay timers run, without any real time passing. */
const settle = () => vi.advanceTimersByTimeAsync(0);
const lastMedia = () =>
  sent.filter((event) => event.type === "media").at(-1) as
    | Extract<LumenPreviewWorkerEvent, { type: "media" }>
    | undefined;

async function startWorker() {
  receive({
    logLevel: "off",
    lookaheadCount: 0,
    renderScale: 1,
    type: "start",
    wasmUrl: "lumen.wasm",
  });
  await settle();
  receive({ canvas: testCanvas as OffscreenCanvas, type: "attach-canvas" });
}

beforeEach(() => {
  vi.useFakeTimers();
  video.audioIndex.mockReset();
  video.sharedAudio.mockReset();
  vi.mocked(probeAudio).mockClear();
  calls.length = 0;
  discarded.length = 0;
  drawn.length = 0;
  shown.length = 0;
  sent.length = 0;
  inventories.clear();
  corruptFiles.clear();
  renderFailure = null;
  loadTraps = false;
  framesOf.clear();
  windowsOf.clear();
  legacyAudio = false;
  testCanvas = { height: 0, width: 0 };
  video.frames = null;
  for (const ids of Object.values(stored)) {
    ids.clear();
  }
  video.disposed = 0;
  video.metadata.clear();
  video.opened = 0;
  gpuReady = deferred();
  vi.stubGlobal("navigator", { gpu: { requestAdapter: async () => ({}) } });
  vi.stubGlobal("postMessage", (event: LumenPreviewWorkerEvent) => sent.push(event));
  vi.stubGlobal("fetch", async () => new Response(new Uint8Array([1])));
  vi.stubGlobal("createImageBitmap", async () => ({ close: () => {}, height: 1, width: 1 }));
  vi.stubGlobal(
    "OffscreenCanvas",
    class {
      getContext() {
        return { drawImage: () => {}, getImageData: () => ({ data: new Uint8ClampedArray(4) }) };
      }
    },
  );
  vi.stubGlobal(
    "addEventListener",
    (_type: string, listener: (event: { data: LumenPreviewWorkerCommand }) => void) => {
      receive = (data) => listener({ data });
    },
  );
  createLumenPreviewWorkerHost({
    initPreview: async () => ({}),
    previewBindings: {
      check: (json: string) => {
        calls.push(`check ${json}`);
        return [];
      },
      evaluate: () => {
        throw Object.assign(new Error("there is no node 9"), {
          code: "render.missing_node",
          diagnostics: [missingNode],
        });
      },
      LumenPreviewController: FakeController,
      mediaDependencies: (json: string) => inventories.get(json) ?? { fonts: [], media: [] },
    } as unknown as LumenPreviewBindings,
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe("createLumenPreviewWorkerHost", () => {
  it("doesn't let a render still waiting for the GPU draw a composition whose media is loading", async () => {
    const fox = deferred<Response>();
    vi.stubGlobal("fetch", () => fox.promise);
    await startWorker();
    needs("B", [["fox", "model"]]);

    load(1, "A");
    await settle();
    load(2, "B", ["fox"]);
    await settle();
    gpuReady.resolve();
    await settle();

    expect(drawn).toEqual(["A"]);
    expect(calls).toEqual(["inventory A", "load A", "inventory B"]);

    fox.resolve(new Response(new Uint8Array([1])));
    await settle();
    expect(calls.slice(3)).toEqual(["model fox", "load B"]);
    expect(drawn.at(-1)).toBe("B");
  });

  it("discards only the preparation of the load whose media failed", async () => {
    const fox = deferred<Response>();
    vi.stubGlobal("fetch", () => fox.promise);
    gpuReady.resolve();
    await startWorker();
    needs("B", [["fox", "model"]]);
    needs("C", [["fox", "model"]]);
    corruptFiles.add("fox");

    load(2, "B", ["fox"]);
    await settle();
    load(2, "C", ["fox"]);
    await settle();
    expect(discarded).toEqual([]);
    fox.resolve(new Response(new Uint8Array([1])));
    await settle();

    expect(calls.filter((call) => call.startsWith("load"))).toEqual([]);
    expect(sent.filter((event) => event.type === "load-failed")).toMatchObject([{ loadId: 2 }]);
    expect(discarded).toEqual(["C"]);
  });

  describe("a movie's audio index", () => {
    async function probeSong(source: Blob | string) {
      gpuReady.resolve();
      await startWorker();
      needs("A", [["song", "audio"]]);
      Object.assign(inventories.get("A")!, { assets: { song: "video" } });
      load(1, "A", [{ name: "song", source }]);
      await settle();
      const request = sent.find((event) => event.type === "audio-source");
      if (request?.type !== "audio-source") throw new Error("missing song");
      const blob =
        source instanceof Blob ? structuredClone(request.input) : new Blob(["RIFF....WAVE"]);
      if (!(blob instanceof Blob)) throw new Error("expected a Blob");
      const probe = (requestId: number) =>
        receive({
          call: { audioRequest: request.requestId, blob, kind: "audio-index" },
          requestId,
          type: "engine-call",
        });
      probe(1);
      await settle();
      return probe;
    }

    it("uses the picture index even when setup finishes after the page requests it", async () => {
      const pending = deferred<{ packets: Float64Array }>();
      video.audioIndex.mockReturnValue(pending.promise);
      await probeSong(new Blob(["movie"]));
      const result = { packets: new Float64Array(7) };
      pending.resolve(result);
      await settle();
      expect(sent).toContainEqual({
        type: "engine-call-settled",
        requestId: 1,
        error: null,
        result,
      });
      expect(probeAudio).not.toHaveBeenCalled();
    });

    it.each(["https://a.test/song", new Blob(["RIFF....WAVE"])])(
      "leaves standalone sound to Web Audio when no index is shared (%s)",
      async (source) => {
        await probeSong(source);
        expect(probeAudio).toHaveBeenCalledTimes(1);
        expect(sent).toContainEqual({
          type: "engine-call-settled",
          requestId: 1,
          error: null,
          result: null,
        });
      },
    );

    it("shares a URL movie's index and bytes with its sound until the sound is released", async () => {
      const index = { packets: new Float64Array(7) };
      const data = new Blob(["movie"]);
      const audio = vi.fn(async (start: number, end: number) => data.slice(start, end));
      const change = new AbortController();
      const reader: { audio?: typeof audio; invalidated: AbortSignal } = {
        audio,
        invalidated: change.signal,
      };
      video.sharedAudio.mockImplementation(async () => reader.audio && { index, source: reader });
      gpuReady.resolve();
      await startWorker();
      needs("A", [["song", "audio"]]);
      Object.assign(inventories.get("A")!, { assets: { song: "video" } });
      load(1, "A", [{ name: "song", source: "https://a.test/song.mp4" }]);
      await settle();
      const request = sent.find((event) => event.type === "audio-source");
      if (request?.type !== "audio-source") throw new Error("missing song");
      const call = (requestId: number, engineCall: LumenPreviewEngineCall) =>
        receive({ call: engineCall, requestId, type: "engine-call" });
      const bytes = {
        audioRequest: request.requestId,
        end: 4,
        kind: "audio-bytes",
        start: 1,
      } as const;

      expect(request.index).toEqual(index);
      receive({ frames: 480_000, id: "song", type: "open-audio-source" });
      receive({ failure: null, requestId: request.requestId, type: "audio-source-settled" });
      call(1, bytes);
      await settle();
      delete reader.audio;
      change.abort();
      await settle();
      expect(sent.filter((event) => event.type === "audio-source-released")).toHaveLength(1);
      const fresh = sent.filter((event) => event.type === "audio-source").at(-1);
      expect(fresh?.requestId).not.toBe(request.requestId);
      expect(fresh?.index).toBeUndefined();
      call(2, bytes);
      await settle();
      const replies = sent.filter((event) => event.type === "engine-call-settled");
      expect(replies).toMatchObject([
        { error: null, requestId: 1, result: expect.any(Blob) },
        { error: expect.anything(), requestId: 2, result: null },
      ]);
      expect(audio).toHaveBeenCalledWith(1, 4, expect.any(AbortSignal));
      expect(probeAudio).not.toHaveBeenCalled();
    });

    it.each(["unload", "cancel"] as const)(
      "stops a pending probe on %s without opening the page's Blob",
      async (action) => {
        const pending = deferred<undefined>();
        video.audioIndex.mockReturnValue(pending.promise);
        const probe = await probeSong(new Blob(["movie"]));
        expect(video.audioIndex).toHaveBeenCalledTimes(1);
        if (action === "unload") {
          receive({ loadId: 2, type: "unload" });
          probe(2);
        } else receive({ requestId: 1, type: "cancel-audio-index" });
        pending.resolve(undefined);
        await settle();
        const replies = sent.filter((event) => event.type === "engine-call-settled");
        expect(replies).toHaveLength(action === "unload" ? 2 : 1);
        for (const reply of replies)
          expect(reply).toMatchObject({ result: null, error: expect.anything() });
        expect(probeAudio).not.toHaveBeenCalled();
      },
    );
  });

  it("mixes chunks from the audio sources it holds, sending the samples back", async () => {
    await startWorker();
    const transfers: Transferable[][] = [];
    vi.stubGlobal("postMessage", (event: LumenPreviewWorkerEvent, transfer: Transferable[]) => {
      sent.push(event);
      transfers.push(transfer);
    });
    const mix = (generation: number) =>
      receive({
        frames: 4,
        generation,
        pieces: new Float64Array([1, 0, 2]),
        startSample: 12_000,
        type: "mix-audio",
      });
    receive({ id: "a", samples: new Float32Array([0.25, 0.25]), type: "set-audio-source" });
    mix(3);
    receive({ id: "a", type: "remove-audio-source" });
    mix(4);
    await settle();

    const chunks = sent.filter((event) => event.type === "chunk");
    expect(chunks.map(({ generation, samples }) => [generation, Array.from(samples)])).toEqual([
      [3, [0, 0, 0.25, 0, 0.25, 0, 0, 0]],
      [4, [0, 0, 0, 0, 0, 0, 0, 0]],
    ]);
    expect(chunks[0]).toMatchObject({ channelCount: 2, frames: 4, startSample: 12_000 });
    expect(transfers.at(-1)).toEqual([chunks[1]?.samples.buffer]);
  });

  it("loads sound held by window once open, and keeps it pending until the plan's windows are in", async () => {
    gpuReady.resolve();
    await startWorker();
    needs("A", [["song", "audio"]]);
    needs("B", [["song", "audio"]]);
    for (const json of ["A", "B"]) {
      Object.assign(inventories.get(json)!, { timing: { song: ["audio"] } });
    }
    windowsOf.set("A", [[0, 48_000]]);
    windowsOf.set("B", [[96_000, 144_000]]);
    const asks = () =>
      sent.flatMap((event) =>
        event.type === "audio-windows" ? [[event.request, ...event.windows]] : [],
      );
    const status = () => lastMedia()?.media[0];

    load(1, "A", ["song"]);
    await settle();
    const request = sent.find((event) => event.type === "audio-source");
    if (request?.type !== "audio-source") throw new Error("missing song");
    expect(request.windowed).toBe(true);
    // Its length sets the duration, and the plan that reads it decides the windows to decode.
    receive({ frames: 480_000, id: "song", type: "open-audio-source" });
    receive({ failure: null, requestId: request.requestId, type: "audio-source-settled" });
    await settle();
    expect(drawn).toEqual(["A"]);
    expect(asks()).toEqual([[1, 0, 48_000]]);
    expect(status()?.status).toBe("pending");

    const failure: MediaFailure = {
      code: "media.decode",
      details: "bad packet",
      source: "song",
      wanted: ["audio"],
    };
    receive({ failure, id: "song", request: 0, type: "audio-window-failed" });
    expect(status()?.status).toBe("pending");
    receive({ failure, id: "song", request: 1, type: "audio-window-failed" });
    expect(status()).toMatchObject({ failure, status: "failed" });

    // A load tries it again, and an edit asks for what its plan plays.
    load(2, "A", ["song"]);
    await settle();
    expect(
      sent.some((event) => event.type === "media" && event.loadId === 2 && event.media[0]?.failure),
    ).toBe(false);
    expect(asks().at(-1)).toEqual([2, 0, 48_000]);
    expect(status()).toMatchObject({ failure: null, status: "pending" });
    const window = { end: 48_000, id: "song", samples: new Float32Array(2), start: 0 };
    receive({ ...window, type: "add-audio-window" });
    expect(status()?.status).toBe("ready");
    load(3, "B", ["song"]);
    await settle();
    expect(asks().at(-1)).toEqual([3, 96_000, 144_000]);
    expect(status()?.status).toBe("pending");
    expect(sent.filter((event) => event.type === "audio-source")).toHaveLength(1);
  });

  it("asks for sound decoded whole from wasm that can't hold it by window", async () => {
    legacyAudio = true;
    gpuReady.resolve();
    await startWorker();
    needs("A", [["song", "audio"]]);
    load(1, "A", ["song"]);
    await settle();
    expect(sent.find((event) => event.type === "audio-source")).toMatchObject({ windowed: false });
  });

  it("answers engine calls without loading or drawing anything", async () => {
    gpuReady.resolve();
    await startWorker();
    receive({
      call: { compositionJson: "A", kind: "check" },
      requestId: 1,
      type: "engine-call",
    });
    receive({
      call: { compositionJson: "A", kind: "evaluate", request: { frame: 0, node: 9, param: "x" } },
      requestId: 2,
      type: "engine-call",
    });
    await settle();

    expect(sent.filter((event) => event.type === "engine-call-settled")).toEqual([
      { error: null, requestId: 1, result: [], type: "engine-call-settled" },
      {
        error: {
          code: "render.missing_node",
          diagnostics: [missingNode],
          message: "there is no node 9",
        },
        requestId: 2,
        result: null,
        type: "engine-call-settled",
      },
    ]);
    expect(calls).toEqual(["check A"]);
    expect(drawn).toEqual([]);
  });

  for (const kind of ["image", "video", "model", "environment", "lut"] as const) {
    it(`holds the last frame shown until a pending ${kind} is ready, then shows the new composition`, async () => {
      const pending = deferred<Response>();
      const opened = deferred();
      if (kind === "video") {
        video.metadata.set("source", opened.promise);
      } else {
        vi.stubGlobal("fetch", () => pending.promise);
      }
      gpuReady.resolve();
      await startWorker();
      needs("B", [["source", kind]]);
      load(1, "A");
      await settle();
      expect(drawn).toEqual(["A"]);

      load(2, "B", ["source"]);
      await settle();
      expect(drawn).toEqual(["A"]);
      expect(lastMedia()).toEqual({
        loadId: 2,
        media: [{ failure: null, kind, source: "source", status: "pending" }],
        type: "media",
      });
      expect(sent.filter((event) => event.type === "loaded")).toHaveLength(1);

      opened.resolve();
      pending.resolve(new Response(new Uint8Array([1])));
      await settle();
      expect(lastMedia()?.media[0]?.status).toBe("ready");
      expect(drawn).toEqual(["A", "B"]);
    });
  }

  it("fails the load with the media failure of a declared source `assets` lacks", async () => {
    await startWorker();
    needs("A", [["sky.hdr", "environment"]]);

    load(1, "A");
    await settle();

    expect(sent.find((event) => event.type === "load-failed")).toMatchObject({
      loadId: 1,
      media: { code: "media.not_found", source: "sky.hdr", wanted: ["environment"] },
    });
    expect(calls).toEqual(["inventory A"]);
  });

  for (const timed of [false, true]) {
    it(`fails the load once for unbound audio ${timed ? "that sets the duration" : "under a fixed duration"}, and loads it bound`, async () => {
      gpuReady.resolve();
      await startWorker();
      needs("A", [["song", "audio"]]);
      if (timed) Object.assign(inventories.get("A")!, { timing: { song: ["audio"] } });

      load(1, "A");
      await settle();
      expect(sent.filter((event) => event.type === "load-failed")).toEqual([
        expect.objectContaining({
          loadId: 1,
          media: expect.objectContaining({ code: "media.not_found", source: "song" }),
        }),
      ]);
      expect(sent.some((event) => event.type === "media" || event.type === "audio-source")).toBe(
        false,
      );
      expect(drawn).toEqual([]);

      load(2, "A", ["song"]);
      await settle();
      const request = sent.find((event) => event.type === "audio-source");
      if (request?.type !== "audio-source") throw new Error("missing song");
      receive({ failure: null, requestId: request.requestId, type: "audio-source-settled" });
      await settle();
      expect(sent.filter((event) => event.type === "loaded")).toEqual([
        expect.objectContaining({ loadId: 2 }),
      ]);
      expect(drawn).toEqual(["A"]);
    });
  }

  it("fails the load with the decode failure of a model that isn't one, and keeps the last frame", async () => {
    gpuReady.resolve();
    await startWorker();
    needs("B", [["fox", "model"]]);
    corruptFiles.add("fox");
    load(1, "A");
    await settle();

    load(2, "B", ["fox"]);
    await settle();

    expect(sent.find((event) => event.type === "load-failed")).toMatchObject({
      loadId: 2,
      media: { code: "media.decode", source: "fox", wanted: ["model"] },
    });
    expect(lastMedia()?.media[0]).toMatchObject({ source: "fox", status: "failed" });
    expect(drawn).toEqual(["A"]);
  });

  it("fails the load with the decode failure of a LUT that isn't one", async () => {
    gpuReady.resolve();
    await startWorker();
    needs("A", [["warm.cube", "lut"]]);
    corruptFiles.add("warm.cube");

    load(1, "A", ["warm.cube"]);
    await settle();

    expect(sent.find((event) => event.type === "load-failed")).toMatchObject({
      loadId: 1,
      media: { code: "media.decode", source: "warm.cube", wanted: ["lut"] },
    });
    expect(lastMedia()?.media[0]).toMatchObject({ source: "warm.cube", status: "failed" });
    expect(drawn).toEqual([]);
  });

  it("tells the page its engine crashed when the wasm traps, and answers nothing after", async () => {
    gpuReady.resolve();
    await startWorker();
    sent.length = 0;
    loadTraps = true;
    load(1, "A");
    await settle();
    receive({
      call: { compositionJson: "A", kind: "check" },
      requestId: 1,
      type: "engine-call",
    });
    await settle();

    expect(sent.filter((event) => event.type !== "media")).toEqual([
      { message: "the engine crashed: unreachable", type: "crashed" },
    ]);
  });

  it("sends the engine's code for a failed render as its diagnostic", async () => {
    gpuReady.resolve();
    await startWorker();
    renderFailure = Object.assign(new Error("a texture is over the device's limit"), {
      code: "render.limit",
    });

    load(1, "A");
    await settle();

    expect(sent.find((event) => event.type === "render-failed")).toEqual({
      diagnostics: [
        {
          code: "render.limit",
          message: "a texture is over the device's limit",
          path: "",
          severity: "error",
        },
      ],
      loadId: 1,
      media: null,
      message: "a texture is over the device's limit",
      type: "render-failed",
    });
  });

  it("keeps the last frame and its size while a video frame decodes, and says playback waits", async () => {
    gpuReady.resolve();
    await startWorker();
    load(1, "A");
    await settle();
    expect(testCanvas).toEqual({ height: 1, width: 1 });

    const frame = deferred();
    video.frames = frame.promise;
    needs("B", [["clip", "video"]]);
    framesOf.set("B", ["clip"]);
    receive({
      changed: [{ name: "clip", source: "https://a.test/clip" }],
      clock: { atEpochMs: performance.timeOrigin + performance.now(), originMs: 0, rate: 1 },
      compositionJson: "B",
      names: ["clip"],
      loadId: 2,
      type: "load",
    });
    await vi.advanceTimersByTimeAsync(150);

    expect(sent.some((event) => event.type === "loaded" && event.loadId === 2)).toBe(true);
    expect(drawn).toEqual(["A"]);
    expect(testCanvas).toEqual({ height: 1, width: 1 });
    expect(sent.filter((event) => event.type === "waiting")).toEqual([
      { loadId: 2, type: "waiting", waiting: true },
    ]);

    frame.resolve();
    await settle();
    expect(drawn.at(-1)).toBe("B");
    expect(testCanvas).toEqual({ height: 2, width: 2 });
    expect(sent.find((event) => event.type === "frame" && event.loadId === 2)).toMatchObject({
      bindMs: 0,
      prepareMs: 150,
      renderMs: 150,
    });
    expect(sent.filter((event) => event.type === "waiting").at(-1)).toMatchObject({
      waiting: false,
    });
    // Stops the playing runner, which would otherwise draw on into the next test.
    receive({ loadId: 3, type: "unload" });
  });

  it("sizes the canvas to the render scale and draws the frame on screen again when it changes", async () => {
    gpuReady.resolve();
    await startWorker();
    load(1, "B");
    await settle();
    expect(testCanvas).toEqual({ height: 2, width: 2 });

    receive({ logLevel: "off", lookaheadCount: 0, renderScale: 2.5, type: "set-options" });
    await settle();
    expect(testCanvas).toEqual({ height: 5, width: 5 });
    expect(drawn).toEqual(["B", "B"]);

    receive({ logLevel: "off", lookaheadCount: 0, renderScale: 0.6, type: "set-options" });
    receive({ logLevel: "off", lookaheadCount: 0, renderScale: 0.9, type: "set-options" });
    await settle();
    expect(testCanvas).toEqual({ height: 2, width: 2 });
    expect(drawn.length).toBeGreaterThanOrEqual(4);
  });

  it("releases what a composition stops naming, so swapping doesn't grow what is registered", async () => {
    gpuReady.resolve();
    await startWorker();
    needs("A", [
      ["logo", "image"],
      ["fox", "model"],
      ["shared", "image"],
    ]);
    needs("B", [
      ["clip", "video"],
      ["sky", "environment"],
      ["warm.cube", "lut"],
      ["shared", "image"],
    ]);
    const media = { A: ["logo", "fox", "shared"], B: ["clip", "sky", "warm.cube", "shared"] };

    for (let loadId = 1; loadId <= 6; loadId += 1) {
      const composition = loadId % 2 ? "A" : "B";
      load(loadId, composition, media[composition]);
      await settle();
      const expected =
        loadId % 2
          ? { environment: [], image: ["logo", "shared"], lut: [], model: ["fox"], video: [] }
          : {
              environment: ["sky"],
              image: ["shared"],
              lut: ["warm.cube"],
              model: [],
              video: ["clip"],
            };
      expect(
        Object.fromEntries(Object.entries(stored).map(([kind, ids]) => [kind, [...ids].sort()])),
      ).toEqual(expected);
    }

    expect(calls.filter((call) => call === "image shared")).toHaveLength(1);
    expect(video.opened - video.disposed).toBe(1);
    expect(drawn.at(-1)).toBe("B");
  });

  it("forgets the assets it was sent when the composition unloads", async () => {
    gpuReady.resolve();
    await startWorker();
    needs("A", [
      ["logo", "image"],
      ["Inter", "font"],
    ]);
    receive({
      changed: [
        { name: "logo", source: "https://a.test/logo" },
        { name: "Inter", source: "https://a.test/inter.ttf" },
      ],
      clock: { atEpochMs: 0, originMs: 0, rate: 0 },
      compositionJson: "A",
      names: ["logo", "Inter"],
      loadId: 1,
      type: "load",
    });
    await settle();
    expect(lastMedia()?.media.map(({ kind, status }) => `${kind} ${status}`)).toEqual([
      "image ready",
      "font ready",
    ]);
    receive({ loadId: 2, type: "unload" });

    // Loads that count on the worker still having what it was sent before the unload.
    const reload = (loadId: number, compositionJson: string) =>
      receive({
        changed: [],
        clock: { atEpochMs: 0, originMs: 0, rate: 0 },
        compositionJson,
        names: ["logo", "Inter"],
        loadId,
        type: "load",
      });
    reload(3, "B");
    await settle();
    expect(lastMedia()?.media).toEqual([]);

    reload(4, "A");
    await settle();
    expect(sent.find((event) => event.type === "load-failed")).toMatchObject({
      loadId: 4,
      media: { code: "media.not_found", source: "logo" },
    });
  });

  it("loads each asset as its declared kind, a font included", async () => {
    gpuReady.resolve();
    await startWorker();
    needs("A", [
      ["logo", "image"],
      ["Brand", "font"],
    ]);
    load(1, "A", ["Brand", "logo"]);
    await settle();

    expect(
      lastMedia()?.media.map(({ kind, source, status }) => `${kind} ${source} ${status}`),
    ).toEqual(["image logo ready", "font Brand ready"]);
    expect(drawn).toEqual(["A"]);
  });

  it("fails the load for a binding of a name the composition doesn't declare", async () => {
    gpuReady.resolve();
    await startWorker();
    needs("A", [["logo", "image"]]);
    load(1, "A", ["logo", "unused"]);
    await settle();

    expect(sent.find((event) => event.type === "load-failed")).toMatchObject({
      loadId: 1,
      media: null,
      message:
        "`assets` binds `unused`, which the composition doesn't declare: declare it in the composition's `assets`, or leave it out",
    });
    expect(calls).toEqual(["inventory A"]);
  });

  it("waits only for sound used to calculate duration and reuses a settled source", async () => {
    gpuReady.resolve();
    await startWorker();
    needs("A", [
      ["song", "audio"],
      ["other", "audio"],
    ]);
    Object.assign(inventories.get("A")!, { timing: { song: ["video", "audio"] } });
    load(1, "A", ["song", "other"]);
    await settle();
    expect(drawn).toEqual([]);
    const request = sent.find((event) => event.type === "audio-source" && event.source === "song");
    if (request?.type !== "audio-source") throw new Error("missing song");
    receive({
      failure: null,
      requestId: request.requestId,
      type: "audio-source-settled",
    });
    await settle();
    expect(drawn).toEqual(["A"]);
    load(2, "A", ["song", "other"]);
    await settle();
    expect(calls.filter((call) => call === "load A")).toHaveLength(2);
    expect(sent.filter((event) => event.type === "audio-source")).toHaveLength(2);
  });

  it("asks the page for audio, shows the composition without waiting for it, and releases it", async () => {
    gpuReady.resolve();
    await startWorker();
    needs("A", [["song", "audio"]]);

    load(1, "A", ["song"]);
    await settle();
    const request = sent.find((event) => event.type === "audio-source");
    expect(request).toMatchObject({ input: "https://a.test/song", source: "song" });
    expect(drawn).toEqual(["A"]);
    expect(lastMedia()?.media[0]?.status).toBe("pending");

    receive({
      failure: null,
      requestId: (request as { requestId: number }).requestId,
      type: "audio-source-settled",
    });
    await settle();
    expect(lastMedia()?.media[0]?.status).toBe("ready");

    load(2, "B");
    await settle();
    expect(sent.filter((event) => event.type === "audio-source-released")).toEqual([
      { source: "song", type: "audio-source-released" },
    ]);
  });

  it("plays only the range it's given, and says when a range that doesn't loop has ended", async () => {
    gpuReady.resolve();
    await startWorker();
    receive({
      clock: { atEpochMs: 0, originMs: 0, rate: 0 },
      loop: false,
      range: { start: 10, end: 14 },
      revision: 3,
      type: "set-playback",
    });

    receive({ clock: { atEpochMs: 0, originMs: 0, rate: 0 }, revision: 4, type: "clock" });

    // 30 fps: frame 10 starts at 333 ms.
    const startMs = (10 * 1_000) / 30;
    receive({
      changed: [],
      clock: { atEpochMs: performance.timeOrigin + performance.now(), originMs: startMs, rate: 1 },
      compositionJson: "A",
      names: [],
      loadId: 1,
      type: "load",
    });
    await vi.advanceTimersByTimeAsync(200);

    expect(shown[0]).toBe(10);
    expect(shown.at(-1)).toBe(13);
    expect(sent.filter((event) => event.type === "ended")).toEqual([
      { loadId: 1, playbackRevision: 4, seekId: 0, type: "ended" },
    ]);
  });
});
