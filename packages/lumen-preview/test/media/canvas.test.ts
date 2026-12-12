import { describe, expect, it, vi } from "vitest";

import {
  createVideoFramePayload,
  decodeImageBitmapToRgba,
  decodeImageBlob,
  syncVideoFrameToTarget,
} from "../../src/media/canvas.js";
import { TransferBuffers } from "../../src/media/transfer-buffers.js";
import type { NativeVideoFrameTarget } from "../../src/media/types.js";
import { Picture } from "../../src/media/video-decoder.js";

function fakeFrame(format: string | null, colorSpace: VideoColorSpaceInit) {
  return {
    format,
    colorSpace,
    visibleRect: { width: 4, height: 2 },
    allocationSize: () => 12,
    copyTo: vi.fn(async () => [
      { offset: 0, stride: 4 },
      { offset: 8, stride: 4 },
    ]),
    close: vi.fn(),
  } as unknown as VideoFrame;
}

/** A 2D canvas whose pixels read back as `pixels`, as `OffscreenCanvas` or `document`'s. */
function stubCanvas(pixels: number[], kind: "offscreen" | "document" = "offscreen") {
  const context = {
    drawImage: vi.fn(),
    getImageData: vi.fn(() => ({ data: Uint8ClampedArray.from(pixels) })),
  };
  const getContext = vi.fn(() => context);
  if (kind === "offscreen") {
    vi.stubGlobal(
      "OffscreenCanvas",
      class {
        getContext = getContext;
      },
    );
  } else {
    vi.stubGlobal("document", { createElement: () => ({ getContext }) });
  }
  return { context, getContext };
}

function fakeTarget() {
  return {
    setVideoFrame: vi.fn(),
    setVideoFrameYuv: vi.fn(),
  } as unknown as NativeVideoFrameTarget & {
    setVideoFrame: ReturnType<typeof vi.fn>;
    setVideoFrameYuv: ReturnType<typeof vi.fn>;
  };
}

/** A 2x2 I420 picture whose planes hold `planes` packed, one byte a sample. */
function planarFrame(planes: number[][]) {
  const bytes = planes.flat();
  let offset = 0;
  const layout = planes.map((plane) => {
    const entry = { offset, stride: plane.length === 4 ? 2 : 1 };
    offset += plane.length;
    return entry;
  });
  return {
    format: "I420",
    codedWidth: 2,
    codedHeight: 2,
    visibleRect: { width: 2, height: 2 },
    colorSpace: {},
    allocationSize: () => bytes.length,
    copyTo: vi.fn(async (destination: Uint8Array) => {
      destination.set(bytes);
      return layout.map((plane) => ({ ...plane }));
    }),
    close: vi.fn(),
  } as unknown as VideoFrame & { close: ReturnType<typeof vi.fn> };
}

function sync(
  target: NativeVideoFrameTarget,
  frame: VideoFrame,
  width: number,
  height: number,
  options: Parameters<typeof createVideoFramePayload>[3] = {},
) {
  const payload = createVideoFramePayload(new Picture(frame), width, height, options);
  return syncVideoFrameToTarget(target, "clip", 0, payload, new TransferBuffers());
}

describe("syncVideoFrameToTarget", () => {
  it("copies a picture and its alpha picture into one buffer as I420A and closes both", async () => {
    const target = fakeTarget();
    const color = planarFrame([[1, 2, 3, 4], [5], [6]]);
    const alpha = planarFrame([[9, 8, 7, 6], [0], [0]]);
    const payload = createVideoFramePayload(new Picture(color, alpha), 2, 2, { rotation: 180 });

    await syncVideoFrameToTarget(target, "clip", 4, payload, new TransferBuffers());

    const [, frame, width, height, format, data, offsets, strides] =
      target.setVideoFrameYuv.mock.calls[0]!;
    expect([frame, width, height, format]).toEqual([4, 2, 2, "I420A"]);
    // The alpha picture's chroma follows its luma in the buffer, but isn't sent.
    expect([...(data as Uint8Array)]).toEqual([1, 2, 3, 4, 5, 6, 9, 8, 7, 6]);
    expect(offsets).toEqual(Uint32Array.from([0, 4, 5, 6]));
    expect(strides).toEqual(Uint32Array.from([2, 1, 1, 2]));
    expect(target.setVideoFrameYuv.mock.calls[0]?.slice(10, 13)).toEqual([180, 2, 2]);
    expect(color.close).toHaveBeenCalledTimes(1);
    expect(alpha.close).toHaveBeenCalledTimes(1);
  });

  it("reuses one buffer for sequential frames and grows it for a larger one", async () => {
    const target = fakeTarget();
    const buffers = new TransferBuffers();
    const send = (frame: VideoFrame) =>
      syncVideoFrameToTarget(
        target,
        "clip",
        0,
        createVideoFramePayload(new Picture(frame), 2, 2),
        buffers,
      );
    const buffer = (call: number) =>
      (target.setVideoFrameYuv.mock.calls[call]![5] as Uint8Array).buffer;

    await send(planarFrame([[1, 2, 3, 4], [5], [6]]));
    await send(planarFrame([[1, 2, 3, 4], [5], [6]]));
    await send(
      planarFrame([
        [1, 2, 3, 4, 5, 6, 7, 8],
        [5, 6],
        [7, 8],
      ]),
    );
    await send(planarFrame([[1, 2, 3, 4], [5], [6]]));

    expect(buffer(1)).toBe(buffer(0));
    expect(buffer(2)).not.toBe(buffer(0));
    expect(buffer(2).byteLength).toBe(12);
    expect(buffer(3)).toBe(buffer(2));
  });

  it("gives each copy in flight a buffer of its own", async () => {
    const target = fakeTarget();
    const buffers = new TransferBuffers();
    let release = () => {};
    const gate = new Promise<void>((resolve) => (release = resolve));
    const held = planarFrame([[1, 2, 3, 4], [5], [6]]);
    const copy = held.copyTo;
    held.copyTo = vi.fn(async (destination: Uint8Array) => {
      await gate;
      return copy(destination);
    }) as typeof held.copyTo;
    const payload = (frame: VideoFrame) => createVideoFramePayload(new Picture(frame), 2, 2);

    const first = syncVideoFrameToTarget(target, "a", 0, payload(held), buffers);
    await syncVideoFrameToTarget(
      target,
      "b",
      0,
      payload(planarFrame([[9, 9, 9, 9], [9], [9]])),
      buffers,
    );
    release();
    await first;

    const [b, a] = target.setVideoFrameYuv.mock.calls.map((call) => call[5] as Uint8Array);
    expect(a!.buffer).not.toBe(b!.buffer);
    expect([...a!]).toEqual([1, 2, 3, 4, 5, 6]);
    expect([...b!]).toEqual([9, 9, 9, 9, 9, 9]);
  });

  it("sends native planes with the source's matrix, the copied samples' range and the rotation", async () => {
    const target = fakeTarget();
    // Safari reports its own BT.709 full-range output on the frame, whatever the source says.
    const frame = fakeFrame("NV12", { matrix: "bt709", fullRange: true });
    const payload = createVideoFramePayload(new Picture(frame), 2, 4, {
      sourceColorSpace: {
        matrix: "smpte170m",
        fullRange: false,
        // TypeScript's DOM types don't list the wide-gamut and HDR tags yet.
        primaries: "smpte432" as VideoColorPrimaries,
        transfer: "hlg" as VideoTransferCharacteristics,
      },
      rotation: 90,
    });

    await syncVideoFrameToTarget(target, "clip", 3, payload, new TransferBuffers());

    expect(frame.copyTo).toHaveBeenCalledWith(expect.any(Uint8Array));
    expect(target.setVideoFrameYuv).toHaveBeenCalledWith(
      "clip",
      3,
      4,
      2,
      "NV12",
      expect.any(Uint8Array),
      Uint32Array.from([0, 8]),
      Uint32Array.from([4, 4]),
      "smpte170m",
      true,
      90,
      2,
      4,
      "smpte432",
      "hlg",
    );
    expect(target.setVideoFrame).not.toHaveBeenCalled();
    expect(frame.close).toHaveBeenCalled();
  });

  it("leaves the matrix to the engine for untagged sources and takes the source's range", async () => {
    const target = fakeTarget();
    await sync(target, fakeFrame("I420P10", {}), 4, 2, { sourceColorSpace: { fullRange: true } });

    expect(target.setVideoFrameYuv.mock.calls[0]?.slice(4, 5)).toEqual(["I420P10"]);
    expect(target.setVideoFrameYuv.mock.calls[0]?.slice(8)).toEqual([
      undefined,
      true,
      0,
      4,
      2,
      undefined,
      undefined,
    ]);
  });

  it("copies RGB frames natively and swizzles them to RGBA", async () => {
    const target = fakeTarget();
    const frame = fakeFrame("BGRX", {});
    vi.mocked(frame.copyTo).mockImplementation(async (destination) => {
      (destination as Uint8Array).set([1, 2, 3, 0]);
      return [];
    });

    await sync(target, frame, 1, 1);

    expect(target.setVideoFrameYuv).not.toHaveBeenCalled();
    expect(frame.copyTo).toHaveBeenCalledWith(expect.any(Uint8Array), {
      layout: [{ offset: 0, stride: 4 }],
    });
    expect(target.setVideoFrame).toHaveBeenCalledWith(
      "clip",
      0,
      1,
      1,
      Uint8Array.from([3, 2, 1, 255]),
    );
  });

  it("copies RGB frames tagged sRGB, BT.709 or BT.601 natively", async () => {
    for (const colorSpace of [
      { primaries: "bt709", transfer: "iec61966-2-1" },
      { primaries: "bt709", transfer: "bt709" },
      { primaries: "smpte170m", transfer: "smpte170m" },
    ] as const) {
      const target = fakeTarget();
      const frame = fakeFrame("RGBA", colorSpace);

      await sync(target, frame, 1, 1);

      expect(frame.copyTo).toHaveBeenCalledWith(expect.any(Uint8Array), {
        layout: [{ offset: 0, stride: 4 }],
      });
    }
  });

  it("converts RGB frames in other primaries or transfers to sRGB on a canvas", async () => {
    const colorSpaces: VideoColorSpaceInit[] = [
      // TypeScript's DOM types don't list the wide-gamut and linear tags yet.
      { primaries: "smpte432" as VideoColorPrimaries, transfer: "iec61966-2-1" },
      { primaries: "bt709", transfer: "linear" as VideoTransferCharacteristics },
    ];
    for (const colorSpace of colorSpaces) {
      const { context, getContext } = stubCanvas([213, 115, 0, 255]);
      try {
        const target = fakeTarget();
        const frame = fakeFrame("BGRA", colorSpace);

        await sync(target, frame, 1, 1);

        expect(frame.copyTo).not.toHaveBeenCalled();
        expect(getContext).toHaveBeenCalledWith("2d", { colorSpace: "srgb" });
        expect(context.drawImage).toHaveBeenCalledWith(frame, 0, 0, 1, 1);
        expect(context.getImageData).toHaveBeenCalledWith(0, 0, 1, 1, { colorSpace: "srgb" });
        expect(target.setVideoFrame).toHaveBeenCalledWith(
          "clip",
          0,
          1,
          1,
          Uint8Array.from([213, 115, 0, 255]),
        );
        expect(frame.close).toHaveBeenCalled();
      } finally {
        vi.unstubAllGlobals();
      }
    }
  });

  it("asks the browser for sRGB RGBA from frames without a pixel format", async () => {
    const target = fakeTarget();
    const frame = fakeFrame(null, { primaries: "smpte432" as VideoColorPrimaries });

    await sync(target, frame, 2, 1);

    expect(frame.copyTo).toHaveBeenCalledWith(expect.any(Uint8Array), {
      format: "RGBA",
      layout: [{ offset: 0, stride: 8 }],
      colorSpace: "srgb",
    });
  });
});

describe("TransferBuffers", () => {
  it("drops a buffer given back after it was cleared", () => {
    const buffers = new TransferBuffers();
    const kept = buffers.take(8);
    buffers.give(kept);
    const inFlight = buffers.take(8);
    expect(inFlight).toBe(kept);

    buffers.clear();
    buffers.give(inFlight);

    expect(buffers.take(8)).not.toBe(kept);
  });
});

describe("decodeImageBitmapToRgba", () => {
  it("draws and reads the image back in sRGB, on either kind of canvas", async () => {
    for (const kind of ["offscreen", "document"] as const) {
      const { context, getContext } = stubCanvas([1, 2, 3, 4], kind);
      try {
        const bitmap = { width: 1, height: 1, close: vi.fn() } as unknown as ImageBitmap;

        const frame = await decodeImageBitmapToRgba(bitmap);

        expect(getContext).toHaveBeenCalledWith(
          "2d",
          kind === "document"
            ? { colorSpace: "srgb", willReadFrequently: true }
            : { colorSpace: "srgb" },
        );
        expect(context.drawImage).toHaveBeenCalledWith(bitmap, 0, 0);
        expect(context.getImageData).toHaveBeenCalledWith(0, 0, 1, 1, { colorSpace: "srgb" });
        expect(frame).toEqual({ width: 1, height: 1, rgba: Uint8Array.from([1, 2, 3, 4]) });
        expect(bitmap.close).toHaveBeenCalled();
      } finally {
        vi.unstubAllGlobals();
      }
    }
  });
});

describe("decodeImageBlob", () => {
  it("asks the browser to honour the image's colour profile", async () => {
    const createImageBitmap = vi.fn(async () => ({}));
    vi.stubGlobal("createImageBitmap", createImageBitmap);
    try {
      const blob = new Blob([]);
      await decodeImageBlob(blob);
      expect(createImageBitmap).toHaveBeenCalledWith(blob, { colorSpaceConversion: "default" });
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
