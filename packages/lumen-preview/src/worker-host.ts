import type { AudioIndex } from "./audio-decode.js";
import {
  LUMEN_AUDIO_CHANNELS,
  LUMEN_AUDIO_SAMPLE_RATE,
  type AudioChunkMessage,
  type AudioMixerMessage,
  type AudioWindowsMessage,
} from "./audio-protocol.js";
import type { ByteSource } from "./media/byte-source.js";
import { probeAudio } from "./media/indexed-media.js";
import type {
  AssetKind,
  Diagnostic,
  DiagnosticCode,
  EvaluateRequest,
  MediaFailure,
} from "@lumiscia/lumen-types";
import { epochNow, type PreviewClock } from "./clock.js";
import {
  previewDependencies,
  samePreviewMediaInput,
  type PreviewInput,
  type PreviewMediaInput,
} from "./media/dependencies.js";
import { LumenMediaError, toMediaError, type LumenMediaErrorCode } from "./media/errors.js";
import { MediaLifecycle, type MediaEntryState, type MediaLoader } from "./media/lifecycle.js";
import { PreviewController, type LumenLogLevel, type LumenPreviewBindings } from "./runtime.js";
import type { MediaSourceInput } from "./media/index.js";
import { sourceInputToBlob } from "./media/source.js";
import type { LumenPreviewErrorCode } from "./preview.js";
import { resolvePlaybackRange, type LumenPreviewRange } from "./playback-range.js";
import { PreviewRunner } from "./runner.js";
import { assetHint } from "./asset-hint.js";
import { describeError, errorMediaFailure, errorRenderDiagnostics } from "./session/errors.js";
import { PlaybackFpsMeter } from "./session/stats.js";
import { readWasmError } from "./wasm-error.js";

export interface LumenPreviewWorkerHostOptions {
  initPreview: (options: { module_or_path: string }) => Promise<object>;
  previewBindings: LumenPreviewBindings;
}

/** A read-only call to the worker. */
export type LumenPreviewEngineCall =
  /** The movie's sound, indexed from `blob` for the audio source request `audioRequest`. */
  | { audioRequest: number; blob: Blob; kind: "audio-index" }
  /** A window of the movie indexed by the picture for this audio request. */
  | { audioRequest: number; end: number; kind: "audio-bytes"; start: number }
  | { compositionJson: string; kind: "check" }
  | { compositionJson: string; kind: "evaluate"; request: EvaluateRequest }
  | { compositionJson: string; kind: "media-dependencies" };

/**
 * What an engine call threw: its message, the code and diagnostics the engine set on it, and the
 * code and found kind of a media error from reading a file.
 */
export interface LumenPreviewEngineCallError {
  code?: DiagnosticCode;
  diagnostics: Diagnostic[];
  media?: { code: LumenMediaErrorCode; found?: AssetKind };
  message: string;
}

export type LumenPreviewWorkerCommand =
  | AudioMixerMessage
  | { type: "cancel-audio-index"; requestId: number }
  | {
      logLevel: LumenLogLevel;
      lookaheadCount: number;
      renderScale: number;
      type: "start";
      wasmUrl: string;
    }
  | {
      canvas: OffscreenCanvas;
      type: "attach-canvas";
    }
  | {
      /** New or changed inputs. A source can be large, so one the worker has isn't sent again. */
      changed: readonly PreviewInput[];
      /** Where playback is. The first render follows it, and so do clock changes during the load. */
      clock: PreviewClock;
      compositionJson: string;
      /** The name of every input this load uses, including those sent by earlier loads. */
      names: readonly string[];
      loadId: number;
      type: "load";
    }
  | {
      /** Null once the page has the audio, or why it couldn't decode it. */
      failure: MediaFailure | null;
      requestId: number;
      type: "audio-source-settled";
    }
  | {
      loadId: number;
      type: "unload";
    }
  | {
      call: LumenPreviewEngineCall;
      /** Names the call in its `engine-call-settled`. */
      requestId: number;
      type: "engine-call";
    }
  | {
      clock: PreviewClock;
      /** The playback revision this clock belongs to. */
      revision: number;
      type: "clock";
    }
  | {
      clock: PreviewClock;
      seekId: number;
      type: "seek";
    }
  | {
      logLevel: LumenLogLevel;
      lookaheadCount: number;
      renderScale: number;
      type: "set-options";
    }
  | {
      /** The same position under the new loop and range, so time counted under the old ones isn't reread. */
      clock: PreviewClock;
      loop: boolean;
      /** Null plays the whole timeline. */
      range: LumenPreviewRange | null;
      /** Counts changes that make a queued `ended` stale; `ended` events say which they ended under. */
      revision: number;
      type: "set-playback";
    };

export type LumenPreviewWorkerEvent =
  | AudioChunkMessage
  | AudioWindowsMessage
  | {
      type: "ready";
    }
  | {
      code: LumenPreviewErrorCode;
      message: string;
      type: "startup-failed";
    }
  | {
      /** The revision of the audio plan the worker mixes from, or null for a silent composition. */
      audioRevision: number | null;
      bindMs?: number;
      fps: number;
      height: number;
      loadId: number;
      totalFrames: number;
      type: "loaded";
      width: number;
    }
  | {
      diagnostics: Diagnostic[];
      loadId: number;
      /** The media source that couldn't be used, when that is why the load failed. */
      media: MediaFailure | null;
      message: string;
      type: "load-failed";
    }
  | {
      actualFps: number;
      bindMs?: number;
      prepareMs?: number;
      frame: number;
      loadId: number;
      renderMs: number;
      /** The newest seek this frame answers. */
      seekId: number;
      type: "frame";
    }
  | {
      /** The engine's code for the failure, when it has one, as the one diagnostic. */
      diagnostics: Diagnostic[];
      loadId: number;
      /** The media source that couldn't be used, when that is why the frame failed. */
      media: MediaFailure | null;
      message: string;
      type: "render-failed";
    }
  | {
      loadId: number;
      /** Each dependency of the composition being loaded or shown, and how far it has got. */
      media: MediaEntryState[];
      type: "media";
    }
  | {
      /** The audio of `source`, which the page decodes, and answers with `audio-source-settled`. */
      input: MediaSourceInput;
      requestId: number;
      source: string;
      type: "audio-source";
      index?: AudioIndex;
      /** Whether the mixer can hold it by window, which it then asks for with `audio-windows`. */
      windowed?: boolean;
    }
  | {
      source: string;
      type: "audio-source-released";
    }
  | {
      /** Null when the call returned `result`. */
      error: LumenPreviewEngineCallError | null;
      requestId: number;
      result: unknown;
      type: "engine-call-settled";
    }
  | {
      loadId: number;
      type: "waiting";
      /** Whether the frame playback is on is still loading its media, so playback should wait. */
      waiting: boolean;
    }
  | {
      /**
       * The wasm engine trapped, as a Rust panic does, and can't be used again. The worker answers
       * nothing more, so the page stops it.
       */
      message: string;
      type: "crashed";
    }
  | {
      loadId: number;
      /** The playback revision the playback ended under. */
      playbackRevision: number;
      /** The newest seek the worker had heard, so a late answer can't end a playback begun since. */
      seekId: number;
      type: "ended";
    };

type PreviewWorkerScope = typeof globalThis & {
  addEventListener(
    type: "message",
    listener: (event: MessageEvent<LumenPreviewWorkerCommand>) => void,
  ): void;
  postMessage(message: LumenPreviewWorkerEvent, transfer?: Transferable[]): void;
};

type WorkerNavigator = Navigator & { gpu?: { requestAdapter(): Promise<unknown> } };

/** Runs inside the preview worker: it holds the wasm controller and renders what the page asks. */
export function createLumenPreviewWorkerHost({
  initPreview,
  previewBindings,
}: LumenPreviewWorkerHostOptions): void {
  const scope = globalThis as PreviewWorkerScope;
  const probes = new Map<number, AbortController>();
  const audioRequests = new Map<
    number,
    {
      input: MediaSourceInput;
      reader?: ByteSource | undefined;
      settle: (failure: MediaFailure | null) => void;
      signal: AbortSignal;
      source: string;
    }
  >();
  let loadGeneration = 0;
  let audioPlanned = false;
  // Each audio source the mixer holds by window, with the newest ask for its windows and why the
  // page couldn't decode one since. It is ready once the mixer holds every window its plan plays.
  const windowedAudio = new Map<string, { failure: MediaFailure | null; request: number }>();
  // The page's inputs, by name, as the last load left them.
  let inputs = new Map<string, PreviewInput>();
  const playbackFps = new PlaybackFpsMeter();
  let crashed = false;
  // What the worker keeps for as long as it lives, as the page sets it.
  const host: {
    audioRequestId: number;
    audioWindowRequest: number;
    canvas: OffscreenCanvas | null;
    // The newest clock the page sent, which a load starts on.
    clock: PreviewClock;
    controller: PreviewController | null;
    lifecycle: MediaLifecycle<PreviewMediaInput> | null;
    loop: boolean;
    playbackRevision: number;
    range: LumenPreviewRange | null;
    renderScale: number;
  } = {
    audioRequestId: 0,
    audioWindowRequest: 0,
    canvas: null,
    clock: { atEpochMs: 0, originMs: 0, rate: 0 },
    controller: null,
    lifecycle: null,
    loop: false,
    playbackRevision: 0,
    range: null,
    renderScale: 1,
  };
  // The composition being loaded or shown, which a load or unload names with the page's load id.
  const composition: {
    // The loaded composition's size, which the canvas takes when its first frame is drawn:
    // resizing clears the canvas, which would drop the frame held while that frame loads.
    canvasSize: { height: number; width: number } | null;
    durationFrames: number;
    bindMs: number;
    lastPrepareMs: number;
    lastRenderMs: number;
    loadId: number;
  } = {
    canvasSize: null,
    durationFrames: 0,
    bindMs: 0,
    lastPrepareMs: 0,
    lastRenderMs: 0,
    loadId: 0,
  };

  const runner = new PreviewRunner<ReturnType<typeof setTimeout>>(
    {
      prepareFrame: () => requireController().prepareFrame(),
      renderFrame: () => {
        const { canvas } = host;
        if (!canvas) {
          throw new Error("the preview worker has no canvas");
        }
        const { canvasSize } = composition;
        if (canvasSize) {
          if (canvas.width !== canvasSize.width) {
            canvas.width = canvasSize.width;
          }
          if (canvas.height !== canvasSize.height) {
            canvas.height = canvasSize.height;
          }
        }
        return requireController().renderPrepared(canvas);
      },
      setFrame: (frame) => requireController().wasm.setFrame(frame),
    },
    {
      clearTimer: (timer) => clearTimeout(timer),
      now: epochNow,
      onEnded: (seekId) => {
        scope.postMessage({
          loadId: composition.loadId,
          playbackRevision: host.playbackRevision,
          seekId,
          type: "ended",
        });
      },
      onFailure: (error) => {
        if (isEngineTrap(error)) {
          crash(error);
          return;
        }
        scope.postMessage({
          ...failureReport(error, errorRenderDiagnostics(error)),
          loadId: composition.loadId,
          type: "render-failed",
        });
      },
      onFrame: (frame, seekId, renderMs, prepareMs) => {
        composition.lastPrepareMs = prepareMs ?? composition.lastPrepareMs;
        composition.lastRenderMs = renderMs ?? composition.lastRenderMs;
        scope.postMessage({
          actualFps: playbackFps.sample(frame, host.clock.rate > 0),
          frame,
          loadId: composition.loadId,
          bindMs: composition.bindMs,
          prepareMs: composition.lastPrepareMs,
          renderMs: composition.lastRenderMs,
          seekId,
          type: "frame",
        });
      },
      onWaiting: (waiting) => {
        scope.postMessage({ loadId: composition.loadId, type: "waiting", waiting });
      },
      setTimer: (callback, delayMs) => setTimeout(callback, delayMs),
    },
  );

  scope.addEventListener("message", (event) => {
    if (crashed) {
      return;
    }
    handleMessage(event.data).catch((error: unknown) => {
      if (!isEngineTrap(error)) {
        throw error;
      }
      crash(error);
    });
  });

  /** Stops answering for good: a trap can leave the engine's state borrowed, so every call fails. */
  function crash(error: unknown): void {
    if (crashed) {
      return;
    }
    crashed = true;
    runner.unload();
    scope.postMessage({ message: `the engine crashed: ${describeError(error)}`, type: "crashed" });
  }

  async function handleMessage(message: LumenPreviewWorkerCommand): Promise<void> {
    switch (message.type) {
      case "start":
        await start(message);
        break;
      case "attach-canvas":
        host.canvas = message.canvas;
        break;
      case "load":
        await load(message);
        break;
      case "unload":
        loadGeneration++;
        audioPlanned = false;
        composition.loadId = message.loadId;
        composition.durationFrames = 0;
        runner.unload();
        requireLifecycle().clear();
        requireController().clear();
        windowedAudio.clear();
        // The page sends every source again for its next load.
        inputs = new Map();
        break;
      case "cancel-audio-index":
        probes.get(message.requestId)?.abort();
        break;
      case "engine-call":
        scope.postMessage({
          ...(await callEngine(message.call, message.requestId)),
          requestId: message.requestId,
          type: "engine-call-settled",
        });
        break;
      case "audio-source-settled":
        audioRequests.get(message.requestId)?.settle(message.failure);
        break;
      case "set-audio-source":
        windowedAudio.delete(message.id);
        requireController().wasm.setAudioSource(message.id, message.samples);
        break;
      case "remove-audio-source":
        windowedAudio.delete(message.id);
        requireController().wasm.removeAudioSource(message.id);
        break;
      case "open-audio-source":
        requireController().openAudioSource(message.id, message.frames);
        windowedAudio.set(message.id, { failure: null, request: 0 });
        if (audioPlanned) askAudioWindows(message.id);
        break;
      case "add-audio-window": {
        const controller = requireController();
        controller.addAudioWindow(message.id, message.start, message.end, message.samples);
        if (windowedAudio.has(message.id) && controller.audioWindows(message.id).length === 0) {
          postMedia();
        }
        break;
      }
      case "audio-window-failed": {
        const windowed = windowedAudio.get(message.id);
        // One from before the newest ask is tried again by it.
        if (windowed?.request === message.request) {
          windowed.failure = message.failure;
          postMedia();
        }
        break;
      }
      case "mix-audio": {
        const samples = requireController().wasm.mixAudio(message.pieces, message.frames);
        scope.postMessage(
          {
            channelCount: LUMEN_AUDIO_CHANNELS,
            frames: message.frames,
            generation: message.generation,
            sampleRate: LUMEN_AUDIO_SAMPLE_RATE,
            samples,
            startSample: message.startSample,
            type: "chunk",
          },
          [samples.buffer as ArrayBuffer],
        );
        break;
      }
      case "clock":
        followClock(message.clock);
        host.playbackRevision = message.revision;
        runner.setClock(message.clock);
        break;
      case "seek":
        followClock(message.clock);
        runner.seek(message.seekId, message.clock);
        break;
      case "set-options":
        setOptions(message);
        break;
      case "set-playback":
        followClock(message.clock);
        host.loop = message.loop;
        host.playbackRevision = message.revision;
        host.range = message.range;
        if (composition.durationFrames > 0) {
          runner.setRange(applyPlaybackRange(requireController()), message.clock);
        }
        break;
    }
  }

  function setOptions(
    message: Omit<Extract<LumenPreviewWorkerCommand, { type: "set-options" }>, "type">,
  ): void {
    const controller = requireController();
    controller.wasm.setLogLevel(message.logLevel);
    controller.setLookaheadCount(message.lookaheadCount);
    controller.wasm.setRenderScale(message.renderScale);
    const scaleChanged = message.renderScale !== host.renderScale;
    host.renderScale = message.renderScale;
    if (composition.durationFrames > 0) {
      composition.canvasSize = outputSize(controller);
      // A scale that rounds to the same size still draws the frame differently.
      if (scaleChanged) {
        runner.redraw();
      }
    }
  }

  /** The size frames render at, which the canvas takes. */
  function outputSize({ wasm }: PreviewController): { height: number; width: number } {
    return { height: wasm.outputHeight() || 1, width: wasm.outputWidth() || 1 };
  }

  function requireController(): PreviewController {
    if (!host.controller) {
      throw new Error("the preview worker has not started");
    }
    return host.controller;
  }

  function requireLifecycle(): MediaLifecycle<PreviewMediaInput> {
    if (!host.lifecycle) {
      throw new Error("the preview worker has not started");
    }
    return host.lifecycle;
  }

  /** Each kind's way into the renderer. Audio is decoded by the page, which plays it. */
  function mediaLoader(target: PreviewController): MediaLoader<PreviewMediaInput> {
    return {
      load: async ({ kind, source }, video, signal) => {
        const input = video.source;
        switch (kind) {
          case "image":
            return target.registerImageSource(source, input);
          case "video":
            return target.registerVideoSource(source, video);
          case "model":
          case "environment":
          case "lut":
            return target.bridge.registerFile(kind, source, input);
          case "font": {
            const bytes = await readFont(source, input, signal);
            if (!signal.aborted) {
              target.registerFontFamily(source, bytes);
            }
            return;
          }
          case "audio": {
            const windowed = target.holdsAudioWindows();
            if (windowed && video.movieAudio) {
              // sync starts every dependency before we join the picture's setup.
              await Promise.resolve();
              signal.throwIfAborted();
              const shared = await target.bridge.sharedAudio(source, input, signal);
              signal.throwIfAborted();
              if (shared) return requestAudio(source, input, signal, windowed, shared);
            }
            return requestAudio(source, input, signal, windowed);
          }
        }
      },
      release: ({ kind, source }) => {
        switch (kind) {
          case "image":
            return target.removeImageSource(source);
          case "video":
            return target.removeVideoSource(source);
          case "model":
          case "environment":
          case "lut":
            return target.bridge.removeFile(kind, source);
          case "font":
            return target.removeFontFamily(source);
          case "audio":
            windowedAudio.delete(source);
            return scope.postMessage({ source, type: "audio-source-released" });
        }
      },
      same: samePreviewMediaInput,
    };
  }

  function requestAudio(
    source: string,
    input: MediaSourceInput,
    signal: AbortSignal,
    windowed: boolean,
    shared?: { index: AudioIndex; source: ByteSource },
  ) {
    const requestId = ++host.audioRequestId;
    const reader = shared?.source;
    return new Promise<void>((resolve, reject) => {
      const settle = (failure: MediaFailure | null) => {
        if (failure || signal.aborted || !reader || !windowedAudio.has(source))
          audioRequests.delete(requestId);
        if (failure) {
          reject(failedMedia(failure));
        } else {
          resolve();
        }
      };
      audioRequests.set(requestId, { input, settle, signal, source, reader });
      signal.addEventListener("abort", () => settle(null), { once: true });
      scope.postMessage({
        input,
        requestId,
        source,
        type: "audio-source",
        windowed,
        ...(shared && { index: shared.index }),
      });
    });
  }

  /**
   * Asks the page for the windows of `id` the plan plays that the mixer doesn't hold, in place of
   * those asked for before, which tries again any that failed.
   */
  function askAudioWindows(id: string): void {
    const windowed = windowedAudio.get(id);
    if (!windowed) {
      return;
    }
    windowed.failure = null;
    windowed.request = ++host.audioWindowRequest;
    const windows = requireController().audioWindows(id);
    scope.postMessage({ id, request: windowed.request, type: "audio-windows", windows }, [
      windows.buffer,
    ]);
  }

  /** The media state, where sound held by window is loaded once the plan's windows are in. */
  function postMedia(): void {
    const controller = requireController();
    const media = requireLifecycle()
      .entries()
      .map((entry): MediaEntryState => {
        const windowed =
          entry.kind === "audio" && entry.status === "ready"
            ? windowedAudio.get(entry.source)
            : undefined;
        if (!windowed) return entry;
        if (!audioPlanned) return { ...entry, status: "pending" };
        if (controller.audioWindows(entry.source).length === 0) return entry;
        const { failure } = windowed;
        return failure ? { ...entry, failure, status: "failed" } : { ...entry, status: "pending" };
      });
    scope.postMessage({ loadId: composition.loadId, media, type: "media" });
  }

  async function start(
    message: Extract<LumenPreviewWorkerCommand, { type: "start" }>,
  ): Promise<void> {
    const { gpu } = navigator as WorkerNavigator;
    if (!gpu || !(await gpu.requestAdapter().catch(() => null))) {
      scope.postMessage({
        code: "webgpu_unavailable",
        message:
          "Lumen preview needs WebGPU, and the preview worker couldn't get a GPU adapter. Check that this browser has WebGPU enabled for this device.",
        type: "startup-failed",
      });
      return;
    }

    try {
      await initPreview({ module_or_path: message.wasmUrl });
      const controller = new PreviewController(previewBindings);
      host.controller = controller;
      host.lifecycle = new MediaLifecycle(mediaLoader(controller), postMedia);
      setOptions(message);
    } catch (error) {
      scope.postMessage({
        code: "worker_failed",
        message: `The Lumen preview worker couldn't load its wasm from ${message.wasmUrl}: ${describeError(error)}. ${assetHint(message.wasmUrl)}`,
        type: "startup-failed",
      });
      return;
    }
    scope.postMessage({ type: "ready" });
  }

  async function callEngine(
    call: LumenPreviewEngineCall,
    requestId: number,
  ): Promise<
    Pick<Extract<LumenPreviewWorkerEvent, { type: "engine-call-settled" }>, "error" | "result">
  > {
    try {
      switch (call.kind) {
        case "audio-index":
        case "audio-bytes": {
          const abort = new AbortController();
          probes.set(requestId, abort);
          try {
            return { error: null, result: await audioCall(call, abort.signal) };
          } finally {
            probes.delete(requestId);
          }
        }
        default:
          return { error: null, result: engineResult(call) };
      }
    } catch (error) {
      if (isEngineTrap(error)) {
        throw error;
      }
      const { code, diagnostics } = readWasmError(error);
      const media =
        error instanceof LumenMediaError
          ? { code: error.code, ...(error.found && { found: error.found }) }
          : null;
      return {
        error: {
          ...(code && { code }),
          diagnostics,
          ...(media && { media }),
          message: describeError(error),
        },
        result: null,
      };
    }
  }

  /** Answers the page decoding a movie's sound, until `cancel` or the audio request is released. */
  async function audioCall(
    call: Extract<LumenPreviewEngineCall, { audioRequest: number }>,
    cancel: AbortSignal,
  ): Promise<unknown> {
    const request = audioRequests.get(call.audioRequest);
    if (!request) throw new DOMException("Audio source released", "AbortError");
    const signal = AbortSignal.any([request.signal, cancel]);
    if (call.kind === "audio-bytes") {
      const reader = request.reader;
      if (!reader) throw new DOMException("Audio source released", "AbortError");
      try {
        const bytes = await reader.audio?.(call.start, call.end, signal);
        signal.throwIfAborted();
        if (bytes && reader.audio) return bytes;
      } finally {
        // Losing version proof invalidates every window, including those already mixed.
        if (!reader.audio && !signal.aborted) requireLifecycle().reload(`audio:${request.source}`);
      }
      throw new DOMException("Audio source released", "AbortError");
    }
    const { bridge } = requireController();
    const shared = await bridge.audioIndex(request.source, request.input, signal);
    signal.throwIfAborted();
    return shared ?? (await probeAudio(call.blob, previewBindings.MediaIndexer, signal));
  }

  function engineResult(call: Exclude<LumenPreviewEngineCall, { audioRequest: number }>): unknown {
    switch (call.kind) {
      case "check":
        return previewBindings.check(call.compositionJson);
      case "evaluate":
        return previewBindings.evaluate(call.compositionJson, call.request);
      case "media-dependencies":
        return previewBindings.mediaDependencies(call.compositionJson);
    }
  }

  async function load(
    message: Extract<LumenPreviewWorkerCommand, { type: "load" }>,
  ): Promise<void> {
    const activeController = requireController();
    const activeLifecycle = requireLifecycle();
    const generation = ++loadGeneration;
    audioPlanned = false;
    const isCurrent = () => generation === loadGeneration;
    composition.loadId = message.loadId;
    runner.unload();
    followClock(message.clock);
    composition.lastRenderMs = 0;
    composition.lastPrepareMs = 0;
    const bindStart = performance.now();
    playbackFps.reset();
    const changed = new Map(message.changed.map((input) => [input.name, input]));
    inputs = new Map(
      message.names.flatMap((name) => {
        const input = changed.get(name) ?? inputs.get(name);
        return input ? [[name, input] as const] : [];
      }),
    );

    try {
      // A composition the engine rejects fails before any media is fetched. It becomes the one
      // renders draw only once everything but its audio is in, as a render still in flight draws
      // whichever is loaded.
      const inventory = activeController.prepareComposition(message.compositionJson);
      const required = previewDependencies(inventory, inputs);
      // An unbound asset fails the load before any media, audio included, starts loading.
      for (const { load } of required) if ("failure" in load) throw failedMedia(load.failure);
      activeLifecycle.sync(required);
      const timing = new Set(Object.keys(inventory.timing ?? {}));
      // Picture metadata supplies the duration of a movie even when its sound is still loading.
      for (const dep of required) if (dep.kind === "video") timing.delete(dep.source);
      const failure = await activeLifecycle.settled(
        ({ kind, source }) => kind !== "audio" || timing.has(source),
      );
      if (!isCurrent()) {
        return;
      }
      if (failure) {
        activeLifecycle.cancelPending();
        throw failedMedia(failure);
      }
      activeController.loadPrepared(message.compositionJson);
      const { wasm } = activeController;
      const audioRevision = wasm.planAudio() ?? null;
      audioPlanned = true;
      for (const id of windowedAudio.keys()) {
        askAudioWindows(id);
      }
      postMedia();
      composition.canvasSize = outputSize(activeController);
      composition.bindMs = performance.now() - bindStart;
      scope.postMessage({
        audioRevision,
        bindMs: composition.bindMs,
        fps: wasm.fps(),
        height: wasm.height(),
        loadId: composition.loadId,
        totalFrames: wasm.durationFrames(),
        type: "loaded",
        width: wasm.width(),
      });
      composition.durationFrames = wasm.durationFrames();
      runner.load(
        composition.durationFrames,
        wasm.fps(),
        host.clock,
        applyPlaybackRange(activeController),
      );
    } catch (error) {
      if (isEngineTrap(error)) {
        throw error;
      }
      if (isCurrent()) {
        activeController.discardPrepared();
        scope.postMessage({
          ...failureReport(error, readWasmError(error).diagnostics),
          loadId: composition.loadId,
          type: "load-failed",
        });
      }
    }
  }

  function applyPlaybackRange(activeController: PreviewController) {
    const resolved = resolvePlaybackRange(host.range, host.loop, composition.durationFrames);
    activeController.setPlaybackRange(resolved);
    return resolved;
  }

  function followClock(next: PreviewClock): void {
    if (next.rate > 0 && host.clock.rate <= 0) {
      playbackFps.reset();
    }
    host.clock = next;
  }
}

async function readFont(
  family: string,
  source: MediaSourceInput,
  signal: AbortSignal,
): Promise<ArrayBuffer> {
  try {
    const blob = await sourceInputToBlob(source, signal);
    return await blob.arrayBuffer();
  } catch (error) {
    throw toMediaError("invalid_source", family, `font "${family}" could not be loaded`, error, {
      wanted: ["font"],
    });
  }
}

/** What the page is told of a failed load or render. */
function failureReport(error: unknown, diagnostics: Diagnostic[]) {
  return { diagnostics, media: errorMediaFailure(error), message: describeError(error) };
}

function isEngineTrap(error: unknown): boolean {
  return error instanceof WebAssembly.RuntimeError;
}

/** An error carrying `failure`, as the wasm bindings throw for a source the engine can't use. */
function failedMedia(failure: MediaFailure): Error {
  return Object.assign(new Error(`${failure.source}: ${failure.details}`), { media: failure });
}
