import type {
  AudioEngineTimeline,
  AudioPlaybackRange,
  AudioWorkerEventMessage,
  AudioWorkerMessage,
  LUMEN_AUDIO_CHANNELS,
  LUMEN_AUDIO_SAMPLE_RATE,
} from "./audio-protocol.js";

// Declared here rather than imported: this file is served as a standalone script.
const CHANNELS: typeof LUMEN_AUDIO_CHANNELS = 2;
const SAMPLE_RATE: typeof LUMEN_AUDIO_SAMPLE_RATE = 48_000;
const CLIP_EDGE_FADE_SAMPLES = 384;

type AudioWorkerScope = {
  onmessage: ((event: MessageEvent<AudioWorkerMessage>) => void) | null;
  postMessage(message: AudioWorkerEventMessage, transfer: Transferable[]): void;
};

const scope = globalThis as unknown as AudioWorkerScope;

let timeline: AudioEngineTimeline | null = null;
let range: AudioPlaybackRange | null = null;
const sources = new Map<string, Float32Array>();

scope.onmessage = (event) => {
  const message = event.data;
  switch (message.type) {
    case "remove-source":
      sources.delete(message.id);
      break;
    case "set-source":
      sources.set(message.id, message.samples);
      break;
    case "set-timeline":
      timeline = message.timeline;
      break;
    case "set-range":
      range = message.range;
      break;
    case "request-chunk":
      postChunk(message);
      break;
  }
};

function postChunk({
  chunkFrames,
  generation,
  startSample,
}: Extract<AudioWorkerMessage, { type: "request-chunk" }>): void {
  if (!timeline) {
    return;
  }
  const samples = mixTimelineChunk(timeline, sources, startSample, chunkFrames, range);
  scope.postMessage(
    {
      type: "chunk",
      generation,
      startSample,
      frames: chunkFrames,
      sampleRate: SAMPLE_RATE,
      channelCount: CHANNELS,
      samples,
    },
    [samples.buffer],
  );
}

/**
 * Mixes interleaved stereo from the engine's audio plan. Playback sample `startSample` is a
 * position in the timeline that keeps counting past the end of `range`: a looping range repeats,
 * and one that doesn't is silent from its end. Without `range` the whole timeline loops.
 * `crates/engine/src/audio/mix.rs` plays plans the same way and writes the fixtures
 * `audio-worker.test.ts` checks this against.
 */
export function mixTimelineChunk(
  nextTimeline: AudioEngineTimeline,
  nextSources: ReadonlyMap<string, Float32Array>,
  startSample: number,
  frames: number,
  range: AudioPlaybackRange | null = null,
): Float32Array {
  const output = new Float32Array(frames * CHANNELS);
  const durationMs = (nextTimeline.durationFrames / nextTimeline.fps) * 1_000;
  const startMs = range ? range.startMs : 0;
  const endMs = range ? range.endMs : durationMs;
  const loop = range ? range.loop : true;
  const rangeStart = (startMs * SAMPLE_RATE) / 1_000;
  const rangeSamples =
    Number.isFinite(endMs) && endMs > startMs
      ? ((endMs - startMs) * SAMPLE_RATE) / 1_000
      : Number.POSITIVE_INFINITY;
  const firstSample = Math.floor(rangeStart);
  const endSample = Math.floor(rangeStart + rangeSamples);

  let outputFrame = 0;
  while (outputFrame < frames) {
    const sample = startSample + outputFrame;
    let timelineStart: number;
    let segmentFrames: number;
    if (loop) {
      const [loopStart, loopEnd] = loopBounds(sample, rangeStart, rangeSamples);
      timelineStart = firstSample + sample - loopStart;
      segmentFrames = Math.min(frames - outputFrame, loopEnd - sample);
    } else if (sample >= endSample) {
      break;
    } else if (sample < firstSample) {
      outputFrame += Math.min(frames - outputFrame, firstSample - sample);
      continue;
    } else {
      timelineStart = sample;
      segmentFrames = Math.min(frames - outputFrame, endSample - sample);
    }
    mixPlanRange(
      nextTimeline,
      nextSources,
      output,
      outputFrame,
      timelineStart,
      timelineStart + segmentFrames,
    );
    outputFrame += segmentFrames;
  }

  for (let index = 0; index < output.length; index += 1) {
    const sample = output[index] ?? 0;
    output[index] = Number.isNaN(sample) ? 0 : Math.min(1, Math.max(-1, sample));
  }
  return output;
}

/**
 * Adds plan samples `[startSample, endSample)` to `output` from `outputStartFrame`. Segment sample
 * `i` plays its voice's clip at `position + step * i`, between `from` and `to`, at a gain moving
 * linearly across the segment, with the clip's edge ramps and equal-power fades. The voice's speed,
 * reverse and loop map that position onto the source, which is read between whole samples
 * linearly, and its pan places the result.
 */
function mixPlanRange(
  plan: AudioEngineTimeline,
  nextSources: ReadonlyMap<string, Float32Array>,
  output: Float32Array,
  outputStartFrame: number,
  startSample: number,
  endSample: number,
): void {
  for (const segment of plan.segments) {
    const voice = plan.voices[segment.voice];
    const source = voice && nextSources.get(voice.sourceId);
    if (!voice || !source) {
      continue;
    }
    const first = Math.max(0, startSample - segment.start);
    const last = Math.min(segment.frames, endSample - segment.start);
    const sourceFrames = source.length / CHANNELS;
    const pan = panner(voice.pan);
    const value: [number, number] = [0, 0];
    for (let i = first; i < last; i += 1) {
      const position = segment.position + segment.step * i;
      if (!(position >= segment.from && position < segment.to)) {
        continue;
      }
      const along = i / segment.frames;
      const gain =
        (segment.gain[0] + (segment.gain[1] - segment.gain[0]) * along) *
        edgeFade(position - segment.from, segment.to - segment.from) *
        fade(position, voice.fadeIn) *
        fade(voice.duration - position, voice.fadeOut);
      const [whole, next, fraction] = sourceTaps(voice, position);
      for (let channel = 0; channel < CHANNELS; channel += 1) {
        const at = sourceSample(source, sourceFrames, whole, channel);
        value[channel] =
          fraction === 0
            ? at
            : at * (1 - fraction) + sourceSample(source, sourceFrames, next, channel) * fraction;
      }
      pan(value);
      const outputFrame = outputStartFrame + segment.start + i - startSample;
      for (let channel = 0; channel < CHANNELS; channel += 1) {
        const index = outputFrame * CHANNELS + channel;
        output[index] = (output[index] ?? 0) + (value[channel] ?? 0) * gain;
      }
    }
  }
}

type AudioVoice = AudioEngineTimeline["voices"][number];

/**
 * The two source samples clip position `position` reads between, and how far it is from the first
 * to the second. A loop wraps both into its range, so its end reads on into its start. Played
 * backwards, source sample `n` of the range plays where `length - 1 - n` would.
 */
function sourceTaps(voice: AudioVoice, position: number): [number, number, number] {
  const along = position * voice.speed;
  const length = voice.loopLength;
  if (length === undefined) {
    const offset = voice.reverse ? voice.duration * voice.speed - 1 - along : along;
    const sourcePosition = voice.sourceStart + offset;
    const whole = Math.floor(sourcePosition);
    return [whole, whole + 1, sourcePosition - whole];
  }
  const wrapped = along % length;
  const offset = voice.reverse ? length - 1 - wrapped : wrapped;
  const whole = Math.floor(offset);
  const tap = (at: number) => voice.sourceStart + (((at % length) + length) % length);
  return [tap(whole), tap(whole + 1), offset - whole];
}

/**
 * Equal-power stereo panning as the Web Audio stereo panner pans a stereo source: panned by `p`
 * towards one side, the far channel keeps `cos(p · π/2)` of itself and the near channel takes in
 * the rest, `sin(p · π/2)` of it.
 */
function panner(pan: number): (value: [number, number]) => void {
  const angle = Math.abs(pan) * (Math.PI / 2);
  const keep = Math.cos(angle);
  const give = Math.sin(angle);
  if (pan < 0) {
    return (value) => {
      value[0] += value[1] * give;
      value[1] *= keep;
    };
  }
  if (pan > 0) {
    return (value) => {
      value[1] += value[0] * give;
      value[0] *= keep;
    };
  }
  return () => {};
}

function sourceSample(
  source: Float32Array,
  sourceFrames: number,
  frame: number,
  channel: number,
): number {
  return frame >= 0 && frame < sourceFrames ? (source[frame * CHANNELS + channel] ?? 0) : 0;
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

function edgeFade(offset: number, length: number): number {
  const fadeSamples = Math.min(CLIP_EDGE_FADE_SAMPLES, Math.floor(length / 2));
  if (fadeSamples <= 0) {
    return 1;
  }
  if (offset < fadeSamples) {
    return offset / fadeSamples;
  }
  const remaining = length - offset;
  return remaining < fadeSamples ? remaining / fadeSamples : 1;
}

function fade(distance: number, length: number): number {
  return length > 0 && distance < length
    ? Math.sin((Math.max(0, distance) / length) * (Math.PI / 2))
    : 1;
}
