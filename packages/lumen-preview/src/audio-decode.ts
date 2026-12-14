import { LUMEN_AUDIO_CHANNELS, LUMEN_AUDIO_SAMPLE_RATE } from "./audio-protocol.js";
import { sourceInputToBlob, wrapMediaInput } from "./media/source.js";
import { mod } from "./playback-range.js";
import type { MediaSourceInput } from "./media/types.js";

/**
 * A movie's audio track as its container index reads it. Times are whole microseconds from the
 * start of the presentation, so encoder padding and audio before an edit have negative times.
 */
export type AudioIndex = {
  /** The WebCodecs codec string, `mp4a.40.2` or `opus`. */
  codec: string;
  /** The WebCodecs description: an AudioSpecificConfig or an OpusHead. */
  config: Uint8Array<ArrayBuffer>;
  sampleRate: number;
  channels: number;
  /** Playable interval in microseconds, after any empty edit. */
  start: number;
  duration: number;
  /**
   * {@link PACKET_STRIDE} numbers per packet in decode order: byte start, byte end, time,
   * duration, then three that sound doesn't use.
   */
  packets: Float64Array;
};

/** Indexes a movie's audio track. Null for a file with no picture to line its sound up with. */
export type AudioIndexProbe = (blob: Blob, signal: AbortSignal) => Promise<AudioIndex | null>;

/** Bytes `[start, end)` of the file an index was read from. */
export type AudioBytes = (start: number, end: number, signal: AbortSignal) => Promise<Uint8Array>;

/**
 * The sound of a URL movie whose picture already reads it, with the bytes that picture's index
 * was read from. Null when no such reader holds bytes that can't change under the index.
 */
export type AudioShare = (
  signal: AbortSignal,
) => Promise<{ index: AudioIndex; read: AudioBytes } | null>;

const PACKET_STRIDE = 7;

/** How far a packet's time may be from the sound before it, at the least, without being a gap. */
const JITTER_FRAMES = 0.015 * LUMEN_AUDIO_SAMPLE_RATE;

/** The most packets a decoder may swallow before its first output. */
const MAX_SWALLOWED_PACKETS = 8;

/** Packets waiting in the decoder, at the most. */
const MAX_QUEUED_PACKETS = 16;

/** The longest byte range read at once, unless one packet is longer. */
const READ_BYTES = 4 * 1024 * 1024;

const CHUNK_SECONDS = 10;

/** Sound a resampled chunk is given on either side of it, at the least. */
const RESAMPLE_MARGIN_FRAMES = 1_024;

/**
 * Sound decoded on either side of a window and then dropped, in output frames. It covers the
 * packets a decoder may swallow or prime with, and the resampling margin.
 */
const WINDOW_EDGE_FRAMES = 0.2 * LUMEN_AUDIO_SAMPLE_RATE;

/**
 * Sound as the mixer holds it, interleaved 48 kHz stereo: decoded whole, or `frames` long and
 * decoded a window at a time. Window frames count from the movie's presentation start, as whole
 * sound does.
 */
export type OpenedAudio =
  | { samples: Float32Array }
  | {
      frames: number;
      /** Frames `[start, end)`, or fewer where the sound ends. */
      decode(start: number, end: number, signal: AbortSignal): Promise<Float32Array>;
    };

/**
 * Reads `source` for decoding. A URL that `share` opens reads only the packets it decodes, and
 * anything else is loaded whole. Sound that `share` or `probe` indexes is timed from the start of
 * its movie's presentation, and decodes by window when `windowed` and {@link decodesByWindow}.
 * Other sound decodes whole, and without an index plays from its first sample.
 */
export async function openAudio(
  source: MediaSourceInput,
  signal: AbortSignal,
  probe?: AudioIndexProbe,
  windowed = false,
  share?: AudioShare,
): Promise<OpenedAudio> {
  const opened = await indexSound(source, signal, probe, share);
  signal.throwIfAborted();
  if ("blob" in opened) return { samples: await decodeWhole(opened.blob) };
  const { index, read } = opened;
  const config = await decoderConfig(index);
  if (!config) throw new Error(`This browser cannot decode ${index.codec} audio with WebCodecs.`);
  const frames = Math.round(toFrames(index.duration));
  const aligned = decodesByWindow(index);
  const decode = (start: number, end: number, windowSignal: AbortSignal) =>
    decodeIndexed(read, index, config, start, end, windowSignal, aligned);
  if (windowed && aligned) return { frames, decode };
  return { samples: await decode(0, frames, signal) };
}

/** The sound's index with a reader of its packets, or the whole file when nothing indexes it. */
async function indexSound(
  source: MediaSourceInput,
  signal: AbortSignal,
  probe: AudioIndexProbe | undefined,
  share: AudioShare | undefined,
): Promise<{ index: AudioIndex; read: AudioBytes } | { blob: Blob }> {
  const shared = share && wrapMediaInput(source).kind === "url" ? await share(signal) : null;
  if (shared) return shared;
  const blob = await sourceInputToBlob(source, signal);
  const index = probe ? await probe(blob, signal) : null;
  if (!index) return { blob };
  const read = async (start: number, end: number) =>
    new Uint8Array(await blob.slice(start, end).arrayBuffer());
  return { index, read };
}

/**
 * Whether a window of the track decodes to the samples the whole track does: AAC, which a decoder
 * settles on within a packet, in packets that follow on without gaps. Placing runs smooths a
 * packet's jitter over from the first packet decoded, which a window doesn't share.
 */
function decodesByWindow(index: AudioIndex): boolean {
  const { packets } = index;
  if (!index.codec.startsWith("mp4a.")) return false;
  for (let at = PACKET_STRIDE; at < packets.length; at += PACKET_STRIDE) {
    const follows = (packets[at - PACKET_STRIDE + 2] ?? 0) + (packets[at - PACKET_STRIDE + 3] ?? 0);
    // Whole microseconds, each rounded on its own.
    if (Math.abs((packets[at + 2] ?? 0) - follows) > 2) return false;
  }
  return true;
}

/** Only from its first sound, so it can't line up with a picture. */
async function decodeWhole(blob: Blob): Promise<Float32Array> {
  const decoder = new OfflineAudioContext(LUMEN_AUDIO_CHANNELS, 1, LUMEN_AUDIO_SAMPLE_RATE);
  const decoded = await toStereo(await decoder.decodeAudioData(await blob.arrayBuffer()));
  const output = new Float32Array(decoded.length * LUMEN_AUDIO_CHANNELS);
  interleave(decoded, 0, decoded.length, output, 0);
  return output;
}

/** Null when this browser can't decode the track with WebCodecs. */
async function decoderConfig(index: AudioIndex): Promise<AudioDecoderConfig | null> {
  if (typeof AudioDecoder === "undefined") {
    return null;
  }
  const config: AudioDecoderConfig = {
    codec: index.codec,
    numberOfChannels: index.channels,
    sampleRate: index.sampleRate,
    ...(index.config.byteLength > 0 && { description: index.config }),
  };
  const { supported } = await AudioDecoder.isConfigSupported(config);
  return supported ? config : null;
}

/** Frames `[from, to)` of an indexed track, decoded from the packets that play them and those near. */
async function decodeIndexed(
  read: AudioBytes,
  index: AudioIndex,
  config: AudioDecoderConfig,
  from: number,
  to: number,
  signal: AbortSignal,
  aligned: boolean,
): Promise<Float32Array> {
  const packets = audioPackets(index.packets);
  const first = packets.findIndex(
    ({ time, duration }) => time + duration > from - WINDOW_EDGE_FRAMES,
  );
  if (first < 0) return new Float32Array(0);
  let last = first;
  while (last < packets.length && (packets[last]?.time ?? 0) < to + WINDOW_EDGE_FRAMES) last += 1;
  const used = packets.slice(first, last);
  const [head] = used;
  const tail = used.at(-1);
  if (!head || !tail) return new Float32Array(0);
  const batch = index.packets.subarray(first * PACKET_STRIDE, last * PACKET_STRIDE);
  const lead = (batch[2] ?? 0) - (index.packets[2] ?? 0);
  if (aligned) {
    // Anchor whole tracks and excerpts to the first packet's sample grid. Rounding a packet timestamp
    // independently can otherwise shift a resampled excerpt by one output frame.
    const origin = toFrames(index.packets[2] ?? 0);
    for (const packet of used) {
      const offset = Math.round(
        ((packet.time - origin) * index.sampleRate) / LUMEN_AUDIO_SAMPLE_RATE,
      );
      packet.time = origin + outputFrames(offset, index.sampleRate);
    }
  }
  const writer = new StereoWriter(Math.ceil(tail.time + tail.duration - head.time) + 4_096, lead);
  const pieces = await decodePackets(read, batch, config, writer, signal);
  const runs = placeRuns(pieces, pieceTimes(pieces, used), JITTER_FRAMES);
  const length = Math.round(toFrames(index.duration));
  const keepFrom = Math.max(from, Math.round(toFrames(index.start)));
  return arrangeRuns(await writer.finish(), runs, keepFrom, Math.min(to, length), from);
}

/** A packet's time and stated length, in output frames. */
export type AudioPacket = { time: number; duration: number };

function audioPackets(batch: Float64Array): AudioPacket[] {
  if (batch.length % PACKET_STRIDE !== 0) {
    throw new Error(`audio index packets come in groups of ${PACKET_STRIDE}`);
  }
  const packets: AudioPacket[] = [];
  for (let at = 0; at < batch.length; at += PACKET_STRIDE) {
    packets.push({ time: toFrames(batch[at + 2] ?? 0), duration: toFrames(batch[at + 3] ?? 0) });
  }
  return packets;
}

function toFrames(micros: number): number {
  return (micros * LUMEN_AUDIO_SAMPLE_RATE) / 1e6;
}

/** What one packet decoded to, as a range of output frames. */
export type AudioPiece = { from: number; to: number };

/**
 * Decodes every packet end to end, with few waiting in the decoder at once and the next range
 * read while one decodes. Browsers differ in the times they give decoded sound, so only its order
 * is kept.
 */
async function decodePackets(
  read: AudioBytes,
  batch: Float64Array,
  config: AudioDecoderConfig,
  writer: StereoWriter,
  signal: AbortSignal,
): Promise<AudioPiece[]> {
  const pieces: AudioPiece[] = [];
  const outputs: AudioData[] = [];
  let failure: { error: unknown } | null = null;
  let wake: (() => void) | null = null;
  const notify = () => {
    wake?.();
    wake = null;
  };
  const decoder = new AudioDecoder({
    output: (data) => {
      outputs.push(data);
      notify();
    },
    error: (error) => {
      failure = { error };
      notify();
    },
  });
  const stop = () => {
    if (decoder.state !== "closed") {
      decoder.close();
    }
    notify();
  };
  const check = () => {
    signal.throwIfAborted();
    if (failure) {
      throw failure.error;
    }
  };
  const drain = async () => {
    for (let data = outputs.shift(); data; data = outputs.shift()) {
      try {
        pieces.push(await writer.append(data));
      } finally {
        data.close();
      }
      check();
    }
  };
  decoder.addEventListener("dequeue", notify);
  signal.addEventListener("abort", stop, { once: true });
  try {
    check();
    decoder.configure(config);
    const ranges = [...readRanges(batch)];
    const readAt = (at: number) => {
      const range = ranges[at];
      const bytes = range && read(range.start, range.end, signal);
      // Awaited in turn, unless an earlier range fails first.
      bytes?.catch(() => {});
      return bytes;
    };
    let next = readAt(0);
    for (const [slot, range] of ranges.entries()) {
      const bytes = await next!;
      next = readAt(slot + 1);
      for (let at = range.first; at < range.last; at += PACKET_STRIDE) {
        await drain();
        while (decoder.decodeQueueSize >= MAX_QUEUED_PACKETS) {
          await new Promise<void>((resolve) => (wake = resolve));
          check();
          await drain();
        }
        check();
        const [start = 0, end = 0, timestamp = 0, duration = 0] = batch.subarray(at, at + 4);
        const data = bytes.subarray(start - range.start, end - range.start);
        decoder.decode(new EncodedAudioChunk({ type: "key", timestamp, duration, data }));
      }
    }
    try {
      await decoder.flush();
    } catch (error) {
      check();
      throw error;
    }
    await drain();
    return pieces;
  } finally {
    signal.removeEventListener("abort", stop);
    decoder.removeEventListener("dequeue", notify);
    outputs.forEach((data) => data.close());
    stop();
  }
}

/** Groups packets into byte ranges of the file to read in one go, by offsets into `batch`. */
function* readRanges(
  batch: Float64Array,
): Generator<{ first: number; last: number; start: number; end: number }> {
  for (let first = 0; first < batch.length;) {
    let start = batch[first] ?? 0;
    let end = batch[first + 1] ?? 0;
    let last = first + PACKET_STRIDE;
    for (; last < batch.length; last += PACKET_STRIDE) {
      const from = Math.min(start, batch[last] ?? 0);
      const to = Math.max(end, batch[last + 1] ?? 0);
      if (to - from > READ_BYTES) {
        break;
      }
      start = from;
      end = to;
    }
    yield { first, last, start, end };
    first = last;
  }
}

/**
 * The time of each piece, from that of its packet. A decoder can swallow the first packets, so
 * packets match from the end. One that trims encoder padding makes its first piece shorter than the
 * packet, and that piece starts later by what is missing, so padding is dropped once whether or
 * not the decoder trims it. A container may state a packet's length as the time to the next, so
 * the next piece's length bounds it. Without a match only the first piece has a time.
 */
export function pieceTimes(
  pieces: readonly AudioPiece[],
  packets: readonly AudioPacket[],
): number[] {
  const swallowed = packets.length - pieces.length;
  if (swallowed < 0 || swallowed > MAX_SWALLOWED_PACKETS) {
    return packets.slice(0, 1).map(({ time }) => time);
  }
  const matched = packets.slice(swallowed);
  const times = matched.map(({ time }) => time);
  const [first, second] = pieces;
  const [packet] = matched;
  if (packet && first && second) {
    const full = Math.min(packet.duration, second.to - second.from);
    times[0] = packet.time + Math.max(0, full - (first.to - first.from));
  }
  return times;
}

/** Output frames `from` to `to` that play without a break from frame `at`. */
export type AudioRun = { from: number; to: number; at: number };

/**
 * Groups `pieces` into runs. A piece within `tolerance` of the sound before it follows straight on.
 * A later one leaves silence, and an earlier one loses what overlaps.
 */
export function placeRuns(
  pieces: readonly AudioPiece[],
  times: readonly number[],
  tolerance: number,
): AudioRun[] {
  const runs: AudioRun[] = [];
  let clock = 0;
  for (const [index, { from, to }] of pieces.entries()) {
    const last = runs.at(-1);
    const time = times[index] ?? clock;
    const ahead = last ? time - clock : 0;
    if (!last || ahead > tolerance) {
      runs.push({ from, to, at: time });
      clock = time + to - from;
    } else if (ahead < -tolerance) {
      const kept = from - ahead;
      if (kept < to) {
        runs.push({ from: kept, to, at: clock });
        clock += to - kept;
      }
    } else {
      // Dropped sound leaves a hole in `samples` that a run can't span.
      if (from - last.to < 1) {
        last.to = to;
      } else {
        runs.push({ from, to, at: clock });
      }
      clock += to - from;
    }
  }
  return runs;
}

/**
 * Lays `runs` of `samples` out as frames `[keepFrom, keepTo)` at their place from frame `origin`,
 * in place when that only drops what comes before and after.
 */
function arrangeRuns(
  samples: Float32Array,
  runs: readonly AudioRun[],
  keepFrom: number,
  keepTo: number,
  origin: number,
): Float32Array {
  const placed = runs
    .map(({ from, to, at }) => {
      // Rounded once, so every decode that holds a run's sound places it alike.
      const shift = Math.round(at - from);
      const first = Math.max(Math.round(from), keepFrom - shift);
      const end = Math.min(Math.round(to), keepTo - shift);
      return { first, end, start: first + shift - origin };
    })
    .filter(({ first, end }) => first < end);
  const [only] = placed;
  if (only && placed.length === 1 && only.start === 0) {
    return samples.subarray(only.first * LUMEN_AUDIO_CHANNELS, only.end * LUMEN_AUDIO_CHANNELS);
  }
  const ends = placed.map(({ first, end, start }) => start + end - first);
  const output = new Float32Array(Math.max(0, ...ends.slice(-1)) * LUMEN_AUDIO_CHANNELS);
  for (const { first, end, start } of placed) {
    output.set(
      samples.subarray(first * LUMEN_AUDIO_CHANNELS, end * LUMEN_AUDIO_CHANNELS),
      start * LUMEN_AUDIO_CHANNELS,
    );
  }
  return output;
}

type Chunk = { buffer: AudioBuffer; filled: number; margin: number; period: number };

/**
 * Converts decoded samples, one after another, to interleaved 48 kHz stereo. It works in chunks so
 * that little is held at the source's rate, each with margins that overlap its neighbours so
 * resampling leaves no seam.
 */
class StereoWriter {
  #chunk: Chunk | null = null;
  #frames = 0;
  /** Microseconds from the track's first packet to the first this writer is given. */
  #lead: number;
  #output: Float32Array;

  constructor(expectedFrames: number, lead = 0) {
    this.#lead = lead;
    this.#output = new Float32Array(expectedFrames * LUMEN_AUDIO_CHANNELS);
  }

  async append(sample: AudioData): Promise<AudioPiece> {
    const { numberOfChannels, numberOfFrames, sampleRate } = sample;
    const open = this.#chunk?.buffer;
    if (open && (open.sampleRate !== sampleRate || open.numberOfChannels !== numberOfChannels)) {
      await this.#flush();
    }
    if (!this.#chunk) {
      this.#chunk = createChunk(numberOfChannels, sampleRate);
      // Silence before the first sound puts it where it falls among the resampled frames of the
      // whole track, so a window resamples to the same samples.
      this.#chunk.filled += mod(Math.round((this.#lead * sampleRate) / 1e6), this.#chunk.period);
      this.#lead = 0;
    }
    const written = this.#chunk.filled - this.#chunk.margin;
    const from = this.#frames + outputFrames(written, sampleRate);

    for (let offset = 0; offset < numberOfFrames;) {
      const { buffer, filled } = this.#chunk;
      const frameCount = Math.min(numberOfFrames - offset, buffer.length - filled);
      for (let channel = 0; channel < numberOfChannels; channel += 1) {
        sample.copyTo(buffer.getChannelData(channel).subarray(filled, filled + frameCount), {
          format: "f32-planar",
          frameCount,
          frameOffset: offset,
          planeIndex: channel,
        });
      }
      this.#chunk.filled += frameCount;
      offset += frameCount;
      if (this.#chunk.filled === buffer.length) {
        this.#chunk = await this.#advance(this.#chunk);
      }
    }
    return { from, to: from + outputFrames(numberOfFrames, sampleRate) };
  }

  async finish(): Promise<Float32Array> {
    await this.#flush();
    return this.#output.subarray(0, this.#frames * LUMEN_AUDIO_CHANNELS);
  }

  /** Writes a full chunk and returns the next, which starts with what their margins share. */
  async #advance(chunk: Chunk): Promise<Chunk> {
    const { buffer, margin } = chunk;
    await this.#write(chunk, buffer.length - 2 * margin);
    const next = createChunk(buffer.numberOfChannels, buffer.sampleRate);
    next.filled = 2 * margin;
    for (let channel = 0; channel < buffer.numberOfChannels; channel += 1) {
      const shared = buffer.getChannelData(channel).subarray(buffer.length - 2 * margin);
      next.buffer.getChannelData(channel).set(shared);
    }
    return next;
  }

  async #flush(): Promise<void> {
    const chunk = this.#chunk;
    this.#chunk = null;
    if (chunk) {
      await this.#write(chunk, chunk.filled - chunk.margin);
    }
  }

  async #write({ buffer, margin }: Chunk, sourceFrames: number): Promise<void> {
    const { sampleRate } = buffer;
    const stereo = await toStereo(buffer);
    const resampled = sampleRate === LUMEN_AUDIO_SAMPLE_RATE ? stereo : await resample(stereo);
    const start = outputFrames(margin, sampleRate);
    const end = start + Math.ceil(outputFrames(sourceFrames, sampleRate));
    const count = Math.min(end, resampled.length) - start;
    const needed = (this.#frames + count) * LUMEN_AUDIO_CHANNELS;
    if (needed > this.#output.length) {
      const grown = new Float32Array(Math.max(needed, this.#output.length * 2));
      grown.set(this.#output);
      this.#output = grown;
    }
    interleave(resampled, start, count, this.#output, this.#frames);
    this.#frames += count;
  }
}

/** A chunk whose margins and body are each a whole number of output frames. */
function createChunk(numberOfChannels: number, sampleRate: number): Chunk {
  const period = sampleRate / gcd(sampleRate, LUMEN_AUDIO_SAMPLE_RATE);
  const margin = period === 1 ? 0 : period * Math.ceil(RESAMPLE_MARGIN_FRAMES / period);
  const length = sampleRate * CHUNK_SECONDS + 2 * margin;
  const buffer = new AudioBuffer({ length, numberOfChannels, sampleRate });
  return { buffer, filled: margin, margin, period };
}

/** Exact when it comes to a whole number of frames, as dividing the rates first isn't. */
function outputFrames(sourceFrames: number, sampleRate: number): number {
  return (sourceFrames * LUMEN_AUDIO_SAMPLE_RATE) / sampleRate;
}

function gcd(a: number, b: number): number {
  return b === 0 ? a : gcd(b, a % b);
}

/** Lets the browser apply its channel-layout-aware up and down mix. */
async function toStereo(buffer: AudioBuffer): Promise<AudioBuffer> {
  if (buffer.numberOfChannels === LUMEN_AUDIO_CHANNELS) {
    return buffer;
  }
  const context = new OfflineAudioContext(LUMEN_AUDIO_CHANNELS, buffer.length, buffer.sampleRate);
  const source = context.createBufferSource();
  source.buffer = buffer;
  source.connect(context.destination);
  source.start();
  return context.startRendering();
}

/** A buffer source would resample by linear interpolation, so this decodes the sound as a file. */
function resample(buffer: AudioBuffer): Promise<AudioBuffer> {
  const context = new OfflineAudioContext(LUMEN_AUDIO_CHANNELS, 1, LUMEN_AUDIO_SAMPLE_RATE);
  return context.decodeAudioData(stereoWav(buffer));
}

function stereoWav(buffer: AudioBuffer): ArrayBuffer {
  const headerBytes = 44;
  const frameBytes = LUMEN_AUDIO_CHANNELS * Float32Array.BYTES_PER_ELEMENT;
  const dataBytes = buffer.length * frameBytes;
  const file = new ArrayBuffer(headerBytes + dataBytes);
  const view = new DataView(file);
  const tag = (at: number, text: string) =>
    [...text].forEach((char, index) => view.setUint8(at + index, char.charCodeAt(0)));
  const floatFormat = 3;
  tag(0, "RIFF");
  view.setUint32(4, file.byteLength - 8, true);
  tag(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, floatFormat, true);
  view.setUint16(22, LUMEN_AUDIO_CHANNELS, true);
  view.setUint32(24, buffer.sampleRate, true);
  view.setUint32(28, buffer.sampleRate * frameBytes, true);
  view.setUint16(32, frameBytes, true);
  view.setUint16(34, Float32Array.BYTES_PER_ELEMENT * 8, true);
  tag(36, "data");
  view.setUint32(40, dataBytes, true);
  interleave(buffer, 0, buffer.length, new Float32Array(file, headerBytes), 0);
  return file;
}

/** Writes `count` frames of `buffer` from `start` to frame `at` of `output`. */
function interleave(
  buffer: AudioBuffer,
  start: number,
  count: number,
  output: Float32Array,
  at: number,
): void {
  for (let channel = 0; channel < LUMEN_AUDIO_CHANNELS; channel += 1) {
    const samples = buffer.getChannelData(channel);
    for (let frame = 0; frame < count; frame += 1) {
      output[(at + frame) * LUMEN_AUDIO_CHANNELS + channel] = samples[start + frame] ?? 0;
    }
  }
}
