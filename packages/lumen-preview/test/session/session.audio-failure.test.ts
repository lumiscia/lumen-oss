import { describe, expect, it, vi } from "vitest";

import { audio } from "./fake-audio-engine.js";
import { composition, playable, useSessionEnvironment } from "./support.js";

vi.mock("../../src/audio-engine.js", async () => ({
  LumenAudioEngine: (await import("./fake-audio-engine.js")).FakeAudioEngine,
}));

const corrupt = {
  code: "media.decode" as const,
  details: "corrupt",
  source: "bad",
  wanted: ["audio" as const],
};
const corruptError = {
  code: "audio_failed",
  diagnostics: [],
  media: corrupt,
  message: "bad: corrupt",
};

describe("LumenPreviewSession: audio failures", () => {
  useSessionEnvironment();

  it("reports a failed decode while other audio is still loading, and not again once ready", async () => {
    const onError = vi.fn();
    const { session, worker } = await playable({ onError });
    const loadId = worker.ofType("load").at(-1)?.loadId as number;
    audio.instances
      .at(-1)
      ?.loadSource.mockRejectedValue(Object.assign(new Error("corrupt"), { media: corrupt }));
    let ready: unknown = "waiting";
    void session.whenReady().then((error) => (ready = error));

    worker.emit({
      input: "https://a.test/bad.wav",
      requestId: 1,
      source: "bad",
      type: "audio-source",
    });
    await new Promise((resolve) => setTimeout(resolve));
    worker.emit({ actualFps: 0, frame: 0, loadId, renderMs: 1, seekId: 0, type: "frame" });
    const failed = {
      failure: corrupt,
      kind: "audio" as const,
      source: "bad",
      status: "failed" as const,
    };
    worker.emit({
      loadId,
      media: [failed, { failure: null, kind: "audio", source: "slow", status: "pending" }],
      type: "media",
    });
    expect(onError.mock.calls).toEqual([[corruptError]]);
    expect(ready).toBe("waiting");

    worker.emit({
      loadId,
      media: [failed, { failure: null, kind: "audio", source: "slow", status: "ready" }],
      type: "media",
    });
    await expect(session.whenReady()).resolves.toEqual(corruptError);
    expect(onError).toHaveBeenCalledOnce();
  });

  it("reports a source's failure in the load that reads it, not a replaced load's late one", async () => {
    const onError = vi.fn();
    const { session, worker } = await playable({ onError });
    let reject: (error: unknown) => void = () => {};
    audio.instances
      .at(-1)
      ?.loadSource.mockReturnValue(new Promise((_, rejected) => (reject = rejected)));
    worker.emit({
      input: "https://a.test/first.wav",
      requestId: 1,
      source: "bad",
      type: "audio-source",
    });

    // A second composition loads while the first one's source is still decoding, then that fails.
    session.setInputs({ composition: composition("second"), onError });
    const loadId = worker.ofType("load").at(-1)?.loadId as number;
    reject(Object.assign(new Error("first"), { media: { ...corrupt, details: "first" } }));
    await new Promise((resolve) => setTimeout(resolve));
    expect(onError).not.toHaveBeenCalled();

    const second = { ...corrupt, details: "second" };
    worker.emit({
      loadId,
      media: [{ failure: second, kind: "audio", source: "bad", status: "failed" }],
      type: "media",
    });
    expect(onError.mock.calls).toEqual([
      [{ code: "audio_failed", diagnostics: [], media: second, message: "bad: second" }],
    ]);
  });

  it("leaves a failed load with its own error when media from the load before fails after it", async () => {
    const onError = vi.fn();
    const { preview, session, worker } = await playable({ onError });
    session.setInputs({ composition: composition("second"), onError });
    const loadId = worker.ofType("load").at(-1)?.loadId as number;
    worker.emit({
      diagnostics: [],
      loadId,
      media: null,
      message: "invalid composition",
      type: "load-failed",
    });

    // The worker still holds the first load's source, and names the load it last heard of.
    worker.emit({
      loadId,
      media: [{ failure: corrupt, kind: "audio", source: "bad", status: "failed" }],
      type: "media",
    });
    expect(onError.mock.calls.map(([error]) => error.code)).toEqual(["load_failed"]);
    expect(preview.getSnapshot().errorCode).toBe("load_failed");
  });

  it("reports each audio failure to onError once, and is ready with the first", async () => {
    const onError = vi.fn();
    const { session, worker } = await playable({ onError });
    const loadId = worker.ofType("load").at(-1)?.loadId as number;
    const missing = {
      code: "media.not_found" as const,
      details: "`media` has no entry by this name",
      source: "gone",
      wanted: ["audio" as const],
    };
    audio.instances
      .at(-1)
      ?.loadSource.mockRejectedValue(Object.assign(new Error("corrupt"), { media: corrupt }));

    // The page decodes "bad" and fails it; "gone" fails in the worker without reaching the page.
    worker.emit({
      input: "https://a.test/bad.wav",
      requestId: 1,
      source: "bad",
      type: "audio-source",
    });
    await new Promise((resolve) => setTimeout(resolve));
    worker.emit({ actualFps: 0, frame: 0, loadId, renderMs: 1, seekId: 0, type: "frame" });
    worker.emit({
      loadId,
      media: [
        { failure: corrupt, kind: "audio", source: "bad", status: "failed" },
        { failure: missing, kind: "audio", source: "gone", status: "failed" },
      ],
      type: "media",
    });

    expect(onError.mock.calls).toEqual([
      [corruptError],
      [
        {
          code: "audio_failed",
          diagnostics: [],
          media: missing,
          message: "gone: `media` has no entry by this name",
        },
      ],
    ]);
    await expect(session.whenReady()).resolves.toEqual(corruptError);
  });
});
