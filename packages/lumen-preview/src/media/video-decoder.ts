import type { VideoPacket } from "./video-packets.js";

/** How long a wait for the decoder lasts before the caller checks its state again. */
const WAIT_FALLBACK_MS = 20;
const ALPHA_FORMATS = new Set<string>(["I420", "NV12"]);

/**
 * A decoded picture: its colour frame and, for VP9 with alpha, the alpha stream's frame of the same
 * timestamp, whose luma is the alpha. The two are cloned and closed together.
 */
export class Picture {
  constructor(
    readonly color: VideoFrame,
    readonly alpha: VideoFrame | null = null,
    /** Opaque, and shared only by the picture's clones and the pictures drawn from it. */
    readonly identity: object = {},
  ) {}

  get timestamp(): number {
    return this.color.timestamp;
  }

  clone(): Picture {
    return new Picture(this.color.clone(), this.alpha?.clone() ?? null, this.identity);
  }

  close(): void {
    this.color.close();
    this.alpha?.close();
  }
}

/**
 * WebCodecs decoding of one video track, with a second decoder for a VP9 alpha stream. Pictures
 * come out in presentation order, each paired with its alpha picture when its packet had one.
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
  take(): Picture {
    if (this.peek() === undefined) {
      throw new Error("no decoded picture is ready");
    }
    const color = this.colorFrames.shift()!;
    if (!this.alphaTimestamps.delete(color.timestamp)) {
      return new Picture(color);
    }
    const picture = new Picture(color, this.alphaFrames.shift()!);
    try {
      checkAlpha(picture.color, picture.alpha!);
    } catch (error) {
      picture.close();
      throw error;
    }
    return picture;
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
 * Throws unless the alpha picture's luma can join the colour planes as I420A. Only 8-bit 4:2:0
 * colour can carry it, which software decoding gives.
 */
function checkAlpha(color: VideoFrame, alpha: VideoFrame): void {
  if (color.format !== "I420" || !alpha.format || !ALPHA_FORMATS.has(alpha.format)) {
    throw new Error(
      `VP9 alpha needs 8-bit 4:2:0 pictures, but this browser decoded ${color.format ?? "opaque"} colour and ${alpha.format ?? "opaque"} alpha`,
    );
  }
  const width = color.visibleRect?.width ?? color.codedWidth;
  const height = color.visibleRect?.height ?? color.codedHeight;
  const alphaWidth = alpha.visibleRect?.width ?? alpha.codedWidth;
  const alphaHeight = alpha.visibleRect?.height ?? alpha.codedHeight;
  if (alphaWidth !== width || alphaHeight !== height) {
    throw new Error(
      `the VP9 alpha stream is ${alphaWidth}x${alphaHeight}, but its pictures are ${width}x${height}`,
    );
  }
}
