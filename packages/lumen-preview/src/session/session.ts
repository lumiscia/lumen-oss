import type {
  Diagnostic,
  EvaluateRequest,
  MediaFailure,
  MediaInventory,
} from "@lumiscia/lumen-types";

import { LumenAudioEngine } from "../audio-engine.js";
import {
  DEFAULT_PLAYBACK,
  readPlaybackSettings,
  type LumenPreviewRange,
  type PlaybackSettings,
} from "../playback-range.js";
import type { MediaEntryState } from "../media/lifecycle.js";
import { sameMediaInput } from "../media/source.js";
import { assetHint } from "../asset-hint.js";
import { invokeCallback } from "../callback.js";
import { createModuleWorker } from "../module-worker.js";
import { internalsOf, type LumenPreviewInternals } from "../preview-internals.js";
import type {
  LumenPreviewContext,
  LumenPreviewError,
  LumenPreviewErrorCode,
  LumenPreviewMediaState,
} from "../preview.js";
import type {
  LumenPreviewEngineCall,
  LumenPreviewEngineCallError,
  LumenPreviewWorkerCommand,
  LumenPreviewWorkerEvent,
} from "../worker-host.js";
import { Attachment, type PreviewWorkerOptions } from "./attachment.js";
import { describeError, errorMediaFailure, reportConsoleError } from "./errors.js";
import {
  absoluteUrl,
  compositionJson,
  resolvePreviewInputs,
  sameMediaEntry,
  type ResolvedPreviewInputs,
} from "./inputs.js";
import { Load } from "./load.js";
import { EMPTY_PREVIEW_STATS } from "./stats.js";
import type {
  LumenPreviewComposition,
  LumenPreviewSessionInputs,
  LumenPreviewSessionOptions,
  WithDeclaredAssets,
  LumenRuntime,
  LumenRuntimeFile,
} from "./types.js";

const DEFAULT_LOOKAHEAD_COUNT = 8;
const NO_MEDIA: LumenPreviewMediaState = { failed: 0, pending: 0, ready: 0 };
const WORKER_STARTUP_TIMEOUT_MS = 30_000;

type WorkerEvent<TType extends LumenPreviewWorkerEvent["type"]> = Extract<
  LumenPreviewWorkerEvent,
  { type: TType }
>;

interface PendingEngineCall {
  call: LumenPreviewEngineCall;
  reject(error: unknown): void;
  resolve(result: unknown): void;
}

class PreviewStartupError extends Error {
  constructor(
    readonly code: LumenPreviewErrorCode,
    message: string,
  ) {
    super(message);
  }
}

/**
 * Shows a composition in a canvas it creates inside a host element.
 *
 * The render loop lives in a worker that owns the canvas, and this side owns playback: it holds the
 * audio and tells the worker where the clock is. Every failure ends up in the preview's state.
 *
 * The worker loads the media the composition needs, and swaps to it once everything but its audio
 * is in. Playing holds its clock, at its position, while anything the composition needs is pending.
 */
export class LumenPreviewSession {
  readonly preview: LumenPreviewContext;
  readonly #previewInternals: LumenPreviewInternals;
  readonly #audioOptions: LumenPreviewSessionOptions["audio"];
  readonly #runtime: RuntimeUrls;
  // Engine calls the worker hasn't answered, by request id. Each is posted to every worker that
  // becomes ready until one answers it.
  readonly #engineCalls = new Map<number, PendingEngineCall>();
  #engineCallCount = 0;
  // Why no worker will answer an engine call until the next attach: the startup failure, the
  // crash or the stop. Null while a worker is starting or running, and before the first attach.
  #engineStopped: { readonly error: unknown } | null = null;
  #inputs: LumenPreviewSessionInputs;
  // What this session is attached with. Every attach replaces it and dispose drops it, so a slow
  // startup can tell it has been replaced.
  #live: Attachment | null = null;
  // Counts across attachments: a load is named the same to the worker that sees it and to the page.
  #loadCount = 0;
  // Why the options last failed validation. The same message isn't reported again, so a callback
  // that re-renders can't loop. Setting inputs reads it also while nothing is attached.
  #optionFailure: string | null = null;
  // How the current composition's load ended, or null while it is pending.
  #ready: { error: LumenPreviewError | null } | null = null;
  // Counts each time readiness starts over, so a failure whose `onError` attached or loaded again
  // leaves the new attempt to settle.
  #readyAttempt = 0;
  #readyWaiters: ((error: LumenPreviewError | null) => void)[] = [];
  // The audio sources each load has reported failed to `onError`.
  #reportedAudio = new WeakMap<Load, Set<string>>();

  constructor({ audio, preview, runtime, runtimeUrl, ...inputs }: LumenPreviewSessionOptions) {
    this.#audioOptions = audio;
    this.#runtime = resolveRuntime(runtime, runtimeUrl);
    this.preview = preview;
    this.#previewInternals = internalsOf(preview);
    this.#inputs = inputs;
  }

  get loop(): boolean {
    return this.#playback().loop;
  }

  get muted(): boolean {
    return this.#playback().muted;
  }

  /** The range being played, or null for the whole composition. */
  get range(): LumenPreviewRange | null {
    const { range } = this.#playback();
    return range && { start: range.start, end: range.end };
  }

  get rate(): number {
    return this.#playback().rate;
  }

  get volume(): number {
    return this.#playback().volume;
  }

  /**
   * Resolves with null once the current composition has loaded with everything it needs, or with
   * the failure `onError` reported when it, or a source or font it needs, didn't load: an audio
   * source that can't be decoded is an `audio_failed` with its `media`, and the composition plays
   * without it. A change of composition, media or fonts before then waits for the new ones
   * instead. Without a composition it resolves at once. It never rejects.
   */
  whenReady(): Promise<LumenPreviewError | null> {
    if (this.#ready) {
      return Promise.resolve(this.#ready.error);
    }
    return new Promise((resolve) => this.#readyWaiters.push(resolve));
  }

  /**
   * What is wrong with `composition`, as the bindings' `check` returns it, worked out in the
   * preview's worker. A composition with errors resolves with them.
   */
  check(composition: LumenPreviewComposition, fonts?: string[] | null): Promise<Diagnostic[]> {
    return this.#callEngine(() => ({
      compositionJson: compositionJson(composition),
      fonts: fonts ?? null,
      kind: "check",
    }));
  }

  /** One param of a root node at a frame, as the bindings' `evaluate` returns it, in the worker. */
  evaluate(composition: LumenPreviewComposition, request: EvaluateRequest): Promise<unknown> {
    return this.#callEngine(() => ({
      compositionJson: compositionJson(composition),
      kind: "evaluate",
      request,
    }));
  }

  /**
   * What `composition` needs before it renders, as the bindings' `mediaDependencies` returns it,
   * in the worker.
   */
  mediaDependencies(composition: LumenPreviewComposition): Promise<MediaInventory> {
    return this.#callEngine(() => ({
      compositionJson: compositionJson(composition),
      kind: "media-dependencies",
    }));
  }

  /** Replaces whatever this session was showing. Resolves when started or failed; never rejects. */
  async attach(host: HTMLElement): Promise<void> {
    this.#teardown();
    this.#restartReady();
    this.#engineStopped = null;
    const attachment = new Attachment(this.#desiredOptions(), (state) =>
      this.#previewInternals.update(state),
    );
    this.#live = attachment;
    this.#previewInternals.update({
      error: null,
      errorCode: null,
      frame: 0,
      isLoaded: false,
      isPlaying: false,
      media: NO_MEDIA,
    });
    this.#previewInternals.attach({
      pause: () => this.#live?.transport.pause(),
      play: () => this.#live?.transport.play(),
      seek: (frame) => this.#seek(frame),
      whenReady: () => this.whenReady(),
    });

    let worker: Worker | null = null;
    try {
      assertBrowserSupport();
      worker = createModuleWorker(this.#runtime.worker);
      await startWorker(
        worker,
        {
          ...attachment.workerOptions,
          type: "start",
          wasmUrl: this.#runtime.wasm,
        },
        this.#runtime.worker,
        attachment.startup.signal,
      );
    } catch (error) {
      worker?.terminate();
      if (attachment === this.#live) {
        const attempt = this.#readyAttempt;
        const code = error instanceof PreviewStartupError ? error.code : "worker_failed";
        this.#rejectEngineCalls(error);
        this.#settleAttempt(attempt, this.#reportError(code, "start", error));
      }
      return;
    }
    if (attachment !== this.#live) {
      worker.terminate();
      return;
    }

    const canvas = document.createElement("canvas");
    canvas.style.cssText = "display:block;width:100%;height:100%;object-fit:contain";
    host.append(canvas);
    const offscreen = canvas.transferControlToOffscreen();

    attachment.canvas = canvas;
    attachment.worker = worker;
    attachment.transport.audio = new LumenAudioEngine({
      ...this.#audioOptions,
      mixer: { postMessage: (message, transfer) => attachment.post(message, transfer) },
      probeAudio: (blob, signal) => this.#callEngine(() => ({ kind: "audio-index", blob }), signal),
      workletUrl: this.#runtime.audioWorklet,
      onClockChange: () => attachment.transport.correctClock(),
      onError: (message) => this.#reportError("audio_failed", "audio", message),
    });
    worker.onmessage = (event: MessageEvent<LumenPreviewWorkerEvent>) => this.#receive(event.data);
    worker.onerror = (event) => this.#workerCrashed(event.message);
    worker.onmessageerror = () => this.#workerCrashed("a message could not be read");
    attachment.post({ canvas: offscreen, type: "attach-canvas" }, [offscreen]);
    for (const [requestId, pending] of this.#engineCalls) {
      this.#postEngineCall(attachment, requestId, pending);
    }
    this.#syncOptions(attachment);
    this.#applyPlayback(attachment, this.#readPlayback(this.#inputs));
    // The onError of an option that can't be used may have disposed or attached again.
    if (attachment === this.#live) {
      this.#syncInputs(attachment);
    }
  }

  /**
   * Replaces every input: one left out returns to its default, so pass the whole set each time.
   * Inputs that are unchanged do nothing, so it is safe to call with them on every render.
   * Playback options that can't be used reject the whole call, also while the worker is starting:
   * it is reported through the callbacks in effect, and everything in effect stays as it was.
   */
  setInputs(inputs: LumenPreviewSessionInputs): void {
    const playback = this.#readPlayback(inputs);
    if (!playback) {
      return;
    }
    this.#inputs = inputs;
    // A session still starting applies these once its worker is ready.
    const live = this.#live;
    if (!live?.worker) {
      return;
    }
    this.#syncOptions(live);
    this.#applyPlayback(live, playback);
    this.#syncInputs(live);
  }

  /** Sets `renderScale` and keeps every other input as it is. */
  setRenderScale(renderScale: number): void {
    this.setInputs({ ...this.#inputs, renderScale });
  }

  dispose(): void {
    this.#teardown();
    this.#restartReady();
    this.#settleReady(stoppedError());
    this.#rejectEngineCalls(stoppedException());
    this.#previewInternals.detach();
  }

  /**
   * Runs `call` in the worker, which it waits for when the worker isn't ready yet. Rejects at once
   * when the worker failed to start, crashed or was stopped, with that error.
   */
  #callEngine<T>(call: () => LumenPreviewEngineCall, signal?: AbortSignal): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      if (this.#engineStopped) {
        reject(this.#engineStopped.error);
        return;
      }
      const requestId = ++this.#engineCallCount;
      signal?.throwIfAborted();
      const cancel = () => {
        if (this.#engineCalls.delete(requestId)) {
          reject(signal?.reason);
          this.#live?.post({ type: "cancel-audio-index", requestId });
        }
      };
      signal?.addEventListener("abort", cancel, { once: true });
      const pending = {
        call: call(),
        reject(error: unknown) {
          signal?.removeEventListener("abort", cancel);
          reject(error);
        },
        resolve(result: unknown) {
          signal?.removeEventListener("abort", cancel);
          resolve(result as T);
        },
      };
      this.#engineCalls.set(requestId, pending);
      if (this.#live?.worker) {
        this.#postEngineCall(this.#live, requestId, pending);
      }
    });
  }

  /** Rejects a call whose arguments can't be cloned to the worker, which no worker can then run. */
  #postEngineCall(live: Attachment, requestId: number, pending: PendingEngineCall): void {
    try {
      live.post({ call: pending.call, requestId, type: "engine-call" });
    } catch (error) {
      this.#engineCalls.delete(requestId);
      pending.reject(error);
    }
  }

  #settleEngineCall({ error, requestId, result }: WorkerEvent<"engine-call-settled">): void {
    const pending = this.#engineCalls.get(requestId);
    this.#engineCalls.delete(requestId);
    if (error) {
      pending?.reject(engineCallError(error));
    } else {
      pending?.resolve(result);
    }
  }

  /** Rejects every pending engine call, and each later one until the next attach. */
  #rejectEngineCalls(error: unknown): void {
    this.#engineStopped = { error };
    const pending = [...this.#engineCalls.values()];
    this.#engineCalls.clear();
    for (const { reject } of pending) {
      reject(error);
    }
  }

  #teardown(): void {
    this.#live?.dispose();
    this.#live = null;
    this.#optionFailure = null;
  }

  /** The playback options in effect: the defaults until a worker is ready to apply the inputs'. */
  #playback(): PlaybackSettings {
    return this.#live?.transport.playback ?? DEFAULT_PLAYBACK;
  }

  #desiredOptions(): PreviewWorkerOptions {
    return {
      logLevel: this.#inputs.logLevel ?? "off",
      lookaheadCount: this.#inputs.lookaheadCount ?? DEFAULT_LOOKAHEAD_COUNT,
      // A scale that can't be used was reported, and renders at the default.
      renderScale: isRenderScale(this.#inputs.renderScale) ? this.#inputs.renderScale : 1,
    };
  }

  #syncOptions(live: Attachment): void {
    const options = this.#desiredOptions();
    if (
      options.logLevel !== live.workerOptions.logLevel ||
      options.lookaheadCount !== live.workerOptions.lookaheadCount ||
      options.renderScale !== live.workerOptions.renderScale
    ) {
      live.workerOptions = options;
      live.post({ ...options, type: "set-options" });
    }
  }

  /** The playback options `inputs` ask for, or null after reporting why they can't be used. */
  #readPlayback(inputs: LumenPreviewSessionInputs): PlaybackSettings | null {
    let next: PlaybackSettings;
    try {
      next = readPlaybackSettings(inputs);
      if (inputs.renderScale !== undefined && !isRenderScale(inputs.renderScale)) {
        throw new RangeError(
          `renderScale must be a number above 0, got ${String(inputs.renderScale)}`,
        );
      }
    } catch (error) {
      const message = describeError(error);
      if (message !== this.#optionFailure) {
        this.#optionFailure = message;
        this.#reportError("invalid_option", "options", error);
      }
      return null;
    }
    if (this.#optionFailure !== null) {
      this.#optionFailure = null;
      if (this.preview.getSnapshot().errorCode === "invalid_option") {
        this.#previewInternals.update({ error: null, errorCode: null });
      }
    }
    return next;
  }

  /** Applies the playback options that changed. */
  #applyPlayback(live: Attachment, next: PlaybackSettings | null): void {
    if (!next) {
      return;
    }
    const { transport } = live;
    const previous = transport.playback;
    if (next.volume !== previous.volume || next.muted !== previous.muted) {
      transport.audio?.setVolume(next.volume, next.muted);
    }
    transport.setPlayback(next);
  }

  /** Reads the composition again and loads only when the JSON or another input the worker reads changed. */
  #syncInputs(live: Attachment): void {
    let next: ResolvedPreviewInputs;
    try {
      const { assets, composition, fonts, media } = this.#inputs;
      next = resolvePreviewInputs(composition, media, fonts, assets);
    } catch (error) {
      const message = describeError(error);
      if (message !== live.resolveFailure) {
        live.resolveFailure = message;
        this.#restartReady();
        const attempt = this.#readyAttempt;
        this.#settleAttempt(attempt, this.#reportError("load_failed", "load", error));
      }
      return;
    }
    // Loading again replaces the resolution error with the loaded inputs' own outcome.
    const recovering = live.resolveFailure !== null;
    live.resolveFailure = null;

    const previous = live.load?.inputs;
    if (
      !recovering &&
      live.load &&
      previous &&
      previous.compositionJson === next.compositionJson &&
      sameEntries(previous.media, next.media, sameMediaEntry) &&
      sameEntries(previous.assets, next.assets, sameMediaEntry) &&
      sameEntries(previous.fonts, next.fonts, sameMediaInput)
    ) {
      live.load.inputs = next;
      return;
    }
    this.#load(live, next);
  }

  #load(live: Attachment, next: ResolvedPreviewInputs): void {
    const load = new Load(++this.#loadCount, next);
    live.load = load;
    live.transport.beginLoad();
    live.reportedFrame = null;
    this.#restartReady();
    const attempt = this.#readyAttempt;

    const { compositionJson } = next;
    if (compositionJson === null) {
      live.transport.unload();
      live.post({ loadId: load.id, type: "unload" });
      // The worker drops every source on unload, so the next load sends them all again.
      live.sentAssets = new Map();
      live.sentFonts = new Map();
      live.sentMedia = new Map();
      this.#previewInternals.update({
        frame: 0,
        height: 0,
        isLoaded: false,
        isPlaying: false,
        media: NO_MEDIA,
        totalFrames: 0,
        width: 0,
      });
      invokeCallback(this.#inputs, this.#inputs.onStats, EMPTY_PREVIEW_STATS);
      this.#settleAttempt(attempt, null);
      return;
    }

    try {
      live.post({
        assets: changedEntries(next.assets, live.sentAssets, sameMediaEntry),
        clock: live.transport.clock,
        compositionJson,
        fonts: changedEntries(next.fonts, live.sentFonts, sameMediaInput),
        keepAssets: [...next.assets.keys()],
        keepFonts: [...next.fonts.keys()],
        keepMedia: [...next.media.keys()],
        loadId: load.id,
        media: changedEntries(next.media, live.sentMedia, sameMediaEntry),
        type: "load",
      });
      live.sentAssets = next.assets;
      live.sentFonts = next.fonts;
      live.sentMedia = next.media;
    } catch (error) {
      // A source that can't cross to a worker, such as a Request, throws here.
      this.#loadFailed(live, load, error);
    }
  }

  #loadFailed(
    live: Attachment,
    load: Load,
    error: unknown,
    diagnostics: readonly Diagnostic[] = [],
    media: MediaFailure | null = errorMediaFailure(error),
  ): void {
    const attempt = this.#readyAttempt;
    load.failed();
    live.transport.failLoad();
    invokeCallback(this.#inputs, this.#inputs.onStats, EMPTY_PREVIEW_STATS);
    this.#previewInternals.update({ isLoaded: false });
    this.#settleAttempt(
      attempt,
      this.#reportError("load_failed", "load", error, diagnostics, media),
    );
  }

  #receive(event: LumenPreviewWorkerEvent): void {
    const live = this.#live;
    if (!live) {
      return;
    }
    const { load, transport } = live;
    switch (event.type) {
      case "loaded":
        this.#onLoaded(live, event);
        break;
      case "load-failed":
        if (load?.id === event.loadId) {
          this.#loadFailed(live, load, event.message, event.diagnostics, event.media);
        }
        break;
      case "frame":
        this.#onFrame(live, event);
        break;
      case "render-failed":
        if (load?.id === event.loadId) {
          const attempt = this.#readyAttempt;
          transport.settleSeeks(false);
          transport.pause();
          const error = this.#reportError(
            "render_failed",
            "render",
            event.message,
            event.diagnostics,
            event.media,
          );
          if (!this.#ready) {
            this.#settleAttempt(attempt, error);
          }
        }
        break;
      case "waiting":
        if (load?.id === event.loadId) {
          transport.setFrameWaiting(event.waiting);
        }
        break;
      case "ended":
        if (load?.id === event.loadId && transport.ended(event.seekId, event.playbackRevision)) {
          invokeCallback(this.#inputs, this.#inputs.onEnded);
        }
        break;
      case "media":
        if (load?.id === event.loadId) {
          this.#onMedia(live, load, event.media);
        }
        break;
      case "audio-source":
        this.#loadAudioSource(live, event);
        break;
      case "audio-source-released":
        transport.audio?.removeSource(event.source);
        break;
      case "chunk":
        transport.audio?.receiveChunk(event);
        break;
      case "engine-call-settled":
        this.#settleEngineCall(event);
        break;
      case "crashed":
        this.#workerCrashed(event.message);
        break;
      case "ready":
      case "startup-failed":
        break;
    }
  }

  #onMedia(live: Attachment, load: Load, media: readonly MediaEntryState[]): void {
    load.media = media;
    const count = (status: MediaEntryState["status"]) =>
      media.filter((entry) => entry.status === status).length;
    this.#previewInternals.update({
      media: { failed: count("failed"), pending: count("pending"), ready: count("ready") },
    });
    live.transport.updateHold();
    // A load that failed has said why, and the worker may still name it for media it holds from
    // the load before.
    if (load.stage !== "failed") {
      for (const { failure, kind, source } of media) {
        if (kind === "audio" && failure && !this.#reportAudioFailure(load, source, failure)) {
          return;
        }
      }
    }
    this.#checkReady(load);
  }

  /**
   * Reports an audio source's failure to `onError` once per load. Returns whether the load is still
   * the current one, as a subscriber or the callback may have loaded or attached again.
   */
  #reportAudioFailure(load: Load, source: string, failure: MediaFailure): boolean {
    if (this.#live?.load !== load) {
      return false;
    }
    const reported = this.#reportedAudio.get(load) ?? new Set<string>();
    if (!reported.has(source)) {
      reported.add(source);
      this.#reportedAudio.set(load, reported);
      const message = `${failure.source}: ${failure.details}`;
      this.#reportError("audio_failed", "audio", message, [], failure);
    }
    return this.#live?.load === load;
  }

  /** Settles `whenReady` once a frame of the composition is shown and nothing it needs is pending. */
  #checkReady(load: Load): void {
    const media = load.media;
    // A subscriber may have replaced the load while this one's event was being handled.
    if (this.#live?.load !== load || this.#ready || !load.isShown || !media || load.mediaPending) {
      return;
    }
    const failure = media.find((entry) => entry.failure)?.failure ?? null;
    this.#settleReady(
      failure && {
        code: "audio_failed",
        diagnostics: [],
        media: failure,
        message: `${failure.source}: ${failure.details}`,
      },
    );
  }

  #restartReady(): void {
    this.#ready = null;
    this.#readyAttempt += 1;
  }

  /** Settles `whenReady` with `error` unless readiness started over since `attempt`. */
  #settleAttempt(attempt: number, error: LumenPreviewError | null): void {
    if (attempt === this.#readyAttempt) {
      this.#settleReady(error);
    }
  }

  #settleReady(error: LumenPreviewError | null): void {
    this.#ready = { error };
    const waiters = this.#readyWaiters;
    this.#readyWaiters = [];
    for (const resolve of waiters) {
      resolve(error);
    }
  }

  #loadAudioSource(
    live: Attachment,
    { input, requestId, source }: WorkerEvent<"audio-source">,
  ): void {
    const audio = live.transport.audio;
    if (!audio) {
      return;
    }
    // Request ids restart with each worker, so only the worker that asked may hear the answer.
    audio.loadSource(source, input).then(
      (durationSeconds) => {
        if (live === this.#live) {
          live.post({
            failure: null,
            requestId,
            type: "audio-source-settled",
            ...(durationSeconds !== undefined && { durationSeconds }),
          });
        }
      },
      (error: unknown) => {
        if (live !== this.#live) {
          return;
        }
        const failure = errorMediaFailure(error) ?? {
          code: "media.decode",
          details: describeError(error),
          source,
          wanted: ["audio"],
        };
        // The worker answers with the media of the load that still wants the source, which reports it.
        live.post({ failure, requestId, type: "audio-source-settled" });
      },
    );
  }

  #onLoaded(live: Attachment, event: WorkerEvent<"loaded">): void {
    const { load, transport } = live;
    if (load?.id !== event.loadId) {
      return;
    }
    load.loaded();
    const frame = transport.load(event, this.preview.getSnapshot().frame);
    invokeCallback(this.#inputs, this.#inputs.onStats, {
      ...EMPTY_PREVIEW_STATS,
      bindMs: event.bindMs ?? 0,
      targetFrameDurationMs: 1_000 / event.fps,
      timelineFps: event.fps,
    });
    this.#previewInternals.update({
      // Newer inputs that didn't resolve keep their error over this earlier load.
      ...(live.resolveFailure === null &&
        this.#optionFailure === null && { error: null, errorCode: null }),
      frame,
      height: event.height,
      isLoaded: true,
      isPlaying: transport.isPlaying,
      totalFrames: event.totalFrames,
      width: event.width,
    });
    this.#checkReady(load);
  }

  #onFrame(live: Attachment, event: WorkerEvent<"frame">): void {
    const { load, transport } = live;
    const timeline = transport.timeline;
    if (load?.id !== event.loadId || !timeline) {
      return;
    }
    if (load.shown()) {
      this.#checkReady(load);
    }
    // This render started before a newer seek, so its frame would pull the playhead back.
    if (!transport.acknowledgeSeeks(event.seekId)) {
      return;
    }
    const recovered =
      this.preview.getSnapshot().errorCode === "render_failed"
        ? { error: null, errorCode: null }
        : {};
    this.#previewInternals.update({ frame: event.frame, ...recovered });
    // A seek to the frame on screen is answered without showing anything.
    if (event.frame !== live.reportedFrame) {
      live.reportedFrame = event.frame;
      invokeCallback(this.#inputs, this.#inputs.onTimeUpdate, {
        frame: event.frame,
        timeMs: (event.frame * 1_000) / timeline.fps,
      });
    }
    invokeCallback(this.#inputs, this.#inputs.onStats, {
      actualFps: event.actualFps,
      frame: event.frame,
      bindMs: event.bindMs ?? 0,
      prepareMs: event.prepareMs ?? 0,
      drawMs: event.renderMs - (event.prepareMs ?? 0),
      renderMs: event.renderMs,
      targetFrameDurationMs: 1_000 / timeline.fps,
      timelineFps: timeline.fps,
    });
  }

  /** The preview still offers its seek once the worker has crashed, though there is nothing to seek. */
  #seek(frame: number): Promise<boolean> {
    if (this.#live) {
      return this.#live.transport.seek(frame);
    }
    this.#previewInternals.update({ frame: Math.max(0, Math.round(frame)) });
    return Promise.resolve(false);
  }

  #workerCrashed(message: string): void {
    const attempt = this.#readyAttempt;
    this.#teardown();
    // Stopped before anything is published, so a subscriber that attaches again starts afresh.
    const stopped = `the preview worker stopped: ${message}`;
    this.#rejectEngineCalls(new Error(stopped));
    this.#previewInternals.update({ isLoaded: false, isPlaying: false, media: NO_MEDIA });
    this.#settleAttempt(attempt, this.#reportError("worker_failed", "worker", stopped));
  }

  #reportError(
    code: LumenPreviewErrorCode,
    scope: string,
    error: unknown,
    diagnostics: readonly Diagnostic[] = [],
    media: MediaFailure | null = errorMediaFailure(error),
  ): LumenPreviewError {
    reportConsoleError(scope, error);
    const message = describeError(error);
    const reported = { code, diagnostics, media, message };
    this.#previewInternals.update({ error: message, errorCode: code });
    invokeCallback(this.#inputs, this.#inputs.onError, reported);
    return reported;
  }
}

function isRenderScale(renderScale: number | undefined): renderScale is number {
  return renderScale !== undefined && Number.isFinite(renderScale) && renderScale > 0;
}

/**
 * Mounts a preview session on `host`. A composition that declared assets needs an `assets` entry
 * for each of their names.
 */
export function mountPreview<Composition extends LumenPreviewComposition = LumenPreviewComposition>(
  host: HTMLElement,
  options: WithDeclaredAssets<LumenPreviewSessionOptions, Composition>,
): LumenPreviewSession {
  const session = new LumenPreviewSession(options as LumenPreviewSessionOptions);
  void session.attach(host);
  return session;
}

interface RuntimeUrls {
  worker: string;
  wasm: string;
  audioWorklet: string;
}

/** Where each runtime file loads from: its `file` in `runtimeUrl` when that is given, else its `url`. */
function resolveRuntime(
  runtime: LumenRuntime | undefined,
  runtimeUrl: string | URL | undefined,
): RuntimeUrls {
  if (!runtime) {
    throw new TypeError(
      "The Lumen preview needs `runtime`: `runtime` from `@lumiscia/lumen-preview/urls`, or `runtime2d` from `@lumiscia/lumen-preview/urls-2d`.",
    );
  }
  const locate = ({ file, url }: LumenRuntimeFile) =>
    runtimeUrl === undefined ? absoluteUrl(url) : runtimeFileUrl(runtimeUrl, file);
  return {
    worker: locate(runtime.worker),
    wasm: locate(runtime.wasm),
    audioWorklet: locate(runtime.audioWorklet),
  };
}

/**
 * `name` in the directory `runtimeUrl` names, which it is whether or not its path ends with a
 * slash. Its query is kept on every file, and its fragment dropped.
 */
function runtimeFileUrl(runtimeUrl: string | URL, name: string): string {
  const base = new URL(absoluteUrl(runtimeUrl));
  if (!base.pathname.endsWith("/")) {
    base.pathname += "/";
  }
  const url = new URL(name, base);
  url.search = base.search;
  return url.href;
}

function stoppedError(): LumenPreviewError {
  return {
    code: "load_failed",
    diagnostics: [],
    media: null,
    message: "the preview stopped before its composition loaded",
  };
}

/** What pending work rejects with when the session stops it. */
function stoppedException(): DOMException {
  return new DOMException("the preview stopped", "AbortError");
}

/** The error an engine call threw in the worker, with the fields the bindings set on it. */
function engineCallError({ code, diagnostics, message }: LumenPreviewEngineCallError): Error {
  return Object.assign(new Error(message), { ...(code && { code }), diagnostics });
}

function assertBrowserSupport(): void {
  if (
    !("gpu" in navigator) ||
    typeof OffscreenCanvas === "undefined" ||
    typeof HTMLCanvasElement.prototype.transferControlToOffscreen !== "function"
  ) {
    throw new PreviewStartupError(
      "webgpu_unavailable",
      "Lumen preview needs WebGPU and OffscreenCanvas, which this browser or page doesn't provide. WebGPU also needs https or localhost.",
    );
  }
}

/** Waits for the worker to prove it can render, before anything irreversible happens to a canvas. */
function startWorker(
  worker: Worker,
  start: Extract<LumenPreviewWorkerCommand, { type: "start" }>,
  workerUrl: string,
  signal: AbortSignal,
): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    const failed = (detail: string) =>
      reject(
        new PreviewStartupError(
          "worker_failed",
          `The Lumen preview worker failed to start from ${workerUrl}: ${detail}. Check that the page's CSP allows it (worker-src, script-src 'wasm-unsafe-eval'). ${assetHint(workerUrl)}`,
        ),
      );
    const timeout = setTimeout(
      () => failed(`no answer after ${WORKER_STARTUP_TIMEOUT_MS / 1_000} s`),
      WORKER_STARTUP_TIMEOUT_MS,
    );
    signal.addEventListener("abort", () => {
      clearTimeout(timeout);
      worker.terminate();
      reject(stoppedException());
    });
    worker.onmessage = (event: MessageEvent<LumenPreviewWorkerEvent>) => {
      if (event.data.type === "ready") {
        clearTimeout(timeout);
        resolve();
      } else if (event.data.type === "startup-failed") {
        clearTimeout(timeout);
        reject(new PreviewStartupError(event.data.code, event.data.message));
      }
    };
    worker.onerror = (event) => {
      clearTimeout(timeout);
      failed(event.message || "the worker script didn't load");
    };
    worker.onmessageerror = () => {
      clearTimeout(timeout);
      failed("a message could not be read");
    };
    worker.postMessage(start);
  });
}

/** The entries of `next` that `sent` doesn't already hold, as a source can be large. */
function changedEntries<T>(
  next: ReadonlyMap<string, T>,
  sent: ReadonlyMap<string, T>,
  same: (left: T, right: T) => boolean,
): [string, T][] {
  return [...next].filter(([key, value]) => {
    const previous = sent.get(key);
    return previous === undefined || !same(previous, value);
  });
}

function sameEntries<T>(
  left: ReadonlyMap<string, T>,
  right: ReadonlyMap<string, T>,
  same: (left: T, right: T) => boolean,
): boolean {
  if (left.size !== right.size) {
    return false;
  }
  for (const [key, value] of left) {
    const other = right.get(key);
    if (other === undefined || !same(value, other)) {
      return false;
    }
  }
  return true;
}
