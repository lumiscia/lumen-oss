import type { AudioIndex } from "../audio-decode.js";
import { LumenMediaError } from "./errors.js";
import { openByteSource, type ByteSource } from "./byte-source.js";
import {
  DEFAULT_BLOB_CACHE_BYTES,
  DEFAULT_URL_CACHE_BYTES,
  type MediaSourceDefaults,
} from "./source.js";
import type { MediaSourceInput } from "./types.js";

/** Media services supplied by the host, shared by the 2D and full runtimes. */
export type IndexerConstructor = new (size: number) => {
  position(): number;
  needed(): number;
  feed(bytes: Uint8Array): boolean;
  finish(): MediaIndex;
  free(): void;
};

export interface MediaIndex {
  width(): number;
  height(): number;
  /** The size before rotation, after the container's pixel aspect ratio. */
  displayWidth(): number;
  displayHeight(): number;
  rotation(): number;
  /** Container colour tags as WebCodecs values, or undefined where the container has none. */
  colorPrimaries(): string | undefined;
  colorTransfer(): string | undefined;
  colorMatrix(): string | undefined;
  fullRange(): boolean | undefined;
  fps(): number;
  frames(): number;
  alpha(): boolean;
  hasAudio(): boolean;
  unsupportedAudio(): string | undefined;
  audioStart(): number;
  channels(): number;
  sampleRate(): number;
  codec(audio: boolean): string;
  config(audio: boolean): Uint8Array;
  duration(audio: boolean): number;
  packetCount(audio: boolean): number;
  writeBatch(audio: boolean, first: number, count: number): Float64Array;
  previousSync(before: number): number | undefined;
  seekFrame(frame: number): Uint32Array | undefined;
  seekFrameAtRate(frame: number, fps: number): Uint32Array | undefined;
  free(): void;
}

interface IndexedMedia {
  index: MediaIndex;
  source: ByteSource;
  format: "mp4" | "webm";
}

/** The caller owns the returned index. Compressed packets stay in the byte source. */
export async function openIndexedMedia(
  input: MediaSourceInput,
  defaults: MediaSourceDefaults,
  signal: AbortSignal,
): Promise<IndexedMedia> {
  const Indexer = defaults.MediaIndexer;
  if (!Indexer) throw new Error("Video requires a Lumen WASM build with a media indexer.");
  const source = await openByteSource(input, defaults, signal);
  const reader = new Indexer(source.size);
  let consumed = false;
  try {
    for (;;) {
      const start = reader.position();
      const end = Math.min(source.size, start + Math.max(reader.needed(), 64 * 1024));
      const bytes = await source.read(start, end);
      signal.throwIfAborted();
      if (reader.feed(bytes)) break;
    }
    // wasm-bindgen consumes the reader even when finish throws.
    consumed = true;
    const index = reader.finish();
    return { source, index, format: index.codec(false).startsWith("vp09") ? "webm" : "mp4" };
  } catch (error) {
    if (error instanceof Error && error.message.startsWith("unsupported media:")) {
      throw new LumenMediaError("unsupported_container", error.message, { cause: error });
    }
    if (error instanceof Error && error.message === "the file holds sound and no video track") {
      throw new LumenMediaError("no_video_track", error.message, { cause: error, found: "audio" });
    }
    if (
      error instanceof Error &&
      error.message === "invalid media container: missing video track"
    ) {
      throw new LumenMediaError("no_video_track", error.message, { cause: error });
    }
    throw error;
  } finally {
    if (!consumed) reader.free();
  }
}

/** Standalone audio uses Web Audio. For movies, keep all packet times relative to the picture. */
export async function probeAudio(
  blob: Blob,
  MediaIndexer: IndexerConstructor | undefined,
  signal: AbortSignal,
): Promise<AudioIndex | null> {
  const header = new DataView(await blob.slice(0, 8).arrayBuffer());
  signal.throwIfAborted();
  if (header.byteLength < 8) return null;
  // A movie can begin with any top-level ISO box, including free space before ftyp.
  const size = header.getUint32(0);
  const isoBox =
    (size === 0 || size === 1 || (size >= 8 && size <= blob.size)) &&
    new Uint8Array(header.buffer, 4, 4).every((byte) => byte >= 32 && byte <= 126);
  if (size !== 0x1a45dfa3 && !isoBox) return null;
  const defaults = {
    MediaIndexer,
    blobCacheBytes: DEFAULT_BLOB_CACHE_BYTES,
    urlCacheBytes: DEFAULT_URL_CACHE_BYTES,
  };
  const media = await openIndexedMedia(blob, defaults, signal).catch((error: unknown) => {
    if (error instanceof LumenMediaError && error.code === "no_video_track") return null;
    throw error;
  });
  if (!media) return null;
  try {
    return audioIndexOf(media.index);
  } finally {
    media.index.free();
  }
}

/**
 * The sound of an indexed movie, with every packet time relative to its picture. A sound track the
 * index left out is `track_not_decodable`, though the picture still plays.
 */
export function audioIndexOf(index: MediaIndex): AudioIndex {
  if (!index.hasAudio()) {
    const reason = index.unsupportedAudio();
    if (reason) {
      throw new LumenMediaError("track_not_decodable", `unsupported audio track: ${reason}`, {
        found: "video",
      });
    }
    throw new LumenMediaError("no_audio_track", "the file has no audio track", { found: "video" });
  }
  return {
    channels: index.channels(),
    codec: index.codec(true),
    config: index.config(true).slice(),
    start: index.audioStart(),
    duration: index.duration(true),
    packets: index.writeBatch(true, 0, index.packetCount(true)),
    sampleRate: index.sampleRate(),
  };
}
