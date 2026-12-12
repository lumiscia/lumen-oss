import { mediaDuration } from "./assets.js";
import { Expr, fps, frame, max, mod, ms, round, time } from "./expression.js";
import type { AudioClipOptions } from "./types.js";

export type AudioPlacement = Omit<AudioClipOptions, "startSeconds" | "durationSeconds"> & {
  readonly startSeconds?: number;
  /** Omit to use the remainder of a named source, adjusted for speed. */
  readonly durationSeconds?: number | Expr<number>;
};

/** Times without a unit suffix are in composition frames, except sourceTime (seconds). */
export interface TimedAudioClip extends AudioClipOptions {
  readonly start: Expr<number>;
  readonly end: Expr<number>;
  readonly duration: Expr<number>;
  readonly elapsed: Expr<number>;
  readonly active: Expr<boolean>;
  readonly progress: Expr<number>;
  /** Position in the source in seconds, including the trim, loop and playback direction. */
  readonly sourceTime: Expr<number>;
  /** Source time on the composition grid, suitable for time_remap.frame. */
  readonly sourceFrame: Expr<number>;
}

function millis(seconds: number): number {
  if (!Number.isFinite(seconds) || seconds < 0)
    throw new RangeError("Expected a non-negative time in seconds.");
  return Math.round(seconds * 1000);
}

/** Place sound once and read its timing from the rest of the graph. */
export function audioClip(options: AudioPlacement): TimedAudioClip {
  const { source, speed = 1, reverse, loopSeconds } = options;
  if (!(speed > 0 && Number.isFinite(speed)))
    throw new RangeError("Audio speed must be positive and finite.");
  const startMs = millis(options.startSeconds ?? 0);
  const offset = millis(options.offsetSeconds ?? 0) / 1000;
  const loop = loopSeconds === undefined ? undefined : millis(loopSeconds) / 1000;
  if (loop === 0) throw new RangeError("An audio loop must last at least one millisecond.");
  let seconds = options.durationSeconds;
  if (seconds === undefined) {
    if (source instanceof Expr)
      throw new TypeError("Set durationSeconds when the source is a template prop.");
    seconds = mediaDuration(typeof source === "string" ? source : source.name)
      .sub(offset)
      .div(speed);
  }
  const durationMs = typeof seconds === "number" ? millis(seconds) : round(seconds.mul(1000));
  if (durationMs === 0) throw new RangeError("An audio clip must last at least one millisecond.");
  const durationSeconds = typeof durationMs === "number" ? durationMs / 1000 : durationMs.div(1000);
  const start = ms(startMs);
  const duration =
    typeof durationSeconds === "number"
      ? ms(Math.round(durationSeconds * 1000))
      : durationSeconds.mul(fps);
  const end = start.add(duration);
  const elapsed = frame.sub(start);
  const progress = elapsed.div(duration).clamp(0, 1);
  const active = frame.gte(start).and(frame.lt(end));
  const along = time
    .sub(startMs / 1000)
    .clamp(0, durationSeconds)
    .mul(speed);
  let position = loop === undefined ? along : mod(along, loop);
  if (reverse) {
    // The final sample is one 48 kHz tick before the exclusive end of the range.
    const length =
      loop ??
      (typeof durationSeconds === "number" ? durationSeconds * speed : durationSeconds.mul(speed));
    position = max(
      0,
      position
        .mul(-1)
        .add(length)
        .sub(1 / 48000),
    );
  }
  const sourceTime = position.add(offset);
  return Object.freeze({
    ...options,
    startSeconds: startMs / 1000,
    durationSeconds,
    start,
    end,
    duration,
    elapsed,
    progress,
    active,
    sourceTime,
    sourceFrame: sourceTime.mul(fps),
  });
}
