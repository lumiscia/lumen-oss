import type { MediaSourceKind } from "@lumiscia/lumen-types";

export type MediaSourceInput =
  | string
  | URL
  | Request
  | Blob
  | BufferSource
  | BlobMediaSourceInput
  | BufferMediaSourceInput
  | UrlMediaSourceInput;

/**
 * A container format a video can be read as. A video's `formats` lists the ones to try, in order;
 * without it, every one is tried.
 */
export type MediaInputFormat =
  | "adts"
  | "flac"
  | "hls"
  | "matroska"
  | "mp3"
  | "mp4"
  | "mpeg-ts"
  | "ogg"
  | "quicktime"
  | "wave"
  | "webm";

export interface BlobMediaSourceOptions {
  /** The most bytes of the blob kept in memory while reading it. Defaults to 8 MiB. */
  maxCacheSize?: number;
  /** Reads the blob with a stream reader. Defaults to true; false reads it slower but steadier. */
  useStreamReader?: boolean;
}

/** The fields of a `RequestInit` that can be copied to the preview's worker. */
export interface MediaRequestInit {
  cache?: RequestCache;
  credentials?: RequestCredentials;
  headers?: Record<string, string> | [name: string, value: string][];
  integrity?: string;
  keepalive?: boolean;
  mode?: RequestMode;
  priority?: RequestPriority;
  redirect?: RequestRedirect;
  referrer?: string;
  referrerPolicy?: ReferrerPolicy;
}

export interface UrlMediaSourceOptions {
  /** The most bytes of the file kept in memory while reading it. Defaults to 64 MiB. */
  maxCacheSize?: number;
  /** How many requests read the file at once. Defaults to 2. */
  parallelism?: number;
  requestInit?: MediaRequestInit;
}

export interface BlobMediaSourceInput {
  kind: "blob";
  blob: Blob;
  options?: BlobMediaSourceOptions;
}

export interface BufferMediaSourceInput {
  kind: "buffer";
  bytes: BufferSource;
}

export interface UrlMediaSourceInput {
  kind: "url";
  url: string | URL | Request;
  options?: UrlMediaSourceOptions;
}

export interface VideoSourceRegistration {
  source: MediaSourceInput;
  /** The rate source frames are numbered at. Defaults to the stream's own rate. */
  fps?: number | null;
  formats?: readonly MediaInputFormat[];
  track?: number | "primary";
}

export interface ImageSourceRegistration {
  imageId: string;
  source: MediaSourceInput;
}

export interface DecodedImageFrame {
  width: number;
  height: number;
  rgba: Uint8Array;
}

export interface VideoFramePayload {
  width: number;
  height: number;
  videoFrame: VideoFrame;
  /** The colour space the source is tagged with, which can leave out the matrix and range. */
  sourceColorSpace?: VideoColorSpaceInit;
  /** Degrees clockwise the frame's native planes turn to show upright. */
  rotation?: 0 | 90 | 180 | 270;
}

export interface VideoFramePixels extends DecodedImageFrame {
  videoFrame?: VideoFrame;
}

export interface VideoFrameMetadata {
  width: number;
  height: number;
  /** Seconds from the first picture shown to the end of the last. */
  duration: number;
  fps: number;
  frameCount: number;
  /** The file time of source frame 0, in seconds. */
  firstTimestamp: number;
  mimeType: string | null;
  trackId: number;
  trackNumber: number;
  codec: string | null;
}

/**
 * A file the engine reads itself, when a render first uses it: a binary glTF model, an `.hdr` or
 * `.exr` environment map, or a `.cube` LUT.
 */
export type FileMediaKind = Extract<MediaSourceKind, "environment" | "lut" | "model">;

export interface LumenMediaTarget {
  clear(): void;
  hasFile(kind: FileMediaKind, source: string): boolean;
  hasImage(imageId: string): boolean;
  hasVideoFrame(streamId: string, frame: number): boolean;
  removeFile(kind: FileMediaKind, source: string): void;
  removeFontFamily(fontFamily: string): void;
  removeImageSource(imageId: string): void;
  removeVideoSource(streamId: string): void;
  /** Takes a file's bytes, which throw here if the engine cannot read them as a `kind`. */
  setFile(kind: FileMediaKind, source: string, bytes: Uint8Array): void;
  setFont(fontFamily: string, bytes: Uint8Array): void;
  setImage(imageId: string, width: number, height: number, rgba: Uint8Array): void;
  setVideoFrameCacheBytes(bytes: number): void;
  setVideoMetadata(
    streamId: string,
    width: number,
    height: number,
    frameCount: number,
    fps: number,
  ): void;
  setVideoFrame(
    streamId: string,
    frame: number,
    width: number,
    height: number,
    rgba: Uint8Array,
  ): void;
}

export interface NativeVideoFrameTarget extends LumenMediaTarget {
  /**
   * Takes a frame's native YUV planes, as `VideoFrame.copyTo` lays them out, for the engine to
   * convert. `width` and `height` are the copied size before `rotation`; `displayWidth` and
   * `displayHeight` are the size it shows at, after rotation and pixel aspect ratio.
   */
  setVideoFrameYuv?(
    streamId: string,
    frame: number,
    width: number,
    height: number,
    format: string,
    data: Uint8Array,
    offsets: Uint32Array,
    strides: Uint32Array,
    matrix: string | undefined,
    fullRange: boolean,
    rotation: number,
    displayWidth: number,
    displayHeight: number,
    primaries?: string,
    transfer?: string,
  ): void;
  setVideoFrameObject?(
    streamId: string,
    frame: number,
    videoFrame: VideoFrame,
    width: number,
    height: number,
  ): void | Promise<void>;
}

export interface LumenMediaBridgeOptions {
  blobCacheBytes?: number;
  /** Byte budget shared by all decoded video frames cached in the wasm media store. */
  frameCacheCapacity?: number;
  /** The formats to try for every video without its own. Defaults to all of them. */
  formats?: readonly MediaInputFormat[];
  urlCacheBytes?: number;
}
