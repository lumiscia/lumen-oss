export const MIN_PLAYBACK_RATE = 0.25;
export const MAX_PLAYBACK_RATE = 4;

/** A section of the timeline, in frames. `end` is exclusive: the range plays frames `start` to `end - 1`. */
export interface LumenPreviewRange {
  start: number;
  end: number;
}

/** What the playback options ask for, with defaults filled in. */
export interface PlaybackSettings {
  loop: boolean;
  muted: boolean;
  range: LumenPreviewRange | null;
  rate: number;
  volume: number;
}

/** The frames `[startFrame, endFrame)` a playback covers on a loaded timeline. */
export interface PlaybackRange {
  startFrame: number;
  endFrame: number;
  loop: boolean;
}

export const DEFAULT_PLAYBACK: PlaybackSettings = {
  loop: false,
  muted: false,
  range: null,
  rate: 1,
  volume: 1,
};

/** Throws a `RangeError` naming the first option with a value that can't be used. */
export function readPlaybackSettings(inputs: {
  [Key in keyof PlaybackSettings]?: PlaybackSettings[Key] | undefined;
}): PlaybackSettings {
  const {
    loop = DEFAULT_PLAYBACK.loop,
    muted = DEFAULT_PLAYBACK.muted,
    range = DEFAULT_PLAYBACK.range,
    rate = DEFAULT_PLAYBACK.rate,
    volume = DEFAULT_PLAYBACK.volume,
  } = inputs;
  if (!Number.isFinite(rate) || rate < MIN_PLAYBACK_RATE || rate > MAX_PLAYBACK_RATE) {
    throw new RangeError(
      `rate must be a number from ${MIN_PLAYBACK_RATE} to ${MAX_PLAYBACK_RATE}, got ${String(rate)}`,
    );
  }
  if (!Number.isFinite(volume) || volume < 0 || volume > 1) {
    throw new RangeError(`volume must be a number from 0 to 1, got ${String(volume)}`);
  }
  if (range !== null) {
    const { start, end } = range;
    if (!Number.isInteger(start) || !Number.isInteger(end) || start < 0) {
      throw new RangeError(
        `range.start and range.end must be whole frame numbers, with start at least 0, got ${String(start)} and ${String(end)}`,
      );
    }
    if (start >= end) {
      throw new RangeError(`range.start must be less than range.end, got ${start} and ${end}`);
    }
  }
  return { loop, muted, range: range && { start: range.start, end: range.end }, rate, volume };
}

/**
 * The range a timeline of `totalFrames` plays: `end` past the end is cut to it, and a range that
 * starts past the end is ignored, which leaves the whole timeline.
 */
export function resolvePlaybackRange(
  range: LumenPreviewRange | null,
  loop: boolean,
  totalFrames: number,
): PlaybackRange {
  if (!range || range.start >= totalFrames) {
    return { startFrame: 0, endFrame: totalFrames, loop };
  }
  return { startFrame: range.start, endFrame: Math.min(range.end, totalFrames), loop };
}

/** Why a requested range doesn't fit a timeline, or null when it does. */
export function describeRangeMisfit(
  range: LumenPreviewRange | null,
  totalFrames: number,
): string | null {
  if (!range) {
    return null;
  }
  if (range.start >= totalFrames) {
    return `range.start is ${range.start}, but the composition has ${totalFrames} frames; playing all of them`;
  }
  return range.end > totalFrames
    ? `range.end is ${range.end}, but the composition has ${totalFrames} frames; playing to the end`
    : null;
}

/**
 * The frame playing at `positionMs`. Frame times round-trip through floats, so a frame's own start
 * mustn't land on the frame before.
 */
export function frameAt(positionMs: number, fps: number): number {
  return Math.floor((positionMs * fps) / 1_000 + 1e-6);
}

/** The frame a playback at absolute frame position `framePosition` shows. */
export function rangeFrame(framePosition: number, range: PlaybackRange): number {
  return range.loop
    ? range.startFrame + mod(framePosition - range.startFrame, range.endFrame - range.startFrame)
    : Math.min(Math.max(framePosition, range.startFrame), range.endFrame - 1);
}

/** A time in the timeline, wrapped round a looping range or held inside one that isn't. */
export function rangeMs(positionMs: number, range: PlaybackRange, fps: number): number {
  const startMs = (range.startFrame * 1_000) / fps;
  const endMs = (range.endFrame * 1_000) / fps;
  return range.loop
    ? startMs + mod(positionMs - startMs, endMs - startMs)
    : Math.min(Math.max(positionMs, startMs), endMs);
}

export function mod(value: number, length: number): number {
  return ((value % length) + length) % length;
}
