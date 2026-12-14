import { Buffer } from "node:buffer";

import { afterEach, describe, expect, it, vi } from "vitest";

import { openByteSource } from "../../src/media/byte-source.js";

const MiB = 1024 * 1024;
const file = Uint8Array.from({ length: 3 * MiB }, (_, index) => index % 251);
const defaults = { blobCacheBytes: 8 * MiB, urlCacheBytes: 4 * MiB };

type Serve = (request: Request) => Response;

/** Stubs `fetch` with a server for `file`, recording the requests it sees. */
function serve(handler: Serve): Request[] {
  const requests: Request[] = [];
  vi.stubGlobal("fetch", async (input: RequestInfo | URL, init?: RequestInit) => {
    const request = new Request(input, init);
    requests.push(request);
    return handler(request);
  });
  return requests;
}

const ranged: Serve = (request) => {
  const [, first, last] = /^bytes=(\d+)-(\d+)$/.exec(request.headers.get("Range") ?? "") ?? [];
  if (first === undefined) {
    return new Response(file);
  }
  const start = Number(first);
  const end = Math.min(Number(last) + 1, file.byteLength);
  return new Response(file.slice(start, end), {
    status: 206,
    headers: { "Content-Range": `bytes ${start}-${end - 1}/${file.byteLength}` },
  });
};

const range = (request: Request) => request.headers.get("Range");

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("openByteSource", () => {
  it("reads a typed array view by its own offsets and rejects bad bounds", async () => {
    const view = new Uint8Array(file.buffer, 10, 100);
    const source = await openByteSource(view, defaults, new AbortController().signal);

    expect(source.size).toBe(100);
    expect(await source.read(5, 9)).toEqual(file.slice(15, 19));
    expect(await source.read(100, 100)).toEqual(new Uint8Array(0));
    await expect(source.read(0, 101)).rejects.toThrow(RangeError);
    await expect(source.read(4, 3)).rejects.toThrow(RangeError);
    await expect(source.read(0.5, 3)).rejects.toThrow(RangeError);
  });

  it("reads a blob across its read-ahead chunks", async () => {
    const source = await openByteSource(
      { kind: "blob", blob: new Blob([file]), options: { maxCacheSize: 1 * MiB } },
      defaults,
      new AbortController().signal,
    );

    expect(await source.read(0, 10)).toEqual(file.slice(0, 10));
    expect(await source.read(MiB / 4 - 5, MiB / 4 + 5)).toEqual(
      file.slice(MiB / 4 - 5, MiB / 4 + 5),
    );
    const bytes = await source.read(MiB, 3 * MiB);
    expect(Buffer.compare(bytes, file.subarray(MiB, 3 * MiB))).toBe(0);
  });

  it("reads a URL in ranges, reading ahead and keeping its headers", async () => {
    const requests = serve(ranged);
    const source = await openByteSource(
      {
        kind: "url",
        url: "https://media.test/a.mp4",
        options: { requestInit: { headers: { "X-Extra": "e" } } },
      },
      defaults,
      new AbortController().signal,
    );

    expect(source.size).toBe(file.byteLength);
    expect(await source.read(100, 200)).toEqual(file.slice(100, 200));
    expect(await source.read(MiB - 10, MiB + 10)).toEqual(file.slice(MiB - 10, MiB + 10));
    expect(await source.read(MiB + 10, MiB + 20)).toEqual(file.slice(MiB + 10, MiB + 20));
    expect(requests.map(range)).toEqual(["bytes=0-1048575", `bytes=${MiB}-${2 * MiB - 1}`]);
    expect(requests.every((request) => request.headers.get("X-Extra") === "e")).toBe(true);
  });

  it("loads the whole file once from a server without ranges", async () => {
    const requests = serve(() => new Response(file));
    const source = await openByteSource(
      "https://media.test/a.mp4",
      defaults,
      new AbortController().signal,
    );

    expect(source.size).toBe(file.byteLength);
    expect(await source.read(2 * MiB, 2 * MiB + 4)).toEqual(file.slice(2 * MiB, 2 * MiB + 4));
    expect(await source.read(5, 9)).toEqual(file.slice(5, 9));
    expect(requests).toHaveLength(1);
  });

  it("rejects a range answered with a different one", async () => {
    let calls = 0;
    serve((request) => {
      calls += 1;
      if (calls === 1) {
        return ranged(request);
      }
      return new Response(file.slice(0, 10), {
        status: 206,
        headers: { "Content-Range": `bytes 0-9/${file.byteLength}` },
      });
    });
    const source = await openByteSource(
      "https://media.test/a.mp4",
      defaults,
      new AbortController().signal,
    );

    await expect(source.read(2 * MiB, 2 * MiB + 10)).rejects.toThrow(/different range/);
  });

  it("requires the original resource and strong validator only for shared sound", async () => {
    let tag: string | null = '"v1"';
    let url = "https://media.test/a.mp4";
    serve((request) => {
      if (tag === "short")
        return new Response(null, { status: 416, headers: { "Content-Range": "bytes */15" } });
      const response = ranged(request);
      Object.defineProperty(response, "url", { value: url });
      if (tag) response.headers.set("ETag", tag);
      return response;
    });
    const signal = new AbortController().signal;
    const open = () => openByteSource("https://media.test/a.mp4", defaults, signal);
    const source = await open();
    expect(source.audio).toBeDefined();
    url = "https://media.test/b.mp4";
    await expect(source.audio!(MiB, MiB + 1, signal)).rejects.toThrow(/changed/);
    expect(source.audio).toBeUndefined();

    const shorter = await open();
    tag = "short";
    await expect(shorter.audio!(MiB, MiB + 1, signal)).rejects.toThrow(/416/);
    expect(shorter.invalidated?.aborted).toBe(true);
    tag = '"v1"';
    const picture = await open();
    tag = null;
    expect(await picture.read(MiB, MiB + 1)).toEqual(file.slice(MiB, MiB + 1));
    expect(picture.audio).toBeUndefined();
    expect(picture.invalidated?.aborted).toBe(true);
    for (const invalid of [null, 'W/"v1"', '"bad tag"']) {
      tag = invalid;
      expect((await open()).audio).toBeUndefined();
    }
  });

  it("reads only the missing span for sound and cancels it independently", async () => {
    const requests = serve((request) => {
      const response = ranged(request);
      Object.defineProperty(response, "url", { value: request.url });
      response.headers.set("ETag", '"a"');
      return response;
    });
    const source = await openByteSource(
      "https://media.test/a.mp4",
      defaults,
      new AbortController().signal,
    );
    await source.read(2 * MiB, 2 * MiB + 1);
    const controller = new AbortController();
    const part = await source.audio!(MiB - 5, 2 * MiB + 5, controller.signal);
    expect(
      Buffer.compare(new Uint8Array(await part.arrayBuffer()), file.subarray(MiB - 5, 2 * MiB + 5)),
    ).toBe(0);
    expect(requests.map(range)).toEqual([
      "bytes=0-1048575",
      "bytes=2097152-3145727",
      "bytes=1048576-2097151",
    ]);
    const pending = source.audio!(MiB, MiB + 1, controller.signal);
    controller.abort();
    await expect(pending).rejects.toThrow();
    expect(requests.at(-1)?.signal.aborted).toBe(true);
    expect(requests[1]?.signal.aborted).toBe(false);
    let resume!: (response: Response) => void;
    vi.stubGlobal(
      "fetch",
      () =>
        new Promise<Response>((resolve) => {
          resume = resolve;
        }),
    );
    const picture = source.read(MiB, MiB + 1);
    const wait = new AbortController();
    const audio = source.audio!(MiB, MiB + 1, wait.signal);
    wait.abort();
    await expect(audio).rejects.toThrow();
    const response = ranged(
      new Request("https://media.test/a.mp4", { headers: { Range: "bytes=1048576-2097151" } }),
    );
    response.headers.set("ETag", '"a"');
    Object.defineProperty(response, "url", { value: "https://media.test/a.mp4" });
    resume(response);
    await picture;
    vi.stubGlobal("fetch", () => {
      throw new Error("already cached");
    });
    const cached = await source.audio!(MiB - 5, 2 * MiB + 5, new AbortController().signal);
    expect(
      Buffer.compare(
        new Uint8Array(await cached.arrayBuffer()),
        file.subarray(MiB - 5, 2 * MiB + 5),
      ),
    ).toBe(0);
  });

  it("fails reads once its signal aborts", async () => {
    const controller = new AbortController();
    const source = await openByteSource(new Blob([file]), defaults, controller.signal);
    controller.abort();

    await expect(source.read(0, 10)).rejects.toThrow();
  });
});
