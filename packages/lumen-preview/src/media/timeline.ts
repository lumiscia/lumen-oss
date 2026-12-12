import { EncodedPacketSink, IsobmffInputFormat, type InputVideoTrack } from "mediabunny";

import { LumenMediaError } from "./errors.js";
import type { VideoFrameMetadata } from "./types.js";

const FRAME_RATE_PACKET_SAMPLE = 100;
/** How far past a frame's time a sample may start and still be that frame's, as native allows. */
const GRID_TOLERANCE_SECONDS = 0.002;
/** Frames a codec may decode ahead of showing them. */
const MAX_REORDERED_FRAMES = 16;

export function normalizeFps(value: number | null | undefined): number | null {
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) {
    return null;
  }

  return value;
}

export function estimateVideoFrameCount(duration: number, fps: number): number {
  return Math.max(1, Math.round(duration * fps));
}

export interface VideoTimeline {
  metadata: VideoFrameMetadata;
  /** The latest file time, in seconds, that `frame`'s sample may start at. */
  timestampForFrame(frame: number): number;
}

export interface CreateVideoTimelineOptions {
  fps: number | null;
  mimeType: string | null;
  streamId: string;
  track: InputVideoTrack;
}

/** Numbers source frames in fixed time steps, as native decoding buckets timestamps. */
export async function createVideoTimeline({
  fps: requestedFps,
  mimeType,
  streamId,
  track,
}: CreateVideoTimelineOptions): Promise<VideoTimeline> {
  const fps = requestedFps ?? (await streamFrameRate(track));
  if (!fps) {
    throw new LumenMediaError(
      "decode_failed",
      `video source "${streamId}": unable to determine stream frame rate`,
      { sourceId: streamId, wanted: ["video"] },
    );
  }

  const firstTimestamp = (await presentationStart(track)) ?? 0;
  const duration = (await track.computeDuration()) - firstTimestamp;
  if (!Number.isFinite(duration) || duration <= 0) {
    throw new LumenMediaError(
      "decode_failed",
      `video source "${streamId}": video track has an invalid duration`,
      { sourceId: streamId, wanted: ["video"] },
    );
  }

  const frameCount = estimateVideoFrameCount(duration, fps);
  const tick = 1 / (await track.getTimeResolution());
  const tolerance = Math.min(Math.max(tick, GRID_TOLERANCE_SECONDS), 0.5 / fps);

  return {
    metadata: {
      width: Math.max(1, Math.round(track.displayWidth)),
      height: Math.max(1, Math.round(track.displayHeight)),
      duration,
      fps,
      frameCount,
      firstTimestamp,
      mimeType,
      trackId: track.id,
      trackNumber: track.number,
      codec: await track.getCodecParameterString(),
    },
    timestampForFrame(frame: number) {
      assertFrameInRange(frame, frameCount, streamId);
      return firstTimestamp + frame / fps + tolerance;
    },
  };
}

/**
 * The file time of the first picture shown, which source time counts from for the picture and for
 * the sound of the same file, or null if the track has no packets. An MP4 or MOV edit list hides
 * samples by giving them times before 0; other containers can simply start there.
 */
export async function presentationStart(track: InputVideoTrack): Promise<number | null> {
  const sink = new EncodedPacketSink(track);
  const options = { metadataOnly: true };
  const first = (await sink.getFirstPacket(options))?.timestamp;
  if (first === undefined) {
    return null;
  }
  if (first >= 0 || !((await track.input.getFormat()) instanceof IsobmffInputFormat)) {
    return first;
  }
  const keyPacket = await sink.getKeyPacket(0, options);
  let start = Number.POSITIVE_INFINITY;
  let shownPackets = 0;
  for await (const packet of sink.packets(keyPacket ?? undefined, undefined, options)) {
    if (packet.timestamp >= 0) {
      start = Math.min(start, packet.timestamp);
      shownPackets += 1;
    }
    if (start === 0 || shownPackets > MAX_REORDERED_FRAMES) {
      break;
    }
  }
  return Number.isFinite(start) ? start : 0;
}

/**
 * The average rate of the first packets, or the standard rate that it is within the rounding of the
 * container's timestamps. Packets that start on a regular grid but skip some of its slots are
 * variable-rate video on that grid's rate, as native reads it.
 */
async function streamFrameRate(track: InputVideoTrack): Promise<number | null> {
  const stats = await track.computePacketStats(FRAME_RATE_PACKET_SAMPLE);
  const average = normalizeFps(stats.averagePacketRate);
  if (average === null) {
    return null;
  }
  const metrics = await track.computeFrameRateMetrics({
    targetPacketCount: FRAME_RATE_PACKET_SAMPLE,
  });
  const grid = normalizeFps(metrics.underlyingFrameRate);
  if (grid !== null && !metrics.frameRateIsConstant && grid > average) {
    return grid;
  }
  const constant = metrics.frameRateIsConstant ? grid : null;
  const drift = constant && Math.abs(stats.packetCount / average - stats.packetCount / constant);
  return drift !== null && drift <= 1 / (await track.getTimeResolution()) ? constant : average;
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
