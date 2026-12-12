import { describe, expect, it, vi } from "vitest";

import { createLumenPreviewRuntime, type LumenPreviewBindings } from "../src/runtime.js";

const bridge = vi.hoisted(() => ({
  gate: null as Promise<void> | null,
  loads: [] as unknown[],
}));

vi.mock("../src/media/index.js", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../src/media/index.js")>()),
  LumenMediaBridge: class {
    async loadFrameRequirements(requirements: unknown) {
      bridge.loads.push(requirements);
      if (requirements === "ahead 1") {
        await bridge.gate;
      }
    }
  },
}));

describe("preview runtime", () => {
  it("loads the playhead's media, then each decode-ahead step until the next frame's plan", async () => {
    const plans = [
      { now: "frame 0", ahead: ["ahead 1", "ahead 2"] },
      { now: "frame 5", ahead: [] },
    ];
    class Controller {
      planFrames() {
        return JSON.stringify(plans.shift());
      }
    }
    const { LumenPreviewController } = createLumenPreviewRuntime({
      LumenPreviewController: Controller,
    } as unknown as LumenPreviewBindings);
    const controller = new LumenPreviewController();
    let release = () => {};
    bridge.gate = new Promise((resolve) => {
      release = resolve;
    });

    await controller.prepareFrame();
    await vi.waitFor(() => expect(bridge.loads).toEqual(["frame 0", "ahead 1"]));
    await controller.prepareFrame();
    release();
    await new Promise((resolve) => setTimeout(resolve));

    expect(bridge.loads).toEqual(["frame 0", "ahead 1", "frame 5"]);
  });
});
