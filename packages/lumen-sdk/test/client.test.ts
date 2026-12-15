import { describe, expect, expectTypeOf, test, vi } from "vitest";

import { Lumen } from "../src/client.js";
import { LumenError } from "../src/errors.js";
import { parseMedia } from "../src/media.js";
import { outputFile } from "../src/output.js";
import { parseRender, renderError } from "../src/render.js";
import type { RenderConfig } from "../src/index.js";

/** Media as lumen-server sends it. */
function mediaBody(fields: Record<string, unknown> = {}) {
  return {
    id: "media 1",
    status: "pending",
    fileName: "a.mp4",
    contentType: "video/mp4",
    createdAt: "2026-11-14T00:00:00Z",
    expiresAt: "2026-11-15T00:00:00Z",
    sizeBytes: 3,
    sourceType: "upload",
    kind: null,
    metadata: null,
    objectKey: null,
    rejectionReason: null,
    sourceUrl: null,
    uploadedBytes: null,
    ...fields,
  };
}

interface RecordedRequest {
  readonly init: RequestInit & { duplex?: string };
  readonly url: string;
}

function recordingFetch(respond: (request: RecordedRequest) => unknown) {
  const requests: RecordedRequest[] = [];
  const stub = async (input: RequestInfo | URL, init: RequestInit = {}) => {
    const request = { init, url: String(input) };
    requests.push(request);
    return Response.json(respond(request));
  };
  return { requests, stub: stub as typeof fetch };
}

describe("Lumen fetch", () => {
  test("calls the configured fetch without the client as receiver", async () => {
    const stub = function (this: unknown) {
      if (this !== undefined) {
        throw new TypeError("Illegal invocation");
      }
      return Promise.resolve(Response.json({ render: { id: "render-1", status: "queued" } }));
    } as unknown as typeof fetch;
    const unbound = new Lumen({ apiKey: "test-key", fetch: stub });

    await expect(unbound.getRender("render-1")).resolves.toMatchObject({ id: "render-1" });
  });
});

describe("Lumen errors", () => {
  const lumenWith = (respond: () => Response | Promise<Response>) =>
    new Lumen({
      apiKey: "test-key",
      baseUrl: "https://api.test/v1",
      fetch: (async () => respond()) as typeof fetch,
    });

  test("an error body becomes a LumenError with its code, status, request id and diagnostics", async () => {
    const missing = {
      severity: "error",
      code: "graph.missing_media_output",
      path: "/nodes",
      message: "no output node",
    };
    const unknownCode = { ...missing, code: "graph.some_future_check", node: 3 };
    const lumen = lumenWith(() =>
      Response.json(
        {
          code: "invalid_composition",
          error: "no output node",
          requestId: "req-1",
          diagnostics: [missing, unknownCode, { code: "not.a.diagnostic" }],
        },
        { status: 422 },
      ),
    );

    const error = await lumen.render({} as never).catch((caught: unknown) => caught);

    expect(error).toBeInstanceOf(LumenError);
    expect(error).toMatchObject({
      code: "invalid_composition",
      message: "no output node",
      requestId: "req-1",
      status: 422,
    });
    expect((error as LumenError).diagnostics).toEqual([missing, unknownCode]);
    expect(new LumenError("network_error", "down").diagnostics).toEqual([]);
  });

  test("a response without a body still names its status", async () => {
    const lumen = lumenWith(() => new Response("<html>bad gateway</html>", { status: 502 }));

    await expect(lumen.getRender("render-1")).rejects.toMatchObject({
      code: "http_502",
      status: 502,
    });
  });

  test("a failed fetch is a network_error, but an abort stays an abort", async () => {
    const down = new Lumen({
      apiKey: "test-key",
      fetch: (async () => {
        throw new TypeError("fetch failed");
      }) as typeof fetch,
    });
    await expect(down.getRender("render-1")).rejects.toMatchObject({
      code: "network_error",
      message: "fetch failed",
    });

    const controller = new AbortController();
    const aborted = new Lumen({
      apiKey: "test-key",
      fetch: (async () => {
        controller.abort();
        throw new DOMException("aborted", "AbortError");
      }) as typeof fetch,
    });
    await expect(
      aborted.getRender("render-1", { signal: controller.signal }),
    ).rejects.toMatchObject({ name: "AbortError" });
  });

  test("an abort while the body is read rejects with the signal's reason", async () => {
    const controller = new AbortController();
    const reason = new Error("stop");
    const stalled = {
      ok: true,
      status: 200,
      json: () =>
        new Promise((_resolve, reject) => {
          controller.signal.addEventListener("abort", () => reject(reason), { once: true });
          queueMicrotask(() => controller.abort(reason));
        }),
    } as unknown as Response;
    const lumen = new Lumen({
      apiKey: "test-key",
      fetch: (async () => stalled) as typeof fetch,
    });

    await expect(lumen.getRender("r", { signal: controller.signal })).rejects.toBe(reason);
  });

  test("a success body that is not a render is rejected", async () => {
    const malformed = lumenWith(() => new Response("ok"));
    await expect(malformed.getRender("render-1")).rejects.toMatchObject({
      code: "invalid_response",
    });

    const wrongShape = lumenWith(() => Response.json({ render: { id: "render-1" } }));
    await expect(wrongShape.getRender("render-1")).rejects.toMatchObject({
      code: "invalid_response",
    });
  });
});

describe("Lumen render and download", () => {
  test("render returns the queued render and sends its idempotency key", async () => {
    const { requests, stub } = recordingFetch(() => ({
      cached: true,
      render: { id: "render-1", status: "queued" },
    }));
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    const render = await lumen.render({} as never, { idempotencyKey: "key-1" });

    expect(render).toEqual({ id: "render-1", status: "queued", progress: 0, cached: true });
    expect(new Headers(requests[0]?.init.headers).get("idempotency-key")).toBe("key-1");
  });

  test("render sends quality, codec, bit depth, alpha and scale only when they are set", async () => {
    const { requests, stub } = recordingFetch(() => ({
      render: { id: "render-1", status: "queued" },
    }));
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await lumen.render({} as never);
    await lumen.render({} as never, { codec: "hevc", quality: "high", bitDepth: 10 });
    await lumen.render({} as never, { alpha: true, output: { format: "webm" } });
    await lumen.render({} as never, { scale: 0.5 });

    const bodies = requests.map((request) => JSON.parse(String(request.init.body)));
    expect(bodies[0]).not.toHaveProperty("quality");
    expect(bodies[0]).not.toHaveProperty("codec");
    expect(bodies[0]).not.toHaveProperty("bitDepth");
    expect(bodies[0]).not.toHaveProperty("alpha");
    expect(bodies[0]).not.toHaveProperty("scale");
    expect(bodies[1]).toMatchObject({ codec: "hevc", quality: "high", bitDepth: 10 });
    expect(bodies[2]).toMatchObject({ alpha: true, output: { format: "webm" } });
    expect(bodies[3]).toMatchObject({ scale: 0.5 });
  });

  test("render sends a shared render config as the request's own fields", async () => {
    const { requests, stub } = recordingFetch(() => ({
      render: { id: "render-1", status: "queued" },
    }));
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });
    const config = {
      quality: "high",
      codec: "hevc",
      bitDepth: 10,
      scale: 0.5,
    } satisfies RenderConfig;

    await lumen.render({} as never, { ...config, output: { frames: { end: 30 } } });

    expect(JSON.parse(String(requests[0]?.init.body))).toMatchObject({
      ...config,
      output: { frames: { end: 30 } },
    });
  });

  test("render refuses a scale the server would not read as a positive number, before sending", async () => {
    const { requests, stub } = recordingFetch(() => ({}));
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await expect(lumen.render({} as never, { scale: Number.NaN })).rejects.toThrow(
      "scale must be a number from 1.4e-45 to 3.4e38, such as 0.5 for half size, got NaN.",
    );
    expect(requests).toEqual([]);
  });

  test("render sends the output description in the server's shape, and only when it is set", async () => {
    const { requests, stub } = recordingFetch(() => ({
      render: { id: "render-1", status: "queued" },
    }));
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await lumen.render({} as never);
    await lumen.render({} as never, {
      output: { format: "jpeg_sequence", frames: { start: 30, end: 60 }, jpegQuality: 80 },
    });
    await lumen.render({} as never, { output: { frames: { end: 24 } } });

    const bodies = requests.map((request) => JSON.parse(String(request.init.body)));
    expect(bodies[0]).not.toHaveProperty("output");
    expect(bodies[1].output).toEqual({
      format: "jpeg_sequence",
      frames: { start: 30, end: 60 },
      jpegQuality: 80,
    });
    expect(bodies[2].output).toEqual({ frames: { end: 24 } });
  });

  test("outputFile names the content type and extension of each format", () => {
    const files = (
      ["mp4", "mov", "webm", "png", "jpeg", "png_sequence", "jpeg_sequence"] as const
    ).map((format) => Object.values(outputFile({ format })));
    expect(files).toEqual([
      ["video/mp4", "mp4"],
      ["video/quicktime", "mov"],
      ["video/webm", "webm"],
      ["image/png", "png"],
      ["image/jpeg", "jpg"],
      ["application/zip", "zip"],
      ["application/zip", "zip"],
    ]);
    expect(outputFile()).toEqual({ contentType: "video/mp4", extension: "mp4" });
  });

  test("download hands back the artifact's own content type and filename", async () => {
    const stub = (async () =>
      new Response("zip", {
        headers: {
          "content-type": "application/zip",
          "content-disposition": 'attachment; filename="r.zip"',
        },
      })) as unknown as typeof fetch;
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    const response = await lumen.download({
      id: "r",
      url: "https://api.test/v1/renders/r/artifact",
    });

    expect(response.headers.get("content-type")).toBe("application/zip");
    expect(response.headers.get("content-disposition")).toContain("r.zip");
  });

  test("cancelRender posts to the cancel route and returns the render", async () => {
    const { requests, stub } = recordingFetch(() => ({
      render: {
        id: "r 1",
        status: "cancelled",
        error: { code: "render_cancelled", message: "the render was cancelled", retryable: false },
      },
    }));
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    const render = await lumen.cancelRender("r 1");

    expect(requests.map((request) => [request.init.method, request.url])).toEqual([
      ["POST", "https://api.test/v1/renders/r%201/cancel"],
    ]);
    expect(render).toEqual({
      id: "r 1",
      status: "cancelled",
      progress: 0,
      error: { code: "render_cancelled", message: "the render was cancelled", retryable: false },
    });
  });

  test("download of a cancelled render fails with its code", async () => {
    const { stub } = recordingFetch(() => ({
      render: {
        id: "r",
        status: "cancelled",
        error: { code: "render_cancelled", message: "the render was cancelled" },
      },
    }));
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await expect(lumen.download("r")).rejects.toMatchObject({ code: "render_cancelled" });
  });

  test("download sends the key to the API origin only", async () => {
    const seen: (string | null)[] = [];
    const stub = (async (_url: unknown, init: RequestInit = {}) => {
      seen.push(new Headers(init.headers).get("authorization"));
      return new Response("bytes");
    }) as typeof fetch;
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await lumen.download({ id: "a", url: "https://api.test/v1/renders/a/artifact" });
    await lumen.download({ id: "b", url: "https://cdn.example/b.mp4" });

    expect(seen).toEqual(["Bearer test-key", null]);
  });

  test("a relative output url is resolved under the API base, with or without a trailing slash", async () => {
    for (const baseUrl of ["https://host/lumen", "https://host/lumen/", "https://host"]) {
      const seen: string[] = [];
      const stub = (async (url: URL) => {
        seen.push(String(url));
        return String(url).endsWith("/renders/r")
          ? Response.json({
              render: { id: "r", status: "succeeded", url: "/renders/r/artifact" },
            })
          : new Response("bytes");
      }) as unknown as typeof fetch;
      const lumen = new Lumen({ apiKey: "test-key", baseUrl, fetch: stub });

      const render = await lumen.getRender("r");
      await lumen.download(render);

      const prefix = baseUrl.replace(/\/$/, "");
      expect(render).toMatchObject({ url: `${prefix}/renders/r/artifact` });
      expect(seen).toEqual([`${prefix}/renders/r`, `${prefix}/renders/r/artifact`]);
    }
  });

  test("an absolute output url is left alone", async () => {
    const { stub } = recordingFetch(() => ({
      render: { id: "r", status: "succeeded", url: "https://cdn.example/r.mp4" },
    }));
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await expect(lumen.getRender("r")).resolves.toMatchObject({ url: "https://cdn.example/r.mp4" });
  });

  test("download looks the render up by id, and fails when it has no output", async () => {
    const { requests, stub } = recordingFetch(() => ({
      render: { id: "r", status: "processing" },
    }));
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await expect(lumen.download("r")).rejects.toMatchObject({
      code: "render_not_ready",
      renderId: "r",
    });
    expect(requests.map((request) => request.url)).toEqual(["https://api.test/v1/renders/r"]);
  });
});

describe("Lumen media uploads", () => {
  const media = mediaBody();
  const upload = (request: RecordedRequest) => {
    const path = new URL(request.url).pathname;
    if (path === "/v1/media") return { media, uploadUrl: "/v1/media/media%201/content" };
    if (path.endsWith("/multipart")) return { uploadId: "up/1" };
    if (path.includes("/parts/")) {
      const partNumber = Number(path.split("/").at(-1));
      return { etag: `etag-${partNumber}`, partNumber };
    }
    return { media };
  };

  test("a small body goes up in one request without an explicit length", async () => {
    const { requests, stub } = recordingFetch(upload);
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await lumen.uploadMedia({ body: new Blob(["abc"], { type: "video/mp4" }), fileName: "a.mp4" });

    expect(requests.map((request) => request.url)).toEqual([
      "https://api.test/v1/media",
      "https://api.test/v1/media/media%201/content",
    ]);
    expect(JSON.parse(String(requests[0]?.init.body))).toEqual({
      contentType: "video/mp4",
      fileName: "a.mp4",
      sizeBytes: 3,
    });
    expect(requests[1]?.init.body).toBeInstanceOf(Blob);
  });

  test("a model upload reports its kind, clips and materials", async () => {
    const model = mediaBody({
      kind: "model",
      metadata: {
        animations: [{ index: 0, name: "Walk", duration: 0.5 }],
        materials: [{ index: 0, hasBaseColorTexture: true }],
      },
    });
    const { stub } = recordingFetch((request) =>
      new URL(request.url).pathname === "/v1/media"
        ? { media: model, uploadUrl: "/v1/media/media%201/content" }
        : { media: model },
    );
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    const uploaded = await lumen.uploadMedia({ body: new Uint8Array(3), fileName: "fox.glb" });

    expect(uploaded.kind).toBe("model");
    expect(uploaded.metadata?.animations?.map((clip) => clip.name)).toEqual(["Walk"]);
    expect(uploaded.metadata?.materials?.[0]?.hasBaseColorTexture).toBe(true);
  });

  test("a stream goes up in multipart parts with the upload id in the path", async () => {
    const sizes: number[] = [];
    let completed: unknown;
    const { requests, stub } = recordingFetch((request) => {
      if (request.url.includes("/parts/")) sizes.push((request.init.body as Uint8Array).byteLength);
      if (request.url.endsWith("/complete"))
        completed = JSON.parse(String(request.init.body)).parts;
      return upload(request);
    });
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });
    const size = 8 * 1024 * 1024 + 5;

    await lumen.uploadMedia({
      body: new Blob([new Uint8Array(size)]).stream(),
      contentType: "video/mp4",
      fileName: "a.mp4",
      sizeBytes: size,
    });

    expect(requests.map((request) => request.url).slice(1)).toEqual([
      "https://api.test/v1/media/media%201/multipart",
      "https://api.test/v1/media/media%201/multipart/up%2F1/parts/1",
      "https://api.test/v1/media/media%201/multipart/up%2F1/parts/2",
      "https://api.test/v1/media/media%201/multipart/up%2F1/complete",
    ]);
    expect(sizes).toEqual([8 * 1024 * 1024, 5]);
    expect(completed).toEqual([
      { etag: "etag-1", partNumber: 1 },
      { etag: "etag-2", partNumber: 2 },
    ]);
  });

  test("a stream needs its size, and must match it", async () => {
    const { stub } = recordingFetch(upload);
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });
    const stream = () => new Blob(["abc"]).stream();
    const contentType = "video/mp4";

    await expect(lumen.uploadMedia({ body: stream(), contentType })).rejects.toMatchObject({
      code: "invalid_upload",
    });
    await expect(
      lumen.uploadMedia({ body: stream(), contentType, sizeBytes: 9 }),
    ).rejects.toMatchObject({
      code: "invalid_upload",
      message: expect.stringContaining("produced 3 bytes"),
    });
  });

  test("the API key is only sent to the API origin", async () => {
    const uploadUrls = ["/v1/media/media1/content", "https://storage.example/put"];
    const authorization: (string | null)[] = [];

    for (const uploadUrl of uploadUrls) {
      const { requests, stub } = recordingFetch(({ url }) =>
        url.endsWith("/media") ? { media, uploadUrl } : { media },
      );
      const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });
      await lumen.uploadMedia({ body: new Uint8Array(3), contentType: "video/mp4" });
      authorization.push(new Headers(requests[1]?.init.headers).get("authorization"));
    }

    expect(authorization).toEqual(["Bearer test-key", null]);
  });

  test("the content type is the given one, the blob's, or the file name's", async () => {
    const sent: string[] = [];
    const { stub } = recordingFetch((request) => {
      if (new URL(request.url).pathname === "/v1/media") {
        sent.push(JSON.parse(String(request.init.body)).contentType);
      }
      return upload(request);
    });
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await lumen.uploadMedia({
      body: new Uint8Array(3),
      contentType: "audio/ogg",
      fileName: "a.mp4",
    });
    await lumen.uploadMedia({ body: new Blob(["abc"], { type: "image/png" }), fileName: "a.mp4" });
    await lumen.uploadMedia({ body: new Uint8Array(3), fileName: "Clip.MOV" });

    expect(sent).toEqual(["audio/ogg", "image/png", "video/quicktime"]);
  });

  test("a content type no source gives is application/octet-stream, and fonts and HDRIs are named", async () => {
    const sent: string[] = [];
    const { stub } = recordingFetch((request) => {
      if (new URL(request.url).pathname === "/v1/media") {
        sent.push(JSON.parse(String(request.init.body)).contentType);
      }
      return upload(request);
    });
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await lumen.uploadMedia({ body: new Uint8Array(3) });
    await lumen.uploadMedia({ body: new Uint8Array(3), fileName: "notes.txt" });
    await lumen.uploadMedia({ body: new Uint8Array(3), fileName: "Inter.TTF" });
    await lumen.uploadMedia({ body: new Uint8Array(3), fileName: "sky.hdr" });

    expect(sent).toEqual([
      "application/octet-stream",
      "application/octet-stream",
      "font/ttf",
      "image/vnd.radiance",
    ]);
  });

  test("aborting a stalled stream rejects at once and cancels the producer", async () => {
    const cancel = vi.fn();
    const body = new ReadableStream<Uint8Array>({ cancel });
    const { stub } = recordingFetch(upload);
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });
    const controller = new AbortController();
    const reason = new Error("stop");

    const uploading = lumen.uploadMedia({
      body,
      contentType: "video/mp4",
      sizeBytes: 1,
      signal: controller.signal,
    });
    await new Promise((resolve) => setTimeout(resolve, 5));
    controller.abort(reason);

    await expect(uploading).rejects.toBe(reason);
    expect(cancel).toHaveBeenCalledOnce();
    expect(body.locked).toBe(false);
  });

  test("a stream that exceeds its size is rejected without being read to the end", async () => {
    const cancel = vi.fn();
    const body = new ReadableStream<Uint8Array>({
      pull(controller) {
        controller.enqueue(new Uint8Array(4));
      },
      cancel,
    });
    const { requests, stub } = recordingFetch(upload);
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await expect(
      lumen.uploadMedia({ body, contentType: "video/mp4", sizeBytes: 6 }),
    ).rejects.toMatchObject({ code: "invalid_upload" });

    expect(cancel).toHaveBeenCalledOnce();
    expect(requests.some((request) => request.url.endsWith("/complete"))).toBe(false);
  });

  test("a media response without a media is invalid_response, not undefined", async () => {
    const lumen = new Lumen({
      apiKey: "test-key",
      baseUrl: "https://api.test/v1",
      fetch: (async () => Response.json({})) as typeof fetch,
    });

    await expect(lumen.createUrlMedia({ url: "https://example.test/a.mp4" })).rejects.toMatchObject(
      {
        code: "invalid_response",
      },
    );
    await expect(
      lumen.uploadMedia({ body: new Uint8Array(3), contentType: "video/mp4" }),
    ).rejects.toMatchObject({ code: "invalid_response" });
  });
});

describe("Lumen render reading", () => {
  const read = (render: unknown) => parseRender(render, new URL("https://api.test/v1"));

  test("a succeeded render has its output url, and a failed or cancelled one its error", () => {
    expect(() => read({ id: "r", status: "succeeded" })).toThrow(
      expect.objectContaining({ code: "invalid_response" }),
    );
    expect(read({ id: "r", status: "failed" })).toEqual({
      id: "r",
      status: "failed",
      progress: 0,
      error: { code: "render_failed", message: "Render r failed.", retryable: false },
    });
    expect(read({ id: "r", status: "cancelled", progress: 0.5 })).toMatchObject({
      progress: 0.5,
      error: { code: "render_cancelled", message: "Render r was cancelled.", retryable: false },
    });
    expect(() => read({ id: "r", status: "paused" })).toThrow(
      expect.objectContaining({ code: "invalid_response" }),
    );
  });

  test("the media source that failed is on the LumenError, from a response or a failed render", async () => {
    const media = { code: "media.decode", source: "hero.png", wanted: ["image"], details: "x" };
    const stub = (async () =>
      Response.json(
        { code: "media_download_failed", error: "no", media },
        { status: 422 },
      )) as typeof fetch;
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });
    const refused = (await lumen.getRender("r").catch((error: unknown) => error)) as LumenError;
    expect(refused.media).toEqual(media);

    const failed = read({
      id: "r",
      status: "failed",
      error: { code: "media.decode", message: "x", media },
    });
    expect(failed.status === "failed" && renderError(failed).media).toEqual(media);
  });

  test("a succeeded render from waitForRender has a url", () => {
    expectTypeOf<Awaited<ReturnType<Lumen["waitForRender"]>>["url"]>().toEqualTypeOf<string>();
  });

  test("media that lacks a required field is rejected, and unknown fields are dropped", () => {
    expect(() => parseMedia({ ...mediaBody(), sizeBytes: "3" })).toThrow(
      expect.objectContaining({ code: "invalid_response" }),
    );
    expect(() => parseMedia({ ...mediaBody(), sourceType: "ftp" })).toThrow(
      expect.objectContaining({ code: "invalid_response" }),
    );
    const { kind: _kind, uploadedBytes: _uploaded, ...sparse } = mediaBody();
    expect(parseMedia({ ...sparse, extra: true })).toEqual(mediaBody());
  });
});

describe("Lumen check and media routes", () => {
  const lumenWith = (stub: typeof fetch) =>
    new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

  test("render and check take anything with toJSON, not only a Composition", async () => {
    const composition = { nodes: [] };
    const { requests, stub } = recordingFetch((request) =>
      request.url.endsWith("/check")
        ? { ok: true, diagnostics: [] }
        : { render: { id: "r", status: "queued" } },
    );
    const lumen = lumenWith(stub);
    const source = { toJSON: () => composition as never };

    await lumen.render(source);
    await lumen.check(source);

    for (const request of requests) {
      expect(JSON.parse(String(request.init.body)).composition).toEqual(composition);
    }
  });

  test("check and render send only the selected media IDs outside the document", async () => {
    const { requests, stub } = recordingFetch((request) =>
      request.url.endsWith("/check")
        ? { ok: true, diagnostics: [] }
        : { render: { id: "r", status: "queued" } },
    );
    const lumen = lumenWith(stub);
    const source = { toJSON: () => ({ nodes: [] }) as never };
    const assets = { interview: mediaBody({ id: "m_1" }), logo: { media: "m_2" } };
    await lumen.check(source, { assets });
    await lumen.render(source, { assets });
    expect(requests).toHaveLength(2);
    for (const request of requests) {
      expect(JSON.parse(String(request.init.body))).toEqual({
        composition: { nodes: [] },
        media: {},
        assets: { interview: { media: "m_1" }, logo: { media: "m_2" } },
      });
    }
  });

  test("check posts the composition and media and returns the report", async () => {
    const warning = { severity: "warning", code: "font.fallback", path: "/nodes/1", message: "x" };
    const { requests, stub } = recordingFetch(() => ({
      ok: true,
      diagnostics: [warning, { code: "malformed" }],
    }));
    const lumen = lumenWith(stub);

    await expect(
      lumen.check({} as never, { media: { hero: "https://a.test/h.png" } }),
    ).resolves.toEqual({
      ok: true,
      diagnostics: [warning],
    });
    expect(requests[0]?.url).toBe("https://api.test/v1/renders/check");
    expect(JSON.parse(String(requests[0]?.init.body)).media).toEqual({
      hero: "https://a.test/h.png",
    });

    const malformed = lumenWith(recordingFetch(() => ({ diagnostics: [] })).stub);
    await expect(malformed.check({} as never)).rejects.toMatchObject({ code: "invalid_response" });
  });

  test("getMedia reads by id, and deleteMedia takes a 204 or the error", async () => {
    const calls: string[] = [];
    let deleted = false;
    const lumen = lumenWith((async (input: RequestInfo | URL, init: RequestInit = {}) => {
      calls.push(`${init.method} ${new URL(String(input)).pathname}`);
      if (init.method === "GET") return Response.json({ media: mediaBody({ id: "m_1" }) });
      if (!deleted) {
        deleted = true;
        return new Response(null, { status: 204 });
      }
      return Response.json({ code: "media_not_found", error: "gone" }, { status: 404 });
    }) as typeof fetch);

    await expect(lumen.getMedia("m_1")).resolves.toMatchObject({ id: "m_1" });
    await expect(lumen.deleteMedia({ id: "m_1" })).resolves.toBeUndefined();
    await expect(lumen.deleteMedia("m_1")).rejects.toMatchObject({
      code: "media_not_found",
      status: 404,
    });
    expect(calls).toEqual(["GET /v1/media/m_1", "DELETE /v1/media/m_1", "DELETE /v1/media/m_1"]);
  });
});

describe("Lumen upload retries", () => {
  type Step = "network" | "body" | "busy" | 500 | 429 | 409 | 400 | "ok";

  function uploadWith(steps: Step[]) {
    let partRequests = 0;
    const stub = (async (input: RequestInfo | URL) => {
      const path = new URL(String(input)).pathname;
      if (path === "/v1/media") {
        return Response.json({ media: mediaBody(), uploadUrl: "/v1/media/m/content" });
      }
      if (path.endsWith("/multipart")) return Response.json({ uploadId: "u" });
      if (path.includes("/parts/")) {
        const step = steps[partRequests] ?? "ok";
        partRequests += 1;
        if (step === "network") throw new TypeError("socket hang up");
        if (step === "body") {
          return new Response(
            new ReadableStream({
              start: (controller) => controller.error(new TypeError("terminated")),
            }),
          );
        }
        if (step === "busy") {
          return Response.json(
            { code: "upload_part_in_progress", error: "busy" },
            { status: 409, headers: { "retry-after": "0" } },
          );
        }
        if (step !== "ok") {
          return Response.json(
            { code: "part_failed", error: "no" },
            { status: step, headers: { "retry-after": "0" } },
          );
        }
        return Response.json({ etag: "e", partNumber: 1 });
      }
      return Response.json({ media: mediaBody() });
    }) as typeof fetch;
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });
    const upload = () =>
      lumen.uploadMedia({
        body: new Blob(["abc"]).stream(),
        contentType: "video/mp4",
        sizeBytes: 3,
      });
    return { partRequests: () => partRequests, upload };
  }

  test("a part is sent again after a network error, a dropped response, a server error or a rate limit", async () => {
    for (const steps of [
      ["network", "body", "ok"],
      [500, 429, "ok"],
    ] as Step[][]) {
      const { partRequests, upload } = uploadWith(steps);

      await expect(upload()).resolves.toMatchObject({ id: "media 1" });
      expect(partRequests()).toBe(3);
    }
  });

  test("a part is sent again while an earlier attempt at it is still being received", async () => {
    const { partRequests, upload } = uploadWith(["busy", "ok"]);

    await expect(upload()).resolves.toMatchObject({ id: "media 1" });
    expect(partRequests()).toBe(2);
  });

  /** A one-request upload whose creates and `PUT`s answer as `steps` say, in turn. */
  function singleUploadWith(steps: (Step | 503 | "uploaded" | "checking")[], reads: string[] = []) {
    const requests: string[] = [];
    let step = 0;
    const answer = (code: string) => {
      const current = steps[step] ?? "ok";
      step += 1;
      if (current === "network") throw new TypeError("socket hang up");
      if (current === "uploaded" || current === "checking") {
        const conflict =
          current === "uploaded" ? "media_already_uploaded" : "media_upload_in_progress";
        return Response.json({ code: conflict, error: conflict }, { status: 409 });
      }
      if (typeof current === "number") {
        return Response.json(
          { code, error: "no" },
          { status: current, headers: { "retry-after": "0" } },
        );
      }
      return undefined;
    };
    const stub = (async (input: RequestInfo | URL, init: RequestInit = {}) => {
      const path = new URL(String(input)).pathname;
      requests.push(`${init.method ?? "GET"} ${path}`);
      if (path === "/v1/media") {
        return (
          answer("create_failed") ??
          Response.json({ media: mediaBody(), uploadUrl: "/v1/media/m/content" })
        );
      }
      if (init.method === "PUT") {
        return answer("put_failed") ?? Response.json({ media: mediaBody({ status: "validated" }) });
      }
      return Response.json({ media: mediaBody({ status: reads.shift() ?? "validated" }) });
    }) as typeof fetch;
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });
    const upload = () => lumen.uploadMedia({ body: new Uint8Array(3), contentType: "video/mp4" });
    return { requests, upload };
  }

  test("a one-request upload is created and sent again after a transient failure", async () => {
    const { requests, upload } = singleUploadWith(["ok", "network", 503, "ok"]);

    await expect(upload()).resolves.toMatchObject({ status: "validated" });
    expect(requests).toEqual(["POST /v1/media", ...Array(3).fill("PUT /v1/media/m/content")]);

    const created = singleUploadWith([503, 429, "ok", "ok"]);
    await expect(created.upload()).resolves.toMatchObject({ status: "validated" });
    expect(created.requests.filter((request) => request === "POST /v1/media")).toHaveLength(3);

    // Network errors on create are not retried, so a lost response never duplicates pending media.
    const droppedCreate = singleUploadWith(["network", "ok", "ok"]);
    await expect(droppedCreate.upload()).rejects.toMatchObject({ code: "network_error" });
    expect(droppedCreate.requests).toEqual(["POST /v1/media"]);

    const refused = singleUploadWith(["ok", 400]);
    await expect(refused.upload()).rejects.toMatchObject({ code: "put_failed", status: 400 });
    expect(refused.requests).toHaveLength(2);
  });

  test("a resent upload the host already has, or is still checking, reads the media", async () => {
    const uploaded = singleUploadWith(["ok", "network", "uploaded"]);
    await expect(uploaded.upload()).resolves.toMatchObject({ status: "validated" });
    expect(uploaded.requests.at(-1)).toBe("GET /v1/media/media%201");

    const checking = singleUploadWith(["ok", "network", "checking"], ["pending", "validated"]);
    await expect(checking.upload()).resolves.toMatchObject({ status: "validated" });
    expect(checking.requests.slice(3)).toEqual(Array(2).fill("GET /v1/media/media%201"));

    // A conflict on the first attempt is someone else's upload, not a lost response.
    const first = singleUploadWith(["ok", "uploaded"]);
    await expect(first.upload()).rejects.toMatchObject({ code: "media_already_uploaded" });
  });

  test("a part whose response is not JSON is not sent again", async () => {
    let partRequests = 0;
    const stub = (async (input: RequestInfo | URL) => {
      const path = new URL(String(input)).pathname;
      if (path === "/v1/media") {
        return Response.json({ media: mediaBody(), uploadUrl: "/v1/media/m/content" });
      }
      if (path.endsWith("/multipart")) return Response.json({ uploadId: "u" });
      partRequests += 1;
      return new Response("not json");
    }) as typeof fetch;
    const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch: stub });

    await expect(
      lumen.uploadMedia({
        body: new Blob(["abc"]).stream(),
        contentType: "video/mp4",
        sizeBytes: 3,
      }),
    ).rejects.toMatchObject({ code: "invalid_response" });
    expect(partRequests).toBe(1);
  });

  test("a part fails with its last error after three attempts", async () => {
    const { partRequests, upload } = uploadWith([500, 500, 500, "ok"]);

    await expect(upload()).rejects.toMatchObject({ code: "part_failed", status: 500 });
    expect(partRequests()).toBe(3);
  });

  test("a client error other than 429 or a busy part is not retried", async () => {
    for (const status of [400, 409] as const) {
      const { partRequests, upload } = uploadWith([status, "ok"]);

      await expect(upload()).rejects.toMatchObject({ status });
      expect(partRequests()).toBe(1);
    }
  });
});
