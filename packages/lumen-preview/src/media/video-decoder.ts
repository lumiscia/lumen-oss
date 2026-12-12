import type { VideoPacket } from "./video-packets.js";

/** How long a wait for the decoder lasts before the caller checks its state again. */
const WAIT_FALLBACK_MS = 20;
const ALPHA_FORMATS = new Set<string>(["I420", "NV12"]);

/**
 * WebCodecs decoding of one video track, with a second decoder for a VP9 alpha stream. Pictures
 * come out in presentation order; a picture with alpha is one I420A frame.
 */
export class PictureDecoder {
  private readonly color: VideoDecoder;
  private readonly alpha: VideoDecoder | null;
  private readonly colorFrames: VideoFrame[] = [];
  private readonly alphaFrames: VideoFrame[] = [];
  /** Timestamps of the packets fed with an alpha stream, which wait for their alpha picture. */
  private readonly alphaTimestamps = new Set<number>();
  private failure: unknown = null;
  private wake: (() => void) | null = null;

  constructor(
    private readonly config: VideoDecoderConfig,
    withAlpha: boolean,
  ) {
    const notify = () => this.notify();
    this.color = this.createDecoder(this.colorFrames);
    this.color.addEventListener?.("dequeue", notify);
    this.alpha = withAlpha ? this.createDecoder(this.alphaFrames) : null;
    this.alpha?.addEventListener?.("dequeue", notify);
  }

  /** Chunks waiting for the slower decoder. */
  get queueSize(): number {
    return Math.max(this.color.decodeQueueSize, this.alpha?.decodeQueueSize ?? 0);
  }

  decode(packet: VideoPacket): void {
    this.throwIfFailed();
    const type = packet.key ? "key" : "delta";
    const { timestamp, duration } = packet;
    this.color.decode(new EncodedVideoChunk({ type, timestamp, duration, data: packet.data }));
    if (this.alpha && packet.alpha) {
      this.alphaTimestamps.add(timestamp);
      this.alpha.decode(new EncodedVideoChunk({ type, timestamp, duration, data: packet.alpha }));
    }
  }

  /** The timestamp of the next whole picture, or undefined until one is ready. */
  peek(): number | undefined {
    this.throwIfFailed();
    const color = this.colorFrames[0];
    if (!color || !this.alphaTimestamps.has(color.timestamp)) {
      return color?.timestamp;
    }
    while (this.alphaFrames[0] && this.alphaFrames[0].timestamp < color.timestamp) {
      this.alphaFrames.shift()!.close();
    }
    const alpha = this.alphaFrames[0];
    if (alpha && alpha.timestamp !== color.timestamp) {
      throw new Error("The VP9 alpha decoder skipped a picture.");
    }
    return alpha ? color.timestamp : undefined;
  }

  /** Takes the picture `peek` found. */
  async take(): Promise<VideoFrame> {
    if (this.peek() === undefined) {
      throw new Error("no decoded picture is ready");
    }
    const color = this.colorFrames.shift()!;
    if (!this.alphaTimestamps.delete(color.timestamp)) {
      return color;
    }
    const alpha = this.alphaFrames.shift()!;
    try {
      return await mergeAlpha(color, alpha);
    } finally {
      color.close();
      alpha.close();
    }
  }

  /** Outputs every picture still held for reordering. The next packet must be a key packet. */
  async flush(): Promise<void> {
    await Promise.all([this.color.flush(), this.alpha?.flush()]);
    this.throwIfFailed();
  }

  /** Resolves when the decoder outputs, takes a chunk, fails or `signal` aborts. */
  wait(signal: AbortSignal): Promise<void> {
    this.throwIfFailed();
    return new Promise((resolve) => {
      const done = () => {
        clearTimeout(timer);
        signal.removeEventListener("abort", done);
        this.wake = null;
        resolve();
      };
      const timer = setTimeout(done, WAIT_FALLBACK_MS);
      signal.addEventListener("abort", done, { once: true });
      this.wake = done;
    });
  }

  /** Drops every pending chunk and picture. The next packet must be a key packet. */
  reset(): void {
    this.throwIfFailed();
    for (const decoder of [this.color, this.alpha]) {
      decoder?.reset();
      decoder?.configure(this.config);
    }
    this.dropFrames();
  }

  close(): void {
    for (const decoder of [this.color, this.alpha]) {
      if (decoder && decoder.state !== "closed") {
        decoder.close();
      }
    }
    this.dropFrames();
    this.notify();
  }

  private createDecoder(frames: VideoFrame[]): VideoDecoder {
    const decoder = new VideoDecoder({
      output: (frame) => {
        frames.push(frame);
        this.notify();
      },
      error: (error) => {
        this.failure ??= error;
        this.notify();
      },
    });
    decoder.configure(this.config);
    return decoder;
  }

  private dropFrames(): void {
    for (const frame of this.colorFrames.splice(0)) {
      frame.close();
    }
    for (const frame of this.alphaFrames.splice(0)) {
      frame.close();
    }
    this.alphaTimestamps.clear();
  }

  private notify(): void {
    this.wake?.();
  }

  private throwIfFailed(): void {
    if (this.failure !== null) {
      throw this.failure;
    }
  }
}

/** `config`, or null when this browser can't decode it. */
export async function supportedDecoderConfig(
  config: VideoDecoderConfig,
): Promise<VideoDecoderConfig | null> {
  if (typeof VideoDecoder === "undefined") {
    return null;
  }
  const support = await VideoDecoder.isConfigSupported(config).catch(() => null);
  return support?.supported ? config : null;
}

/**
 * One I420A frame of a picture and its alpha picture, whose luma is the alpha. Only 8-bit 4:2:0
 * colour can carry it, which software decoding gives.
 */
async function mergeAlpha(color: VideoFrame, alpha: VideoFrame): Promise<VideoFrame> {
  const width = color.visibleRect?.width ?? color.codedWidth;
  const height = color.visibleRect?.height ?? color.codedHeight;
  const alphaWidth = alpha.visibleRect?.width ?? alpha.codedWidth;
  const alphaHeight = alpha.visibleRect?.height ?? alpha.codedHeight;
  if (color.format !== "I420" || !alpha.format || !ALPHA_FORMATS.has(alpha.format)) {
    throw new Error(
      `VP9 alpha needs 8-bit 4:2:0 pictures, but this browser decoded ${color.format ?? "opaque"} colour and ${alpha.format ?? "opaque"} alpha`,
    );
  }
  if (alphaWidth !== width || alphaHeight !== height) {
    throw new Error(
      `the VP9 alpha stream is ${alphaWidth}x${alphaHeight}, but its pictures are ${width}x${height}`,
    );
  }

  const colorSize = color.allocationSize();
  // Copy both decoders into one buffer. The alpha picture's chroma is outside
  // the I420A layout, so only its luma plane contributes to the output.
  const data = new Uint8Array(colorSize + alpha.allocationSize());
  const [layout, [luma]] = await Promise.all([
    color.copyTo(data.subarray(0, colorSize)),
    alpha.copyTo(data.subarray(colorSize)),
  ]);
  if (!luma) throw new Error("VP9 alpha is missing its luma plane.");
  const offset = colorSize + luma.offset;
  const end = offset + (height - 1) * luma.stride + width;
  const init: VideoFrameBufferInit & { transfer: ArrayBuffer[] } = {
    transfer: [data.buffer],
    format: "I420A",
    codedWidth: width,
    codedHeight: height,
    timestamp: color.timestamp,
    ...(color.duration !== null && { duration: color.duration }),
    displayWidth: color.displayWidth,
    displayHeight: color.displayHeight,
    colorSpace: color.colorSpace.toJSON(),
    layout: [...layout, { offset, stride: luma.stride }],
  };
  return new VideoFrame(data.subarray(0, end), init);
}
