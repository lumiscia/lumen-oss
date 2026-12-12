import { afterEach, describe, expect, it, vi } from "vitest";

import { PictureDecoder } from "../../src/media/video-decoder.js";

/** A 2x2 picture whose planes hold `planes`, one byte a sample. */
function fakePicture(timestamp: number, format: string, planes: number[][]) {
  const bytes = planes.flat();
  let offset = 0;
  const layout = planes.map((plane) => {
    const entry = { offset, stride: plane.length === 4 ? 2 : 1 };
    offset += plane.length;
    return entry;
  });
  return {
    timestamp,
    duration: null,
    format,
    codedWidth: 2,
    codedHeight: 2,
    displayWidth: 2,
    displayHeight: 2,
    visibleRect: { width: 2, height: 2 },
    colorSpace: { toJSON: () => ({ matrix: "bt709" }) },
    allocationSize: () => bytes.length,
    copyTo: async (destination: Uint8Array) => {
      destination.set(bytes);
      return layout;
    },
    close: vi.fn(),
  };
}

/** Decoders that output a picture for each chunk straight away: colour first, then alpha. */
function stubDecoders(
  picture: (timestamp: number, alpha: boolean) => ReturnType<typeof fakePicture>,
) {
  let created = 0;
  vi.stubGlobal(
    "VideoDecoder",
    class {
      decodeQueueSize = 0;
      private readonly alpha = created++ === 1;
      constructor(private readonly init: { output(frame: unknown): void }) {}
      configure() {}
      decode(chunk: { timestamp: number }) {
        this.init.output(picture(chunk.timestamp, this.alpha));
      }
    },
  );
  vi.stubGlobal(
    "EncodedVideoChunk",
    class {
      constructor(init: object) {
        Object.assign(this, init);
      }
    },
  );
}

const packet = (timestamp: number, alpha: boolean) => ({
  data: new Uint8Array(1),
  alpha: alpha ? new Uint8Array(1) : null,
  timestamp,
  duration: 1,
  key: true,
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("PictureDecoder", () => {
  it("pairs a picture with its VP9 alpha picture without copying either", () => {
    const pictures: ReturnType<typeof fakePicture>[] = [];
    stubDecoders((timestamp, alpha) => {
      const picture = alpha
        ? fakePicture(timestamp, "I420", [[9, 8, 7, 6], [0], [0]])
        : fakePicture(timestamp, "I420", [[1, 2, 3, 4], [5], [6]]);
      pictures.push(picture);
      return picture;
    });
    const decoder = new PictureDecoder({ codec: "vp09.00.10.08" }, true);
    decoder.decode(packet(5, true));

    expect(decoder.peek()).toBe(5);
    const picture = decoder.take();

    expect(picture.color).toBe(pictures[0]);
    expect(picture.alpha).toBe(pictures[1]);
    expect(picture.timestamp).toBe(5);
    picture.close();
    expect(pictures.every((frame) => frame.close.mock.calls.length === 1)).toBe(true);
  });

  it("takes a picture without an alpha packet as opaque", () => {
    const color = fakePicture(0, "I420", [[1, 2, 3, 4], [5], [6]]);
    stubDecoders(() => color);
    const decoder = new PictureDecoder({ codec: "vp09.00.10.08" }, true);
    decoder.decode(packet(0, false));

    const picture = decoder.take();
    expect(picture.color).toBe(color);
    expect(picture.alpha).toBeNull();
  });

  it("says which pictures can't carry alpha and closes both", () => {
    const pictures: ReturnType<typeof fakePicture>[] = [];
    stubDecoders((timestamp) => {
      const picture = fakePicture(timestamp, "NV12", [
        [1, 2, 3, 4],
        [5, 6],
      ]);
      pictures.push(picture);
      return picture;
    });
    const decoder = new PictureDecoder({ codec: "vp09.00.10.08" }, true);
    decoder.decode(packet(0, true));

    expect(() => decoder.take()).toThrow(
      "VP9 alpha needs 8-bit 4:2:0 pictures, but this browser decoded NV12 colour and NV12 alpha",
    );
    expect(pictures).toHaveLength(2);
    expect(pictures.every((frame) => frame.close.mock.calls.length === 1)).toBe(true);
  });
});
