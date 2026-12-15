import { apiOperations } from "@lumiscia/lumen-types";
import type {
  ApiOperationId,
  AssetRef,
  CheckReport,
  CompositionSource,
  DeclaredAssetName,
  LumenComposition,
  Media,
} from "@lumiscia/lumen-types";

import {
  AssetUploadError,
  defaultAssetConcurrency,
  eachBounded,
  isReadyAs,
  uploadOptionsOf,
} from "./assets.js";
import { LumenError, errorFromResponse, isRecord, readDiagnostics } from "./errors.js";
import {
  parseMedia,
  parsePart,
  parseUploadId,
  parseUploadTarget,
  parseUploadTargets,
  type UploadTarget,
} from "./media.js";
import { isTerminal, parseRender, renderError, resolveUrl } from "./render.js";
import { watchRender, type SocketUpdate } from "./socket.js";
import type {
  AssetRefSet,
  CheckOptions,
  CreateUrlMediaOptions,
  FailedAssetUpload,
  LumenOptions,
  OptionsArgument,
  Render,
  RenderAssetBindings,
  RenderOptions,
  RenderStatus,
  SucceededRender,
  UploadAssetFile,
  UploadAssetFiles,
  UploadAssetsOptions,
  UploadAssetsProgress,
  UploadAssetsResult,
  UploadableAssetKey,
  UploadedAsset,
  UploadMediaOptions,
  WaitForRenderOptions,
} from "./types.js";
import { contentTypeOf, partsOf, singleRequestLimitBytes, sizeOf } from "./upload.js";

const defaultBaseUrl = "https://api.lumiscia.com/v1";

/** The longest one socket is held open before the render is read again. */
const socketSessionMs = 60_000;
/** Sockets are opened at least this far apart, and the gap doubles up to the maximum while they end early. */
const minSocketGapMs = 5_000;
const maxSocketGapMs = 30_000;
/** A wait gives up when reads have failed with server or network errors for this long. */
const giveUpAfterMs = 10 * 60_000;
const maxBackoffMs = 30_000;
const maxRateLimitBackoffMs = 60_000;
/**
 * An upload sends each request that creates media, single-request content and multipart part this
 * many times before giving up on it.
 */
const maxUploadAttempts = 3;
const uploadRetryBaseMs = 500;
/** The most media one `createMediaBatch` request creates. */
const maxMediaBatch = 50;
/** Media is read again this long after an upload while the host checks it, doubling to the maximum. */
const readyPollBaseMs = 250;
const maxReadyPollMs = 5_000;
/** Waiting for media to be checked gives up after this many server or network errors in a row. */
const maxReadyPollFailures = 5;
/** Spreads waits that started together: a delay grows by up to this fraction. */
const jitter = 0.25;

function statusOrder(status: RenderStatus): number {
  return isTerminal(status) ? 2 : status === "processing" ? 1 : 0;
}

type SendInit = Omit<RequestInit, "signal"> & {
  readonly signal?: AbortSignal | undefined;
};

/** The names in braces in a path: `"id" | "uploadId"` for `/media/{id}/multipart/{uploadId}`. */
type PathParamNames<Path extends string> = Path extends `${string}{${infer Name}}${infer Rest}`
  ? Name | PathParamNames<Rest>
  : never;

/** A value for each path parameter of an operation. */
type PathParams<Id extends ApiOperationId> = Readonly<
  Record<PathParamNames<(typeof apiOperations)[Id]["path"]>, string | number>
>;

/** An operation's path with its parameters filled in. */
function operationPath<Id extends ApiOperationId>(id: Id, params: PathParams<Id>): string {
  const values: Readonly<Record<string, string | number>> = params;
  return apiOperations[id].path.replace(/\{(\w+)\}/g, (_, name: string) =>
    encodeURIComponent(String(values[name])),
  );
}

/** What `createMedia` takes for one upload. */
interface CreateMediaBody {
  readonly contentType: string;
  readonly fileName: string;
  readonly sizeBytes: number;
}

interface RequestOptions {
  readonly body?: unknown;
  readonly idempotencyKey?: string | undefined;
  readonly signal?: AbortSignal | undefined;
}

export class Lumen {
  readonly #apiKey: string;
  readonly #baseUrl: URL;
  readonly #fetch: typeof fetch;
  /** Waits on this client send no request before this time, after the API rate limited one. */
  #cooldownUntil = 0;
  #rateLimitStreak = 0;
  /** Whether the host answered that it has no `createMediaBatch`, so media is created one by one. */
  #batchCreateUnsupported = false;

  constructor(options: LumenOptions) {
    this.#apiKey = options.apiKey;
    this.#baseUrl = new URL(options.baseUrl ?? defaultBaseUrl);
    const fetchImpl = options.fetch;
    this.#fetch = (...args) => (fetchImpl ?? globalThis.fetch)(...args);
  }

  /**
   * Submits a render and returns it queued. Pass it to `waitForRender`, then to `download`. A
   * composition that declared `assets` needs each of their names bound in `assets` or `media`,
   * except fonts, which the host looks up when they aren't bound.
   */
  async render<Source extends CompositionSource, Remote extends string = never>(
    composition: Source,
    ...[given]: OptionsArgument<
      RenderOptions<DeclaredAssetName<Source>, Remote, DeclaredAssetName<Source, "font">>
    >
  ): Promise<Render> {
    const options = (given ?? {}) as RenderOptions;
    const { scale } = options;
    // The server reads `scale` as a positive `f32`, and JSON writes `NaN` and `Infinity` as `null`.
    if (scale !== undefined && !(Math.fround(scale) > 0 && scale <= 3.4028234663852886e38)) {
      throw new LumenError(
        "invalid_output",
        `scale must be a number from 1.4e-45 to 3.4e38, such as 0.5 for half size, got ${scale}.`,
      );
    }
    const body = await this.#request(
      "createRender",
      {},
      {
        body: {
          composition: compositionJson(composition),
          media: options.media ?? {},
          ...assetBindings(options.assets),
          ...(options.webhookUrl !== undefined ? { webhookUrl: options.webhookUrl } : {}),
          ...(options.quality !== undefined ? { quality: options.quality } : {}),
          ...(options.codec !== undefined ? { codec: options.codec } : {}),
          ...(options.bitDepth !== undefined ? { bitDepth: options.bitDepth } : {}),
          ...(options.alpha !== undefined ? { alpha: options.alpha } : {}),
          ...(options.output !== undefined ? { output: options.output } : {}),
          ...(scale !== undefined ? { scale } : {}),
        },
        idempotencyKey: options.idempotencyKey,
        signal: options.signal,
      },
    );
    return parseRender(
      body.render,
      this.#baseUrl,
      typeof body.cached === "boolean" ? { cached: body.cached } : {},
    );
  }

  /**
   * Checks a composition without rendering it: what `render` would refuse, and warnings. It takes
   * the same bindings as `render`.
   */
  async check<Source extends CompositionSource, Remote extends string = never>(
    composition: Source,
    ...[given]: OptionsArgument<
      CheckOptions<DeclaredAssetName<Source>, Remote, DeclaredAssetName<Source, "font">>
    >
  ): Promise<CheckReport> {
    const options = (given ?? {}) as CheckOptions;
    const body = await this.#request(
      "checkRender",
      {},
      {
        body: {
          composition: compositionJson(composition),
          media: options.media ?? {},
          ...assetBindings(options.assets),
        },
        signal: options.signal,
      },
    );
    if (typeof body.ok !== "boolean" || !Array.isArray(body.diagnostics)) {
      throw new LumenError("invalid_response", "Lumen API returned a malformed check report.");
    }
    return { ok: body.ok, diagnostics: readDiagnostics(body.diagnostics) };
  }

  async getRender(id: string, options: { signal?: AbortSignal } = {}): Promise<Render> {
    const body = await this.#request("getRender", { id }, options);
    return parseRender(body.render, this.#baseUrl);
  }

  /**
   * Asks lumen-server to stop a render and returns it. A queued render comes back `cancelled`; a
   * running one comes back still `processing` and ends as `cancelled` at its next frame, so follow
   * with `waitForRender`, which then rejects with the `render_cancelled` code (not retryable). A
   * render that already ended is returned as it is, and one that finishes while the request is in
   * flight may still end `succeeded`. Only lumen-server has this route.
   */
  async cancelRender(id: string, options: { signal?: AbortSignal } = {}): Promise<Render> {
    const body = await this.#request("cancelRender", { id }, options);
    return parseRender(body.render, this.#baseUrl);
  }

  /**
   * Waits for a render to finish and returns it, or rejects with a `LumenError` if it failed or
   * was cancelled.
   *
   * The render is read from `GET /renders/:id/progress`, which is the source of truth. Between
   * reads a socket is held open for up to a minute to hear about progress, but is never relied on:
   * if sockets fail, the wait reads the render every 5 to 30 seconds instead, and the 5 second
   * minimum between sockets holds even when a socket reports an end the next read doesn't show.
   * `onProgress` never goes backwards.
   *
   * A rate limit never ends a wait: it makes every wait on this client hold off, for the API's
   * `Retry-After` or else a growing delay. Server errors and network failures are retried with
   * backoff and end the wait only after ten minutes without a successful read. Any other
   * `LumenError`, such as a 401 or 404, ends it at once, and an aborted `signal` rejects with its
   * reason from wherever the wait is. Someone waiting on many renders at once should use
   * `webhookUrl` instead.
   */
  async waitForRender(
    render: string | Pick<Render, "id">,
    options: WaitForRenderOptions = {},
  ): Promise<SucceededRender> {
    const id = typeof render === "string" ? render : render.id;
    const { signal } = options;
    let status: RenderStatus = "queued";
    let progress = 0;
    let lastReported = "";
    const report = (update: SocketUpdate) => {
      if (statusOrder(update.status) >= statusOrder(status)) {
        status = update.status;
      }
      progress = Math.max(progress, update.progress ?? 0);
      const key = `${status} ${progress}`;
      if (key !== lastReported) {
        lastReported = key;
        options.onProgress?.({ id, status, progress });
      }
    };

    const reads = { lastSucceededAt: Date.now() };
    let gapMs = minSocketGapMs;
    let nextReadAt = 0;
    let nextSessionAt = 0;
    for (;;) {
      await sleep(nextReadAt - Date.now(), signal);
      const current = await this.#readProgress(id, signal, reads);
      report({
        id,
        status: current.status,
        ...(current.progress !== undefined ? { progress: current.progress } : {}),
      });
      if (current.status === "succeeded") {
        return current;
      }
      if (current.status === "failed" || current.status === "cancelled") {
        throw renderError(current);
      }

      await sleep(nextSessionAt - Date.now(), signal);
      await this.#cooldown(signal);
      const startedAt = Date.now();
      const session = await watchRender({
        apiKey: this.#apiKey,
        fetch: this.#fetch,
        onProgress: report,
        signal,
        timeoutMs: socketSessionMs,
        url: this.#apiUrl(operationPath("renderSocket", { id })),
      });
      if (session.rejection?.status === 429) {
        this.#rateLimited(session.rejection);
      }
      gapMs = session.end === "dropped" ? Math.min(gapMs * 2, maxSocketGapMs) : minSocketGapMs;
      nextSessionAt = startedAt + jittered(gapMs);
      nextReadAt = session.end === "ended" ? 0 : nextSessionAt;
    }
  }

  /**
   * Fetches a succeeded render's output: the response's `Content-Type` and `Content-Disposition`
   * filename say what it is (`outputFile` gives the same for the `output` a render was requested
   * with). The API key is only sent when the output is on the API's
   * own origin. Rejects with a `LumenError` when the render has no output.
   */
  async download(
    render: string | { id: string; url?: string },
    options: { signal?: AbortSignal } = {},
  ): Promise<Response> {
    const id = typeof render === "string" ? render : render.id;
    let url = typeof render === "string" ? undefined : render.url;
    if (url === undefined) {
      const current = await this.getRender(id, options);
      if (current.status === "failed" || current.status === "cancelled") {
        throw renderError(current);
      }
      if (current.status !== "succeeded") {
        throw new LumenError("render_not_ready", `Render ${id} has no output yet.`, {
          renderId: id,
        });
      }
      url = current.url;
    }
    return this.#send(new URL(resolveUrl(url, this.#baseUrl)), { method: "GET", ...options });
  }

  /**
   * Uploads a file for renders to use. A body over 64 MiB, and any stream, goes up in 8 MiB parts;
   * anything smaller in one request. Bind it to a name the composition uses with `render`'s
   * `assets`, as `{ assets: { logo: upload } }`.
   */
  async uploadMedia(options: UploadMediaOptions): Promise<Media> {
    const create = createMediaBody(options);
    const target = await this.#createMedia(create, options.signal);
    return this.#uploadContent(target, create, options);
  }

  /**
   * Uploads a file for each of the declared assets `files` names, `concurrency` at a time, and
   * waits until the host has validated each as its declared kind. Any of the assets may be left
   * out, and a `lut` doesn't upload. Several files are created up to 50 per request where the host
   * can, and one by one where it can't. An `AssetUploadError` retains the completed media and
   * individual failures. Nothing here starts a render.
   *
   * ```ts
   * const assets = defineAssets({ interview: "video", logo: "image" });
   * const uploaded = await lumen.uploadAssets(assets, { interview: file, logo: { body, fileName } });
   * const id = uploaded.interview.id;
   * ```
   */
  async uploadAssets<Refs extends AssetRefSet, Key extends UploadableAssetKey<Refs>>(
    assets: Refs,
    files: UploadAssetFiles<Refs, Key>,
    options: UploadAssetsOptions<Key> = {},
  ): Promise<UploadAssetsResult<Refs, Key>> {
    const { concurrency = defaultAssetConcurrency, signal } = options;
    const onProgress = options.onProgress as ((progress: UploadAssetsProgress) => void) | undefined;
    if (!Number.isInteger(concurrency) || concurrency < 1) {
      throw new LumenError(
        "invalid_upload",
        `concurrency must be a whole number of at least 1, got ${concurrency}.`,
      );
    }
    const refs: Readonly<Record<string, AssetRef>> = assets;
    const fileOf = files as Readonly<Record<string, UploadAssetFile | undefined>>;
    const keys = Object.keys(fileOf).filter((key) => fileOf[key] !== undefined);
    signal?.throwIfAborted();
    for (const key of keys) {
      if (!Object.hasOwn(refs, key) || refs[key]?.name !== key || refs[key]?.kind === "lut") {
        throw new LumenError("invalid_upload", `Expected an uploadable asset named "${key}".`);
      }
    }

    const targetOf = keys.length > 1 ? this.#batchTargets(keys, fileOf, signal) : undefined;
    const uploaded: Record<string, UploadedAsset> = Object.create(null);
    const failed: Record<string, FailedAssetUpload> = Object.create(null);
    let settled = 0;
    const report = (key: string, status: UploadAssetsProgress["status"]) => {
      if (status === "validated" || status === "failed") settled += 1;
      notify(onProgress, { key, status, settled, total: keys.length });
    };
    await eachBounded(keys, concurrency, async (key) => {
      const ref = refs[key] as AssetRef;
      let media: Media | undefined;
      try {
        signal?.throwIfAborted();
        report(key, "uploading");
        const upload = uploadOptionsOf(fileOf[key] as UploadAssetFile, signal);
        const create = createMediaBody(upload);
        const target = (await targetOf?.(key)) ?? (await this.#createMedia(create, upload.signal));
        media = await this.#uploadContent(target, create, upload);
        if (media.status !== "validated" && media.status !== "rejected") report(key, "validating");
        for (let delayMs = readyPollBaseMs, failures = 0; !isReadyAs(media, ref);) {
          await sleep(jittered(delayMs), signal);
          try {
            media = await this.getMedia(media, signal === undefined ? {} : { signal });
            failures = 0;
            delayMs = Math.min(delayMs * 2, maxReadyPollMs);
          } catch (error) {
            failures += 1;
            if (!isTransient(error) || failures >= maxReadyPollFailures) {
              throw error;
            }
            delayMs = error.retryAfterMs ?? Math.min(delayMs * 2, maxReadyPollMs);
          }
        }
        uploaded[key] = media;
        report(key, "validated");
      } catch (error) {
        failed[key] = { ref, error, ...(media !== undefined ? { media } : {}) };
        report(key, "failed");
      }
    });
    signal?.throwIfAborted();
    if (Object.keys(failed).length > 0) {
      throw new AssetUploadError(uploaded, failed);
    }
    return uploaded as UploadAssetsResult<Refs, Key>;
  }

  /** Has the API fetch a file from a public URL, for renders to use. */
  async createUrlMedia(options: CreateUrlMediaOptions): Promise<Media> {
    const body = await this.#request(
      "createMediaFromUrl",
      {},
      {
        body: {
          ...(options.fileName !== undefined ? { fileName: options.fileName } : {}),
          url: String(options.url),
        },
        signal: options.signal,
      },
    );
    return parseMedia(body.media);
  }

  /** Reads uploaded media by id. */
  async getMedia(
    media: string | Pick<Media, "id">,
    options: { signal?: AbortSignal } = {},
  ): Promise<Media> {
    const body = await this.#request("getMedia", { id: mediaId(media) }, options);
    return parseMedia(body.media);
  }

  /**
   * Deletes uploaded media. A render that is using it keeps reading it until that render ends,
   * and lumen-server removes the files then; a render queued afterwards finds none. Rejects with
   * `media_not_found` when the media doesn't exist or has expired.
   */
  async deleteMedia(
    media: string | Pick<Media, "id">,
    options: { signal?: AbortSignal } = {},
  ): Promise<void> {
    await this.#send(this.#apiUrl(operationPath("deleteMedia", { id: mediaId(media) })), {
      method: apiOperations.deleteMedia.method,
      signal: options.signal,
    });
  }

  /** Creates media with `createMedia`, retrying only server refusals so lost responses don't duplicate pending media. */
  async #createMedia(
    create: CreateMediaBody,
    signal: AbortSignal | undefined,
  ): Promise<UploadTarget> {
    const body = await retrying(signal, isCreateRetryable, () =>
      this.#request("createMedia", {}, { body: create, signal }),
    );
    return parseUploadTarget(body);
  }

  /**
   * Where each of `keys` uploads to, created with `createMediaBatch` up to 50 at a time: each batch
   * when one of its keys first asks, so media isn't left waiting for content long before it is
   * sent. Resolves `undefined` for a key the host couldn't create in a batch, which is created on
   * its own instead: one the host has no batch route for, or whose batch a client error refused, so
   * that error is told apart by key. Any other failure rejects every key of its batch.
   */
  #batchTargets(
    keys: readonly string[],
    fileOf: Readonly<Record<string, UploadAssetFile | undefined>>,
    signal: AbortSignal | undefined,
  ): (key: string) => Promise<UploadTarget | undefined> {
    const creates: { key: string; create: CreateMediaBody }[] = [];
    for (const key of keys) {
      try {
        creates.push({
          key,
          create: createMediaBody(uploadOptionsOf(fileOf[key] as UploadAssetFile, signal)),
        });
      } catch {
        // Fails again, for this key alone, when its upload starts.
      }
    }
    const batchOf = new Map<string, () => Promise<ReadonlyMap<string, UploadTarget> | undefined>>();
    for (let start = 0; start < creates.length; start += maxMediaBatch) {
      const batch = creates.slice(start, start + maxMediaBatch);
      let created: Promise<ReadonlyMap<string, UploadTarget> | undefined> | undefined;
      const create = () => (created ??= this.#createBatch(batch, signal));
      for (const { key } of batch) batchOf.set(key, create);
    }
    return async (key) => (await batchOf.get(key)?.())?.get(key);
  }

  async #createBatch(
    batch: readonly { key: string; create: CreateMediaBody }[],
    signal: AbortSignal | undefined,
  ): Promise<ReadonlyMap<string, UploadTarget> | undefined> {
    if (this.#batchCreateUnsupported) return undefined;
    let body: Record<string, unknown>;
    try {
      body = await retrying(signal, isBatchCreateRetryable, () =>
        this.#request(
          "createMediaBatch",
          {},
          { body: { media: batch.map(({ create }) => create) }, signal },
        ),
      );
    } catch (error) {
      if (!(error instanceof LumenError)) throw error;
      if (error.code === "route_not_found" || error.code === "method_not_allowed") {
        this.#batchCreateUnsupported = true;
        return undefined;
      }
      if (
        error.code === "media_upload_limit" ||
        (error.status !== undefined &&
          error.status >= 400 &&
          error.status < 500 &&
          error.status !== 429)
      ) {
        return undefined;
      }
      throw error;
    }
    const targets = parseUploadTargets(body, batch.length);
    return new Map(batch.map(({ key }, index) => [key, targets[index] as UploadTarget]));
  }

  /**
   * Sends created media its content: a stream or a body over 64 MiB in parts, anything else in one
   * request, which is sent again after a transient failure. When an earlier attempt's response was
   * lost, the host may already have the content, or still be checking it, and answers `409`: the
   * media is then read instead.
   */
  async #uploadContent(
    target: UploadTarget,
    create: CreateMediaBody,
    options: UploadMediaOptions,
  ): Promise<Media> {
    const { body, signal } = options;
    const { id } = target.media;
    if (body instanceof ReadableStream || create.sizeBytes > singleRequestLimitBytes) {
      return this.#uploadParts(id, body, create.sizeBytes, signal);
    }
    // A Blob or BufferSource, which can be sent again.
    const url = new URL(target.uploadUrl, this.#baseUrl);
    for (let attempt = 1; ; attempt += 1) {
      try {
        const response = await this.#send(url, {
          body: body as BodyInit,
          headers: { "content-type": create.contentType },
          method: "PUT",
          signal,
        });
        return parseMedia((await readJson(response, signal)).media);
      } catch (error) {
        if (attempt > 1 && error instanceof LumenError && error.status === 409) {
          if (error.code === "media_already_uploaded") {
            return this.getMedia(id, signal === undefined ? {} : { signal });
          }
          if (error.code === "media_upload_in_progress") {
            const media = await this.#mediaOnceChecked(id, signal);
            // Still pending: the check ended without a result, as it does when the request that
            // sent the bytes drops, so they go again.
            if (media.status !== "pending") return media;
            if (attempt < maxUploadAttempts) continue;
          }
        }
        if (attempt >= maxUploadAttempts || !isTransient(error)) {
          throw error;
        }
        // Even when the host asks for no wait, so it notices the dropped request first and doesn't
        // count its bytes against the new one.
        await sleep(jittered(Math.max(error.retryAfterMs ?? 0, retryDelayMs(attempt))), signal);
      }
    }
  }

  /** Reads media until it leaves `pending` or a few reads have found it there, and returns it. */
  async #mediaOnceChecked(id: string, signal: AbortSignal | undefined): Promise<Media> {
    let media: Media | undefined;
    for (let delayMs = readyPollBaseMs; delayMs <= maxReadyPollMs; delayMs *= 2) {
      await sleep(jittered(delayMs), signal);
      media = await this.getMedia(id, signal === undefined ? {} : { signal });
      if (media.status !== "pending") break;
    }
    return media as Media;
  }

  async #uploadParts(
    id: string,
    body: UploadMediaOptions["body"],
    sizeBytes: number,
    signal: AbortSignal | undefined,
  ): Promise<Media> {
    const uploadId = parseUploadId(await this.#request("startMultipartUpload", { id }, { signal }));

    const parts: { etag: string; partNumber: number }[] = [];
    for await (const part of partsOf(body, sizeBytes, signal)) {
      const partNumber = parts.length + 1;
      const path = operationPath("putMultipartPart", { id, uploadId, partNumber });
      parts.push(await this.#putPart(this.#apiUrl(path), part, signal));
    }

    const done = await this.#request(
      "completeMultipartUpload",
      { id, uploadId },
      { body: { parts }, signal },
    );
    return parseMedia(done.media);
  }

  /**
   * Sends one part, again after a network error, a response that dropped while it was read, a
   * server error, a rate limit or while an earlier attempt at it is still being received.
   */
  async #putPart(
    url: URL,
    part: Blob | Uint8Array<ArrayBuffer>,
    signal: AbortSignal | undefined,
  ): Promise<{ readonly etag: string; readonly partNumber: number }> {
    return retrying(signal, isRetryablePartError, async () => {
      const response = await this.#send(url, {
        body: part,
        method: apiOperations.putMultipartPart.method,
        signal,
      });
      return parsePart(await readJson(response, signal));
    });
  }

  /**
   * Reads a render and its progress. Rate limits wait out the client's cooldown and server and
   * network errors back off, until a read has not succeeded for ten minutes.
   */
  async #readProgress(
    id: string,
    signal: AbortSignal | undefined,
    reads: { lastSucceededAt: number },
  ): Promise<Render> {
    for (let failures = 0; ;) {
      await this.#cooldown(signal);
      try {
        const body = await this.#request("getRenderProgress", { id }, { signal });
        const render = parseRender(body.render, this.#baseUrl);
        this.#rateLimitStreak = 0;
        reads.lastSucceededAt = Date.now();
        return render;
      } catch (error) {
        if (!(error instanceof LumenError)) {
          throw error;
        }
        if (error.status === 429) {
          this.#rateLimited(error);
          reads.lastSucceededAt = Date.now();
        } else if (isTransient(error) && Date.now() - reads.lastSucceededAt < giveUpAfterMs) {
          failures += 1;
          const backoffMs = error.retryAfterMs ?? Math.min(1000 * 2 ** failures, maxBackoffMs);
          await sleep(jittered(backoffMs), signal);
        } else {
          throw error;
        }
      }
    }
  }

  /** Waits out the cooldown a rate limit started. */
  async #cooldown(signal: AbortSignal | undefined): Promise<void> {
    // Another wait can extend the cooldown during the sleep.
    for (;;) {
      const remainingMs = this.#cooldownUntil - Date.now();
      if (remainingMs <= 0) {
        return;
      }
      await sleep(jittered(remainingMs), signal);
    }
  }

  /** Makes every wait on this client hold off, until the latest deadline any rate limit gave. */
  #rateLimited(error: LumenError): void {
    if (Date.now() >= this.#cooldownUntil) {
      this.#rateLimitStreak += 1;
    }
    const delayMs =
      error.retryAfterMs ?? Math.min(1000 * 2 ** this.#rateLimitStreak, maxRateLimitBackoffMs);
    this.#cooldownUntil = Math.max(this.#cooldownUntil, Date.now() + jittered(delayMs));
  }

  /**
   * The one place a request is built and checked: adds the key for the API's own origin, and turns
   * network and HTTP failures into `LumenError`.
   */
  async #send(url: URL, init: SendInit): Promise<Response> {
    const headers = new Headers(init.headers);
    if (url.origin === this.#baseUrl.origin) {
      headers.set("authorization", `Bearer ${this.#apiKey}`);
    }

    let response: Response;
    try {
      response = await this.#fetch(url, { ...init, headers, signal: init.signal ?? null });
    } catch (cause) {
      if (init.signal?.aborted) {
        throw cause;
      }
      throw new LumenError(
        "network_error",
        cause instanceof Error ? cause.message : "Lumen API request failed.",
        { cause },
      );
    }

    if (!response.ok) {
      throw await errorFromResponse(response, init.signal);
    }
    return response;
  }

  /** Calls an operation of the API that answers with JSON and returns its success body. */
  async #request<Id extends ApiOperationId>(
    id: Id,
    params: PathParams<Id>,
    options: RequestOptions = {},
  ): Promise<Record<string, unknown>> {
    const response = await this.#send(this.#apiUrl(operationPath(id, params)), {
      method: apiOperations[id].method,
      ...(options.body !== undefined ? { body: JSON.stringify(options.body) } : {}),
      headers: {
        ...(options.body !== undefined ? { "content-type": "application/json" } : {}),
        ...(options.idempotencyKey ? { "idempotency-key": options.idempotencyKey } : {}),
      },
      signal: options.signal,
    });
    return readJson(response, options.signal);
  }

  #apiUrl(path: string): URL {
    const basePath = this.#baseUrl.pathname.endsWith("/")
      ? this.#baseUrl.pathname
      : `${this.#baseUrl.pathname}/`;
    const url = new URL(this.#baseUrl);
    url.pathname = `${basePath}${path.replace(/^\/+/, "")}`;
    return url;
  }
}

/**
 * What `createMedia` takes for an upload: its size, name and content type, from the options or
 * else the body. Throws for a stream without `sizeBytes`.
 */
function createMediaBody(options: UploadMediaOptions): CreateMediaBody {
  const { body } = options;
  const sizeBytes = body instanceof ReadableStream ? options.sizeBytes : sizeOf(body);
  if (sizeBytes === undefined) {
    throw new LumenError("invalid_upload", "Uploading a stream requires sizeBytes.");
  }
  const fileName =
    options.fileName ??
    (body instanceof Blob && "name" in body && typeof body.name === "string"
      ? body.name
      : undefined);
  const contentType =
    options.contentType ??
    (body instanceof Blob && body.type !== "" ? body.type : undefined) ??
    (fileName !== undefined ? contentTypeOf(fileName) : undefined) ??
    "application/octet-stream";
  return { contentType, fileName: fileName ?? "upload", sizeBytes };
}

/** The id of media given as an id or as the media itself. */
function mediaId(media: string | Pick<Media, "id">): string {
  return typeof media === "string" ? media : media.id;
}

function assetBindings(bindings: RenderAssetBindings | undefined) {
  if (bindings === undefined) return {};
  const entries = Object.entries(bindings).map(
    ([name, asset]) => [name, { media: "media" in asset ? asset.media : asset.id }] as const,
  );
  return { assets: Object.fromEntries(entries) };
}

function compositionJson(source: CompositionSource): LumenComposition {
  return hasToJSON(source) ? source.toJSON() : source;
}

function hasToJSON(source: CompositionSource): source is { toJSON(): LumenComposition } {
  return "toJSON" in source && typeof source.toJSON === "function";
}

async function readJson<T extends object = Record<string, unknown>>(
  response: Response,
  signal: AbortSignal | undefined,
): Promise<T> {
  let body: unknown;
  try {
    body = await response.json();
  } catch (cause) {
    if (signal?.aborted) {
      throw signal.reason;
    }
    if (!(cause instanceof SyntaxError)) {
      throw new LumenError(
        "network_error",
        cause instanceof Error ? cause.message : "Lumen API response could not be read.",
        { cause },
      );
    }
  }
  if (!isRecord(body)) {
    throw new LumenError("invalid_response", "Lumen API returned a malformed response body.", {
      status: response.status,
    });
  }
  return body as T;
}

/** Calls `callback` with `value`. What it throws is thrown again on a task of its own. */
function notify<T>(callback: ((value: T) => void) | undefined, value: T): void {
  try {
    callback?.(value);
  } catch (error) {
    queueMicrotask(() => {
      throw error;
    });
  }
}

function isTransient(error: unknown): error is LumenError {
  return (
    error instanceof LumenError &&
    (error.code === "network_error" ||
      error.status === 429 ||
      (error.status !== undefined && error.status >= 500))
  );
}

/** Server refusals where a create wasn't committed; excludes `network_error` to avoid duplicates. */
function isCreateRetryable(error: unknown): error is LumenError {
  return (
    error instanceof LumenError &&
    (error.status === 429 || (error.status !== undefined && error.status >= 500))
  );
}

/** Excludes `media_upload_limit`, which falls back to creating items individually instead. */
function isBatchCreateRetryable(error: unknown): error is LumenError {
  return isCreateRetryable(error) && error.code !== "media_upload_limit";
}

function isRetryablePartError(error: unknown): error is LumenError {
  return (
    isTransient(error) || (error instanceof LumenError && error.code === "upload_part_in_progress")
  );
}

/** The wait before attempt `attempt + 1` of an upload request: 500 ms, doubling. */
function retryDelayMs(attempt: number): number {
  return uploadRetryBaseMs * 2 ** (attempt - 1);
}

/**
 * Calls `send` until it succeeds, up to `maxUploadAttempts` times while its failures are
 * `retryable`, waiting before each attempt for the host's `Retry-After` or else a doubling backoff.
 */
async function retrying<T>(
  signal: AbortSignal | undefined,
  retryable: (error: unknown) => error is LumenError,
  send: () => Promise<T>,
): Promise<T> {
  for (let attempt = 1; ; attempt += 1) {
    try {
      return await send();
    } catch (error) {
      if (attempt >= maxUploadAttempts || !retryable(error)) {
        throw error;
      }
      await sleep(jittered(error.retryAfterMs ?? retryDelayMs(attempt)), signal);
    }
  }
}

/** `ms`, lengthened by up to 25% so that waits started together drift apart. */
function jittered(ms: number): number {
  return ms * (1 + Math.random() * jitter);
}

/** Resolves after `ms`, or rejects with the reason `signal` aborts with. */
function sleep(ms: number, signal: AbortSignal | undefined): Promise<void> {
  return new Promise((resolve, reject) => {
    signal?.throwIfAborted();
    if (ms <= 0) {
      resolve();
      return;
    }
    const onAbort = () => {
      clearTimeout(timer);
      reject(signal?.reason);
    };
    const timer = setTimeout(
      () => {
        signal?.removeEventListener("abort", onAbort);
        resolve();
      },
      Math.max(0, ms),
    );
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}
