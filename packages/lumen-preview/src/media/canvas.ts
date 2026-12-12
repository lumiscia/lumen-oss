import type {
  DecodedImageFrame,
  NativeVideoFrameTarget,
  VideoFramePayload,
  VideoFramePixels,
} from "./types.js";

/** A 2D canvas in sRGB, which renders treat images and video as. */
export function createCanvas(width: number, height: number) {
  if (typeof document !== "undefined") {
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const context = canvas.getContext("2d", { colorSpace: "srgb", willReadFrequently: true });
    if (!context) {
      throw new Error("2D canvas context is unavailable");
    }

    return { canvas, context };
  }

  if (typeof OffscreenCanvas !== "undefined") {
    const canvas = new OffscreenCanvas(width, height);
    const context = canvas.getContext("2d", { colorSpace: "srgb" });
    if (!context) {
      throw new Error("2D offscreen canvas context is unavailable");
    }

    return { canvas, context };
  }

  throw new Error("A canvas implementation is required to bridge media into lumen-preview");
}

/**
 * Decodes an image as a render does: its embedded colour profile is honoured and its colour
 * converted to 8-bit sRGB, whatever the display. Colour outside sRGB is clipped, and 16-bit images
 * arrive at 8 bits.
 */
export function decodeImageBlob(blob: Blob): Promise<ImageBitmap> {
  return createImageBitmap(blob, { colorSpaceConversion: "default" });
}

export async function decodeImageBitmapToRgba(bitmap: ImageBitmap): Promise<DecodedImageFrame> {
  try {
    const { context } = createCanvas(bitmap.width, bitmap.height);
    context.drawImage(bitmap, 0, 0);
    const rgba = new Uint8Array(
      context.getImageData(0, 0, bitmap.width, bitmap.height, { colorSpace: "srgb" }).data,
    );
    return { width: bitmap.width, height: bitmap.height, rgba };
  } finally {
    bitmap.close?.();
  }
}

export async function decodeVideoFramePixels(
  payload: VideoFramePayload,
): Promise<VideoFramePixels> {
  const { videoFrame, width, height } = payload;
  const rgba = new Uint8Array(width * height * 4);
  const layout = [{ offset: 0, stride: width * 4 }];
  const rgbFrame = !!videoFrame.format && RGB_FORMATS.has(videoFrame.format);
  if (rgbFrame && !readsAsSrgb(videoFrame.colorSpace)) {
    // Safari ignores `format` on RGB frames, so colour in other primaries or another transfer is
    // converted by drawing the frame on an sRGB canvas, which every browser colour-manages.
    const { context } = createCanvas(width, height);
    context.drawImage(videoFrame, 0, 0, width, height);
    rgba.set(context.getImageData(0, 0, width, height, { colorSpace: "srgb" }).data);
  } else if (rgbFrame) {
    // Safari ignores `format` and copies the native layout, so RGB frames are copied as they are.
    await videoFrame.copyTo(rgba, { layout });
    if (videoFrame.format.startsWith("BGR")) {
      for (let i = 0; i < rgba.length; i += 4) {
        const blue = rgba[i]!;
        rgba[i] = rgba[i + 2]!;
        rgba[i + 2] = blue;
      }
    }
    if (videoFrame.format.endsWith("X")) {
      for (let i = 3; i < rgba.length; i += 4) {
        rgba[i] = 255;
      }
    }
  } else {
    await videoFrame.copyTo(rgba, { format: "RGBA", layout, colorSpace: "srgb" });
  }

  return { width, height, rgba, videoFrame };
}

export function createVideoFramePayload(
  videoFrame: VideoFrame,
  width: number,
  height: number,
  { sourceColorSpace, rotation }: Pick<VideoFramePayload, "sourceColorSpace" | "rotation"> = {},
): VideoFramePayload {
  return {
    width,
    height,
    videoFrame,
    ...(sourceColorSpace && { sourceColorSpace }),
    ...(rotation && { rotation }),
  };
}

/** Whether `target` takes YUV planes, which the engine rotates itself. */
export function takesYuvPlanes(target: NativeVideoFrameTarget): boolean {
  return (
    typeof target.setVideoFrameYuv === "function" &&
    typeof target.setVideoFrameObject !== "function"
  );
}

/** Whether the frame's native planes are a YUV layout the engine converts. */
export function isYuvVideoFrame(videoFrame: VideoFrame): boolean {
  return !!videoFrame.format && YUV_FORMATS.has(videoFrame.format);
}

/**
 * Bakes a rotation clockwise into a new frame `width` by `height`, its size once turned, because
 * `VideoFrame.copyTo` returns coded pixels. The canvas stores colour premultiplied, so colour at
 * partial alpha comes back rounded rather than as the file's own values.
 */
export function createUprightVideoFrame(
  videoFrame: VideoFrame,
  rotation: 0 | 90 | 180 | 270,
  width: number,
  height: number,
): VideoFrame {
  const { canvas, context } = createCanvas(width, height);
  const [drawWidth, drawHeight] = rotation % 180 === 0 ? [width, height] : [height, width];
  context.translate(width / 2, height / 2);
  context.rotate((rotation * Math.PI) / 180);
  context.drawImage(videoFrame, -drawWidth / 2, -drawHeight / 2, drawWidth, drawHeight);
  return new VideoFrame(canvas, { timestamp: videoFrame.timestamp });
}

export async function syncVideoFrameToTarget(
  target: NativeVideoFrameTarget,
  streamId: string,
  frame: number,
  payload: VideoFramePayload,
  isCurrent: () => boolean = () => true,
): Promise<void> {
  try {
    if (typeof target.setVideoFrameObject === "function") {
      if (isCurrent()) {
        await target.setVideoFrameObject(
          streamId,
          frame,
          payload.videoFrame,
          payload.width,
          payload.height,
        );
      }
      return;
    }

    if (takesYuvPlanes(target) && isYuvVideoFrame(payload.videoFrame)) {
      await copyYuvToTarget(target, streamId, frame, payload, isCurrent);
      return;
    }

    const pixels = await decodeVideoFramePixels(payload);
    if (isCurrent()) {
      target.setVideoFrame(streamId, frame, pixels.width, pixels.height, pixels.rgba);
    }
  } finally {
    closeVideoFrame(payload.videoFrame);
  }
}

const RGB_FORMATS = new Set<string>(["RGBA", "RGBX", "BGRA", "BGRX"]);
const SDR_PRIMARIES = new Set<string>(["bt709", "bt470bg", "smpte170m"]);
const SDR_TRANSFERS = new Set<string>(["bt709", "iec61966-2-1", "smpte170m"]);

/**
 * Whether RGB in `colorSpace` is already what a render reads: untagged, or BT.709 or BT.601
 * primaries (which a render reads as BT.709) with an SDR transfer (which it reads as sRGB).
 */
function readsAsSrgb({ primaries, transfer }: VideoColorSpace): boolean {
  return (!primaries || SDR_PRIMARIES.has(primaries)) && (!transfer || SDR_TRANSFERS.has(transfer));
}
const YUV_FORMATS = new Set<string>([
  "NV12",
  ...["I420", "I422", "I444"].flatMap((base) =>
    ["", "A", "P10", "P12", "AP10", "AP12"].map((suffix) => `${base}${suffix}`),
  ),
]);

/**
 * Hands the engine the frame's native planes, so it converts with the same matrix, primaries and
 * transfer as a render rather than the browser's. Those come from the source's tags, because
 * browsers report their own guess on the frame. The range comes from the frame when it reports
 * one, because Safari expands samples to full range.
 */
async function copyYuvToTarget(
  target: NativeVideoFrameTarget,
  streamId: string,
  frame: number,
  {
    videoFrame,
    sourceColorSpace,
    rotation,
    width: displayWidth,
    height: displayHeight,
  }: VideoFramePayload,
  isCurrent: () => boolean,
): Promise<void> {
  const data = new Uint8Array(videoFrame.allocationSize());
  const layout = await videoFrame.copyTo(data);
  if (!isCurrent()) {
    return;
  }
  const { width, height } = videoFrame.visibleRect ?? {
    width: videoFrame.codedWidth,
    height: videoFrame.codedHeight,
  };
  target.setVideoFrameYuv!(
    streamId,
    frame,
    width,
    height,
    videoFrame.format!,
    data,
    Uint32Array.from(layout, (plane) => plane.offset),
    Uint32Array.from(layout, (plane) => plane.stride),
    sourceColorSpace?.matrix ?? undefined,
    videoFrame.colorSpace.fullRange ?? sourceColorSpace?.fullRange ?? false,
    rotation ?? 0,
    displayWidth,
    displayHeight,
    sourceColorSpace?.primaries ?? undefined,
    sourceColorSpace?.transfer ?? undefined,
  );
}

export function closeVideoFrame(frame: VideoFrame | undefined): void {
  frame?.close();
}
