import { formatNumber, grouped, type Num } from "./expression-core.js";
import { Expr, fps, frame, max, mediaDuration, min, mod, sec, time } from "./expression.js";
import type { AudioClipOptions, PlayTiming } from "./types.js";

/**
 * `audioClip` options: `start_seconds` defaults to 0, and `duration_seconds` to the range, or for a
 * named source the rest of it, at `speed`.
 */
export type AudioPlacement = Omit<AudioClipOptions, "start_seconds" | "duration_seconds"> & {
  readonly start_seconds?: number;
  readonly duration_seconds?: number | Expr<number>;
};

/** An audio clip of a media file, with the frames it plays at and the source it reads. */
export interface TimedAudioClip extends AudioClipOptions, PlayTiming {
  /** The position in the source, in seconds, after the range start, speed, loop and direction. */
  readonly source_seconds: Expr<number>;
  /** `source_seconds` in the composition's frames, as a `time_remap`'s `frame` takes it. */
  readonly source_frame: Expr<number>;
}

function frames(value: Num): Expr<number> {
  return value instanceof Expr ? value : grouped<number>(formatNumber(value));
}

/**
 * The timing of something that plays from frame `start` for `duration` frames. Without a duration
 * it plays to the end of the composition it is in, whose length expressions cannot read, so its
 * `duration_frames`, `end_frame` and `progress` throw.
 */
export function playTiming(start: Num, duration?: Num): PlayTiming {
  const start_frame = frames(start);
  const elapsed_frames = frame.sub(start_frame);
  if (duration === undefined) {
    const unknown = (): never => {
      throw new TypeError(
        "A placement without `duration_frames` plays to the end of the composition it is in, so its `duration_frames`, `end_frame` and `progress` are unknown; set `duration_frames`.",
      );
    };
    return Object.defineProperties(
      { start_frame, elapsed_frames, active: frame.gte(start_frame) },
      {
        duration_frames: { get: unknown },
        end_frame: { get: unknown },
        progress: { get: unknown },
      },
    ) as PlayTiming;
  }
  const duration_frames = frames(duration);
  const end_frame = start_frame.add(duration_frames);
  return {
    start_frame,
    end_frame,
    duration_frames,
    elapsed_frames,
    progress: elapsed_frames.div(duration_frames).clamp(0, 1),
    active: frame.gte(start_frame).and(frame.lt(end_frame)),
  };
}

const rate = 48_000;

/** `value` on the 48 kHz sample grid the mixer plays it on. */
function onSample(value: number): number {
  return Math.round(value * rate) / rate;
}

function seconds(value: number | undefined, key: string): number | undefined {
  if (value === undefined) return undefined;
  if (!(Number.isFinite(value) && value >= 0))
    throw new RangeError(`An audio clip's \`${key}\` must be a finite number of at least 0.`);
  return onSample(value);
}

/**
 * Place the sound of a media file once and read its timing from the rest of the graph. Its times
 * round to the 48 kHz samples the mixer plays them on.
 */
export function audioClip(options: AudioPlacement): TimedAudioClip {
  const { source, speed = 1, reverse, on_end } = options;
  if (!(speed > 0 && Number.isFinite(speed)))
    throw new RangeError("An audio clip's `speed` must be positive and finite.");
  const start = seconds(options.start_seconds, "start_seconds") ?? 0;
  const rangeStart = seconds(options.range_start_seconds, "range_start_seconds") ?? 0;
  const rangeEnd = seconds(options.range_end_seconds, "range_end_seconds");
  const range = rangeEnd === undefined ? undefined : rangeEnd - rangeStart;
  if (range !== undefined && range <= 0)
    throw new RangeError(
      "An audio clip's `range_end_seconds` must be after `range_start_seconds`.",
    );
  if (on_end === "loop" && range === undefined)
    throw new RangeError("An audio clip that loops needs `range_end_seconds`.");
  let duration = options.duration_seconds;
  if (duration === undefined) {
    if (range !== undefined && on_end !== "loop") {
      duration = onSample(range / speed);
    } else if (source instanceof Expr || on_end === "loop") {
      throw new TypeError(
        "Set `duration_seconds` when the clip loops or its source is a template prop.",
      );
    } else {
      duration = mediaDuration(typeof source === "string" ? source : source.name)
        .sub(rangeStart)
        .div(speed);
    }
  }
  if (typeof duration === "number") {
    duration = Number.isFinite(duration) ? onSample(duration) : 0;
    if (duration <= 0) throw new RangeError("An audio clip must last at least one sample.");
  }
  const timing = playTiming(
    sec(start),
    typeof duration === "number" ? sec(duration) : duration.mul(fps),
  );
  const along = time.sub(start).clamp(0, duration).mul(speed);
  let position =
    range === undefined ? along : on_end === "loop" ? mod(along, range) : min(along, range);
  if (reverse) {
    // The last sample is one 48 kHz tick before the exclusive end of what plays.
    const length = range ?? (typeof duration === "number" ? duration * speed : duration.mul(speed));
    position = max(
      0,
      position
        .mul(-1)
        .add(length)
        .sub(1 / rate),
    );
  }
  const source_seconds = position.add(rangeStart);
  return Object.freeze({
    ...options,
    start_seconds: start,
    duration_seconds: duration,
    ...timing,
    source_seconds,
    source_frame: source_seconds.mul(fps),
  });
}
