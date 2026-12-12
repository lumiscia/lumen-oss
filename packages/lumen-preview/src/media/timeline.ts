import type { MediaIndex } from "./indexed-media.js";
import { LumenMediaError } from "./errors.js";
import type { VideoFrameMetadata } from "./types.js";

const MICROS_PER_SECOND = 1_000_000;

export function normalizeFps(value: number | null | undefined): number | null {
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) {
    return null;
  }

  return value;
}

export function estimateVideoFrameCount(duration: number, fps: number): number {
  return Math.max(1, Math.round(duration * fps));
}

/** Decode packets `first..=target`, in decode order, to show a frame: the target's picture. */
export interface VideoSeek {
  first: number;
  target: number;
}

export interface VideoTimeline {
  metadata: VideoFrameMetadata;
  seekFrame(frame: number): VideoSeek;
}

/** The parts of a media index a timeline reads. Its display size comes before rotation. */
export type VideoTimelineIndex = Pick<
  MediaIndex,
  | "codec"
  | "displayHeight"
  | "displayWidth"
  | "duration"
  | "fps"
  | "frames"
  | "rotation"
  | "seekFrame"
  | "seekFrameAtRate"
>;

export interface CreateVideoTimelineOptions {
  /** The rate to number frames at, or null for the stream's own. */
  fps: number | null;
  index: VideoTimelineIndex;
  mimeType: string | null;
  streamId: string;
}

/**
 * Numbers source frames as native decoding does. At the stream's own rate those are the index's
 * frames; at another rate, frame `n` shows the picture on screen `n / fps` seconds in.
 */
export function createVideoTimeline({
  fps: requestedFps,
  index,
  mimeType,
  streamId,
}: CreateVideoTimelineOptions): VideoTimeline {
  const nativeFps = normalizeFps(index.fps());
  const nativeFrames = index.frames();
  const duration = index.duration(false) / MICROS_PER_SECOND;
  if (!nativeFps || nativeFrames <= 0 || !Number.isFinite(duration) || duration <= 0) {
    throw new LumenMediaError(
      "decode_failed",
      `video source "${streamId}": video track has no frames`,
      { sourceId: streamId, wanted: ["video"] },
    );
  }

  const fps = requestedFps ?? nativeFps;
  const frameCount =
    requestedFps === null ? nativeFrames : estimateVideoFrameCount(duration, requestedFps);
  const rotation = index.rotation();
  const sideways = rotation === 90 || rotation === 270;
  const width = Math.max(1, index.displayWidth());
  const height = Math.max(1, index.displayHeight());

  return {
    metadata: {
      width: sideways ? height : width,
      height: sideways ? width : height,
      duration,
      fps,
      frameCount,
      firstTimestamp: 0,
      mimeType,
      // The index holds the file's one video track.
      trackId: 1,
      trackNumber: 1,
      codec: index.codec(false),
    },
    seekFrame(frame: number) {
      assertFrameInRange(frame, frameCount, streamId);
      const seek =
        requestedFps === null ? index.seekFrame(frame) : index.seekFrameAtRate(frame, fps);
      if (!seek || seek.length < 2) {
        throw new LumenMediaError(
          "frame_unavailable",
          `video frame ${frame} is unavailable for "${streamId}"`,
          { sourceId: streamId, wanted: ["video"] },
        );
      }
      return { first: seek[0]!, target: seek[1]! };
    },
  };
}

function assertFrameInRange(frame: number, frameCount: number, streamId: string): void {
  if (!Number.isInteger(frame) || frame < 0 || frame >= frameCount) {
    throw new LumenMediaError(
      "frame_unavailable",
      `video source "${streamId}": frame ${frame} is out of range (${frameCount} frames)`,
      { sourceId: streamId, wanted: ["video"] },
    );
  }
}
