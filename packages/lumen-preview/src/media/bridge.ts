import type { AudioIndex } from "../audio-decode.js";
import type { ByteSource } from "./byte-source.js";
import { syncVideoFrameToTarget } from "./canvas.js";
import { LumenMediaError } from "./errors.js";
import { ImageSession } from "./image-session.js";
import { samePreviewMediaInput } from "./dependencies.js";
import { readSceneFile } from "./model.js";
import {
  DEFAULT_BLOB_CACHE_BYTES,
  DEFAULT_URL_CACHE_BYTES,
  inputBlob,
  sameMediaInput,
  type MediaSourceDefaults,
} from "./source.js";
import { TransferBuffers } from "./transfer-buffers.js";
import type { FrameRequirements } from "@lumiscia/lumen-types";
import type {
  FileMediaKind,
  MediaSourceInput,
  NativeVideoFrameTarget,
  VideoFrameMetadata,
  VideoFramePayload,
  VideoSourceRegistration,
} from "./types.js";
import {
  DEFAULT_VIDEO_FRAME_CACHE_CAPACITY,
  VideoSession,
  dedupeFrameNumbers,
} from "./video-session.js";

// Async work holds on to its entry and uploads only while the map still holds that same object,
// so nothing from a removed source can land on a later source with the same id.
// Removing an entry aborts its reads.
type ImageEntry = {
  abort: AbortController;
  session: ImageSession;
  source: MediaSourceInput;
};

type FileEntry = {
  abort: AbortController;
  source: MediaSourceInput;
  /** The read and hand-over in flight, which loads of the same entry join. */
  upload: Promise<void> | null;
};

type VideoEntry = {
  /** Frames being decoded and uploaded, which a load of the same frame joins. */
  loading: Map<number, { promise: Promise<void>; batch: boolean }>;
  registration: VideoSourceRegistration;
  session: VideoSession;
  syncedMetadata: VideoFrameMetadata | null;
  /** The frame handed over last and its picture's identity, which a frame showing it shares. */
  lastUpload: { frame: number; identity: object } | null;
};

/** Hands each kind of media to the wasm target: images and video frames decoded, files as bytes. */
export class LumenMediaBridge<TTarget extends NativeVideoFrameTarget> {
  private readonly files: Record<FileMediaKind, Map<string, FileEntry>> = {
    environment: new Map(),
    lut: new Map(),
    model: new Map(),
  };
  private readonly images = new Map<string, ImageEntry>();
  private readonly options: MediaSourceDefaults;
  /** Shared by every video source, so a source holds a buffer only while it transfers a frame. */
  private readonly transferBuffers = new TransferBuffers();
  private readonly videos = new Map<string, VideoEntry>();

  constructor(
    private readonly target: TTarget,
    MediaIndexer?: MediaSourceDefaults["MediaIndexer"],
  ) {
    this.options = {
      MediaIndexer,
      blobCacheBytes: DEFAULT_BLOB_CACHE_BYTES,
      urlCacheBytes: DEFAULT_URL_CACHE_BYTES,
    };
    target.setVideoFrameCacheBytes(DEFAULT_VIDEO_FRAME_CACHE_CAPACITY);
  }

  clear(): void {
    const files = Object.values(this.files);
    for (const entry of [...this.images.values(), ...files.flatMap((map) => [...map.values()])]) {
      entry.abort.abort();
    }
    this.images.clear();
    for (const map of files) {
      map.clear();
    }
    for (const video of this.videos.values()) {
      video.session.dispose();
    }
    this.videos.clear();
    this.transferBuffers.clear();
  }

  removeImageSource(imageId: string): void {
    this.images.get(imageId)?.abort.abort();
    this.images.delete(imageId);
    this.target.removeImageSource(imageId);
  }

  removeFile(kind: FileMediaKind, source: string): void {
    this.files[kind].get(source)?.abort.abort();
    this.files[kind].delete(source);
    this.target.removeFile(kind, source);
  }

  /**
   * The sound of video `streamId` from the index its pictures read, when it reads this very blob.
   * Undefined when it reads anything else, or can't answer.
   */
  async audioIndex(
    streamId: string,
    source: MediaSourceInput,
    signal: AbortSignal,
  ): Promise<AudioIndex | undefined> {
    const entry = this.videos.get(streamId);
    const blob = inputBlob(source);
    return blob && entry && blob === inputBlob(entry.registration.source)
      ? entry.session.audioIndex(signal)
      : undefined;
  }

  /**
   * The sound of video `streamId` with the bytes its index was read from, when it reads the same
   * input and those bytes can't change. Undefined otherwise.
   */
  async sharedAudio(
    streamId: string,
    source: MediaSourceInput,
    signal: AbortSignal,
  ): Promise<{ index: AudioIndex; source: ByteSource } | undefined> {
    const entry = this.videos.get(streamId);
    return entry && sameMediaInput(entry.registration.source, source)
      ? entry.session.sharedAudio(signal)
      : undefined;
  }

  removeVideoSource(streamId: string): void {
    this.videos.get(streamId)?.session.dispose();
    this.videos.delete(streamId);
    this.target.removeVideoSource(streamId);
    if (this.videos.size === 0) {
      this.transferBuffers.clear();
    }
  }

  async registerImageSource(imageId: string, source: MediaSourceInput): Promise<void> {
    const existing = this.images.get(imageId);
    if (existing && sameMediaInput(existing.source, source)) {
      await this.loadImageSource(imageId);
      return;
    }

    this.removeImageSource(imageId);
    const abort = new AbortController();
    this.images.set(imageId, {
      abort,
      session: new ImageSession(imageId, source, abort.signal),
      source,
    });
    await this.loadImageSource(imageId);
  }

  async registerVideoSource(
    streamId: string,
    registration: VideoSourceRegistration,
  ): Promise<VideoFrameMetadata> {
    const existing = this.videos.get(streamId);
    if (existing && samePreviewMediaInput(existing.registration, registration)) {
      return this.loadVideoMetadata(streamId);
    }

    this.removeVideoSource(streamId);
    this.videos.set(streamId, {
      loading: new Map(),
      registration,
      session: new VideoSession(streamId, registration, this.options),
      syncedMetadata: null,
      lastUpload: null,
    });
    return this.loadVideoMetadata(streamId);
  }

  async loadImageSource(imageId: string): Promise<void> {
    const entry = this.images.get(imageId);
    if (!entry) {
      throw new LumenMediaError(
        "source_not_registered",
        `image source "${imageId}" is not registered`,
        { sourceId: imageId },
      );
    }
    if (this.target.hasImage(imageId)) {
      return;
    }

    const frame = await entry.session.load();
    if (this.images.get(imageId) === entry) {
      this.target.setImage(imageId, frame.width, frame.height, frame.rgba);
    }
  }

  /**
   * Hands the file `source` holds to the nodes that name `id`: a binary glTF (`.glb`) model to
   * `model_3d`, an `.hdr` or `.exr` file to `environment_map` params, a `.cube` file to
   * `color_grade`'s `lut_source`.
   */
  async registerFile(kind: FileMediaKind, id: string, source: MediaSourceInput): Promise<void> {
    const files = this.files[kind];
    let entry = files.get(id);
    if (!entry || !sameMediaInput(entry.source, source)) {
      this.removeFile(kind, id);
      entry = { abort: new AbortController(), source, upload: null };
      files.set(id, entry);
    }
    if (this.target.hasFile(kind, id)) {
      return;
    }

    const current = entry;
    current.upload ??= readSceneFile(kind, id, source, current.abort.signal)
      .then((bytes) => {
        if (files.get(id) === current) {
          this.target.setFile(kind, id, bytes);
        }
      })
      .finally(() => {
        current.upload = null;
      });
    await current.upload;
  }

  async loadVideoMetadata(streamId: string): Promise<VideoFrameMetadata> {
    const entry = this.requireVideoEntry(streamId);
    if (entry.syncedMetadata) {
      return entry.syncedMetadata;
    }

    const metadata = await entry.session.loadMetadata();
    if (this.videos.get(streamId) !== entry) {
      return metadata;
    }

    this.target.setVideoMetadata(
      streamId,
      metadata.width,
      metadata.height,
      metadata.frameCount,
      metadata.fps,
    );
    entry.syncedMetadata = metadata;
    return metadata;
  }

  async loadVideoFrame(streamId: string, frame: number): Promise<void> {
    await this.syncDecodedFrames(streamId, [frame]);
  }

  async loadFrameRequirements(requirements: FrameRequirements): Promise<void> {
    await Promise.all(requirements.images.map((imageId) => this.loadImageSource(imageId)));
    await Promise.all(
      requirements.videos.map((video) => this.syncDecodedFrames(video.streamId, video.frames)),
    );
  }

  private requireVideoEntry(streamId: string): VideoEntry {
    const entry = this.videos.get(streamId);
    if (!entry) {
      throw new LumenMediaError(
        "source_not_registered",
        `video source "${streamId}" is not registered`,
        { sourceId: streamId },
      );
    }
    return entry;
  }

  /** Decodes and uploads `frames`, which the wasm frame plan names as missing. */
  private async syncDecodedFrames(streamId: string, frames: Iterable<number>): Promise<void> {
    const entry = this.requireVideoEntry(streamId);
    const joined: Promise<void>[] = [];
    const wantedFrames: number[] = [];
    for (const frame of dedupeFrameNumbers(frames)) {
      const loading = entry.loading.get(frame);
      if (loading) {
        // A different picture in a shared batch may have failed. Retry only the
        // frames this caller needs, even when a seek reads several from one stream.
        joined.push(
          loading.batch
            ? loading.promise.catch((error) => {
                if (this.videos.get(streamId) !== entry) throw error;
                return this.syncDecodedFrames(streamId, [frame]);
              })
            : loading.promise,
        );
      } else {
        wantedFrames.push(frame);
      }
    }
    if (wantedFrames.length > 0) {
      const load = this.decodeAndUpload(streamId, entry, wantedFrames).finally(() => {
        for (const frame of wantedFrames) {
          if (entry.loading.get(frame)?.promise === load) {
            entry.loading.delete(frame);
          }
        }
      });
      const pending = { promise: load, batch: wantedFrames.length > 1 };
      for (const frame of wantedFrames) {
        entry.loading.set(frame, pending);
      }
      joined.push(load);
    }
    await Promise.all(joined);
  }

  private async decodeAndUpload(
    streamId: string,
    entry: VideoEntry,
    wantedFrames: number[],
  ): Promise<void> {
    const isCurrent = () => this.videos.get(streamId) === entry;
    let decodedFrames: Map<number, VideoFramePayload>;
    try {
      await this.loadVideoMetadata(streamId);
      decodedFrames = await entry.session.decodeFrames(wantedFrames);
    } catch (error) {
      // Removing a source cancels its reads, which is not a failure of this load.
      if (!isCurrent()) {
        return;
      }
      throw error;
    }

    try {
      for (const [frame, payload] of decodedFrames) {
        // A removed source's remaining pictures are closed below without being copied.
        if (!isCurrent()) {
          break;
        }
        const { identity } = payload.picture;
        const last = entry.lastUpload;
        const shared =
          last?.identity === identity && this.target.shareVideoFrame?.(streamId, last.frame, frame);
        decodedFrames.delete(frame);
        // Publish the identity in the same turn as the write, even when uploads overlap.
        const uploaded = () => {
          entry.lastUpload = { frame, identity };
        };
        if (shared) {
          uploaded();
          payload.picture.close();
        } else {
          // A frame being replaced mustn't be shared as the picture it showed before.
          entry.lastUpload = null;
          await syncVideoFrameToTarget(
            this.target,
            streamId,
            frame,
            payload,
            this.transferBuffers,
            isCurrent,
            uploaded,
          );
        }
      }
    } finally {
      for (const payload of decodedFrames.values()) {
        payload.picture.close();
      }
    }
  }
}
