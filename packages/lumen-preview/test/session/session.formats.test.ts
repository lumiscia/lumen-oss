import { describe, expect, it, vi } from "vitest";

import type { MediaInputFormat } from "../../src/index.js";
import { FakeWorker } from "../support/fake-worker.js";
import { started, useSessionEnvironment } from "./support.js";

vi.mock("../../src/audio-engine.js", async () => ({
  LumenAudioEngine: (await import("./fake-audio-engine.js")).FakeAudioEngine,
}));

describe("LumenPreviewSession: video formats", () => {
  useSessionEnvironment();

  it("sends a video's format ids to the worker as they are", async () => {
    FakeWorker.clonesMessages = true;
    const { worker } = await started({
      media: { clip: { formats: ["mp4", "webm"], source: "https://a.test/clip.mp4" } },
    });
    const sent = structuredClone(worker.ofType("load").at(-1)!);

    expect(sent.media.map(([, entry]) => entry.formats)).toEqual([["mp4", "webm"]]);
  });

  it("fails the load on the page for a format it doesn't know", async () => {
    const onError = vi.fn();
    const { worker } = await started({
      media: { clip: { formats: ["mp5" as MediaInputFormat], source: "clip.mp4" } },
      onError,
    });

    expect(worker.ofType("load")).toEqual([]);
    expect(onError).toHaveBeenCalledWith(
      expect.objectContaining({
        code: "load_failed",
        message: expect.stringContaining(`media "clip" lists the format "mp5"`),
      }),
    );
  });
});
