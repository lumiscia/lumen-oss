import type { AudioBytes } from "../audio-decode.js";
import { LumenMediaError } from "./errors.js";
import { wrapMediaInput, type MediaSourceDefaults } from "./source.js";
import type { MediaRequestInit, MediaSourceInput } from "./types.js";

/** Random access to the bytes of a media file. */
export interface ByteSource {
  readonly size: number;
  /** Reads a movie excerpt only while every range agrees with the index's resource and version. */
  readonly audio?: AudioBytes | undefined;
  /** Fires when a subsequent picture or audio request loses the original version. */
  readonly invalidated?: AbortSignal;
  /** The bytes from `start` up to but not including `end`. Reads can share storage. Never mutate or transfer the view. */
  read(start: number, end: number): Promise<Uint8Array>;
}

const MAX_READ_AHEAD_BYTES = 4 * 1024 * 1024;
const MIN_PROBE_BYTES = 64 * 1024;

/**
 * Opens `input` for reading. A URL is read in ranges when the server answers one with a valid
 * `Content-Range`, and otherwise loaded whole once. `signal` aborts the open and every later read.
 */
export async function openByteSource(
  input: MediaSourceInput,
  defaults: Pick<MediaSourceDefaults, "blobCacheBytes" | "urlCacheBytes">,
  signal: AbortSignal,
): Promise<ByteSource> {
  signal.throwIfAborted();
  const wrapped = wrapMediaInput(input);
  switch (wrapped.kind) {
    case "blob":
      return blobByteSource(
        wrapped.blob,
        wrapped.options?.maxCacheSize ?? defaults.blobCacheBytes,
        signal,
      );
    case "buffer":
      return bufferByteSource(wrapped.bytes, signal);
    case "url":
      return urlByteSource(
        wrapped.url,
        wrapped.options?.requestInit,
        defaults,
        wrapped.options?.maxCacheSize ?? defaults.urlCacheBytes,
        signal,
      );
  }
}

function bufferByteSource(source: BufferSource, signal: AbortSignal): ByteSource {
  const bytes = ArrayBuffer.isView(source)
    ? new Uint8Array(source.buffer, source.byteOffset, source.byteLength)
    : new Uint8Array(source);
  return {
    size: bytes.byteLength,
    read: async (start, end) => {
      signal.throwIfAborted();
      checkRange(start, end, bytes.byteLength);
      return bytes.subarray(start, end);
    },
  };
}

function blobByteSource(blob: Blob, cacheBytes: number, signal: AbortSignal): ByteSource {
  const source = cachedByteSource(blob.size, cacheBytes, signal, async (start, end) => {
    const bytes = new Uint8Array(await blob.slice(start, end).arrayBuffer());
    signal.throwIfAborted();
    return bytes;
  });
  return { ...source, audio: async (start, end) => blob.slice(start, end) };
}

async function urlByteSource(
  url: string | URL,
  requestInit: MediaRequestInit | undefined,
  defaults: Pick<MediaSourceDefaults, "blobCacheBytes">,
  cacheBytes: number,
  signal: AbortSignal,
): Promise<ByteSource> {
  const request = (range?: [number, number], abort = signal) => {
    const headers = new Headers(requestInit?.headers);
    if (range) {
      headers.set("Range", `bytes=${range[0]}-${range[1] - 1}`);
    }
    return fetch(url, { ...requestInit, headers, signal: abort });
  };
  const loadWhole = async (response?: Response) => {
    const whole = response ?? (await request());
    if (!whole.ok) {
      throw await loadFailed(whole);
    }
    return blobByteSource(await whole.blob(), defaults.blobCacheBytes, signal);
  };

  if (requestInit?.integrity) return loadWhole();

  const probe = await request([0, Math.max(readAheadBytes(cacheBytes), MIN_PROBE_BYTES)]);
  const probeRange = probe.status === 206 ? contentRange(probe) : null;
  if (!probeRange || probeRange.start !== 0 || probeRange.size === null) {
    // A server without ranges sends the whole file. One that can't satisfy the range holds an
    // empty file, and one whose range can't be read is asked for the whole file.
    if (probe.status === 206 || probe.status === 416) {
      await probe.body?.cancel();
      return loadWhole();
    }
    return loadWhole(probe);
  }
  const size = probeRange.size;

  const tag = probe.headers.get("ETag");
  const version = new AbortController();
  if (!probe.url || !tag || !/^"[\x21\x23-\x7e\x80-\xff]*"$/.test(tag)) version.abort();
  const readRange = async (start: number, end: number, abort = signal) => {
    const response = await request([start, end], abort);
    if (!response.ok) {
      if (response.status === 416) version.abort();
      throw await loadFailed(response);
    }
    if (response.url !== probe.url || response.headers.get("ETag") !== tag) version.abort();
    const range = response.status === 206 ? contentRange(response) : null;
    if (!range || range.start !== start || range.end !== end || range.size !== size) {
      version.abort();
      await response.body?.cancel();
      throw new LumenMediaError(
        "invalid_source",
        `media source answered bytes ${start}-${end - 1} with a different range or file size`,
      );
    }
    return response;
  };
  const probeBytes = await bodyBytes(probe, probeRange.end);
  const chunks: Chunk[] = [];
  const source = cachedByteSource(
    size,
    cacheBytes,
    signal,
    async (start, end) => bodyBytes(await readRange(start, end), end - start),
    probeBytes,
    chunks,
  );

  // Use the picture's cached prefix and suffix. A single independent miss belongs to this
  // excerpt, so cancelling it never aborts a picture read or changes picture read-ahead.
  const audio: AudioBytes = async (start, end, abort) => {
    checkRange(start, end, size);
    abort.throwIfAborted();
    const held = chunks
      .filter((c) => c.start < end && start < c.end)
      .sort((a, b) => a.start - b.start);
    const prefix: BlobPart[] = [];
    let from = start;
    for (const chunk of held) {
      if (chunk.start > from) break;
      const stop = Math.min(end, chunk.end);
      if (stop <= from) continue;
      prefix.push(await cachedPart(chunk, from, stop, abort));
      from = stop;
    }
    const suffix: BlobPart[] = [];
    let to = end;
    for (const chunk of held.reverse()) {
      if (chunk.end < to) continue;
      const begin = Math.max(from, chunk.start);
      if (begin >= to) continue;
      suffix.push(await cachedPart(chunk, begin, to, abort));
      to = begin;
    }
    if (from < to) {
      const response = await readRange(from, to, AbortSignal.any([signal, abort]));
      if (!version.signal.aborted) prefix.push(await response.blob());
      else await response.body?.cancel();
    }
    abort.throwIfAborted();
    if (version.signal.aborted)
      throw new LumenMediaError("invalid_source", "media source changed while it was read");
    const blob = new Blob([...prefix, ...suffix.reverse()]);
    if (blob.size !== end - start)
      throw new LumenMediaError("invalid_source", "incomplete audio range");
    return blob;
  };
  return {
    ...source,
    invalidated: version.signal,
    get audio() {
      return !version.signal.aborted && !signal.aborted ? audio : undefined;
    },
  };
}

async function loadFailed(response: Response): Promise<LumenMediaError> {
  await response.body?.cancel();
  return new LumenMediaError(
    "invalid_source",
    `failed to load media source: ${response.status} ${response.statusText}`,
  );
}

interface ContentRange {
  start: number;
  /** Exclusive. */
  end: number;
  size: number | null;
}

function contentRange(response: Response): ContentRange | null {
  const match = /^bytes (\d+)-(\d+)\/(\d+|\*)$/i.exec(
    response.headers.get("Content-Range")?.trim() ?? "",
  );
  if (!match) {
    return null;
  }
  const start = Number(match[1]);
  const end = Number(match[2]) + 1;
  const size = match[3] === "*" ? null : Number(match[3]);
  if (
    !Number.isSafeInteger(start) ||
    !Number.isSafeInteger(end) ||
    end <= start ||
    (size !== null && (!Number.isSafeInteger(size) || end > size))
  ) {
    return null;
  }
  return { start, end, size };
}

async function bodyBytes(response: Response, length: number): Promise<Uint8Array> {
  const bytes = new Uint8Array(await response.arrayBuffer());
  if (bytes.byteLength !== length) {
    throw new LumenMediaError(
      "invalid_source",
      `media source sent ${bytes.byteLength} bytes for a range of ${length}`,
    );
  }
  return bytes;
}

interface Chunk {
  start: number;
  end: number;
  bytes: Promise<Uint8Array>;
}

/** Stop waiting for a shared picture read without cancelling that read. */
async function cachedPart(chunk: Chunk, start: number, end: number, signal: AbortSignal) {
  signal.throwIfAborted();
  let cancel!: () => void;
  const stopped = new Promise<never>((_, reject) => {
    cancel = () => reject(signal.reason);
    signal.addEventListener("abort", cancel, { once: true });
  });
  try {
    const bytes = await Promise.race([chunk.bytes, stopped]);
    return bytes.slice(start - chunk.start, end - chunk.start);
  } finally {
    signal.removeEventListener("abort", cancel);
  }
}

function readAheadBytes(cacheBytes: number): number {
  return Math.min(Math.floor(Math.max(cacheBytes, 0) / 4), MAX_READ_AHEAD_BYTES);
}

/**
 * Reads through `load`, reading ahead of each miss so sequential reads share one load. Loaded
 * chunks are kept, least recently used first out, while they fit in `cacheBytes`.
 */
function cachedByteSource(
  size: number,
  cacheBytes: number,
  signal: AbortSignal,
  load: (start: number, end: number) => Promise<Uint8Array>,
  first?: Uint8Array,
  chunks: Chunk[] = [],
): ByteSource {
  if (!Number.isSafeInteger(cacheBytes) || cacheBytes < 0)
    throw new RangeError("Invalid media cache size");
  const readAhead = readAheadBytes(cacheBytes);
  let cached = 0;

  const remove = (chunk: Chunk) => {
    const index = chunks.indexOf(chunk);
    if (index >= 0) {
      chunks.splice(index, 1);
      cached -= chunk.end - chunk.start;
    }
  };
  const add = (chunk: Chunk) => {
    if (chunk.end - chunk.start > cacheBytes) {
      return;
    }
    chunks.push(chunk);
    cached += chunk.end - chunk.start;
    while (cached > cacheBytes) {
      remove(chunks[0]!);
    }
    chunk.bytes.catch(() => remove(chunk));
  };
  const chunkAt = (position: number, end: number): Chunk => {
    const hit = chunks.find((chunk) => chunk.start <= position && position < chunk.end);
    if (hit) {
      chunks.splice(chunks.indexOf(hit), 1);
      chunks.push(hit);
      return hit;
    }
    const stop = Math.min(size, Math.max(end, position + readAhead));
    const chunk = { start: position, end: stop, bytes: load(position, stop) };
    add(chunk);
    return chunk;
  };

  if (first) {
    add({ start: 0, end: first.byteLength, bytes: Promise.resolve(first) });
  }

  return {
    size,
    read: async (start, end) => {
      checkRange(start, end, size);
      signal.throwIfAborted();
      const parts: Uint8Array[] = [];
      for (let position = start; position < end;) {
        const chunk = chunkAt(position, end);
        const stop = Math.min(end, chunk.end);
        parts.push((await chunk.bytes).subarray(position - chunk.start, stop - chunk.start));
        position = stop;
      }
      if (parts.length === 1) {
        return parts[0]!;
      }
      const bytes = new Uint8Array(end - start);
      let offset = 0;
      for (const part of parts) {
        bytes.set(part, offset);
        offset += part.byteLength;
      }
      return bytes;
    },
  };
}

function checkRange(start: number, end: number, size: number): void {
  if (
    !Number.isInteger(start) ||
    !Number.isInteger(end) ||
    start < 0 ||
    start > end ||
    end > size
  ) {
    throw new RangeError(`byte range ${start}-${end} is outside a file of ${size} bytes`);
  }
}
