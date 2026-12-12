import { composition, defineAssets, nodes as n } from "@lumiscia/lumen-shared";
import type { AssetRef } from "@lumiscia/lumen-types";
import { describe, expect, expectTypeOf, test } from "vitest";

import { AssetUploadError } from "../src/assets.js";
import { Lumen } from "../src/client.js";
import { LumenError } from "../src/errors.js";
import type { UploadAssetsProgress, UploadedAsset } from "../src/types.js";

const assets = {
  interview: { type: "asset", name: "interview", kind: "video" },
  logo: { type: "asset", name: "logo", kind: "image" },
} as const satisfies Record<string, AssetRef>;

function mediaBody(id: string, fields: Record<string, unknown> = {}) {
  return {
    id,
    status: "pending",
    fileName: id,
    contentType: "application/octet-stream",
    createdAt: "2026-12-12T00:00:00Z",
    expiresAt: "2026-12-13T00:00:00Z",
    sizeBytes: 3,
    sourceType: "upload",
    kind: null,
    metadata: null,
    ...fields,
  };
}

/**
 * A host that names each upload after its file and validates it on the first read, as `checked`
 * says. Responses wait a tick so concurrent uploads overlap.
 */
function fakeHost(checked: (id: string) => Record<string, unknown>) {
  const requests: string[] = [];
  let inFlight = 0;
  let maxInFlight = 0;
  const fetch = (async (input: RequestInfo | URL, init: RequestInit = {}) => {
    const url = new URL(String(input));
    const method = init.method ?? "GET";
    requests.push(`${method} ${url.pathname}`);
    inFlight += 1;
    maxInFlight = Math.max(maxInFlight, inFlight);
    await new Promise((resolve) => setTimeout(resolve, 5));
    inFlight -= 1;
    if (init.signal?.aborted) {
      throw init.signal.reason;
    }
    if (method === "POST") {
      const { fileName } = JSON.parse(String(init.body)) as { fileName: string };
      return Response.json({
        media: mediaBody(fileName),
        uploadUrl: `/v1/media/${fileName}/content`,
      });
    }
    const id = decodeURIComponent(url.pathname.split("/")[3] ?? "");
    return Response.json({ media: method === "PUT" ? mediaBody(id) : mediaBody(id, checked(id)) });
  }) as typeof globalThis.fetch;
  const lumen = new Lumen({ apiKey: "test-key", baseUrl: "https://api.test/v1", fetch });
  return { lumen, requests, maxInFlight: () => maxInFlight };
}

const validated = (kind: string) => ({ status: "validated", kind });
const file = (fileName: string) => ({ body: new Uint8Array(3), fileName });

describe("Lumen uploadAssets", () => {
  test("uploads each declared asset and waits until it is validated as its kind", async () => {
    const host = fakeHost((id) => validated(id === "a.mp4" ? "video" : "image"));

    const result = await host.lumen.uploadAssets(assets, {
      interview: file("a.mp4"),
      logo: new File([new Uint8Array(3)], "logo.png"),
    });

    expect(result.interview).toMatchObject({ id: "a.mp4", status: "validated", kind: "video" });
    expect(result.logo.id).toBe("logo.png");
    expectTypeOf(result.interview).toEqualTypeOf<UploadedAsset<typeof assets.interview>>();
    expectTypeOf(result.logo.kind).toEqualTypeOf<"image">();
    expect(host.requests.filter((request) => request.startsWith("GET")).sort()).toEqual([
      "GET /v1/media/a.mp4",
      "GET /v1/media/logo.png",
    ]);
  });

  test("never has more uploads in flight than its concurrency", async () => {
    const host = fakeHost(() => validated("image"));
    const many = Object.fromEntries(
      ["a", "b", "c", "d", "e"].map((name) => [name, { type: "asset", name, kind: "image" }]),
    ) as Record<string, AssetRef<string, "image">>;
    const files = Object.fromEntries(Object.keys(many).map((name) => [name, file(name)]));

    const result = await host.lumen.uploadAssets(many, files, { concurrency: 2 });

    expect(Object.keys(result)).toHaveLength(5);
    expect(host.maxInFlight()).toBe(2);
  });

  test("a rejected or mismatched asset fails alone, keeping the others and its media", async () => {
    const host = fakeHost((id) =>
      id === "a.mp4"
        ? { status: "rejected", rejectionReason: "no video stream" }
        : validated(id === "logo.png" ? "video" : "image"),
    );

    await expect(
      host.lumen.uploadAssets(assets, {
        interview: file("a.mp4"),
        logo: file("logo.png"),
      }),
    ).rejects.toMatchObject({
      uploaded: {},
      failed: {
        interview: {
          error: {
            code: "media_rejected",
            message: 'Asset "interview" was rejected: no video stream',
          },
        },
        logo: {
          ref: assets.logo,
          error: { code: "asset_kind_mismatch" },
          media: { id: "logo.png" },
        },
      },
    });
    const retry = await host.lumen.uploadAssets({ logo: assets.logo }, { logo: file("ok.png") });
    expect(retry.logo.id).toBe("ok.png");
  });

  test("reports each asset's progress, failures included, and survives a throwing callback", async () => {
    const host = fakeHost((id) =>
      id === "a.mp4" ? validated("video") : { status: "rejected", rejectionReason: "empty" },
    );
    const events: UploadAssetsProgress<"interview" | "logo">[] = [];
    const thrown = new Promise((resolve) => process.once("uncaughtException", resolve));

    await expect(
      host.lumen.uploadAssets(
        assets,
        { interview: file("a.mp4"), logo: file("logo.png") },
        {
          concurrency: 1,
          onProgress: (progress) => {
            events.push(progress);
            if (progress.status === "uploading" && progress.key === "logo") {
              throw new Error("callback");
            }
          },
        },
      ),
    ).rejects.toMatchObject({ uploaded: { interview: { id: "a.mp4" } }, failed: { logo: {} } });
    await expect(thrown).resolves.toMatchObject({ message: "callback" });
    expect(events).toEqual([
      { key: "interview", status: "uploading", settled: 0, total: 2 },
      { key: "interview", status: "validating", settled: 0, total: 2 },
      { key: "interview", status: "validated", settled: 1, total: 2 },
      { key: "logo", status: "uploading", settled: 1, total: 2 },
      { key: "logo", status: "validating", settled: 1, total: 2 },
      { key: "logo", status: "failed", settled: 2, total: 2 },
    ]);
  });

  test("retains completed uploads if a validated response is missing its kind", async () => {
    const host = fakeHost((id) =>
      id === "a.mp4" ? validated("video") : { status: "validated", kind: null },
    );
    const batch = host.lumen.uploadAssets(assets, {
      interview: file("a.mp4"),
      logo: file("logo.png"),
    });
    await expect(batch).rejects.toBeInstanceOf(AssetUploadError);
    await expect(batch).rejects.toMatchObject({
      uploaded: { interview: { id: "a.mp4" } },
      failed: { logo: { error: { code: "asset_kind_mismatch" } } },
    });
  });

  test("aborting rejects with the signal reason", async () => {
    const controller = new AbortController();
    const host = fakeHost(() => {
      controller.abort(new Error("stop"));
      return { status: "pending" };
    });
    await expect(
      host.lumen.uploadAssets(
        assets,
        { interview: file("a.mp4"), logo: file("logo.png") },
        { concurrency: 1, signal: controller.signal },
      ),
    ).rejects.toThrow("stop");
    expect(host.requests.some((request) => request.includes("logo.png"))).toBe(false);
  });

  test("uploads only the assets given a file", async () => {
    const host = fakeHost(() => validated("video"));

    const result = await host.lumen.uploadAssets(assets, { interview: file("a.mp4") });

    expect(Object.keys(result)).toEqual(["interview"]);
    expectTypeOf(result).toEqualTypeOf<{
      readonly interview: UploadedAsset<typeof assets.interview>;
    }>();
    expect(host.requests.some((request) => request.includes("logo"))).toBe(false);
  });

  test("an undeclared or lut asset or a bad concurrency rejects before any request", async () => {
    const host = fakeHost(() => validated("video"));
    const graded = { ...assets, look: { type: "asset", name: "look", kind: "lut" } } as const;
    const unknown = { closing: file("b.mp4") } as never;

    await expect(host.lumen.uploadAssets(assets, unknown)).rejects.toThrow(
      new LumenError("invalid_upload", 'Expected an uploadable asset named "closing".'),
    );
    await expect(
      host.lumen.uploadAssets({ logo: assets.logo }, { logo: file("a.png") }, { concurrency: 0 }),
    ).rejects.toMatchObject({ code: "invalid_upload" });
    expect(host.requests).toEqual([]);
    // @ts-expect-error `closing` isn't declared
    void host.lumen.uploadAssets(assets, { closing: file("b.mp4") }).catch(() => {});
    // @ts-expect-error a lut doesn't upload
    void host.lumen.uploadAssets(graded, { look: file("look.cube") }).catch(() => {});
  });
});

describe("declared composition assets", () => {
  const declared = defineAssets({ interview: "video", logo: "image", serif: "font" });
  const film = composition({ assets: declared, root: n.media_in({ source: declared.interview }) });
  const binding = { media: "m_1" };
  const lumen = new Lumen({ apiKey: "k", fetch: (() => Promise.reject(new Error("x"))) as never });
  const settle = (promise: Promise<unknown>) => void promise.catch(() => {});

  test("render and check need a binding for each declared name but fonts", () => {
    settle(lumen.render(film, { assets: { interview: binding, logo: binding } }));
    settle(lumen.render(film, { assets: { interview: binding, logo: binding, serif: binding } }));
    settle(
      lumen.check(film, { assets: { logo: binding }, media: { interview: "https://x/a.mp4" } }),
    );
    settle(lumen.check(film, { media: { interview: "https://x/a.mp4", logo: "https://x/b.png" } }));
    // @ts-expect-error `logo` is unbound
    settle(lumen.render(film, { assets: { interview: binding } }));
    // @ts-expect-error `closing` isn't declared
    settle(lumen.render(film, { assets: { interview: binding, logo: binding, closing: binding } }));
    // @ts-expect-error a declared composition needs its bindings
    settle(lumen.check(film));
    // A composition that declares nothing takes no names; plain JSON takes any or none.
    const loose = composition({ root: n.text() });
    settle(lumen.render(loose));
    // @ts-expect-error nothing is declared
    settle(lumen.render(loose, { assets: { anything: binding } }));
    settle(lumen.check(loose.toJSON(), { assets: { anything: binding } }));
  });
});
