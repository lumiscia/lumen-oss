import { chmodSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import type { LumenComposition, RenderConfig } from "@lumiscia/lumen-types";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import { checkArgs, previewArgs, renderArgs } from "../src/args.js";
import { flags } from "../src/flags.js";
import { LumenCliError, check, preview, render } from "../src/index.js";

const stub = fileURLToPath(new URL("./stub.mjs", import.meta.url));

vi.mock("../src/binary.js", () => ({ resolveBinary: () => stub }));

const composition = { nodes: [], connections: [] } as unknown as LumenComposition;

/** Stands in for `stream.write`, accepting each chunk as a stream with room does. */
function spyOnWrite(stream: NodeJS.WriteStream) {
  return vi.spyOn(stream, "write").mockImplementation(((
    _chunk: string,
    callback?: (error?: Error | null) => void,
  ) => {
    callback?.();
    return true;
  }) as typeof stream.write);
}

describe("argument mapping", () => {
  test("render maps every option to its flag and reaches every flag the CLI takes", () => {
    const args = renderArgs({
      output: "out.mp4",
      frames: { start: 30, end: 90 },
      frame: 0,
      mediaRoot: "media",
      assets: "assets.json",
      fontDir: "fonts",
      maxTextGlyphs: 1000,
      codec: "hevc",
      quality: "high",
      qualityConfig: "quality.json",
      bitDepth: 10,
      alpha: false,
      encoder: "libx265",
      bitrate: "14M",
      crf: 20,
      qp: 20,
      preset: "slow",
      jpegQuality: 90,
      scale: 0.5,
      profileNodes: true,
    });
    expect(args).toEqual([
      "render",
      "-",
      "--output=out.mp4",
      "--frames=30..90",
      "--frame=0",
      "--media-root=media",
      "--assets=assets.json",
      "--font-dir=fonts",
      "--max-text-glyphs=1000",
      "--codec=hevc",
      "--quality=high",
      "--quality-config=quality.json",
      "--bit-depth=10",
      "--encoder=libx265",
      "--bitrate=14M",
      "--crf=20",
      "--qp=20",
      "--preset=slow",
      "--jpeg-quality=90",
      "--alpha=false",
      "--scale=0.5",
      "--profile-nodes",
    ]);
    const reached = args.slice(2).map((arg) => arg.replace(/^--/, "").split("=")[0]);
    expect([...reached].sort()).toEqual([...flags.render].sort());
    expect(renderArgs({ output: "a.png", profileNodes: false })).toEqual([
      "render",
      "-",
      "--output=a.png",
    ]);
  });

  test("render leaves out what is unset and keeps an open-ended range", () => {
    expect(renderArgs({ output: "a.png", frames: { end: 60 }, alpha: true, frame: 0 })).toEqual([
      "render",
      "-",
      "--output=a.png",
      "--frames=..60",
      "--frame=0",
      "--alpha=true",
    ]);
    expect(renderArgs({ output: "a.png", frames: {} })).toEqual(["render", "-", "--output=a.png"]);
  });

  test("render takes a shared render config as the flags of the same name", () => {
    const config = {
      quality: "high",
      codec: "hevc",
      bitDepth: 10,
      scale: 0.5,
    } satisfies RenderConfig;
    expect(renderArgs({ output: "a.mp4", ...config })).toEqual([
      "render",
      "-",
      "--output=a.mp4",
      "--codec=hevc",
      "--quality=high",
      "--bit-depth=10",
      "--scale=0.5",
    ]);
  });

  test("check asks for the JSON report", () => {
    expect(checkArgs({ mediaRoot: "media", assets: "assets.json" })).toEqual([
      "check",
      "-",
      "--format=json",
      "--media-root=media",
      "--assets=assets.json",
    ]);
  });

  test("preview maps its options", () => {
    expect(
      previewArgs({
        output: "sheet.png",
        count: 20,
        columns: 5,
        width: 1600,
        frames: { start: 10 },
        assets: "assets.json",
      }),
    ).toEqual([
      "preview",
      "-",
      "--output=sheet.png",
      "--count=20",
      "--columns=5",
      "--width=1600",
      "--frames=10..",
      "--assets=assets.json",
    ]);
  });
});

describe("running the binary", () => {
  let dir: string;
  let record: string;

  const recorded = () => JSON.parse(readFileSync(record, "utf8")) as Record<string, unknown>;

  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "lumen-cli-test-"));
    record = join(dir, "record.json");
    chmodSync(stub, 0o755);
    vi.stubEnv("STUB_RECORD", record);
  });

  afterEach(() => {
    vi.unstubAllEnvs();
    vi.restoreAllMocks();
    rmSync(dir, { recursive: true, force: true });
  });

  test("render pipes the composition to stdin and closes it", async () => {
    vi.stubEnv("STUB_MODE", "ok");
    const result = await render({ toJSON: () => composition }, { output: "out.png", quiet: true });
    expect(result).toEqual({ output: "out.png", files: [] });
    expect(recorded()).toEqual({
      args: ["render", "-", "--output=out.png"],
      stdin: JSON.stringify(composition),
    });
  });

  test("render resolves with each file the binary wrote, and passes stdout through unless quiet", async () => {
    const stdout = [
      "progress frame=1/2",
      "output written to f/a_0028.png",
      "output written to f/a_0029.png",
      "render complete output=f/a_%d.png frames=2",
      "",
    ].join("\n");
    vi.stubEnv("STUB_MODE", "report");
    vi.stubEnv("STUB_STDOUT", stdout);
    vi.stubEnv("STUB_EXIT", "0");
    const written = spyOnWrite(process.stdout);

    expect(await render(composition, { output: "f/a_%d.png" })).toEqual({
      output: "f/a_%d.png",
      files: ["f/a_0028.png", "f/a_0029.png"],
    });
    expect(written.mock.calls.map(([chunk]) => chunk).join("")).toBe(stdout);

    written.mockClear();
    await render(composition, { output: "f/a_%d.png", quiet: true });
    expect(written).not.toHaveBeenCalled();
  });

  test("a closed stdout stops the passthrough without failing the render or losing files", async () => {
    vi.stubEnv("STUB_MODE", "report");
    vi.stubEnv("STUB_STDOUT", "output written to a.png\n".repeat(2_000));
    vi.stubEnv("STUB_EXIT", "0");
    const closed = Object.assign(new Error("write EPIPE"), { code: "EPIPE" });
    // As a pipe whose reader has gone: the write calls back with the error, then the stream emits it.
    const written = vi.spyOn(process.stdout, "write").mockImplementation(((
      _chunk: string,
      callback?: (error?: Error | null) => void,
    ) => {
      process.nextTick(() => {
        callback?.(closed);
        process.nextTick(() => process.stdout.emit("error", closed));
      });
      return false;
    }) as typeof process.stdout.write);

    const result = await render(composition, { output: "a_%d.png" });
    expect(result.files).toHaveLength(2_000);
    expect(written).toHaveBeenCalledTimes(1);
    await new Promise((resolve) => setImmediate(resolve));
    expect(process.stdout.listenerCount("error")).toBe(0);
  });

  test("preview pipes the composition to stdin", async () => {
    vi.stubEnv("STUB_MODE", "ok");
    await preview(composition, { output: "sheet.png", count: 4, quiet: true });
    expect(recorded()).toMatchObject({
      args: ["preview", "-", "--output=sheet.png", "--count=4"],
      stdin: JSON.stringify(composition),
    });
  });

  test("a failed run rejects with the exit code and stderr, and passes stderr through unless quiet", async () => {
    vi.stubEnv("STUB_MODE", "fail");
    const written = spyOnWrite(process.stderr);

    const error = await render(composition, { output: "out.mp4" }).catch(
      (caught: unknown) => caught,
    );
    expect(error).toBeInstanceOf(LumenCliError);
    expect(error).toMatchObject({ exitCode: 3, signal: null, stderr: "lumen failed: boom\n" });
    expect(written).toHaveBeenCalledWith("lumen failed: boom\n", expect.any(Function));

    written.mockClear();
    await expect(render(composition, { output: "out.mp4", quiet: true })).rejects.toMatchObject({
      stderr: "lumen failed: boom\n",
    });
    expect(written).not.toHaveBeenCalled();
  });

  test("a binary that exits before reading its input rejects without an unhandled error", async () => {
    vi.stubEnv("STUB_MODE", "exit-early");
    const large = { padding: "x".repeat(8_000_000) } as unknown as LumenComposition;
    await expect(render(large, { output: "out.mp4", quiet: true })).rejects.toMatchObject({
      exitCode: 2,
      stderr: "rejected early\n",
    });
  });

  test("check resolves with the report for a composition with errors", async () => {
    const report = {
      ok: false,
      diagnostics: [
        { severity: "error", code: "node.unknown_param", path: "/nodes/0", message: "bad" },
      ],
    };
    vi.stubEnv("STUB_MODE", "report");
    vi.stubEnv("STUB_STDOUT", JSON.stringify(report));
    vi.stubEnv("STUB_EXIT", "1");
    expect(await check(composition)).toEqual(report);
    expect(recorded()).toMatchObject({ args: ["check", "-", "--format=json"] });
  });

  test("check rejects when exit 1 comes without a report", async () => {
    vi.stubEnv("STUB_MODE", "report");
    vi.stubEnv("STUB_STDOUT", "");
    vi.stubEnv("STUB_EXIT", "1");
    await expect(check(composition)).rejects.toMatchObject({ exitCode: 1 });
  });

  test("aborting kills the child and rejects with the signal's reason", async () => {
    vi.stubEnv("STUB_MODE", "hang");
    const controller = new AbortController();
    const pending = render(composition, { output: "out.mp4", signal: controller.signal }).catch(
      (caught: unknown) => caught,
    );
    const { pid } = await vi.waitFor(() => recorded() as { pid: number });
    controller.abort();
    expect(await pending).toBe(controller.signal.reason);
    expect(() => process.kill(pid, 0)).toThrow();
  });
});
