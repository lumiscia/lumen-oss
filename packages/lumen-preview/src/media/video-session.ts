import type { AudioIndex } from "../audio-decode.js";
import type { ByteSource } from "./byte-source.js";
import type { MediaIndex } from "./indexed-media.js";
import { createUprightVideoFrame, createVideoFramePayload, isYuvVideoFrame } from "./canvas.js";
import { LumenMediaError, toMediaError } from "./errors.js";
import { audioIndexOf, openIndexedMedia } from "./indexed-media.js";
import type { MediaSourceDefaults } from "./source.js";
import { createVideoTimeline, normalizeFps, type VideoTimeline } from "./timeline.js";
import type { VideoFrameMetadata, VideoFramePayload, VideoSourceRegistration } from "./types.js";
import { Picture, PictureDecoder, supportedDecoderConfig } from "./video-decoder.js";
import { VideoPacketReader } from "./video-packets.js";

/** Default byte budget for decoded video frames cached in the wasm media store. */
export const DEFAULT_VIDEO_FRAME_CACHE_CAPACITY = 512 * 1024 * 1024;
/** Chunks queued in a decoder ahead of what it has taken. */
const MAX_DECODE_QUEUE = 8;

type Rotation = 0 | 90 | 180 | 270;

type VideoSetup = {
  config: VideoDecoderConfig;
  alpha: boolean;
  /** The container's colour tags, which can leave some out. */
  colorSpace: VideoColorSpaceInit | undefined;
  /** The container's display size before rotation, when its pixels aren't square. */
  displaySize: [number, number] | null;
  index: MediaIndex;
  packets: VideoPacketReader;
  rotation: Rotation;
  /** The bytes `index` was read from. */
  source: ByteSource;
  timeline: VideoTimeline;
};

/** A decoder fed packets in decode order from a key packet on. */
type DecodeCursor = {
  decoder: PictureDecoder;
  /** The key packet decoding started from. */
  start: number;
  /** The next packet to feed. */
  next: number;
  /** Flushed, so it can't take another packet until it restarts. */
  drained: boolean;
  /** The picture shown last, which a later frame can show again. */
  shown: Picture | null;
};

export class VideoSession {
  private readonly abort = new AbortController();
  private cursor: DecodeCursor | null = null;
  private disposed = false;
  private readonly recoveryStarts = new Map<number, number>();
  private operationQueue = Promise.resolve();
  private setupPromise: Promise<VideoSetup> | null = null;

  constructor(
    private readonly streamId: string,
    private readonly registration: VideoSourceRegistration,
    private readonly options: MediaSourceDefaults,
  ) {}

  /**
   * Cancels reads straight away, because a decode holding the queue may be stalled on one. Its
   * pictures and the index are freed once that decode has unwound.
   */
  dispose(): void {
    if (this.disposed) {
      return;
    }
    this.disposed = true;
    this.abort.abort();
    void this.serialize(async () => {
      this.closeCursor();
      const setup = await this.setupPromise?.catch(() => null);
      setup?.index.free();
    });
  }

  /** Share an existing picture index only while its session owns it. */
  async audioIndex(signal: AbortSignal): Promise<AudioIndex | undefined> {
    const setup = await this.setupPromise?.catch(() => undefined);
    signal.throwIfAborted();
    return setup && !this.disposed ? audioIndexOf(setup.index) : undefined;
  }

  /**
   * The sound of its index, with the bytes it was indexed from, while it owns them and they can't
   * change under the index. Reads fail once it is disposed.
   */
  async sharedAudio(
    signal: AbortSignal,
  ): Promise<{ index: AudioIndex; source: ByteSource } | undefined> {
    const setup = await this.setupPromise?.catch(() => undefined);
    signal.throwIfAborted();
    return setup?.source.audio &&
      !this.disposed &&
      setup.index.hasAudio() &&
      setup.index.codec(true).startsWith("mp4a.")
      ? { index: audioIndexOf(setup.index), source: setup.source }
      : undefined;
  }

  async loadMetadata(): Promise<VideoFrameMetadata> {
    const setup = await this.ensureSetup();
    return setup.timeline.metadata;
  }

  /** The caller owns every returned frame. A failed decode closes what it had collected. */
  async decodeFrames(frames: Iterable<number>): Promise<Map<number, VideoFramePayload>> {
    return this.serialize(async () => {
      const results = new Map<number, VideoFramePayload>();
      if (this.disposed) {
        return results;
      }

      const setup = await this.ensureSetup();
      const { frameCount } = setup.timeline.metadata;
      const requested = dedupeFrameNumbers(frames).filter(
        (frame) => frame >= 0 && frame < frameCount,
      );

      let activeFrame: number | undefined;
      try {
        for (const frame of requested) {
          activeFrame = frame;
          const picture = await this.decodeFrame(setup, frame);
          results.set(frame, this.createPayload(picture, setup));
        }
        return results;
      } catch (error) {
        this.closeCursor();
        for (const payload of results.values()) {
          payload.picture.close();
        }
        throw toMediaError(
          "decode_failed",
          this.streamId,
          activeFrame === undefined
            ? `video frames failed to decode for "${this.streamId}"`
            : `video frame ${activeFrame} failed to decode for "${this.streamId}"`,
          error,
          { wanted: ["video"] },
        );
      }
    });
  }

  private ensureSetup(): Promise<VideoSetup> {
    this.setupPromise ??= this.createSetup().catch((error: unknown) => {
      this.setupPromise = null;
      throw error;
    });
    return this.setupPromise;
  }

  private async createSetup(): Promise<VideoSetup> {
    let index: MediaIndex | undefined;
    try {
      this.throwIfDisposed();
      const opened = await openIndexedMedia(
        this.registration.source,
        this.options,
        this.abort.signal,
      );
      index = opened.index;
      this.throwIfDisposed();

      const { formats } = this.registration;
      if (formats && !formats.includes(opened.format)) {
        throw new LumenMediaError(
          "unsupported_container",
          `video source "${this.streamId}" is ${opened.format === "mp4" ? "an MP4" : "a WebM"} file, which its formats leave out`,
          { sourceId: this.streamId, wanted: ["video"] },
        );
      }

      const timeline = createVideoTimeline({
        fps: normalizeFps(this.registration.fps),
        index,
        streamId: this.streamId,
      });
      const { track } = this.registration;
      if (track !== undefined && track !== "primary" && track !== timeline.metadata.trackId) {
        throw new LumenMediaError(
          "track_not_found",
          `video source "${this.streamId}" does not contain video track ${track}`,
          { sourceId: this.streamId, wanted: ["video"] },
        );
      }

      const alpha = index.alpha();
      const description = index.config(false);
      const colorSpace = containerColorSpace(index);
      const displaySize = containerDisplaySize(index);
      const codec = index.codec(false);
      const config = await supportedDecoderConfig({
        codec,
        codedWidth: index.width(),
        codedHeight: index.height(),
        ...(description.length > 0 && { description }),
        // A partial colour space would replace the bitstream's tags with blanks.
        ...(colorSpace && isComplete(colorSpace) && { colorSpace }),
        ...(displaySize && {
          displayAspectWidth: displaySize[0],
          displayAspectHeight: displaySize[1],
        }),
        // Alpha joins software-decoded I420 pictures as a fourth plane.
        ...(alpha && { hardwareAcceleration: "prefer-software" }),
      });
      if (!config) {
        throw new LumenMediaError(
          "track_not_decodable",
          `video source "${this.streamId}" (${codec}) cannot be decoded in this browser`,
          { sourceId: this.streamId, wanted: ["video"] },
        );
      }
      this.throwIfDisposed();

      return {
        config,
        alpha,
        colorSpace,
        displaySize,
        index,
        packets: new VideoPacketReader(index, opened.source),
        rotation: toRotation(index.rotation()),
        source: opened.source,
        timeline,
      };
    } catch (error) {
      index?.free();
      throw toMediaError(
        "decode_failed",
        this.streamId,
        `video source "${this.streamId}" could not be opened`,
        error,
        { wanted: ["video"] },
      );
    }
  }

  /**
   * Decodes on from where the last frame left off when that reaches `frame` without passing a
   * key packet, and otherwise restarts at the key packet before it.
   */
  private async decodeFrame(setup: VideoSetup, frame: number, retries = 0): Promise<Picture> {
    const { first: sync, target } = setup.timeline.seekFrame(frame);
    const first = this.recoveryStarts.get(sync) ?? sync;
    const { packets } = setup;
    const timestamp = packets.timestamp(target);

    let cursor = this.cursor;
    if (cursor?.shown?.timestamp === timestamp) {
      return cursor.shown.clone();
    }
    if (
      !cursor ||
      first < cursor.start ||
      first > cursor.next ||
      (cursor.shown && timestamp < cursor.shown.timestamp) ||
      (cursor.drained && target >= cursor.next)
    ) {
      cursor = this.restart(setup, first);
    }

    const { decoder } = cursor;
    let best: Picture | null = null;
    try {
      for (;;) {
        this.throwIfDisposed();
        const ready = decoder.peek();
        if (ready !== undefined && ready <= timestamp) {
          const picture = decoder.take();
          best?.close();
          best = picture;
          if (ready === timestamp) {
            break;
          }
        } else if (ready !== undefined) {
          // The decoder skipped the target, so the picture before it stays on screen.
          break;
        } else if (cursor.next < packets.count && decoder.queueSize < MAX_DECODE_QUEUE) {
          decoder.decode(await packets.read(cursor.next));
          cursor.next += 1;
        } else if (cursor.next < packets.count) {
          await decoder.wait(this.abort.signal);
        } else if (!cursor.drained) {
          cursor.drained = true;
          await decoder.flush();
        } else {
          break;
        }
      }
    } catch (error) {
      best?.close();
      // Some H.264 sync packets are recovery points in an open GOP. A browser may
      // require an IDR. Try two earlier sync samples before falling back to packet zero.
      if (
        cursor.start > 0 &&
        setup.config.codec.startsWith("avc1") &&
        !this.disposed &&
        error instanceof DOMException &&
        ["EncodingError", "DataError"].includes(error.name)
      ) {
        const earlier = retries < 2 ? (setup.index.previousSync(cursor.start) ?? 0) : 0;
        this.recoveryStarts.set(sync, this.recoveryStarts.get(earlier) ?? earlier);
        this.closeCursor();
        return this.decodeFrame(setup, frame, retries + 1);
      }
      throw error;
    }

    if (!best) {
      throw new LumenMediaError(
        "frame_unavailable",
        `video frame ${frame} is unavailable for "${this.streamId}"`,
        { sourceId: this.streamId },
      );
    }
    cursor.shown?.close();
    cursor.shown = best;
    return best.clone();
  }

  private restart(setup: VideoSetup, first: number): DecodeCursor {
    const cursor = this.cursor;
    if (cursor) {
      // `shown` is cleared before the reset, which throws a decoder's recorded failure.
      cursor.shown?.close();
      cursor.shown = null;
      cursor.decoder.reset();
      Object.assign(cursor, { start: first, next: first, drained: false });
      return cursor;
    }
    this.cursor = {
      decoder: new PictureDecoder(setup.config, setup.alpha),
      start: first,
      next: first,
      drained: false,
      shown: null,
    };
    return this.cursor;
  }

  private closeCursor(): void {
    const cursor = this.cursor;
    this.cursor = null;
    cursor?.shown?.close();
    cursor?.decoder.close();
  }

  /**
   * The engine turns and stretches YUV planes itself. Anything else is drawn upright at its
   * display size here, because a copy of the frame's pixels keeps its visible size. Only YUV
   * pictures carry alpha.
   */
  private createPayload(picture: Picture, setup: VideoSetup): VideoFramePayload {
    const { colorSpace, rotation } = setup;
    const { color } = picture;
    const tags = colorSpace ? { sourceColorSpace: colorSpace } : {};
    const [shownWidth, shownHeight] = setup.displaySize ?? [
      color.displayWidth,
      color.displayHeight,
    ];
    const sideways = rotation === 90 || rotation === 270;
    const width = Math.max(1, sideways ? shownHeight : shownWidth);
    const height = Math.max(1, sideways ? shownWidth : shownHeight);
    if (isYuvVideoFrame(color)) {
      return createVideoFramePayload(picture, width, height, { ...tags, rotation });
    }
    const visible = color.visibleRect ?? { width: color.codedWidth, height: color.codedHeight };
    if (rotation === 0 && visible.width === width && visible.height === height) {
      return createVideoFramePayload(picture, width, height, tags);
    }
    try {
      return createVideoFramePayload(
        new Picture(
          createUprightVideoFrame(color, rotation, width, height),
          null,
          picture.identity,
        ),
        width,
        height,
      );
    } finally {
      picture.close();
    }
  }

  private throwIfDisposed(): void {
    if (this.disposed) {
      throw new LumenMediaError(
        "source_not_registered",
        `video source "${this.streamId}" was removed`,
        { sourceId: this.streamId, wanted: ["video"] },
      );
    }
  }

  private serialize<T>(operation: () => Promise<T>): Promise<T> {
    const next = this.operationQueue.then(operation, operation);
    this.operationQueue = next.then(
      () => undefined,
      () => undefined,
    );
    return next;
  }
}

export function dedupeFrameNumbers(frames: Iterable<number>): number[] {
  return [...new Set(frames)].sort((left, right) => left - right);
}

/** The container's colour tags, leaving out the ones it doesn't give. */
function containerColorSpace(index: MediaIndex): VideoColorSpaceInit | undefined {
  const primaries = index.colorPrimaries() as VideoColorPrimaries | undefined;
  const transfer = index.colorTransfer() as VideoTransferCharacteristics | undefined;
  const matrix = index.colorMatrix() as VideoMatrixCoefficients | undefined;
  const fullRange = index.fullRange();
  const colorSpace: VideoColorSpaceInit = {
    ...(primaries && { primaries }),
    ...(transfer && { transfer }),
    ...(matrix && { matrix }),
    ...(fullRange !== undefined && { fullRange }),
  };
  return Object.keys(colorSpace).length > 0 ? colorSpace : undefined;
}

function isComplete(colorSpace: VideoColorSpaceInit): boolean {
  const { primaries, transfer, matrix, fullRange } = colorSpace;
  return !!primaries && !!transfer && !!matrix && fullRange !== undefined;
}

function containerDisplaySize(index: MediaIndex): [number, number] | null {
  const width = index.displayWidth();
  const height = index.displayHeight();
  const square = width === index.width() && height === index.height();
  return square || width <= 0 || height <= 0 ? null : [width, height];
}

function toRotation(degrees: number): Rotation {
  return degrees === 90 || degrees === 180 || degrees === 270 ? degrees : 0;
}
