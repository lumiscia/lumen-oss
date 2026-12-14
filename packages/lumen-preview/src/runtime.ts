import type {
  CompositionSource,
  Diagnostic,
  EvaluateRequest,
  FrameRequirements,
  ModelInfo,
} from "@lumiscia/lumen-types";

import type { AudioIndex } from "./audio-decode.js";
import type { PreviewInventory } from "./media/dependencies.js";
import { LumenMediaBridge, toUint8Array } from "./media/index.js";
import type {
  FileMediaKind,
  MediaSourceInput,
  NativeVideoFrameTarget,
  VideoSourceRegistration,
} from "./media/index.js";
import type { PlaybackRange } from "./playback-range.js";
import { readWasmError } from "./wasm-error.js";

export type LumenLogLevel = "off" | "error" | "warn" | "info" | "debug" | "trace";

/** What `planFrames` returns: the playhead's missing media, then each decode-ahead step's. */
interface FramePlan {
  now: FrameRequirements;
  ahead: FrameRequirements[];
}

/** The wasm controller, whose media comes from the bridge. */
export interface LumenPreviewControllerBinding extends NativeVideoFrameTarget {
  clearPlaybackRange(): void;
  /** Drops the composition `prepareComposition` read. Given with the other two or not at all. */
  discardPrepared?(): void;
  durationFrames(): number;
  fps(): number;
  height(): number;
  loadComposition(compositionJson: string): void;
  /**
   * Loads the composition `prepareComposition` read, once, with the media given since. Throws
   * when none is prepared, and keeps the loaded composition when the load throws.
   */
  loadPrepared?(): void;
  outputHeight(): number;
  outputWidth(): number;
  /** The JSON of a `FramePlan` for the playhead. */
  planFrames(): string;
  mixAudio(pieces: Float64Array, frames: number): Float32Array;
  planAudio(): number | undefined;
  /**
   * Reads and checks a composition before its media loads, for `loadPrepared`, and gives what
   * `mediaDependencies` does. A later preparation, a load and `clear` replace it. Throws, with
   * `diagnostics`, on a composition the engine rejects.
   */
  prepareComposition?(compositionJson: string): PreviewInventory;
  removeAudioSource(id: string): void;
  renderNow(canvas: HTMLCanvasElement | OffscreenCanvas): Promise<void>;
  setAudioSource(id: string, samples: Float32Array): void;
  setFrame(frame: number): void;
  setLogLevel(level: LumenLogLevel): void;
  setLookahead(frames: number): void;
  setPlaybackRange(start: number, end: number, loop: boolean): void;
  setRenderScale(scale: number): void;
  width(): number;
}

/** What newer wasm adds to {@link LumenPreviewControllerBinding} to hold sound by window. */
interface WindowedAudioBinding {
  addAudioWindow(id: string, start: number, end: number, samples: Float32Array): boolean;
  audioWindows(id: string): Float64Array;
  openAudioSource(id: string, frames: number): void;
}

export interface LumenPreviewBindings {
  MediaIndexer?: import("./media/indexed-media.js").IndexerConstructor;
  /**
   * Checks a composition without loading it, warning of text families that name no declared
   * `font` asset.
   */
  check(compositionJson: string): Diagnostic[];
  /**
   * One param of a root node as a render would evaluate it at a frame, in the JSON that sets the
   * param, without rendering. A copy of an `instance_3d` is chosen with `instance`. Throws, with
   * `diagnostics`, on a composition the engine rejects, on a node or param it doesn't have, and on
   * an expression that fails, which includes one that needs media.
   */
  evaluate(composition: string | CompositionSource, request: EvaluateRequest): unknown;
  /**
   * What a composition needs before it renders: the media its nodes and audio clips name, with
   * the kinds each reads and where it is used, the font families its text uses, the media its
   * timing expressions read and the kind each asset is declared as. Throws, with `diagnostics`,
   * on a composition the engine rejects.
   */
  mediaDependencies(compositionJson: string): PreviewInventory;
  /**
   * The animation clips and materials of a binary glTF (`.glb`), which a `model_3d` selects with
   * `animation` and `texture_material`. Reads the file as a render would and throws on one it
   * cannot read.
   */
  modelInfo(bytes: Uint8Array): ModelInfo;
  LumenPreviewController: new () => LumenPreviewControllerBinding;
}

/** The wasm controller with each kind's browser-side decode in front of it. */
export interface LumenPreviewController {
  /** The sound of video `streamId` when it reads this very blob, from the index its pictures read. */
  audioIndex(
    streamId: string,
    source: MediaSourceInput,
    signal: AbortSignal,
  ): Promise<AudioIndex | undefined>;
  clear(): void;
  /** Drops the composition `prepareComposition` read. */
  discardPrepared(): void;
  durationFrames(): number;
  fps(): number;
  height(): number;
  loadComposition(compositionJson: string): void;
  /**
   * Loads the composition `prepareComposition` read, once, and keeps the loaded composition when
   * it throws. Bindings without `prepareComposition` load `compositionJson` instead.
   */
  loadPrepared(compositionJson: string): void;
  /**
   * Holds decoded interleaved stereo at 48 kHz as frames `[start, end)` of the open audio source
   * `id`, if `audioWindows` names them. Returns whether it held them.
   */
  addAudioWindow(id: string, start: number, end: number, samples: Float32Array): boolean;
  /**
   * The frames of open audio source `id` the plan plays and the mixer doesn't hold, in pairs.
   * Empty for a source held whole.
   */
  audioWindows(id: string): Float64Array;
  /** Whether the wasm holds audio sources by window. Bindings from before hold them whole. */
  holdsAudioWindows(): boolean;
  /**
   * `frames` frames of the planned audio, interleaved stereo: `pieces` holds the output frame,
   * timeline sample and frames of each run of the timeline to play.
   */
  mixAudio(pieces: Float64Array, frames: number): Float32Array;
  /** Holds nothing yet of audio source `id`, which is `frames` long, until its windows arrive. */
  openAudioSource(id: string, frames: number): void;
  /** The height of rendered frames: the composition's at the render scale, rounded up. */
  outputHeight(): number;
  /** The width of rendered frames: the composition's at the render scale, rounded up. */
  outputWidth(): number;
  /**
   * Plans the loaded composition's audio for `mixAudio`. Returns the plan's revision, which
   * changes only with the plan, or undefined for a composition without sound.
   */
  planAudio(): number | undefined;
  /**
   * Reads and checks a composition before its media loads, giving what `mediaDependencies` does
   * and keeping it for `loadPrepared`. A later preparation, a load and `clear` replace it.
   */
  prepareComposition(compositionJson: string): PreviewInventory;
  /** Loads what the playhead's frame needs, then starts decoding the frames after it. */
  prepareFrame(): Promise<void>;
  registerFile(kind: FileMediaKind, sourceId: string, source: MediaSourceInput): Promise<void>;
  registerFontFamily(fontFamily: string, bytes: BufferSource): void;
  registerImageSource(imageId: string, source: MediaSourceInput): Promise<void>;
  registerVideoSource(
    streamId: string,
    source: MediaSourceInput,
    options: Omit<VideoSourceRegistration, "source">,
  ): Promise<void>;
  removeAudioSource(id: string): void;
  removeFile(kind: FileMediaKind, sourceId: string): void;
  removeFontFamily(fontFamily: string): void;
  removeImageSource(imageId: string): void;
  removeVideoSource(streamId: string): void;
  /** Renders a frame `prepareFrame` loaded. */
  renderPrepared(canvas: HTMLCanvasElement | OffscreenCanvas): Promise<void>;
  /** Holds decoded interleaved stereo at 48 kHz as audio source `id` for `mixAudio`. */
  setAudioSource(id: string, samples: Float32Array): void;
  setFrame(frame: number): void;
  setLogLevel(level: LumenLogLevel): void;
  setLookaheadCount(lookaheadCount: number): void;
  /** Device pixels per composition pixel from the next frame, kept across loads. */
  setRenderScale(scale: number): void;
  /** Limits lookahead to the range being played. It wraps round the range only if it loops. */
  setPlaybackRange(range: PlaybackRange | null): void;
  width(): number;
}

export interface LumenPreviewRuntime {
  LumenPreviewController: new () => LumenPreviewController;
}

export function createLumenPreviewRuntime(bindings: LumenPreviewBindings): LumenPreviewRuntime {
  class RuntimeLumenPreviewController implements LumenPreviewController {
    private readonly controller = new bindings.LumenPreviewController();
    private readonly bridge = new LumenMediaBridge(this.controller, bindings.MediaIndexer);
    private readonly preparation =
      this.controller.prepareComposition &&
      this.controller.loadPrepared &&
      this.controller.discardPrepared
        ? this.controller
        : undefined;
    private readonly windows = windowedAudio(this.controller);
    /** Bumped to stop the decode-ahead started by an earlier `prepareFrame`. */
    private aheadGeneration = 0;

    clear(): void {
      this.controller.clear();
      this.bridge.clear();
      this.stopDecodeAhead();
    }

    discardPrepared(): void {
      this.preparation?.discardPrepared?.();
    }

    durationFrames(): number {
      return this.controller.durationFrames();
    }

    fps(): number {
      return this.controller.fps();
    }

    height(): number {
      return this.controller.height();
    }

    loadComposition(compositionJson: string): void {
      this.controller.loadComposition(compositionJson);
      this.stopDecodeAhead();
    }

    loadPrepared(compositionJson: string): void {
      if (this.preparation?.loadPrepared) {
        this.preparation.loadPrepared();
      } else {
        this.controller.loadComposition(compositionJson);
      }
      this.stopDecodeAhead();
    }

    addAudioWindow(id: string, start: number, end: number, samples: Float32Array): boolean {
      return this.windows?.addAudioWindow(id, start, end, samples) ?? false;
    }

    audioWindows(id: string): Float64Array {
      return this.windows?.audioWindows(id) ?? new Float64Array();
    }

    holdsAudioWindows(): boolean {
      return this.windows !== null;
    }

    mixAudio(pieces: Float64Array, frames: number): Float32Array {
      return this.controller.mixAudio(pieces, frames);
    }

    openAudioSource(id: string, frames: number): void {
      if (!this.windows) {
        throw new Error("this wasm holds audio sources whole");
      }
      this.windows.openAudioSource(id, frames);
    }

    outputHeight(): number {
      return this.controller.outputHeight();
    }

    outputWidth(): number {
      return this.controller.outputWidth();
    }

    planAudio(): number | undefined {
      return this.controller.planAudio();
    }

    prepareComposition(compositionJson: string): PreviewInventory {
      return (
        this.preparation?.prepareComposition?.(compositionJson) ??
        bindings.mediaDependencies(compositionJson)
      );
    }

    async prepareFrame(): Promise<void> {
      const generation = this.stopDecodeAhead();
      const plan = this.plan();
      await this.bridge.loadFrameRequirements(plan.now);
      if (generation === this.aheadGeneration) {
        void this.decodeAhead(plan.ahead, generation);
      }
    }

    async registerFile(
      kind: FileMediaKind,
      sourceId: string,
      source: MediaSourceInput,
    ): Promise<void> {
      await this.bridge.registerFile(kind, sourceId, source);
    }

    registerFontFamily(fontFamily: string, bytes: BufferSource): void {
      this.stopDecodeAhead();
      this.controller.setFont(fontFamily, toUint8Array(bytes));
    }

    async registerImageSource(imageId: string, source: MediaSourceInput): Promise<void> {
      this.stopDecodeAhead();
      await this.bridge.registerImageSource(imageId, source);
    }

    async registerVideoSource(
      streamId: string,
      source: MediaSourceInput,
      options: Omit<VideoSourceRegistration, "source">,
    ): Promise<void> {
      this.stopDecodeAhead();
      await this.bridge.registerVideoSource(streamId, source, options);
    }

    audioIndex(
      streamId: string,
      source: MediaSourceInput,
      signal: AbortSignal,
    ): Promise<AudioIndex | undefined> {
      return this.bridge.audioIndex(streamId, source, signal);
    }

    removeAudioSource(id: string): void {
      this.controller.removeAudioSource(id);
    }

    removeFile(kind: FileMediaKind, sourceId: string): void {
      this.bridge.removeFile(kind, sourceId);
    }

    removeFontFamily(fontFamily: string): void {
      this.controller.removeFontFamily(fontFamily);
      this.stopDecodeAhead();
    }

    removeImageSource(imageId: string): void {
      this.bridge.removeImageSource(imageId);
      this.stopDecodeAhead();
    }

    removeVideoSource(streamId: string): void {
      this.bridge.removeVideoSource(streamId);
      this.stopDecodeAhead();
    }

    async renderPrepared(canvas: HTMLCanvasElement | OffscreenCanvas): Promise<void> {
      try {
        await this.controller.renderNow(canvas);
      } catch (error) {
        if (!this.isRecoverableFrameMiss(error)) {
          throw error;
        }
        await this.bridge.loadFrameRequirements(this.plan().now);
        await this.controller.renderNow(canvas);
      }
    }

    setAudioSource(id: string, samples: Float32Array): void {
      this.controller.setAudioSource(id, samples);
    }

    setFrame(frame: number): void {
      this.controller.setFrame(frame);
    }

    setLogLevel(level: LumenLogLevel): void {
      this.controller.setLogLevel(level);
    }

    setLookaheadCount(lookaheadCount: number): void {
      this.controller.setLookahead(lookaheadCount);
      this.stopDecodeAhead();
    }

    setRenderScale(scale: number): void {
      this.controller.setRenderScale(scale);
    }

    setPlaybackRange(range: PlaybackRange | null): void {
      if (range) {
        this.controller.setPlaybackRange(range.startFrame, range.endFrame, range.loop);
      } else {
        this.controller.clearPlaybackRange();
      }
      this.stopDecodeAhead();
    }

    width(): number {
      return this.controller.width();
    }

    private isRecoverableFrameMiss(error: unknown): boolean {
      return readWasmError(error).frameNotLoaded;
    }

    private plan(): FramePlan {
      return JSON.parse(this.controller.planFrames()) as FramePlan;
    }

    private stopDecodeAhead(): number {
      this.aheadGeneration += 1;
      return this.aheadGeneration;
    }

    /** Loads each step in turn until a later `prepareFrame` or media change stops it. */
    private async decodeAhead(steps: FrameRequirements[], generation: number): Promise<void> {
      try {
        for (const step of steps) {
          if (generation !== this.aheadGeneration) {
            return;
          }
          await this.bridge.loadFrameRequirements(step);
        }
      } catch {
        // The playhead's own load reports persistent media errors.
      }
    }
  }

  return {
    LumenPreviewController: RuntimeLumenPreviewController,
  };
}

function windowedAudio(controller: LumenPreviewControllerBinding): WindowedAudioBinding | null {
  const windowed = controller as LumenPreviewControllerBinding & Partial<WindowedAudioBinding>;
  return typeof windowed.addAudioWindow === "function" &&
    typeof windowed.audioWindows === "function" &&
    typeof windowed.openAudioSource === "function"
    ? (windowed as LumenPreviewControllerBinding & WindowedAudioBinding)
    : null;
}
