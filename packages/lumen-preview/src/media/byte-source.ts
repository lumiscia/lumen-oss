import { LumenMediaError } from "./errors.js";
import { wrapMediaInput, type MediaSourceDefaults } from "./source.js";
import type { MediaRequestInit, MediaSourceInput } from "./types.js";

/** Random access to the bytes of a media file. */
export interface ByteSource {
  readonly size: number;
  /**
   * Whether every read is of one version of the file: bytes held whole, or ranges each answered
   * with the strong `ETag` of the first.
   */
  readonly stable: boolean;
  /**
   * The bytes from `start` up to but not including `end`, and ahead of them on a miss unless
   * `exact`. Reads can share storage. Never mutate or transfer the view.
   */
  read(start: number, end: number, exact?: boolean): Promise<Uint8Array>;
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
    stable: true,
    read: async (start, end) => {
      signal.throwIfAborted();
      checkRange(start, end, bytes.byteLength);
      return bytes.subarray(start, end);
    },
  };
}

function blobByteSource(blob: Blob, cacheBytes: number, signal: AbortSignal): ByteSource {
  return cachedByteSource(blob.size, cacheBytes, signal, true, async (start, end) => {
    const bytes = new Uint8Array(await blob.slice(start, end).arrayBuffer());
    signal.throwIfAborted();
    return bytes;
  });
}

async function urlByteSource(
  url: string | URL,
  requestInit: MediaRequestInit | undefined,
  defaults: Pick<MediaSourceDefaults, "blobCacheBytes">,
  cacheBytes: number,
  signal: AbortSignal,
): Promise<ByteSource> {
  const request = (range?: [number, number]) => {
    const headers = new Headers(requestInit?.headers);
    if (range) {
      headers.set("Range", `bytes=${range[0]}-${range[1] - 1}`);
    }
    return fetch(url, { ...requestInit, headers, signal });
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
  const validator = strongValidator(probe);

  const readRange = async (start: number, end: number) => {
    const response = await request([start, end]);
    if (!response.ok) {
      throw await loadFailed(response);
    }
    const range = response.status === 206 ? contentRange(response) : null;
    if (!range || range.start !== start || range.end !== end || range.size !== size) {
      await response.body?.cancel();
      throw new LumenMediaError(
        "invalid_source",
        `media source answered bytes ${start}-${end - 1} with a different range or file size`,
      );
    }
    if (validator !== null && strongValidator(response) !== validator) {
      await response.body?.cancel();
      throw new LumenMediaError(
        "invalid_source",
        `media source changed while it was read: bytes ${start}-${end - 1} came from another version`,
      );
    }
    return bodyBytes(response, end - start);
  };
  const probeBytes = await bodyBytes(probe, probeRange.end);
  return cachedByteSource(size, cacheBytes, signal, validator !== null, readRange, probeBytes);
}

/**
 * The response's `ETag` when it is strong, which names these exact bytes. A cross-origin server
 * must expose it for the preview to see it.
 */
function strongValidator(response: Response): string | null {
  const tag = response.headers.get("ETag")?.trim() ?? "";
  return /^"[^"]*"$/.test(tag) ? tag : null;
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
  stable: boolean,
  load: (start: number, end: number) => Promise<Uint8Array>,
  first?: Uint8Array,
): ByteSource {
  if (!Number.isSafeInteger(cacheBytes) || cacheBytes < 0)
    throw new RangeError("Invalid media cache size");
  const readAhead = readAheadBytes(cacheBytes);
  const chunks: Chunk[] = [];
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
  const chunkAt = (position: number, end: number, exact: boolean): Chunk => {
    const hit = chunks.find((chunk) => chunk.start <= position && position < chunk.end);
    if (hit) {
      chunks.splice(chunks.indexOf(hit), 1);
      chunks.push(hit);
      return hit;
    }
    // A miss stops where the next held chunk starts, so no byte is loaded twice while held.
    const held = chunks.filter((chunk) => chunk.start > position).map((chunk) => chunk.start);
    const stop = Math.min(size, ...held, exact ? end : Math.max(end, position + readAhead));
    const chunk = { start: position, end: stop, bytes: load(position, stop) };
    add(chunk);
    return chunk;
  };

  if (first) {
    add({ start: 0, end: first.byteLength, bytes: Promise.resolve(first) });
  }

  return {
    size,
    stable,
    read: async (start, end, exact = false) => {
      checkRange(start, end, size);
      signal.throwIfAborted();
      const parts: Uint8Array[] = [];
      for (let position = start; position < end;) {
        const chunk = chunkAt(position, end, exact);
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
