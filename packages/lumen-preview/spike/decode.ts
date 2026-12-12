import { Index, WebmSeek, audio_adjustment } from "./generated/browser.js";

type Bytes = Uint8Array<ArrayBuffer>;

// Skip mdat in JS so even a tail moov only copies metadata into linear memory.
export function movieBox(file: Bytes): Bytes {
  const view = new DataView(file.buffer, file.byteOffset, file.byteLength);
  for (let at = 0; at + 8 <= file.length;) {
    const size = view.getUint32(at);
    const header = size === 1 ? 16 : 8;
    const bytes = size === 1 ? Number(view.getBigUint64(at + 8)) : size || file.length - at;
    if (bytes < header || bytes > file.length - at) throw Error("Invalid MP4 box");
    if (view.getUint32(at + 4) === 0x6d6f6f76) return file.subarray(at + header, at + bytes);
    at += bytes;
  }
  throw Error("Missing moov");
}

const stride = 7;
function* packets(
  index: Index,
  file: Bytes,
  kind: "video" | "audio" | "alpha",
  first: number,
  end: number,
) {
  for (let i = first; i < end; i += 32) {
    const batch = index.batch(kind === "audio", i, Math.min(32, end - i));
    yield* unpack(batch, file, kind);
  }
}

function* unpack(batch: Float64Array, file: Bytes, kind: "video" | "audio" | "alpha") {
  for (let j = 0; j < batch.length; j += stride) {
    const offset = kind === "alpha" ? j + 5 : j;
    const data = file.subarray(batch[offset]!, batch[offset + 1]!);
    if (!data.length) throw Error("Missing " + kind + " packet");
    yield {
      data,
      timestamp: batch[j + 2]!,
      duration: batch[j + 3]!,
      type: batch[j + 4] ? ("key" as const) : ("delta" as const),
    };
  }
}

export async function videoConfig(index: Index) {
  const description = index.config(false);
  const config: VideoDecoderConfig = {
    codec: index.codec(false),
    codedWidth: index.width(),
    codedHeight: index.height(),
    ...(description.length ? { description } : {}),
  };
  if (
    typeof VideoDecoder === "undefined" ||
    !(await VideoDecoder.isConfigSupported(config)).supported
  )
    throw Error("No VideoDecoder for " + config.codec);
  return config;
}

async function throttle(decoder: VideoDecoder | AudioDecoder) {
  await new Promise<void>((resolve) =>
    decoder.addEventListener("dequeue", () => resolve(), { once: true }),
  );
}

export async function video(
  index: Index,
  file: Bytes,
  config: VideoDecoderConfig,
  options: {
    alpha?: boolean;
    frame?: number;
    keep?: VideoFrame[];
    draw?: (frame: VideoFrame) => Promise<void>;
  } = {},
) {
  const { alpha, frame, keep, draw } = options;
  const [key, target] =
    frame === undefined ? ([0, index.count(false) - 1] as const) : index.seek(frame);
  return decode(
    config,
    packets(index, file, alpha ? "alpha" : "video", key!, target! + 1),
    keep,
    draw,
  );
}

async function decode(
  config: VideoDecoderConfig,
  chunks: Iterable<EncodedVideoChunkInit>,
  keep?: VideoFrame[],
  draw?: (frame: VideoFrame) => Promise<void>,
) {
  let drain = Promise.resolve();
  let pending = 0;
  let drawError: unknown;
  const timestamps: number[] = [];
  const expected: number[] = [];
  let error: DOMException | undefined;
  const decoder = new VideoDecoder({
    output(picture) {
      if (keep && keep.length < 4) keep.push(picture.clone());
      timestamps.push(picture.timestamp);
      if (!draw) {
        picture.close();
        return;
      }
      // Serialize writes to shared staging textures and release every borrowed frame.
      pending++;
      drain = drain.then(async () => {
        try {
          if (!drawError) await draw(picture);
        } catch (e) {
          drawError = e;
        } finally {
          picture.close();
          pending--;
        }
      });
    },
    error(e) {
      error = e;
    },
  });
  try {
    decoder.configure(config);
    for (const packet of chunks) {
      if (pending >= 4) await drain;
      if (drawError) throw drawError;
      expected.push(packet.timestamp);
      decoder.decode(new EncodedVideoChunk(packet));
      if (decoder.decodeQueueSize >= 12) await throttle(decoder);
    }
    await decoder.flush();
    await drain;
    if (drawError) throw drawError;
    const wanted = expected.at(-1)!;
    expected.sort((a, b) => a - b);
    if (
      !timestamps.includes(wanted) ||
      timestamps.length !== expected.length ||
      expected.some((pts, i) => pts !== timestamps[i])
    )
      throw Error("Unexpected presentation timestamps");
    return timestamps.length;
  } catch (e) {
    throw error ?? e;
  } finally {
    if (decoder.state !== "closed") decoder.close();
    await drain;
  }
}

export async function audio(index: Index, file: Bytes) {
  if (!index.channels()) return "No audio";
  const codec = index.codec(true);
  const rate = index.rate();
  if (rate !== 48000) throw Error("Spike requires 48 kHz audio");
  // Raw Opus packets keep the pre-skip in the track clock. AAC needs AudioSpecificConfig.
  const config: AudioDecoderConfig = {
    codec,
    sampleRate: rate,
    numberOfChannels: index.channels(),
    ...(codec === "opus" ? {} : { description: index.config(true) }),
  };
  if (
    typeof AudioDecoder === "undefined" ||
    !(await AudioDecoder.isConfigSupported(config)).supported
  )
    throw Error("No AudioDecoder for " + codec);
  const output = new Float32Array(Math.round((index.duration(true) * rate) / 1e6));
  let cursor: number | undefined;
  let error: DOMException | undefined;
  let written = 0;
  const decoder = new AudioDecoder({
    output(data) {
      try {
        const start = Math.round((data.timestamp * rate) / 1e6);
        cursor = cursor === undefined ? start : cursor + audio_adjustment(start, cursor);
        const skip = Math.max(0, -cursor, written - cursor);
        const count = Math.min(data.numberOfFrames - skip, output.length - cursor - skip);
        if (count > 0) {
          data.copyTo(output.subarray(cursor + skip, cursor + skip + count), {
            planeIndex: 0,
            format: "f32-planar",
            frameOffset: skip,
            frameCount: count,
          });
          written = cursor + skip + count;
        }
        cursor += data.numberOfFrames;
      } finally {
        data.close();
      }
    },
    error(e) {
      error = e;
    },
  });
  try {
    decoder.configure(config);
    for (const packet of packets(index, file, "audio", 0, index.count(true))) {
      decoder.decode(new EncodedAudioChunk(packet));
      if (decoder.decodeQueueSize >= 12) await throttle(decoder);
    }
    await decoder.flush();
    const rms = Math.sqrt(output.reduce((sum, n) => sum + n * n, 0) / output.length);
    return { codec, written, samples: output.length, rms: +rms.toFixed(4) };
  } catch (e) {
    throw error ?? e;
  } finally {
    if (decoder.state !== "closed") decoder.close();
  }
}

// The source can be a byte view or a worker reading slices of a local Blob.
export function seekWebm(
  size: number,
  read: (start: number, end: number) => Bytes,
  frame: number,
  readAhead = false,
) {
  let bytes = 0,
    reads = 0;
  function range(offset: number, length: number) {
    const data = read(offset, Math.min(size, offset + length));
    bytes += data.length;
    reads++;
    return data;
  }
  const seek = new WebmSeek(range(0, 4096), size);
  function element(offset: number, bound: number, limit: number) {
    const hint = bound - offset;
    const data = range(offset, readAhead && hint >= 12 && hint <= limit ? hint : 12);
    const length = seek.extent(offset, data.subarray(0, 12));
    return data.length >= length ? data.subarray(0, length) : range(offset, length);
  }
  try {
    seek.load_cues(element(seek.cues_offset(), size, 64 * 1024));
    const indexBytes = bytes;
    const cluster = element(seek.cluster_offset(frame), seek.cluster_bound(frame), 1024 * 1024);
    const batch = seek.window(frame, cluster);
    const config: VideoDecoderConfig = {
      codec: seek.codec(),
      codedWidth: seek.width(),
      codedHeight: seek.height(),
    };
    return { indexBytes, bytes, reads, config, cluster, batch };
  } finally {
    seek.free();
  }
}

export async function decodeWindow(window: ReturnType<typeof seekWebm>) {
  const { batch, cluster, config } = window;
  const count = await decode(config, unpack(batch, cluster, "video"));
  if (batch[6]) await decode(config, unpack(batch, cluster, "alpha"));
  return { count, pts: batch[batch.length - stride + 2] };
}
