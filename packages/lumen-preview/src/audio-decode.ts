import {
  ALL_FORMATS,
  AudioSampleSink,
  BlobSource,
  EncodedPacketSink,
  Input,
  type AudioSample,
  type InputAudioTrack,
} from "mediabunny";

import { LUMEN_AUDIO_CHANNELS, LUMEN_AUDIO_SAMPLE_RATE } from "./audio-protocol.js";
import { matroskaCodecDelay } from "./media/matroska.js";
import { sourceInputToBlob } from "./media/source.js";
import { presentationStart } from "./media/timeline.js";
import type { MediaSourceInput } from "./media/types.js";

/** How far a packet's time may be from the sound before it, at the least, without being a gap. */
const JITTER_SECONDS = 0.015;

/** The most packets a decoder may swallow before its first output. */
const MAX_SWALLOWED_PACKETS = 8;

const CHUNK_SECONDS = 10;

/** Codecs whose encoder pads the start with sound that a decoder may trim. */
const PADDED_CODECS: ReadonlySet<string | null> = new Set(["aac", "mp3", "opus"]);

/** Sound a resampled chunk is given on either side of it, at the least. */
const RESAMPLE_MARGIN_FRAMES = 1_024;

/** Decodes `source` to interleaved 48 kHz stereo, timed from its first picture if it has any. */
export async function decodeStereo(
  source: MediaSourceInput,
  signal: AbortSignal,
): Promise<Float32Array> {
  const blob = await sourceInputToBlob(source, signal);
  return (await decodeTimed(blob, signal)) ?? (await decodeWhole(blob));
}

/** Only from its first sound, so it can't line up with a picture. */
async function decodeWhole(blob: Blob): Promise<Float32Array> {
  const decoder = new OfflineAudioContext(LUMEN_AUDIO_CHANNELS, 1, LUMEN_AUDIO_SAMPLE_RATE);
  const decoded = await toStereo(await decoder.decodeAudioData(await blob.arrayBuffer()));
  const output = new Float32Array(decoded.length * LUMEN_AUDIO_CHANNELS);
  interleave(decoded, 0, decoded.length, output, 0);
  return output;
}

/** Null when the file has no picture to line up with, or the sound can't be decoded this way. */
async function decodeTimed(blob: Blob, signal: AbortSignal): Promise<Float32Array | null> {
  signal.throwIfAborted();
  const input = new Input({ formats: ALL_FORMATS, source: new BlobSource(blob) });
  const dispose = () => input.dispose();
  signal.addEventListener("abort", dispose, { once: true });
  try {
    const video = await input.getPrimaryVideoTrack();
    const audio = video && (await input.getPrimaryAudioTrack());
    if (!audio || !(await audio.canDecode())) {
      return null;
    }

    const picture = await presentationStart(video);
    if (picture === null) {
      return null;
    }
    const resolution = await audio.getTimeResolution();
    const delay = await matroskaCodecDelay(blob, audio.id);
    const start = picture + Math.round(delay * resolution) / resolution;
    const packets = await readPackets(audio, start);
    const { output, pieces } = await decodeContiguous(audio, expectedFrames(packets));
    const padded = PADDED_CODECS.has(await audio.getCodec());
    const tolerance = Math.max(1 / resolution, JITTER_SECONDS) * LUMEN_AUDIO_SAMPLE_RATE;
    return arrangeRuns(output, placeRuns(pieces, pieceTimes(pieces, packets, padded), tolerance));
  } catch {
    signal.throwIfAborted();
    return null;
  } finally {
    signal.removeEventListener("abort", dispose);
    dispose();
  }
}

/** A packet's time and stated length, in output frames, the time counted from the start. */
export type AudioPacket = { time: number; duration: number };

async function readPackets(track: InputAudioTrack, start: number): Promise<AudioPacket[]> {
  const packets: AudioPacket[] = [];
  const sink = new EncodedPacketSink(track);
  for await (const packet of sink.packets(undefined, undefined, { metadataOnly: true })) {
    packets.push({
      time: (packet.timestamp - start) * LUMEN_AUDIO_SAMPLE_RATE,
      duration: packet.duration * LUMEN_AUDIO_SAMPLE_RATE,
    });
  }
  return packets;
}

/** Room for what the packets decode to, the last of which is under a second long. */
function expectedFrames(packets: readonly AudioPacket[]): number {
  const span = (packets.at(-1)?.time ?? 0) - (packets[0]?.time ?? 0);
  return Math.ceil(span) + LUMEN_AUDIO_SAMPLE_RATE;
}

/** What one packet decoded to, as a range of output frames. */
export type AudioPiece = { from: number; to: number };

/** Decodes the whole track end to end. Browsers differ in whether decoded times keep gaps. */
async function decodeContiguous(
  track: InputAudioTrack,
  frames: number,
): Promise<{ output: Float32Array; pieces: AudioPiece[] }> {
  const writer = new StereoWriter(frames);
  const pieces: AudioPiece[] = [];
  for await (const sample of new AudioSampleSink(track).samples()) {
    try {
      pieces.push(await writer.append(sample));
    } finally {
      sample.close();
    }
  }
  return { output: await writer.finish(), pieces };
}

/**
 * The time of each piece, from that of its packet. A decoder can swallow the first packets, so
 * packets match from the end. One that trims encoder padding makes its first piece shorter than the
 * packet, and that piece starts later by what is missing. A container may state a packet's length as
 * the time to the next, so the next piece's length bounds it. Without a match only the first piece
 * has a time.
 */
export function pieceTimes(
  pieces: readonly AudioPiece[],
  packets: readonly AudioPacket[],
  padded: boolean,
): number[] {
  const swallowed = packets.length - pieces.length;
  if (swallowed < 0 || swallowed > MAX_SWALLOWED_PACKETS) {
    return packets.slice(0, 1).map(({ time }) => time);
  }
  const matched = packets.slice(swallowed);
  const times = matched.map(({ time }) => time);
  const [first, second] = pieces;
  const [packet] = matched;
  if (padded && packet && first && second) {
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

/** Lays `runs` of `samples` out from frame 0, in place when that only drops what comes before. */
function arrangeRuns(samples: Float32Array, runs: readonly AudioRun[]): Float32Array {
  const placed = runs
    .map(({ from, to, at }) => {
      const start = Math.round(at);
      const first = Math.round(from) + Math.max(0, -start);
      return { first, end: Math.round(to), start: Math.max(0, start) };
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

type Chunk = { buffer: AudioBuffer; filled: number; margin: number };

/**
 * Converts decoded samples, one after another, to interleaved 48 kHz stereo. It works in chunks so
 * that little is held at the source's rate, each with margins that overlap its neighbours so
 * resampling leaves no seam.
 */
class StereoWriter {
  #chunk: Chunk | null = null;
  #frames = 0;
  #output: Float32Array;

  constructor(expectedFrames: number) {
    this.#output = new Float32Array(expectedFrames * LUMEN_AUDIO_CHANNELS);
  }

  async append(sample: AudioSample): Promise<AudioPiece> {
    const { numberOfChannels, numberOfFrames, sampleRate } = sample;
    const open = this.#chunk?.buffer;
    if (open && (open.sampleRate !== sampleRate || open.numberOfChannels !== numberOfChannels)) {
      await this.#flush();
    }
    this.#chunk ??= createChunk(numberOfChannels, sampleRate);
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
  return { buffer, filled: margin, margin };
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
