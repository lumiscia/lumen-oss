import { describe, expect, it, vi } from "vitest";

import { errorMediaFailure, toMediaError } from "../../src/media/errors.js";
import { FakeWorker } from "../support/fake-worker.js";
import { audio } from "./fake-audio-engine.js";
import { composition, createSession, started, useSessionEnvironment } from "./support.js";

vi.mock("../../src/audio-engine.js", async () => ({
  LumenAudioEngine: (await import("./fake-audio-engine.js")).FakeAudioEngine,
}));

describe("LumenPreviewSession: engine calls", () => {
  useSessionEnvironment();

  it("runs each call in the worker once it is ready, and resolves with its reply", async () => {
    const { attached, session, worker } = createSession();
    const checked = session.check(composition("other"));
    expect(worker.ofType("engine-call")).toHaveLength(0);

    worker.emit({ type: "ready" });
    await attached;
    const evaluated = session.evaluate(composition("other"), { frame: 3, node: 2, param: "x" });
    const inventory = session.mediaDependencies(composition("other"));
    const posted = worker.ofType("engine-call");
    expect(posted.map(({ call }) => call)).toEqual([
      { compositionJson: '{"metadata":{"name":"other"}}', kind: "check" },
      {
        compositionJson: '{"metadata":{"name":"other"}}',
        kind: "evaluate",
        request: { frame: 3, node: 2, param: "x" },
      },
      { compositionJson: '{"metadata":{"name":"other"}}', kind: "media-dependencies" },
    ]);

    const results = [
      [{ code: "font.fallback", message: "Inter", path: "", severity: "warning" }],
      12,
      { fonts: [], media: [] },
    ];
    for (const [index, { requestId }] of posted.entries()) {
      worker.emit({ error: null, requestId, result: results[index], type: "engine-call-settled" });
    }
    await expect(Promise.all([checked, evaluated, inventory])).resolves.toEqual(results);
    expect(worker.ofType("load")).toHaveLength(1);
  });

  it("rejects with the engine's message and diagnostics when the call throws", async () => {
    const { session, worker } = await started();
    const inventory = session.mediaDependencies(composition("broken"));
    const diagnostics = [
      { code: "document.invalid", message: "bad", path: "/nodes", severity: "error" as const },
    ];
    worker.emit({
      error: { code: "document.invalid", diagnostics, message: "the composition is invalid" },
      requestId: worker.ofType("engine-call")[0]!.requestId,
      result: null,
      type: "engine-call-settled",
    });

    await expect(inventory).rejects.toThrow("the composition is invalid");
    await expect(inventory).rejects.toMatchObject({ code: "document.invalid", diagnostics });
  });

  it("rejects an audio probe with the media error the worker read the file with", async () => {
    const { worker } = await started();
    worker.emit({
      input: "https://a.test/song",
      requestId: 5,
      source: "song",
      type: "audio-source",
    });
    await new Promise((resolve) => setTimeout(resolve));
    const probe = audio.instances.at(-1)!.loadSource.mock.calls[0]![2]!;
    const blob = new Blob(["mp4"]);
    const probed = probe(blob, new AbortController().signal);
    // The worker holds the audio request that asked, to answer from the picture's index.
    expect(worker.ofType("engine-call")[0]!.call).toEqual({
      audioRequest: 5,
      blob,
      kind: "audio-index",
    });
    worker.emit({
      error: {
        diagnostics: [],
        media: { code: "no_audio_track", found: "video" },
        message: "the file has no audio track",
      },
      requestId: worker.ofType("engine-call")[0]!.requestId,
      result: null,
      type: "engine-call-settled",
    });

    // As the audio engine reports a source that failed to load.
    const error = toMediaError(
      "decode_failed",
      "song",
      "not loaded",
      await probed.catch((e) => e),
      {
        wanted: ["audio"],
      },
    );
    expect(errorMediaFailure(error)).toMatchObject({
      code: "media.wrong_kind",
      found: "video",
      source: "song",
      wanted: ["audio"],
    });
  });

  it("rejects a call made after the worker failed to start, and waits again after a new attach", async () => {
    const { attached, session, worker } = createSession();
    worker.emit({ code: "webgpu_unavailable", message: "no adapter", type: "startup-failed" });
    await attached;

    await expect(session.check(composition("other"))).rejects.toThrow("no adapter");

    void session.attach(document.createElement("div"));
    const checked = session.check(composition("other"));
    session.dispose();
    await expect(checked).rejects.toMatchObject({ name: "AbortError" });
  });

  it("takes calls on the worker an onError handler attached", async () => {
    const host = { append: () => {} } as unknown as HTMLElement;
    let reattached: Promise<void> | undefined;
    const holder: { session?: ReturnType<typeof createSession>["session"] } = {};
    const onError = vi.fn(() => {
      reattached = holder.session?.attach(host);
    });
    const { attached, session, worker } = createSession({ onError });
    holder.session = session;
    worker.emit({ code: "webgpu_unavailable", message: "no adapter", type: "startup-failed" });
    await attached;
    expect(onError).toHaveBeenCalledTimes(1);

    const retry = FakeWorker.instances.at(-1) as FakeWorker;
    retry.emit({ type: "ready" });
    await reattached;
    const checked = session.check(composition("other"));
    const { requestId } = retry.ofType("engine-call")[0]!;
    retry.emit({ error: null, requestId, result: [], type: "engine-call-settled" });
    await expect(checked).resolves.toEqual([]);
  });

  it("rejects a call that can't cross to the worker, and leaves later attaches alone", async () => {
    FakeWorker.clonesMessages = true;
    const { session } = await started();
    const request = { frame: 0, node: 1, param: "x", extra: () => {} };
    await expect(session.evaluate(composition("other"), request)).rejects.toMatchObject({
      name: "DataCloneError",
    });

    const attached = session.attach({ append: () => {} } as unknown as HTMLElement);
    const next = FakeWorker.instances.at(-1) as FakeWorker;
    next.emit({ type: "ready" });
    await expect(attached).resolves.toBeUndefined();
    expect(next.ofType("engine-call")).toEqual([]);
    expect(next.ofType("load")).toHaveLength(1);
  });

  it("rejects a call still pending when the session is disposed", async () => {
    const { session } = await started();
    const checked = session.check(composition("other"));
    session.dispose();

    await expect(checked).rejects.toMatchObject({
      message: "the preview stopped",
      name: "AbortError",
    });
  });
});
