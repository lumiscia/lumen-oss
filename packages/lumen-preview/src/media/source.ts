import { toUint8Array } from "./buffer.js";
import { LumenMediaError } from "./errors.js";
import type {
  BlobMediaSourceInput,
  BufferMediaSourceInput,
  MediaSourceInput,
  UrlMediaSourceInput,
} from "./types.js";

export const DEFAULT_BLOB_CACHE_BYTES = 8 * 1024 * 1024;
export const DEFAULT_URL_CACHE_BYTES = 64 * 1024 * 1024;

export interface MediaSourceDefaults {
  MediaIndexer?: import("./indexed-media.js").IndexerConstructor | undefined;
  blobCacheBytes: number;
  urlCacheBytes: number;
}

export function isBlob(value: unknown): value is Blob {
  return typeof Blob !== "undefined" && value instanceof Blob;
}

/** The blob an input is, whose bytes can't change. Other inputs read bytes by address or copy. */
export function inputBlob(input: MediaSourceInput): Blob | undefined {
  if (isBlob(input)) return input;
  return typeof input === "object" && "kind" in input && input.kind === "blob"
    ? input.blob
    : undefined;
}

export function isUrlLike(value: unknown): value is string | URL {
  return typeof value === "string" || value instanceof URL;
}

export function isBufferSource(value: unknown): value is BufferSource {
  return value instanceof ArrayBuffer || ArrayBuffer.isView(value);
}

/** `input` as the `kind` wrapper it stands for, which every reader of its bytes switches on. */
export function wrapMediaInput(
  input: MediaSourceInput,
): BlobMediaSourceInput | BufferMediaSourceInput | UrlMediaSourceInput {
  if (isBlob(input)) {
    return { kind: "blob", blob: input };
  }
  if (isBufferSource(input)) {
    return { kind: "buffer", bytes: input };
  }
  if (isUrlLike(input)) {
    return { kind: "url", url: input };
  }
  if (!input || typeof input !== "object" || !("kind" in input)) {
    throw new LumenMediaError("invalid_source", "media source input is invalid");
  }
  switch (input.kind) {
    case "blob":
    case "buffer":
    case "url":
      return input;
    default:
      throw new LumenMediaError("invalid_source", "media source kind is unsupported");
  }
}

export async function sourceInputToBlob(
  input: MediaSourceInput,
  signal?: AbortSignal,
): Promise<Blob> {
  const wrapped = wrapMediaInput(input);
  switch (wrapped.kind) {
    case "blob":
      return wrapped.blob;
    case "buffer":
      return bytesToBlob(toUint8Array(wrapped.bytes));
    case "url":
      return fetchBlob(wrapped.url, wrapped.options?.requestInit, signal);
  }
}

/**
 * Whether two inputs read the same bytes. URLs compare by address and the `kind` wrappers by what
 * they wrap and the value of their options, so a recreated wrapper doesn't reload.
 */
export function sameMediaInput(left: MediaSourceInput, right: MediaSourceInput): boolean {
  const [leftPayload, leftOptions] = mediaInputIdentity(left);
  const [rightPayload, rightOptions] = mediaInputIdentity(right);
  // Options hold only numbers, strings and header lists.
  return (
    leftPayload === rightPayload && JSON.stringify(leftOptions) === JSON.stringify(rightOptions)
  );
}

function mediaInputIdentity(input: MediaSourceInput): [payload: unknown, options?: unknown] {
  if (input instanceof URL) {
    return [input.href];
  }
  if (typeof input !== "object" || !("kind" in input)) {
    return [input];
  }
  switch (input.kind) {
    case "blob":
      return [input.blob, input.options];
    case "buffer":
      return [input.bytes];
    case "url":
      return [input.url instanceof URL ? input.url.href : input.url, input.options];
  }
}

export async function fetchBlob(
  source: string | URL,
  requestInit?: RequestInit,
  signal?: AbortSignal,
): Promise<Blob> {
  // A signal passed to `fetch` replaces the one in `requestInit`.
  const signals = [signal, requestInit?.signal];
  const aborts = signals.filter((entry): entry is AbortSignal => entry != null);
  const response = await fetch(
    source,
    aborts.length > 0 ? { ...requestInit, signal: AbortSignal.any(aborts) } : requestInit,
  );
  if (!response.ok) {
    throw new LumenMediaError(
      "invalid_source",
      `failed to load media source: ${response.status} ${response.statusText}`,
    );
  }

  return response.blob();
}

function bytesToBlob(bytes: Uint8Array): Blob {
  const buffer = new ArrayBuffer(bytes.byteLength);
  new Uint8Array(buffer).set(bytes);
  return new Blob([buffer]);
}
