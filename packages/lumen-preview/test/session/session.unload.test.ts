import { describe, expect, it, vi } from "vitest";

import { composition, playable, useSessionEnvironment } from "./support.js";

vi.mock("../../src/audio-engine.js", async () => ({
  LumenAudioEngine: (await import("./fake-audio-engine.js")).FakeAudioEngine,
}));

describe("LumenPreviewSession: unload", () => {
  useSessionEnvironment();

  it("sends every source again when a composition loads after an unload", async () => {
    const inputs = {
      composition: composition("first"),
      fonts: { Inter: new Uint8Array([1]) },
      media: { logo: new Blob(["i"], { type: "image/png" }) },
    };
    const { session, worker } = await playable(inputs);

    session.setInputs({ ...inputs, composition: null });
    expect(worker.posted.at(-1)?.type).toBe("unload");
    session.setInputs(inputs);

    const load = worker.ofType("load").at(-1);
    expect(worker.ofType("load")).toHaveLength(2);
    expect(load?.media.map(([source]) => source)).toEqual(["logo"]);
    expect(load?.fonts.map(([family]) => family)).toEqual(["Inter"]);
  });
});
