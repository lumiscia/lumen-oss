import {
  BlobSource,
  BufferSource as MediabunnyBufferSource,
  UrlSource,
  type BlobSourceOptions,
  type Source,
  type UrlSourceOptions,
} from "mediabunny";

import { toUint8Array } from "./buffer.js";
import { LumenMediaError } from "./errors.js";
import { isBlob, isBufferSource, isUrlLike, type MediaSourceDefaults } from "./source.js";
import type { MediaSourceInput } from "./types.js";

export function createInputSource(
  input: MediaSourceInput,
  defaults: Pick<MediaSourceDefaults, "blobCacheBytes" | "urlCacheBytes">,
): Source {
  if (isUrlLike(input)) {
    return createUrlSource(input, { maxCacheSize: defaults.urlCacheBytes });
  }

  if (isBlob(input)) {
    return createBlobSource(input, { maxCacheSize: defaults.blobCacheBytes });
  }

  if (isBufferSource(input)) {
    return new MediabunnyBufferSource(toUint8Array(input));
  }

  if (!input || typeof input !== "object" || !("kind" in input)) {
    throw new LumenMediaError("invalid_source", "media source input is invalid");
  }

  switch (input.kind) {
    case "blob":
      return createBlobSource(input.blob, {
        maxCacheSize: defaults.blobCacheBytes,
        ...input.options,
      });
    case "buffer":
      return new MediabunnyBufferSource(toUint8Array(input.bytes));
    case "url":
      return createUrlSource(input.url, {
        maxCacheSize: defaults.urlCacheBytes,
        ...input.options,
      });
    default:
      throw new LumenMediaError("invalid_source", "media source kind is unsupported");
  }
}

function createBlobSource(blob: Blob, options: BlobSourceOptions): BlobSource {
  return new BlobSource(blob, options);
}

function createUrlSource(url: string | URL | Request, options: UrlSourceOptions): UrlSource {
  return new UrlSource(url, options);
}
