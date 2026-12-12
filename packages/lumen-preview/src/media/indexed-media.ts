import type { AudioIndex } from "../audio-decode.js";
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
  rotation(): number;
  fps(): number;
  frames(): number;
  alpha(): boolean;
  hasAudio(): boolean;
  channels(): number;
  sampleRate(): number;
  codec(audio: boolean): string;
  config(audio: boolean): Uint8Array;
  duration(audio: boolean): number;
  packetCount(audio: boolean): number;
  writeBatch(audio: boolean, first: number, count: number): Float64Array;
  seekFrame(frame: number): Uint32Array | undefined;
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
  if (
    header.byteLength < 8 ||
    (header.getUint32(0) !== 0x1a45dfa3 && header.getUint32(4) !== 0x66747970)
  ) {
    return null;
  }
  const defaults = {
    MediaIndexer,
    blobCacheBytes: DEFAULT_BLOB_CACHE_BYTES,
    urlCacheBytes: DEFAULT_URL_CACHE_BYTES,
  };
  const media = await openIndexedMedia(blob, defaults, signal).catch((error: unknown) => {
    if (error instanceof Error && error.message.includes("missing video track")) return null;
    throw error;
  });
  if (!media) return null;
  const { index } = media;
  try {
    if (!index.hasAudio()) throw new Error("This video has no audio track.");
    return {
      channels: index.channels(),
      codec: index.codec(true),
      config: index.config(true).slice(),
      duration: index.duration(true),
      packets: index.writeBatch(true, 0, index.packetCount(true)),
      sampleRate: index.sampleRate(),
    };
  } finally {
    index.free();
  }
}
