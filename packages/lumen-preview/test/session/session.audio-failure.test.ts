import { describe, expect, it, vi } from "vitest";

import { audio } from "./fake-audio-engine.js";
import { playable, useSessionEnvironment } from "./support.js";

vi.mock("../../src/audio-engine.js", async () => ({
  LumenAudioEngine: (await import("./fake-audio-engine.js")).FakeAudioEngine,
}));

describe("LumenPreviewSession: audio failures", () => {
  useSessionEnvironment();

  it("reports each audio failure to onError once, and is ready with the first", async () => {
    const onError = vi.fn();
    const { session, worker } = await playable({ onError });
    const loadId = worker.ofType("load").at(-1)?.loadId as number;
    const corrupt = {
      code: "media.decode" as const,
      details: "corrupt",
      source: "bad",
      wanted: ["audio" as const],
    };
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

    const first = {
      code: "audio_failed",
      diagnostics: [],
      media: corrupt,
      message: "bad: corrupt",
    };
    expect(onError.mock.calls).toEqual([
      [first],
      [
        {
          code: "audio_failed",
          diagnostics: [],
          media: missing,
          message: "gone: `media` has no entry by this name",
        },
      ],
    ]);
    await expect(session.whenReady()).resolves.toEqual(first);
  });
});
