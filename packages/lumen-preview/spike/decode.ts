import { Index, audio_adjustment } from "./generated/browser.js";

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
  alpha: boolean,
  frame?: number,
  keep?: VideoFrame[],
) {
  const [key, target] =
    frame === undefined ? ([0, index.count(false) - 1] as const) : index.seek(frame);
  const timestamps: number[] = [];
  const expected: number[] = [];
  let error: DOMException | undefined;
  const decoder = new VideoDecoder({
    output(picture) {
      if (keep && keep.length < 4) keep.push(picture.clone());
      timestamps.push(picture.timestamp);
      picture.close();
    },
    error(e) {
      error = e;
    },
  });
  try {
    decoder.configure(config);
    for (const packet of packets(index, file, alpha ? "alpha" : "video", key!, target! + 1)) {
      expected.push(packet.timestamp);
      decoder.decode(new EncodedVideoChunk(packet));
      if (decoder.decodeQueueSize >= 12) await throttle(decoder);
    }
    await decoder.flush();
    const wanted = expected.at(-1)!;
    expected.sort((a, b) => a - b);
    if (
      !timestamps.includes(wanted) ||
      timestamps.length !== expected.length ||
      expected.some((pts, i) => pts !== timestamps[i])
    )
      throw Error("Unexpected presentation timestamps for " + (frame ?? "sequential decode"));
    return timestamps.length;
  } catch (e) {
    throw error ?? e;
  } finally {
    if (decoder.state !== "closed") decoder.close();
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
