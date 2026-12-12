import type { MediaIndex } from "./indexed-media.js";

/** Reads a file's bytes `start..end`, end exclusive. */
export interface PacketByteSource {
  read(start: number, end: number): Promise<Uint8Array>;
}

export interface VideoPacket {
  data: Uint8Array;
  /** The packet's VP9 alpha stream, when it carries one. */
  alpha: Uint8Array | null;
  /** Microseconds from the start of the presentation. */
  timestamp: number;
  duration: number;
  key: boolean;
}

/** Packet metadata the index hands over at once. */
const BATCH_PACKETS = 256;
/** `MediaIndex.writeBatch` values per packet. */
const STRIDE = 7;
/** How far past a packet's start one read may reach to take the packets after it as well. */
const READ_SPAN_BYTES = 4 * 1024 * 1024;

/**
 * Reads video packets in decode order. A read takes the following packets that fit in one span,
 * so playback reads the file in large ranges and holds at most one span of it.
 */
export class VideoPacketReader {
  readonly count: number;
  private batchStart = 0;
  private batch: Float64Array = new Float64Array(0);
  private spanStart = 0;
  private span: Uint8Array = new Uint8Array(0);

  constructor(
    private readonly index: Pick<MediaIndex, "packetCount" | "writeBatch">,
    private readonly source: PacketByteSource,
  ) {
    this.count = index.packetCount(false);
  }

  /** The packet's presentation time in microseconds. */
  timestamp(packet: number): number {
    const at = this.locate(packet);
    return this.batch[at + 2]!;
  }

  async read(packet: number): Promise<VideoPacket> {
    const at = this.locate(packet);
    const batch = this.batch;
    const start = batch[at]!;
    const end = batch[at + 1]!;
    const timestamp = batch[at + 2]!;
    const duration = batch[at + 3]!;
    const key = batch[at + 4]!;
    const alphaStart = batch[at + 5]!;
    const alphaEnd = batch[at + 6]!;
    const data = await this.bytes(packet, start, end);
    const alpha = alphaEnd > alphaStart ? await this.bytes(packet, alphaStart, alphaEnd) : null;
    return { data, alpha, timestamp, duration, key: key === 1 };
  }

  private locate(packet: number): number {
    const loaded = this.batch.length / STRIDE;
    if (packet < this.batchStart || packet >= this.batchStart + loaded) {
      if (!Number.isInteger(packet) || packet < 0 || packet >= this.count) {
        throw new RangeError(`video packet ${packet} is out of range (${this.count} packets)`);
      }
      this.batch = this.index.writeBatch(false, packet, BATCH_PACKETS);
      this.batchStart = packet;
    }
    return (packet - this.batchStart) * STRIDE;
  }

  private async bytes(packet: number, start: number, end: number): Promise<Uint8Array> {
    if (start < this.spanStart || end > this.spanStart + this.span.length) {
      const spanEnd = this.spanEnd(packet, start, end);
      const bytes = await this.source.read(start, spanEnd);
      if (bytes.length < spanEnd - start) {
        throw new Error(`the file ends inside video packet ${packet}`);
      }
      this.spanStart = start;
      this.span = bytes;
    }
    return this.span.subarray(start - this.spanStart, end - this.spanStart);
  }

  /** The end of a read from `start`, which takes in each following packet that fits in a span. */
  private spanEnd(packet: number, start: number, end: number): number {
    const limit = start + READ_SPAN_BYTES;
    let spanEnd = end;
    const first = this.locate(packet) + STRIDE;
    const batch = this.batch;
    for (let at = first; at < batch.length; at += STRIDE) {
      const hasAlpha = batch[at + 6]! > batch[at + 5]!;
      const last = Math.max(batch[at + 1]!, batch[at + 6]!);
      if (batch[at]! < start || (hasAlpha && batch[at + 5]! < start) || last > limit) {
        break;
      }
      spanEnd = Math.max(spanEnd, last);
    }
    return spanEnd;
  }
}
