import type { AudioIndexProbe, OpenedAudio } from "./audio-decode.js";
import { errorMediaFailure, toMediaError, type LumenMediaError } from "./media/errors.js";
import type { MediaSourceInput } from "./media/types.js";
import {
  LUMEN_AUDIO_CHANNELS,
  LUMEN_AUDIO_SAMPLE_RATE,
  type AudioChunkMessage,
  type AudioEngineTimeline,
  type AudioMixerMessage,
  type AudioTimelineLength,
  type AudioPlaybackRange,
  type AudioWindowsMessage,
  type WorkletEventMessage,
  type WorkletMessage,
} from "./audio-protocol.js";
import { mod } from "./playback-range.js";

const MS_PER_SECOND = 1_000;

export interface LumenAudioEngineOptions {
  latencyHint?: AudioContextLatencyCategory | number;
  /** Called when the position starts or stops moving, or jumps because the mix restarted. */
  onClockChange?: () => void;
  /**
   * Called when the audio worklet fails, or once when audio stops arriving mid-playback. The
   * position keeps moving without it.
   */
  onError?: (message: string) => void;
}

/**
 * Where the mix is made: the preview worker, whose wasm holds the plan and the decoded sources and
 * answers each `mix-audio` with a chunk for {@link LumenAudioEngine.receiveChunk}.
 */
export interface LumenAudioMixer {
  postMessage(message: AudioMixerMessage, transfer?: Transferable[]): void;
}

/** The engine's options, with its mixer and where its worklet is served. */
export interface LumenAudioEngineConfig extends LumenAudioEngineOptions {
  mixer: LumenAudioMixer;
  workletUrl: string;
}

// How long a playback holds for audio that hasn't started, such as on a page with no user gesture
// yet or with a mixer that has nothing to send. After that the position runs without it for the rest
// of the playback, and audio joins at that position if it ever arrives.
const AUDIO_START_BUDGET_MS = 1_000;

// How quickly the output level follows a volume or mute change. About 50 ms to settle, which is too
// slow to click and too fast to notice.
const GAIN_TIME_CONSTANT_S = 0.015;

// How long the worklet may report an underrun before the audio is given up on. A mix restarted by a
// source that is still arriving over a slow connection can take several seconds to refill, so this
// is well past that while still surfacing a dead mixer within one breath of the user noticing.
export const AUDIO_STALL_TIMEOUT_MS = 10_000;

/** The last position the worklet reported, or the requested start until it has reported one. */
type PlaybackClock = {
  contextTime: number;
  /** When the budget for holding ends. */
  holdUntil: number;
  ms: number;
  stalled: boolean;
  workletReported: boolean;
};

function msPastHold(playback: PlaybackClock): number {
  return Math.max(performance.now() - playback.holdUntil, 0);
}

// Async work holds on to its entry and publishes only while the map still holds that same object.
type AudioSourceEntry = {
  abort: AbortController;
  /** Decodes a window of a source the mixer holds by window, once it is open. */
  decode: Extract<OpenedAudio, { frames: number }>["decode"] | null;
  /** Settles once the window decoding now is done, so a source decodes one window at a time. */
  decoded: Promise<unknown>;
  /** The windows decoding or waiting to, by `start:end`. */
  decoding: Map<string, AbortController>;
  /** Resolves to why it failed, or null once loaded or superseded. */
  failure: Promise<LumenMediaError | null>;
  /** The mixer holds samples under this id, possibly from the source this entry replaced. */
  mixed: boolean;
  probe: AudioIndexProbe | undefined;
  /** The newest windows the worker asked for. */
  request: number;
  source: MediaSourceInput;
  /** Whether the mixer can hold it by window. */
  windowed: boolean;
};

const LUMEN_AUDIO_CHUNK_FRAMES = 12_000;
const LUMEN_AUDIO_LOOKAHEAD_FRAMES = LUMEN_AUDIO_SAMPLE_RATE * 2;

export class LumenAudioEngine {
  #context: AudioContext | null = null;
  #disposed = false;
  #gain: GainNode | null = null;
  // Every stop or restart bumps this, and async work or chunks from an older value are dropped.
  #generation = 0;
  #initialization: Promise<AudioWorkletNode | null> | null = null;
  #muted = false;
  #node: AudioWorkletNode | null = null;
  #pausedMs = 0;
  #playback: PlaybackClock | null = null;
  #queuedChunkStarts = new Set<number>();
  #range: AudioPlaybackRange | null = null;
  #rate = 1;
  // Bumped by every rate change, so a report from before one is told apart even at the same rate.
  #rateRevision = 0;
  #sources = new Map<string, AudioSourceEntry>();
  #audioAbandoned = false;
  #stallTimer: ReturnType<typeof setTimeout> | null = null;
  #timeline: AudioEngineTimeline | null = null;
  #timelineKey: string | null = null;
  #volume = 1;
  readonly #options: LumenAudioEngineConfig;

  constructor(options: LumenAudioEngineConfig) {
    this.#options = options;
  }

  /**
   * Replaces the timeline with the plan the mixer made for a newly loaded composition, by its
   * revision, which plays over `length`. Null is a composition without sound. An identical
   * timeline leaves playback running. A different one stops it and parks at 0, so the caller plays
   * or seeks to where the video is. Returns whether the timeline changed.
   */
  loadAudioTimeline(revision: null): boolean;
  loadAudioTimeline(revision: number | null, length: AudioTimelineLength): boolean;
  loadAudioTimeline(revision: number | null, length?: AudioTimelineLength): boolean {
    const key = revision === null ? null : JSON.stringify([revision, length]);
    if (key === this.#timelineKey) {
      return false;
    }
    this.#halt();
    this.#pausedMs = 0;
    this.#timelineKey = key;
    this.#timeline = revision === null || length === undefined ? null : { revision, ...length };
    return true;
  }

  /** Passes a chunk the mixer made to the worklet, unless it is from before the last restart. */
  receiveChunk(chunk: AudioChunkMessage): void {
    const node = this.#node;
    if (node && chunk.generation === this.#generation) {
      this.#post(node, chunk, [chunk.samples.buffer as ArrayBuffer]);
    }
  }

  /**
   * Decodes the windows of `id` the worker asks for, one at a time and each on its own, in place of
   * those it asked for before: one it no longer asks for stops.
   */
  receiveWindows({ id, request, windows }: AudioWindowsMessage): void {
    const entry = this.#sources.get(id);
    if (!entry?.decode) {
      return;
    }
    entry.request = request;
    const asked = new Set<string>();
    for (let at = 0; at + 1 < windows.length; at += 2) {
      const [start = 0, end = 0] = windows.subarray(at, at + 2);
      const key = `${start}:${end}`;
      asked.add(key);
      if (!entry.decoding.has(key)) {
        void this.#decodeWindow(id, entry, entry.decode, start, end, key);
      }
    }
    for (const [key, abort] of entry.decoding) {
      if (!asked.has(key)) {
        abort.abort();
        entry.decoding.delete(key);
      }
    }
  }

  /**
   * Decodes `source` for the clips that play `id`, replacing what `id` held, and restarts the mix
   * at its position to add it. A movie's sound is timed from its picture by what `probe` indexes.
   * When the mixer is `windowed`, a long movie's sound may open with just its length, and decode
   * the windows the worker then asks for with {@link receiveWindows}.
   * Rejects with a media error when it can't be decoded, and the clips
   * then play silent. Resolves without effect once `removeSource` or another `loadSource` of `id`
   * replaces it, which aborts its fetch.
   */
  async loadSource(
    id: string,
    source: MediaSourceInput,
    probe?: AudioIndexProbe,
    windowed = false,
  ): Promise<void> {
    if (this.#disposed) {
      return;
    }
    const entry = this.#startSourceLoad(id, source, probe, windowed, this.#sources.get(id));
    const failure = await entry.failure;
    if (failure) throw failure;
  }

  /** Drops the samples of `id`, whose clips then play silent. */
  removeSource(id: string): void {
    if (this.#removeSource(id)) {
      this.#restartMix();
    }
  }

  #startSourceLoad(
    id: string,
    source: MediaSourceInput,
    probe: AudioIndexProbe | undefined,
    windowed: boolean,
    replaced: AudioSourceEntry | undefined,
  ): AudioSourceEntry {
    replaced?.abort.abort();
    const entry: AudioSourceEntry = {
      abort: new AbortController(),
      decode: null,
      decoded: Promise.resolve(),
      decoding: new Map(),
      failure: Promise.resolve(null),
      mixed: replaced?.mixed ?? false,
      probe,
      request: 0,
      source,
      windowed,
    };
    this.#sources.set(id, entry);
    entry.failure = this.#loadSource(id, entry);
    return entry;
  }

  async #loadSource(id: string, entry: AudioSourceEntry): Promise<LumenMediaError | null> {
    const { signal } = entry.abort;
    try {
      const { openAudio } = await import("./audio-decode.js");
      if (signal.aborted) return null;
      const opened = await openAudio(entry.source, signal, entry.probe, entry.windowed);
      if (this.#sources.get(id) !== entry) {
        return null;
      }
      if ("samples" in opened) {
        const { samples } = opened;
        this.#options.mixer.postMessage({ type: "set-audio-source", id, samples }, [
          samples.buffer as ArrayBuffer,
        ]);
      } else {
        entry.decode = opened.decode;
        this.#options.mixer.postMessage({ type: "open-audio-source", id, frames: opened.frames });
      }
      entry.mixed = true;
    } catch (error) {
      if (this.#sources.get(id) !== entry) {
        return null;
      }
      if (this.#removeSource(id)) {
        this.#restartMix();
      }
      return toMediaError("decode_failed", id, `audio source "${id}" could not be loaded`, error, {
        wanted: ["audio"],
      });
    }
    this.#restartMix();
    return null;
  }

  /**
   * Decodes frames `[start, end)` of `id` and hands them to the mixer, or tells the worker why it
   * couldn't. Nothing is sent once it stops or the source is replaced.
   */
  async #decodeWindow(
    id: string,
    entry: AudioSourceEntry,
    decode: NonNullable<AudioSourceEntry["decode"]>,
    start: number,
    end: number,
    key: string,
  ): Promise<void> {
    const abort = new AbortController();
    entry.decoding.set(key, abort);
    const signal = AbortSignal.any([entry.abort.signal, abort.signal]);
    const decoding = entry.decoded.then(() => {
      signal.throwIfAborted();
      return decode(start, end, signal);
    });
    entry.decoded = decoding.catch(() => null);
    try {
      const samples = await decoding;
      if (!signal.aborted && this.#sources.get(id) === entry) {
        this.#options.mixer.postMessage({ type: "add-audio-window", id, start, end, samples }, [
          samples.buffer as ArrayBuffer,
        ]);
        this.#restartMix();
      }
    } catch (error) {
      if (!signal.aborted && this.#sources.get(id) === entry) {
        const message = `audio source "${id}" could not be decoded`;
        const failure = errorMediaFailure(
          toMediaError("decode_failed", id, message, error, { wanted: ["audio"] }),
        );
        if (failure) {
          const { request } = entry;
          this.#options.mixer.postMessage({ type: "audio-window-failed", failure, id, request });
        }
      }
    } finally {
      if (entry.decoding.get(key) === abort) {
        entry.decoding.delete(key);
      }
    }
  }

  #restartMix(positionMs = this.currentTimeMs()): void {
    if (this.#playback && !this.#audioAbandoned) {
      const holdUntil = Math.max(this.#playback.holdUntil, performance.now());
      this.#start(positionMs, holdUntil);
      this.#options.onClockChange?.();
    }
  }

  /**
   * Plays the timeline `rate` times as fast, with pitch following speed. The position carries on
   * from where it is, without a restart.
   */
  setRate(rate: number): void {
    if (rate === this.#rate) {
      return;
    }
    const playback = this.#playback;
    if (playback) {
      this.#playback = this.#rebased(playback);
    }
    this.#rate = rate;
    this.#rateRevision += 1;
    if (playback && this.#node) {
      this.#post(this.#node, { type: "rate", rate, rateRevision: this.#rateRevision });
    }
  }

  /**
   * Plays only this part of the timeline, wrapping round it or stopping at its end. Null plays the
   * whole timeline, looping. Audio playing restarts at its position, which the range fits.
   */
  setRange(range: AudioPlaybackRange | null): void {
    if (
      range?.startMs === this.#range?.startMs &&
      range?.endMs === this.#range?.endMs &&
      range?.loop === this.#range?.loop
    ) {
      return;
    }
    const positionMs = this.currentTimeMs();
    this.#range = range;
    this.#pausedMs = this.#fitMs(this.#pausedMs);
    if (this.#audioAbandoned && this.#playback) {
      // The elapsed time counted under the old range must not be read again under the new one.
      this.#playback = { ...this.#playback, holdUntil: performance.now(), ms: positionMs };
    }
    this.#restartMix(positionMs);
  }

  /** The output level is `volume`, or silence while `muted`. Either changes without a click. */
  setVolume(volume: number, muted: boolean): void {
    this.#volume = volume;
    this.#muted = muted;
    if (this.#gain && this.#context) {
      this.#gain.gain.setTargetAtTime(
        this.#gainTarget(),
        this.#context.currentTime,
        GAIN_TIME_CONSTANT_S,
      );
    }
  }

  #gainTarget(): number {
    return this.#muted ? 0 : this.#volume;
  }

  play(fromMs = this.#pausedMs): void {
    this.#start(fromMs, performance.now() + AUDIO_START_BUDGET_MS);
  }

  #start(fromMs: number, holdUntil: number): void {
    this.#halt();
    this.#pausedMs = this.#fitMs(fromMs);
    if (this.#disposed || !this.#hasClips()) {
      return;
    }

    const generation = this.#generation;
    this.#playback = {
      contextTime: 0,
      holdUntil,
      ms: this.#pausedMs,
      stalled: true,
      workletReported: false,
    };
    let starting: Promise<[AudioWorkletNode | null, void]>;
    try {
      // A browser that refuses an AudioContext throws here, and fails like a worklet that won't load.
      const resumed = this.#getContext().resume();
      starting = Promise.all([this.#ensureWorklet(), resumed]);
    } catch (error) {
      starting = Promise.reject(error);
    }
    void starting
      .then(([node]) => {
        if (!node || generation !== this.#generation) {
          return;
        }
        const startSample = msToLumenAudioSample(this.currentTimeMs());
        const holdFrames = msToLumenAudioSample(Math.max(holdUntil - performance.now(), 0));
        this.#post(node, {
          type: "play",
          generation,
          holdFrames,
          rate: this.#rate,
          rateRevision: this.#rateRevision,
          startSample,
        });
        this.#queueChunks(startSample);
      })
      .catch((error: unknown) => {
        if (generation === this.#generation) {
          this.#playback = null;
          console.error("[LumenAudioEngine]", error);
          this.#options.onError?.(
            `the audio worklet failed to start: ${error instanceof Error ? error.message : String(error)}`,
          );
        }
      });
  }

  pause(): void {
    this.#pausedMs = this.currentTimeMs();
    this.#halt();
  }

  seekMs(ms: number): void {
    const wasPlaying = this.isPlaying();
    this.#halt();
    this.#pausedMs = this.#fitMs(ms);
    if (wasPlaying) {
      this.play(this.#pausedMs);
    }
  }

  currentTimeMs(): number {
    const playback = this.#playback;
    return playback ? this.#fitMs(this.#movedMs(playback)) : this.#pausedMs;
  }

  /** Where the playback has got to, counting on past the end of the range it repeats. */
  #movedMs(playback: PlaybackClock): number {
    if (!playback.workletReported) {
      return playback.ms + msPastHold(playback) * this.#rate;
    }
    if (playback.stalled || !this.#context) {
      return playback.ms;
    }
    return (
      playback.ms + (this.#context.currentTime - playback.contextTime) * MS_PER_SECOND * this.#rate
    );
  }

  /** The same position, counted from now, so a different rate applies only from here on. */
  #rebased(playback: PlaybackClock): PlaybackClock {
    const ms = this.#movedMs(playback);
    return playback.workletReported && this.#context
      ? { ...playback, contextTime: this.#context.currentTime, ms }
      : { ...playback, holdUntil: Math.max(playback.holdUntil, performance.now()), ms };
  }

  isPlaying(): boolean {
    return this.#playback !== null;
  }

  /** Whether the position is moving. It holds through an underrun or a suspended context. */
  isClockRunning(): boolean {
    const playback = this.#playback;
    if (!playback) {
      return false;
    }
    if (!playback.workletReported) {
      return performance.now() >= playback.holdUntil;
    }
    return !playback.stalled && this.#context?.state === "running";
  }

  dispose(): void {
    this.#disposed = true;
    this.#halt();
    this.#node?.disconnect();
    this.#node = null;
    this.#gain?.disconnect();
    this.#gain = null;
    this.#initialization = null;
    this.#clearSources();
    void this.#context?.close();
    this.#context = null;
  }

  #halt(): void {
    this.#audioAbandoned = false;
    this.#clearStallTimer();
    this.#generation += 1;
    this.#playback = null;
    this.#queuedChunkStarts.clear();
    if (this.#node) {
      this.#post(this.#node, { type: "pause" });
    }
  }

  #clearStallTimer(): void {
    if (this.#stallTimer !== null) {
      clearTimeout(this.#stallTimer);
      this.#stallTimer = null;
    }
  }

  // Only a reported underrun on a running context counts, so suspension restarts the timeout.
  #syncStallTimer(): void {
    const playback = this.#playback;
    if (!playback?.workletReported || !playback.stalled || this.#context?.state !== "running") {
      this.#clearStallTimer();
      return;
    }
    this.#stallTimer ??= setTimeout(() => {
      this.#stallTimer = null;
      this.#abandonAudio();
    }, AUDIO_STALL_TIMEOUT_MS);
  }

  // Later worklet reports and chunks belong to the old generation, so audio stays off until the
  // next play, seek or composition load, and the position runs on the clock used before audio
  // starts.
  #abandonAudio(): void {
    const playback = this.#playback;
    if (!playback) {
      return;
    }
    this.#audioAbandoned = true;
    this.#generation += 1;
    this.#queuedChunkStarts.clear();
    if (this.#node) {
      this.#post(this.#node, { type: "pause" });
    }
    this.#playback = { ...playback, holdUntil: performance.now(), workletReported: false };
    this.#options.onError?.(
      "audio stopped arriving during playback; the video continues without it",
    );
    this.#options.onClockChange?.();
  }

  #hasClips(): boolean {
    return this.#timeline !== null;
  }

  /** Returns whether the mix changed. */
  #removeSource(id: string): boolean {
    const entry = this.#sources.get(id);
    this.#sources.delete(id);
    entry?.abort.abort();
    if (!entry?.mixed) {
      return false;
    }
    this.#options.mixer.postMessage({ type: "remove-audio-source", id });
    return true;
  }

  #clearSources(): void {
    for (const entry of this.#sources.values()) {
      entry.abort.abort();
    }
    this.#sources.clear();
  }

  #ensureWorklet(): Promise<AudioWorkletNode | null> {
    this.#initialization ??= this.#createWorklet().catch((error: unknown) => {
      this.#initialization = null;
      throw error;
    });
    return this.#initialization;
  }

  async #createWorklet(): Promise<AudioWorkletNode | null> {
    const context = this.#getContext();
    const { workletUrl } = this.#options;
    await context.audioWorklet.addModule(workletUrl);
    if (this.#disposed) {
      return null;
    }
    let node: AudioWorkletNode;
    try {
      node = new AudioWorkletNode(context, "lumen-audio-worklet", {
        numberOfInputs: 0,
        numberOfOutputs: 1,
        outputChannelCount: [LUMEN_AUDIO_CHANNELS],
      });
    } catch (error) {
      throw new Error(
        `failed to create Lumen audio worklet node from ${workletUrl}: ${String(error)}`,
      );
    }
    node.connect(this.#outputGain());
    // A processor that throws outputs silence for good, so the next play builds a new node.
    node.onprocessorerror = () => {
      if (this.#node !== node) {
        return;
      }
      node.disconnect();
      this.#node = null;
      this.#initialization = null;
      this.#pausedMs = this.currentTimeMs();
      this.#halt();
      this.#options.onError?.(`the audio worklet from ${workletUrl} failed while playing`);
      this.#options.onClockChange?.();
    };
    node.port.onmessage = (event: MessageEvent<WorkletEventMessage>) => {
      const message = event.data;
      if (message.type === "error") {
        console.error("[LumenAudioEngine]", message.message ?? "audio worklet failed");
      } else if (
        message.generation === this.#generation &&
        message.rateRevision === this.#rateRevision &&
        this.#playback
      ) {
        const wasRunning = this.isClockRunning();
        this.#playback = {
          ...this.#playback,
          contextTime: message.contextTime,
          ms: (message.currentSample / LUMEN_AUDIO_SAMPLE_RATE) * MS_PER_SECOND,
          stalled: message.stalled,
          workletReported: true,
        };
        this.#queueChunks(message.currentSample);
        this.#syncStallTimer();
        if (this.isClockRunning() !== wasRunning) {
          this.#options.onClockChange?.();
        }
      }
    };
    this.#node = node;
    return node;
  }

  #outputGain(): GainNode {
    if (!this.#gain) {
      const context = this.#getContext();
      this.#gain = context.createGain();
      this.#gain.gain.value = this.#gainTarget();
      this.#gain.connect(context.destination);
    }
    return this.#gain;
  }

  #getContext(): AudioContext {
    if (!this.#context) {
      this.#context = new AudioContext({
        latencyHint: this.#options.latencyHint ?? "interactive",
        sampleRate: LUMEN_AUDIO_SAMPLE_RATE,
      });
      this.#context.onstatechange = () => {
        this.#syncStallTimer();
        this.#options.onClockChange?.();
      };
    }
    return this.#context;
  }

  #post(node: AudioWorkletNode, message: WorkletMessage, transfer: Transferable[] = []): void {
    node.port.postMessage(message, transfer);
  }

  /** Wrapped round a looping range, or held inside one that isn't. */
  #fitMs(ms: number): number {
    const range = this.#range ?? this.#wholeTimeline();
    if (!range || !(range.endMs > range.startMs)) {
      return Math.max(0, ms);
    }
    return range.loop
      ? range.startMs + mod(ms - range.startMs, range.endMs - range.startMs)
      : Math.min(Math.max(ms, range.startMs), range.endMs);
  }

  #wholeTimeline(): AudioPlaybackRange | null {
    const timeline = this.#timeline;
    return timeline
      ? {
          endMs: (timeline.durationFrames / timeline.fps) * MS_PER_SECOND,
          loop: true,
          startMs: 0,
        }
      : null;
  }

  #queueChunks(fromSample: number): void {
    const timeline = this.#timeline;
    if (!timeline) {
      return;
    }
    const firstChunk =
      Math.floor(Math.max(0, fromSample) / LUMEN_AUDIO_CHUNK_FRAMES) * LUMEN_AUDIO_CHUNK_FRAMES;
    for (const startSample of this.#queuedChunkStarts) {
      if (startSample < firstChunk) {
        this.#queuedChunkStarts.delete(startSample);
      }
    }

    const throughSample = fromSample + LUMEN_AUDIO_LOOKAHEAD_FRAMES * this.#rate;
    for (
      let startSample = firstChunk;
      startSample <= throughSample;
      startSample += LUMEN_AUDIO_CHUNK_FRAMES
    ) {
      if (this.#queuedChunkStarts.has(startSample)) {
        continue;
      }
      this.#queuedChunkStarts.add(startSample);
      const pieces = playbackPieces(timeline, this.#range, startSample, LUMEN_AUDIO_CHUNK_FRAMES);
      this.#options.mixer.postMessage(
        {
          type: "mix-audio",
          frames: LUMEN_AUDIO_CHUNK_FRAMES,
          generation: this.#generation,
          pieces,
          startSample,
        },
        [pieces.buffer],
      );
    }
  }
}

function msToLumenAudioSample(ms: number): number {
  return Math.floor((Math.max(0, ms) * LUMEN_AUDIO_SAMPLE_RATE) / MS_PER_SECOND);
}

/**
 * The runs of the timeline that playback samples `[startSample, startSample + frames)` play, as
 * `mix-audio` takes them. Playback sample `startSample` is a position in the timeline that keeps
 * counting past the end of `range`: a looping range repeats, and one that doesn't is silent from
 * its end. Without `range` the whole timeline loops.
 */
export function playbackPieces(
  length: AudioTimelineLength,
  range: AudioPlaybackRange | null,
  startSample: number,
  frames: number,
): Float64Array {
  const durationMs = (length.durationFrames / length.fps) * MS_PER_SECOND;
  const startMs = range ? range.startMs : 0;
  const endMs = range ? range.endMs : durationMs;
  const loop = range ? range.loop : true;
  const rangeStart = (startMs * LUMEN_AUDIO_SAMPLE_RATE) / MS_PER_SECOND;
  const rangeSamples =
    Number.isFinite(endMs) && endMs > startMs
      ? ((endMs - startMs) * LUMEN_AUDIO_SAMPLE_RATE) / MS_PER_SECOND
      : Number.POSITIVE_INFINITY;
  const firstSample = Math.floor(rangeStart);
  const endSample = Math.floor(rangeStart + rangeSamples);

  const pieces: number[] = [];
  let outputFrame = 0;
  while (outputFrame < frames) {
    const sample = startSample + outputFrame;
    let timelineStart: number;
    let pieceFrames: number;
    if (loop) {
      const [loopStart, loopEnd] = loopBounds(sample, rangeStart, rangeSamples);
      timelineStart = firstSample + sample - loopStart;
      pieceFrames = Math.min(frames - outputFrame, loopEnd - sample);
    } else if (sample >= endSample) {
      break;
    } else if (sample < firstSample) {
      outputFrame += Math.min(frames - outputFrame, firstSample - sample);
      continue;
    } else {
      timelineStart = sample;
      pieceFrames = Math.min(frames - outputFrame, endSample - sample);
    }
    pieces.push(outputFrame, timelineStart, pieceFrames);
    outputFrame += pieceFrames;
  }
  return Float64Array.from(pieces);
}

// Loop k covers playback samples [floor(start + k * length), floor(start + (k + 1) * length)), so a
// fractional loop length stays in phase with the millisecond clock across repetitions.
function loopBounds(sample: number, start: number, length: number): [number, number] {
  if (!Number.isFinite(length)) {
    return [0, Number.POSITIVE_INFINITY];
  }
  let loop = Math.floor((sample - start) / length);
  if (sample >= Math.floor(start + (loop + 1) * length)) {
    loop += 1;
  }
  return [Math.floor(start + loop * length), Math.floor(start + (loop + 1) * length)];
}
