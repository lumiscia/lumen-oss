import type { MediaFailure } from "@lumiscia/lumen-types";

// Types and literals shared by `audio-engine.ts`, the preview worker that mixes, and
// `audio-worklet.ts`. The worklet is served as a standalone script, so it imports only types from
// here and declares its own copies of the constants, typed against these.

export const LUMEN_AUDIO_SAMPLE_RATE = 48_000;
export const LUMEN_AUDIO_CHANNELS = 2;

/** How long the timeline an audio plan plays over is. */
export interface AudioTimelineLength {
  durationFrames: number;
  fps: number;
}

/**
 * The audio plan the preview worker holds for the loaded composition, by the revision it gave it,
 * and the timeline it plays over, which playback loops.
 */
export type AudioEngineTimeline = AudioTimelineLength & { revision: number };

/** The part of the timeline that plays, `endMs` exclusive. It repeats when `loop` is set. */
export interface AudioPlaybackRange {
  endMs: number;
  loop: boolean;
  startMs: number;
}

/** Interleaved samples the mixer mixed for `startSample` onwards, which the worklet plays. */
export type AudioChunkMessage = {
  channelCount: number;
  frames: number;
  generation: number;
  sampleRate: number;
  samples: Float32Array;
  startSample: number;
  type: "chunk";
};

/**
 * The windows of open audio source `id` that the mixer's plan plays and it doesn't hold, as
 * `[start, end)` frame pairs, which the engine decodes in place of those it asked for before.
 * `request` counts the worker's asks.
 */
export type AudioWindowsMessage = {
  id: string;
  request: number;
  type: "audio-windows";
  windows: Float64Array;
};

/** From the engine to the worklet. */
export type WorkletMessage =
  | AudioChunkMessage
  | {
      generation: number;
      holdFrames: number;
      rate: number;
      rateRevision: number;
      startSample: number;
      type: "play";
    }
  | {
      type: "pause";
    }
  | {
      rate: number;
      rateRevision: number;
      type: "rate";
    };

/** From the worklet to the engine. */
export type WorkletEventMessage =
  | {
      message?: string;
      type: "error";
    }
  | {
      contextTime: number;
      currentSample: number;
      generation: number;
      rate: number;
      /** The rate change the worklet had heard when it reported. */
      rateRevision: number;
      stalled: boolean;
      type: "position";
    };

/** From the engine to the mixer, which holds the plan and the decoded sources in wasm. */
export type AudioMixerMessage =
  | {
      id: string;
      type: "remove-audio-source";
    }
  | {
      id: string;
      /** Interleaved stereo at {@link LUMEN_AUDIO_SAMPLE_RATE}, held until replaced or removed. */
      samples: Float32Array;
      type: "set-audio-source";
    }
  | {
      /** The source's length, of which the mixer holds only the windows it asks for. */
      frames: number;
      id: string;
      type: "open-audio-source";
    }
  | {
      end: number;
      id: string;
      /** Frames `[start, end)` of an open source, or fewer where it ends. */
      samples: Float32Array;
      start: number;
      type: "add-audio-window";
    }
  | {
      failure: MediaFailure;
      id: string;
      /** The newest {@link AudioWindowsMessage} the engine had for `id` when a window failed. */
      request: number;
      type: "audio-window-failed";
    }
  | {
      frames: number;
      generation: number;
      /**
       * Three numbers for each run of the timeline the chunk plays: the chunk frame it starts at,
       * the timeline sample it starts from, and its frames. The rest of the chunk is silent.
       */
      pieces: Float64Array;
      startSample: number;
      type: "mix-audio";
    };
