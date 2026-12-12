import type { AssetRef, Media } from "@lumiscia/lumen-types";

import { LumenError } from "./errors.js";
import type {
  FailedAssetUpload,
  UploadedAsset,
  UploadAssetFile,
  UploadMediaOptions,
} from "./types.js";

export const defaultAssetConcurrency = 4;

/** A batch finished with failures. Reuse successful uploads and retry only the failed keys. */
export class AssetUploadError extends LumenError {
  constructor(
    readonly uploaded: Readonly<Record<string, UploadedAsset>>,
    readonly failed: Readonly<Record<string, FailedAssetUpload>>,
  ) {
    super("asset_upload_failed", `Upload failed for ${Object.keys(failed).join(", ")}.`);
    this.name = "AssetUploadError";
  }
}

/** `uploadMedia`'s options for an asset's file, given as a bare body or with options. */
export function uploadOptionsOf(
  file: UploadAssetFile,
  signal: AbortSignal | undefined,
): UploadMediaOptions {
  const isBody =
    file instanceof Blob ||
    file instanceof ReadableStream ||
    file instanceof ArrayBuffer ||
    ArrayBuffer.isView(file);
  const options = isBody ? { body: file } : file;
  return signal === undefined ? options : { ...options, signal };
}

/**
 * Whether media is ready to use as `ref`: `true` once validated as its kind, `false` while the host
 * is still checking it. Throws when the host rejected it or validated it as another kind.
 */
export function isReadyAs(media: Media, ref: AssetRef): media is UploadedAsset {
  if (media.status === "rejected") {
    throw new LumenError(
      "media_rejected",
      `Asset "${ref.name}" was rejected${media.rejectionReason ? `: ${media.rejectionReason}` : "."}`,
    );
  }
  if (media.status !== "validated") {
    return false;
  }
  if (media.kind !== ref.kind) {
    throw new LumenError(
      "asset_kind_mismatch",
      `Asset "${ref.name}" is declared as ${ref.kind}, but the upload is ${media.kind}.`,
    );
  }
  return true;
}

/** Runs `task` on each item, at most `concurrency` at once. `task` must not reject. */
export async function eachBounded<T>(
  items: readonly T[],
  concurrency: number,
  task: (item: T) => Promise<void>,
): Promise<void> {
  let next = 0;
  const worker = async () => {
    while (next < items.length) {
      await task(items[next++] as T);
    }
  };
  await Promise.all(Array.from({ length: Math.min(concurrency, items.length) }, worker));
}
