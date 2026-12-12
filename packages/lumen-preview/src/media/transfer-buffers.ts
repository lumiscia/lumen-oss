/** Idle buffers kept between transfers, enough for a few video sources loading at once. */
const MAX_IDLE_BUFFERS = 4;

/**
 * Buffers that video planes are copied into on their way to the wasm store, which copies them in
 * turn. A buffer is taken for one transfer and given back once the store holds its bytes, so an
 * asynchronous copy owns it alone. The bridge shares one pool between all its video sources: a
 * source holds a buffer only while one of its frames is in flight.
 */
export class TransferBuffers {
  private readonly idle: Uint8Array<ArrayBuffer>[] = [];
  /** Buffers taken since the last `clear()`, the only ones given back to the pool. */
  private readonly lent = new Set<Uint8Array<ArrayBuffer>>();

  /**
   * The smallest idle buffer of at least `size` bytes. When none is large enough, the largest
   * idle buffer is replaced by one of `size` bytes.
   */
  take(size: number): Uint8Array<ArrayBuffer> {
    const fitting = this.idle.filter((buffer) => buffer.byteLength >= size);
    const chosen = fitting.length > 0 ? smallest(fitting) : largest(this.idle);
    if (chosen) {
      this.idle.splice(this.idle.indexOf(chosen), 1);
    }
    const buffer = chosen && chosen.byteLength >= size ? chosen : new Uint8Array(size);
    this.lent.add(buffer);
    return buffer;
  }

  /**
   * Keeps `buffer` for later transfers, dropping the smallest idle buffer beyond the limit. A
   * buffer taken before the last `clear()` is dropped.
   */
  give(buffer: Uint8Array<ArrayBuffer>): void {
    if (!this.lent.delete(buffer)) {
      return;
    }
    this.idle.push(buffer);
    if (this.idle.length > MAX_IDLE_BUFFERS) {
      this.idle.splice(this.idle.indexOf(smallest(this.idle)!), 1);
    }
  }

  /** Drops the idle buffers and every buffer still in flight once it comes back. */
  clear(): void {
    this.idle.length = 0;
    this.lent.clear();
  }
}

function smallest(buffers: Uint8Array<ArrayBuffer>[]): Uint8Array<ArrayBuffer> | undefined {
  return buffers.reduce<Uint8Array<ArrayBuffer> | undefined>(
    (min, buffer) => (min && min.byteLength <= buffer.byteLength ? min : buffer),
    undefined,
  );
}

function largest(buffers: Uint8Array<ArrayBuffer>[]): Uint8Array<ArrayBuffer> | undefined {
  return buffers.reduce<Uint8Array<ArrayBuffer> | undefined>(
    (max, buffer) => (max && max.byteLength >= buffer.byteLength ? max : buffer),
    undefined,
  );
}
