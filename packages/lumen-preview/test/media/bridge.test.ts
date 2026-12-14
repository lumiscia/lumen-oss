import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { LumenMediaBridge } from "../../src/media/bridge.js";
import type {
  FileMediaKind,
  MediaRequestInit,
  NativeVideoFrameTarget,
} from "../../src/media/types.js";
import { Picture } from "../../src/media/video-decoder.js";
import { errorMediaFailure } from "../../src/session/errors.js";

type FakeFrame = {
  close: () => void;
  closed: boolean;
  copyTo: (rgba: Uint8Array) => Promise<unknown>;
};

const mock = vi.hoisted(() => ({
  audio: { packets: new Float64Array() } as never,
  frames: [] as { closed: boolean }[],
  inputs: [] as { disposed: boolean }[],
  decode: null as
    | (() => Promise<{ picture: Picture; width: number; height: number; rotation?: number }>)
    | null,
}));

vi.mock("../../src/media/video-session.js", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../src/media/video-session.js")>()),
  VideoSession: class {
    disposed = false;
    constructor() {
      mock.inputs.push(this);
    }
    dispose() {
      this.disposed = true;
    }
    async audioIndex() {
      return mock.audio;
    }
    async loadMetadata() {
      return { fps: 10, width: 1, height: 1, frameCount: 100 };
    }
    async decodeFrames(frames: number[]) {
      const results = new Map();
      for (const frame of frames) {
        results.set(
          frame,
          mock.decode
            ? await mock.decode()
            : { picture: picture(fakeFrame()), width: 1, height: 1 },
        );
      }
      return results;
    }
  },
}));

function fakeFrame(): FakeFrame {
  const frame: FakeFrame = {
    close: () => {
      frame.closed = true;
    },
    closed: false,
    copyTo: async () => {},
  };
  mock.frames.push(frame);
  return frame;
}

function picture(frame: FakeFrame): Picture {
  return new Picture(frame as unknown as VideoFrame);
}

/** A 2x2 I420 frame whose copy is `copyTo`. */
function i420(copyTo: () => Promise<PlaneLayout[]>) {
  return Object.assign(fakeFrame(), {
    format: "I420",
    colorSpace: {},
    visibleRect: { width: 2, height: 2 },
    allocationSize: () => 6,
    copyTo,
  });
}

const I420_LAYOUT = [
  { offset: 0, stride: 2 },
  { offset: 4, stride: 1 },
  { offset: 5, stride: 1 },
];

function fakeTarget(overrides: Partial<NativeVideoFrameTarget> = {}) {
  const frames = new Set<string>();
  const images = new Map<string, number>();
  const files = new Map<string, Uint8Array>();
  const target = {
    clear: () => {},
    hasFile: (kind: FileMediaKind, id: string) => files.has(`${kind}:${id}`),
    hasImage: (id: string) => images.has(id),
    hasVideoFrame: (id: string, frame: number) => frames.has(`${id}:${frame}`),
    removeFile: vi.fn((kind: FileMediaKind, id: string) => files.delete(`${kind}:${id}`)),
    removeFontFamily: () => {},
    removeImageSource: (id: string) => images.delete(id),
    removeVideoSource: (id: string) => {
      for (const key of frames) {
        if (key.startsWith(`${id}:`)) frames.delete(key);
      }
    },
    setFile: vi.fn((kind: FileMediaKind, id: string, bytes: Uint8Array) =>
      files.set(`${kind}:${id}`, bytes),
    ),
    setFont: () => {},
    setImage: vi.fn((id: string, width: number) => images.set(id, width)),
    setVideoFrameCacheBytes: () => {},
    setVideoFrame: vi.fn((id: string, frame: number) => frames.add(`${id}:${frame}`)),
    setVideoFrameYuv: vi.fn(),
    setVideoMetadata: vi.fn(),
    shareVideoFrame: vi.fn((id: string, from: number, frame: number) => {
      const held = frames.has(`${id}:${from}`);
      if (held) frames.add(`${id}:${frame}`);
      return held;
    }),
    ...overrides,
  };
  return { frames, target };
}

const FPS = { fps: 10 };

function deferred<T = void>() {
  let resolve: (value: T) => void = () => {};
  let reject: (reason: unknown) => void = () => {};
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, reject, resolve };
}

describe("LumenMediaBridge", () => {
  beforeEach(() => {
    mock.frames.length = 0;
    mock.inputs.length = 0;
    mock.decode = null;
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  describe("audio index", () => {
    it("is answered from a video only for the very blob it reads", async () => {
      const bridge = new LumenMediaBridge(fakeTarget().target);
      const blob = new Blob(["movie"]);
      const signal = new AbortController().signal;
      await bridge.registerVideoSource("clip", { source: { kind: "blob", blob }, ...FPS });
      await bridge.registerVideoSource("remote", { source: "https://a.test/v.mp4", ...FPS });

      expect(await bridge.audioIndex("clip", blob, signal)).toBe(mock.audio);
      expect(await bridge.audioIndex("clip", { kind: "blob", blob }, signal)).toBe(mock.audio);
      expect(await bridge.audioIndex("clip", new Blob(["movie"]), signal)).toBeUndefined();
      expect(await bridge.audioIndex("other", blob, signal)).toBeUndefined();
      expect(await bridge.audioIndex("remote", "https://a.test/v.mp4", signal)).toBeUndefined();
      expect(
        await bridge.audioIndex("remote", { kind: "url", url: "https://a.test/v.mp4" }, signal),
      ).toBe(undefined);

      await bridge.registerVideoSource("clip", { source: new Blob(["replaced"]), ...FPS });
      expect(await bridge.audioIndex("clip", blob, signal)).toBeUndefined();
    });
  });

  describe("video frames", () => {
    it("closes the frames it never uploaded when an upload fails", async () => {
      const { target } = fakeTarget({
        setVideoFrame: () => {
          throw new Error("upload failed");
        },
      });
      const bridge = new LumenMediaBridge(target);
      await bridge.registerVideoSource("clip", { source: "clip.mp4", ...FPS });

      await expect(
        bridge.loadFrameRequirements({
          images: [],
          videos: [{ streamId: "clip", frames: [0, 1, 2] }],
        }),
      ).rejects.toThrow("upload failed");

      expect(mock.frames).toHaveLength(3);
      expect(mock.frames.every((frame) => frame.closed)).toBe(true);
    });

    it("drops frames decoded for a source that was replaced under the same id", async () => {
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      await bridge.registerVideoSource("clip", { source: "old.mp4", ...FPS });

      const gate = deferred();
      mock.decode = async () => {
        await gate.promise;
        return { picture: picture(fakeFrame()), width: 1, height: 1 };
      };
      const stale = bridge.loadVideoFrame("clip", 1);
      await Promise.resolve();

      bridge.removeVideoSource("clip");
      await bridge.registerVideoSource("clip", { source: "new.mp4", ...FPS });
      gate.resolve();
      await stale;

      expect(target.setVideoFrame).not.toHaveBeenCalled();
      expect(mock.frames.every((frame) => frame.closed)).toBe(true);
    });

    it("drops a frame whose source is replaced while its pixels are being read", async () => {
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      await bridge.registerVideoSource("clip", { source: "old.mp4", ...FPS });

      const gate = deferred();
      const read = fakeFrame();
      read.copyTo = () => gate.promise;
      mock.decode = async () => {
        return { picture: picture(read), width: 1, height: 1 };
      };
      const stale = bridge.loadVideoFrame("clip", 0);
      await vi.waitFor(() => expect(mock.frames.length).toBeGreaterThan(0));
      await new Promise((resolve) => setTimeout(resolve));

      bridge.removeVideoSource("clip");
      gate.resolve();
      await stale;

      expect(target.setVideoFrame).not.toHaveBeenCalled();
      expect(read.closed).toBe(true);
    });

    it("sends rotated YUV frames unrotated with their display size to a target that takes planes", async () => {
      const setVideoFrameYuv = vi.fn();
      const { target } = fakeTarget({ setVideoFrameYuv });
      const bridge = new LumenMediaBridge(target);
      await bridge.registerVideoSource("clip", { source: "clip.mp4", ...FPS });
      const nv12 = {
        ...fakeFrame(),
        format: "NV12",
        colorSpace: {},
        visibleRect: { width: 4, height: 2 },
        allocationSize: () => 12,
        copyTo: async () => [
          { offset: 0, stride: 4 },
          { offset: 8, stride: 4 },
        ],
      };
      mock.decode = async () => {
        return { picture: picture(nv12), width: 2, height: 4, rotation: 90 };
      };

      await bridge.loadVideoFrame("clip", 0);

      expect(setVideoFrameYuv.mock.calls[0]?.slice(2, 5)).toEqual([4, 2, "NV12"]);
      expect(setVideoFrameYuv.mock.calls[0]?.slice(10, 13)).toEqual([90, 2, 4]);
    });

    it("reports an alpha picture that can't be read as that source's frame failing to decode", async () => {
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      await bridge.registerVideoSource("clip", { source: "clip.webm", ...FPS });
      const color = i420(async () => I420_LAYOUT);
      const alpha = i420(() => Promise.reject(new DOMException("detached", "InvalidStateError")));
      mock.decode = async () => ({
        picture: new Picture(color as unknown as VideoFrame, alpha as unknown as VideoFrame),
        width: 2,
        height: 2,
      });

      const error = await bridge.loadVideoFrame("clip", 3).catch((caught: unknown) => caught);

      expect(errorMediaFailure(error)).toMatchObject({ code: "media.decode", source: "clip" });
      expect(String(error)).toContain('video frame 3 failed to decode for "clip"');
      expect(target.setVideoFrameYuv).not.toHaveBeenCalled();
      expect(color.closed && alpha.closed).toBe(true);
    });

    it("drops its transfer buffers once no video source remains", async () => {
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      mock.decode = async () => ({
        picture: picture(i420(async () => I420_LAYOUT)),
        width: 2,
        height: 2,
      });
      const sent = () =>
        vi.mocked(target.setVideoFrameYuv).mock.calls.map((call) => call[5].buffer);

      await bridge.registerVideoSource("clip", { source: "clip.mp4", ...FPS });
      await bridge.loadVideoFrame("clip", 0);
      await bridge.loadVideoFrame("clip", 1);
      bridge.removeVideoSource("clip");
      await bridge.registerVideoSource("clip", { source: "clip.mp4", ...FPS });
      await bridge.loadVideoFrame("clip", 0);

      const [first, second, third] = sent();
      expect(second).toBe(first);
      expect(third).not.toBe(first);
    });

    it("stops copying a load's frames once its last source is removed or the bridge cleared", async () => {
      for (const remove of ["source", "clear"] as const) {
        const { target } = fakeTarget();
        const bridge = new LumenMediaBridge(target);
        await bridge.registerVideoSource("clip", { source: "clip.mp4", ...FPS });
        let release = () => {};
        const gate = new Promise<void>((resolve) => (release = resolve));
        const first = i420(async () => {
          await gate;
          return I420_LAYOUT;
        });
        const second = i420(async () => I420_LAYOUT);
        const copied = [vi.spyOn(first, "copyTo"), vi.spyOn(second, "copyTo")];
        const closed = [vi.spyOn(first, "close"), vi.spyOn(second, "close")];
        const pictures = [first, second];
        mock.decode = async () => ({ picture: picture(pictures.shift()!), width: 2, height: 2 });

        const load = bridge.loadFrameRequirements({
          images: [],
          videos: [{ streamId: "clip", frames: [0, 1] }],
        });
        await vi.waitFor(() => expect(copied[0]).toHaveBeenCalled());
        if (remove === "source") {
          bridge.removeVideoSource("clip");
        } else {
          bridge.clear();
        }
        release();
        await load;

        expect(copied[1]).not.toHaveBeenCalled();
        expect(closed.map((close) => close.mock.calls.length)).toEqual([1, 1]);
        expect(target.setVideoFrameYuv).not.toHaveBeenCalled();
        const pool = (bridge as unknown as { transferBuffers: { idle: unknown[] } })
          .transferBuffers;
        expect(pool.idle).toEqual([]);
      }
    });

    it.each([[7], [7, 10]].map((frames) => ({ frames })))(
      "loads $frames when another upload in its speculative batch fails",
      async ({ frames }) => {
        const { target } = fakeTarget({
          setVideoFrame: (_id, frame) => {
            if (frame === 4) throw new Error("bad frame");
          },
        });
        const bridge = new LumenMediaBridge(target);
        await bridge.registerVideoSource("clip", { source: "clip.mp4", ...FPS });
        const ahead = bridge.loadFrameRequirements({
          images: [],
          videos: [{ streamId: "clip", frames: [4, 5, 6, 7] }],
        });
        await Promise.resolve();
        const playhead = bridge.loadFrameRequirements({
          images: [],
          videos: [{ streamId: "clip", frames }],
        });
        await expect(ahead).rejects.toThrow("bad frame");
        await expect(playhead).resolves.toBeUndefined();
        await expect(bridge.loadVideoFrame("clip", 4)).rejects.toThrow("bad frame");
      },
    );

    it("shares a held picture only with frames that show that same picture", async () => {
      const { frames, target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      await bridge.registerVideoSource("clip", { source: "clip.mp4", ...FPS });
      // Every picture has one timestamp, so only identity tells them apart.
      const [a, b] = [{}, {}];
      const shows = [a, a, b, a, a];
      mock.decode = async () => {
        const frame = Object.assign(fakeFrame(), { timestamp: 0 });
        return { picture: new Picture(frame as never, null, shows.shift()), width: 1, height: 1 };
      };

      await bridge.loadFrameRequirements({
        images: [],
        videos: [{ streamId: "clip", frames: [0, 1, 2] }],
      });
      await bridge.loadVideoFrame("clip", 3);
      frames.delete("clip:3");
      await bridge.loadVideoFrame("clip", 4);

      const uploaded = vi.mocked(target.setVideoFrame).mock.calls.map((call) => call[1]);
      expect(uploaded).toEqual([0, 2, 3, 4]);
      expect(vi.mocked(target.shareVideoFrame!).mock.calls).toEqual([
        ["clip", 0, 1],
        ["clip", 3, 4],
      ]);
      expect(mock.frames.every((frame) => frame.closed)).toBe(true);

      const older: NativeVideoFrameTarget = fakeTarget().target;
      delete older.shareVideoFrame;
      const olderBridge = new LumenMediaBridge(older);
      await olderBridge.registerVideoSource("clip", { source: "clip.mp4", ...FPS });
      shows.push(a, a);
      await olderBridge.loadFrameRequirements({
        images: [],
        videos: [{ streamId: "clip", frames: [0, 1] }],
      });
      expect(vi.mocked(older.setVideoFrame).mock.calls.map((call) => call[1])).toEqual([0, 1]);
    });

    it("joins a frame that is still loading instead of decoding it again", async () => {
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      await bridge.registerVideoSource("clip", { source: "clip.mp4", ...FPS });
      const gate = deferred();
      mock.decode = async () => {
        await gate.promise;
        return { picture: picture(fakeFrame()), width: 1, height: 1 };
      };

      const ahead = bridge.loadFrameRequirements({
        images: [],
        videos: [{ streamId: "clip", frames: [1, 2] }],
      });
      await new Promise((resolve) => setTimeout(resolve));
      const playhead = bridge.loadVideoFrame("clip", 1);
      gate.resolve();
      await Promise.all([ahead, playhead]);
      expect(mock.frames).toHaveLength(2);

      await bridge.loadVideoFrame("clip", 1);
      expect(mock.frames).toHaveLength(3);
    });
  });

  describe("video sessions", () => {
    it("always disposes the input", async () => {
      const bridge = new LumenMediaBridge(fakeTarget().target);
      await bridge.registerVideoSource("clip", { source: "clip.mp4", ...FPS });
      await bridge.loadVideoFrame("clip", 0);

      bridge.removeVideoSource("clip");

      await vi.waitFor(() => expect(mock.inputs[0]?.disposed).toBe(true));
    });

    it("drops a frame load whose source is removed and whose read is cancelled", async () => {
      const bridge = new LumenMediaBridge(fakeTarget().target);
      await bridge.registerVideoSource("clip", { source: "clip.mp4", ...FPS });
      const gate = deferred();
      mock.decode = async () => {
        await gate.promise;
        return { picture: picture(fakeFrame()), width: 1, height: 1 };
      };

      const loading = bridge.loadVideoFrame("clip", 0);
      await new Promise((resolve) => setTimeout(resolve));
      bridge.removeVideoSource("clip");
      gate.reject(new Error("Input has been disposed."));

      await expect(loading).resolves.toBeUndefined();
    });

    it("keeps a session for equal inputs", async () => {
      const bridge = new LumenMediaBridge(fakeTarget().target);

      await bridge.registerVideoSource("clip", {
        source: { kind: "url", url: "https://a.test/v.mp4" },
        ...FPS,
      });
      await bridge.registerVideoSource("clip", {
        source: { kind: "url", url: "https://a.test/v.mp4" },
        ...FPS,
      });
      expect(mock.inputs).toHaveLength(1);
    });
  });

  describe("clear", () => {
    it("uploads nothing that was loading", async () => {
      const slow = deferred();
      vi.stubGlobal("createImageBitmap", async () => {
        await slow.promise;
        return { close: () => {}, height: 1, width: 1 };
      });
      vi.stubGlobal(
        "OffscreenCanvas",
        class {
          getContext() {
            return {
              drawImage: () => {},
              getImageData: () => ({ data: new Uint8ClampedArray(4) }),
            };
          }
        },
      );
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);

      const image = bridge.registerImageSource("logo", new Blob(["1"]));
      await new Promise((resolve) => setTimeout(resolve));
      bridge.clear();
      slow.resolve();
      await image;

      expect(target.setImage).not.toHaveBeenCalled();
    });
  });

  describe("images", () => {
    function stubImageDecoding(createImageBitmap: (blob: Blob) => Promise<unknown>) {
      vi.stubGlobal("createImageBitmap", createImageBitmap);
      vi.stubGlobal(
        "OffscreenCanvas",
        class {
          getContext() {
            return {
              drawImage: () => {},
              getImageData: () => ({ data: new Uint8ClampedArray(4) }),
            };
          }
        },
      );
    }
    const bitmap = (width: number) => ({ close: () => {}, height: 1, width });

    it("retries an image after a failed load", async () => {
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      const source = new Blob(["image"]);

      stubImageDecoding(() => Promise.reject(new Error("offline")));
      await expect(bridge.registerImageSource("logo", source)).rejects.toThrow("offline");

      stubImageDecoding(async () => bitmap(2));
      await bridge.registerImageSource("logo", source);
      expect(target.setImage).toHaveBeenCalledOnce();

      await bridge.registerImageSource("logo", source);
      expect(target.setImage).toHaveBeenCalledOnce();
    });

    it("ignores a load from before the id was removed and registered again", async () => {
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      const oldDecode = deferred<unknown>();
      const newDecode = deferred<unknown>();
      const decodes = [oldDecode, newDecode];
      stubImageDecoding(() => decodes.shift()!.promise);

      const stale = bridge.registerImageSource("logo", new Blob(["old"]));
      await new Promise((resolve) => setTimeout(resolve));
      bridge.removeImageSource("logo");
      const current = bridge.registerImageSource("logo", new Blob(["new"]));
      await new Promise((resolve) => setTimeout(resolve));

      newDecode.resolve(bitmap(2));
      await current;
      oldDecode.resolve(bitmap(1));
      await stale;

      expect(target.setImage).toHaveBeenCalledOnce();
      expect(vi.mocked(target.setImage).mock.calls[0]?.[1]).toBe(2);
    });
  });

  describe("files", () => {
    it("hands over a model's bytes once, and removes it", async () => {
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      const source = new Uint8Array([0x67, 0x6c, 0x54, 0x46]);

      await bridge.registerFile("model", "fox", source);
      await bridge.registerFile("model", "fox", source);
      expect(target.setFile).toHaveBeenCalledOnce();
      expect(vi.mocked(target.setFile).mock.calls[0]).toEqual(["model", "fox", source]);

      bridge.removeFile("model", "fox");
      expect(target.removeFile).toHaveBeenCalledWith("model", "fox");
    });

    it("hands over a model once when the same source is registered twice at a time", async () => {
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      const source = new Uint8Array([0x67, 0x6c, 0x54, 0x46]);

      await Promise.all([
        bridge.registerFile("model", "fox", source),
        bridge.registerFile("model", "fox", source),
      ]);
      expect(target.setFile).toHaveBeenCalledOnce();
    });

    it("hands an environment map to the target as one, apart from models", async () => {
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      const bytes = new Uint8Array([0x23, 0x3f]);

      await bridge.registerFile("environment", "sky.hdr", bytes);
      await bridge.registerFile("environment", "sky.hdr", bytes);
      expect(target.setFile).toHaveBeenCalledOnce();
      expect(vi.mocked(target.setFile).mock.calls[0]).toEqual(["environment", "sky.hdr", bytes]);
      expect(target.hasFile("model", "sky.hdr")).toBe(false);

      bridge.removeFile("environment", "sky.hdr");
      expect(target.hasFile("environment", "sky.hdr")).toBe(false);
    });

    it("names the model in a failed fetch", async () => {
      vi.stubGlobal(
        "fetch",
        async () => new Response(null, { status: 404, statusText: "Not Found" }),
      );
      const bridge = new LumenMediaBridge(fakeTarget().target);

      await expect(
        bridge.registerFile("model", "fox", "https://a.test/fox.glb"),
      ).rejects.toMatchObject({
        code: "invalid_source",
        message: 'model source "fox" failed to load: failed to load media source: 404 Not Found',
        sourceId: "fox",
      });
    });

    it("aborts a read when either the caller's signal or the lifecycle's does", async () => {
      const signals: AbortSignal[] = [];
      vi.stubGlobal("fetch", (_url: string, init?: RequestInit) => {
        signals.push(init?.signal as AbortSignal);
        return new Promise<Response>(() => {});
      });
      const caller = new AbortController();
      const bridge = new LumenMediaBridge(fakeTarget().target);
      void bridge
        .registerImageSource("logo", {
          kind: "url",
          url: "https://a.test/logo.png",
          // The type omits `signal`, but plain JavaScript callers can still pass one.
          options: { requestInit: { signal: caller.signal } as MediaRequestInit },
        })
        .catch(() => {});
      await new Promise((resolve) => setTimeout(resolve));
      expect(signals[0]?.aborted).toBe(false);

      caller.abort();

      expect(signals[0]?.aborted).toBe(true);
    });

    it("cancels the reads of an image, model or environment map removed while loading", async () => {
      const signals: AbortSignal[] = [];
      vi.stubGlobal("fetch", (_url: string, init?: RequestInit) => {
        if (init?.signal) {
          signals.push(init.signal);
        }
        return new Promise<Response>(() => {});
      });
      const { target } = fakeTarget();
      const bridge = new LumenMediaBridge(target);
      void bridge.registerImageSource("logo", "https://a.test/logo.png").catch(() => {});
      void bridge.registerFile("model", "fox", "https://a.test/fox.glb").catch(() => {});
      void bridge.registerFile("environment", "sky", "https://a.test/sky.hdr").catch(() => {});
      await new Promise((resolve) => setTimeout(resolve));
      expect(signals).toHaveLength(3);

      bridge.removeImageSource("logo");
      bridge.removeFile("model", "fox");
      bridge.removeFile("environment", "sky");

      expect(signals.map(({ aborted }) => aborted)).toEqual([true, true, true]);
    });
  });
});
