import type {
  AssetNameRecord,
  AssetRef,
  Media,
  MediaKind,
  Render as WireRender,
  RenderConfig,
  RenderFailure,
  AssetBinding,
  RenderOutput,
} from "@lumiscia/lumen-types";

export type { QualityPreset, RenderConfig } from "@lumiscia/lumen-types";

export interface LumenOptions {
  readonly apiKey: string;
  /** API base URL. Defaults to the hosted Lumiscia API, `https://api.lumiscia.com/v1`. */
  readonly baseUrl?: string;
  readonly fetch?: typeof fetch;
}

/**
 * `media` and `assets` for a composition whose declared asset names are `Name`: each declared name
 * is bound in exactly one of them. `Remote` is the names `media` binds. When `Name` is `string`, as
 * for a composition that declared no assets, any names in either.
 */
export type AssetBindingOptions<
  Name extends string = string,
  Remote extends string = never,
> = string extends Name
  ? {
      /** Remote media by the alias the composition uses, as an `http` or `https` URL. */
      readonly media?: RenderMediaManifest;
      /** Names bound to uploaded media independently of the composition. */
      readonly assets?: RenderAssetBindings;
    }
  : {
      /** Remote media by alias, as an `http` or `https` URL. A declared name here needs no asset. */
      readonly media?: { readonly [Key in Remote]: string };
    } & ([Exclude<Name, NoInfer<Remote>>] extends [never]
      ? { readonly assets?: Readonly<Record<never, AssetBindingValue>> }
      : {
          /** Uploaded media for each declared name `media` doesn't bind. */
          readonly assets: AssetNameRecord<Exclude<Name, NoInfer<Remote>>, AssetBindingValue>;
        });

export type RenderOptions<
  Name extends string = string,
  Remote extends string = never,
> = RenderSettings & AssetBindingOptions<Name, Remote>;

/** `check`'s options: `render`'s asset bindings and signal. */
export type CheckOptions<Name extends string = string, Remote extends string = never> = Pick<
  RenderSettings,
  "signal"
> &
  AssetBindingOptions<Name, Remote>;

/** The options argument, which may be left out unless a declared asset needs a binding. */
export type OptionsArgument<Options> = {} extends Options
  ? [options?: Options]
  : [options: Options];

/** `render`'s options other than its asset bindings. */
export interface RenderSettings extends RenderConfig {
  readonly signal?: AbortSignal;
  /** Only the hosted API honours it; `lumen-server` ignores the header and runs every request. */
  readonly idempotencyKey?: string;
  readonly webhookUrl?: string;
  /**
   * The format and frames to render. Unset, an MP4 of the whole timeline. `quality`, `codec`,
   * `bitDepth` and `alpha` apply to videos only, and a host rejects them with another format.
   */
  readonly output?: RenderOutput;
}

/** What every render has, whatever its status. */
interface RenderFields extends Partial<
  Pick<
    WireRender,
    "costMicros" | "createdAt" | "durationMs" | "inputHash" | "organizationId" | "outputBytes"
  >
> {
  readonly id: string;
  /** From 0 to 1. 0 when the API reports none. */
  readonly progress: number;
  /** Whether an earlier render with the same input answered this request. Only `render()` sets it. */
  readonly cached?: boolean;
  /** When the hosted API deletes the output. `lumen-server` sends none. */
  readonly outputExpiresAt?: string;
}

/** A render as `render`, `getRender` and `waitForRender` return it: its `status` says what else it has. */
export type Render =
  | (RenderFields & { readonly status: "queued" | "processing" })
  | SucceededRender
  | FailedRender;

export interface SucceededRender extends RenderFields {
  readonly status: "succeeded";
  /** Absolute URL of the output. Pass the render to `download`. */
  readonly url: string;
}

export interface FailedRender extends RenderFields {
  readonly status: "failed" | "cancelled";
  readonly error: RenderFailure;
}

/** The statuses a render can have. `cancelled` is a render stopped by `cancelRender`, which only lumen-server supports. */
export type RenderStatus = Render["status"];

/** Remote media by alias: the alias is what a node's source says, the value an `http` or `https` URL. */
export type RenderMediaManifest = Record<string, string>;

/** Either the media returned by an upload or a stored media ID under its wire key. */
export type AssetBindingValue = AssetBinding | { readonly id: string };

/** Uploaded media by the name the composition uses. */
export type RenderAssetBindings = Readonly<Record<string, AssetBindingValue>>;

/** What a node's source says to use an uploaded file: `asset:<id>`. */
export type AssetSource = `asset:${string}`;

/** What `onProgress` receives while a render is waited on. */
export interface RenderProgress {
  readonly id: string;
  readonly status: RenderStatus;
  /** From 0 to 1. */
  readonly progress: number;
}

export interface WaitForRenderOptions {
  /** Called when the status or progress changes, from the render's socket and from reads. */
  readonly onProgress?: (progress: RenderProgress) => void;
  readonly signal?: AbortSignal;
}

export type UploadMediaBody = Blob | BufferSource | ReadableStream<Uint8Array>;

export interface UploadMediaOptions {
  readonly body: UploadMediaBody;
  /** Defaults to the file's name, or `upload`. */
  readonly fileName?: string;
  /**
   * Defaults to the blob's type, then the file name's extension, then `application/octet-stream`.
   * The host reads the file's bytes, not this, to tell what it is.
   */
  readonly contentType?: string;
  /** Required for a stream. Taken from any other body. */
  readonly sizeBytes?: number;
  readonly signal?: AbortSignal;
}

export interface CreateUrlMediaOptions {
  readonly fileName?: string;
  readonly signal?: AbortSignal;
  readonly url: string | URL;
}

/** Asset references by key, such as what `defineAssets` returns. */
export type AssetRefSet = { readonly [key: string]: AssetRef<string, MediaKind> };

/** A file for an asset: its body, or the body with `uploadMedia`'s other options. */
export type UploadAssetFile = UploadMediaBody | Omit<UploadMediaOptions, "signal">;

/** A file for each reference, under the same key. */
export type UploadAssetFiles<Refs extends AssetRefSet> = {
  readonly [Key in keyof Refs]: UploadAssetFile;
};

export interface UploadAssetsOptions<Key extends string = string> {
  /** How many files upload at once. Defaults to 4. */
  readonly concurrency?: number;
  /**
   * Called as each asset starts uploading, waits for the host to validate it, and succeeds or
   * fails. What it throws is thrown again on a task of its own, so it never stops the batch.
   */
  readonly onProgress?: (progress: UploadAssetsProgress<Key>) => void;
  /** Cancels uploads and polling. The promise rejects with the abort reason. */
  readonly signal?: AbortSignal;
}

/** Where one asset of an `uploadAssets` batch has got to. */
export interface UploadAssetsProgress<Key extends string = string> {
  readonly key: Key;
  /**
   * `uploading` while its file goes up, `validating` while the host checks it, then `validated` or
   * `failed`. A failed asset is in the `AssetUploadError`'s `failed`, unless the batch was aborted.
   */
  readonly status: "uploading" | "validating" | "validated" | "failed";
  /** How many assets of the batch are `validated` or `failed`, this one included. */
  readonly settled: number;
  readonly total: number;
}

/** Media validated by the host as the declared kind, ready to bind by name. */
export type UploadedAsset<Ref extends AssetRef = AssetRef> = Media & {
  readonly kind: Ref["kind"];
  readonly status: "validated";
};

export interface FailedAssetUpload<Ref extends AssetRef = AssetRef> {
  readonly ref: Ref;
  /**
   * A `LumenError`, the signal's abort reason, or what reading the body threw. The host rejecting
   * the file is `media_rejected`, and validating it as another kind `asset_kind_mismatch`.
   */
  readonly error: unknown;
  /** The media, when the host created it before the failure. Delete it if it won't be reused. */
  readonly media?: Media;
}

/** Validated media keyed by declaration name. */
export type UploadAssetsResult<Refs extends AssetRefSet> = {
  readonly [Key in keyof Refs]: UploadedAsset<Refs[Key]>;
};
