import { MP4, WEBM, type InputFormat } from "mediabunny";
import { describe, expect, it, vi } from "vitest";

import { fromMediaMessageEntry } from "../../src/media/formats.js";
import { FakeWorker } from "../support/fake-worker.js";
import { started, useSessionEnvironment } from "./support.js";

vi.mock("../../src/audio-engine.js", async () => ({
  LumenAudioEngine: (await import("./fake-audio-engine.js")).FakeAudioEngine,
}));

describe("LumenPreviewSession: video formats", () => {
  useSessionEnvironment();

  it("sends a video's formats so the worker reads them as Mediabunny formats", async () => {
    FakeWorker.clonesMessages = true;
    const { worker } = await started({
      media: { clip: { formats: [MP4, WEBM], source: "https://a.test/clip.mp4" } },
    });
    const sent = structuredClone(worker.ofType("load").at(-1)!);
    const formats = sent.media.map(([, entry]) => fromMediaMessageEntry(entry).formats);

    expect(formats).toHaveLength(1);
    expect(formats[0]).toHaveLength(2);
    expect(formats[0]?.[0]).toBe(MP4);
    expect(formats[0]?.[1]).toBe(WEBM);
  });

  it("fails the load on the page for a format it can't send", async () => {
    const onError = vi.fn();
    const { worker } = await started({
      media: {
        clip: { formats: [{ name: "MP4" } as unknown as InputFormat], source: "clip.mp4" },
      },
      onError,
    });

    expect(worker.ofType("load")).toEqual([]);
    expect(onError).toHaveBeenCalledWith(
      expect.objectContaining({
        code: "load_failed",
        message: expect.stringContaining(`media "clip" lists a format the preview can't send`),
      }),
    );
  });
});
