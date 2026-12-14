// Compares two existing Lumen builds on the same inputs; nothing is built or downloaded.
// Native: `lumen-bench-frame-graph` on shared scene files. Node: CPU-only WebAssembly work of a
// `@lumiscia/lumen-preview` package. Payload: file sizes of a bundled preview app.
// Usage is in crates/bench/README.md.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath, pathToFileURL } from "node:url";
import { gzipSync } from "node:zlib";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SIDES = ["base", "candidate"];
const sha256 = (...buffers) => buffers.reduce((hash, b) => hash.update(b), createHash("sha256"));
function median(values) {
  const sorted = values.toSorted((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}
const MOVIE = {
  timeline: { fps: 30, duration_frames: 240 },
  render_settings: { width: 1920, height: 1080 },
  assets: { movie: "video" },
  nodes: [
    { id: 1, type: "media_in", params: { source: "movie" } },
    { id: 2, type: "media_output" },
  ],
  connections: [{ from_node: 1, to_node: 2, to_port: "source" }],
  audio: {
    tracks: [{ id: "t" }],
    clips: [{ id: "c", source: "movie", track_id: "t", start_seconds: 0, duration_seconds: 8 }],
  },
};

/** `turned-copies.json` as written mixes frames of 1 copy, 72 copies and rotation. The two
 * rotating scenes differ only in copy count and rotate over their whole timeline. */
function scenes() {
  const mixed = JSON.parse(fs.readFileSync(path.join(HERE, "turned-copies.json"), "utf8"));
  const circle = /key\(80, '([^']+)'/.exec(mixed.nodes.find((n) => n.id === 2).params.data)[1];
  const turning = { anchor: [960, 540], rotation: "=(instance + 1) * 5 * progress(0, 47)" };
  const rotating = (count) => ({
    ...mixed,
    timeline: { fps: 30, duration_frames: 48 },
    nodes: [
      { id: 2, type: "path_2d", params: { data: circle, position: [960, 540] } },
      { id: 9, type: "stroke_2d", params: { paint: "#0e0d12ff", width: 1.25 } },
      { id: 10, type: "instance_2d", params: { count, ...turning } },
      ...mixed.nodes.filter((n) => n.id === 11 || n.id === 8),
    ],
  });
  return {
    mixed,
    "rotating, 1 copy": rotating(1),
    "rotating, 72 copies": rotating(72),
    movie: MOVIE,
  };
}

function nativeRun(bin, file, frames, passes, launch) {
  const args = ["--workload", `file:${file}`, "--launch-dir", launch, "--seq", "loop"];
  args.push("--frames", `${frames}`, "--passes", `${passes}`);
  const exe = path.join(bin, "lumen-bench-frame-graph");
  const output = execFileSync(exe, args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  const row = JSON.parse(output.trim().split("\n").at(-1));
  if (row.frames !== frames || row.passes !== passes || row.seq !== "loop") {
    throw new Error(`${file} ran ${row.frames} frames x ${row.passes} passes, ${row.seq}`);
  }
  return row;
}

function nativeSample(bin, scene, launch) {
  const first = nativeRun(bin, scene.file, 1, 1, launch);
  const run = nativeRun(bin, scene.file, scene.frames, 3, launch);
  return {
    adapter: run.adapter,
    first_frame_ms: first.cold.total_ms.median,
    first_pass_ms: run.cold.total_ms.median,
    later_passes_ms: run.warm.total_ms.median,
    later_passes_bind_ms: run.warm.bind_ms.median,
    // Sampled every 120 frames; 0 where the platform gives no figure.
    max_sampled_rss_mib: run.peak_rss_bytes / 2 ** 20 || null,
  };
}

/** Runs in a fresh Node process: the preview's WebAssembly on the CPU, with no GPU or worker. */
async function previewSample(packageDir, build, file, hasMovie) {
  const glue = path.join(packageDir, "wasm", build === "2d" ? "lumen_wasm_2d.js" : "lumen_wasm.js");
  const wasm = await import(pathToFileURL(glue).href);
  wasm.initSync({ module: fs.readFileSync(glue.replace(/\.js$/, "_bg.wasm")) });
  const controller = new wasm.LumenPreviewController();
  const source = fs.readFileSync(file, "utf8");
  if (hasMovie) controller.setVideoMetadata("movie", 1920, 1080, 240, 30);
  const timed = (work) => {
    const started = performance.now();
    work();
    return performance.now() - started;
  };
  const load =
    controller.prepareComposition && controller.loadPrepared && controller.discardPrepared
      ? () => {
          controller.prepareComposition(source);
          controller.loadPrepared();
        }
      : () => {
          wasm.mediaDependencies(source);
          controller.loadComposition(source);
        };
  const first = timed(load);
  const reloads = Array.from({ length: 20 }, () => timed(load));
  const frames = controller.durationFrames();
  if (frames !== JSON.parse(source).timeline.duration_frames) {
    throw new Error(`${file} loaded with an unexpected duration of ${frames} frames`);
  }
  const order = Array.from({ length: frames }, (_, index) => (index * 97) % frames);
  const requirements = timed(() => order.forEach((frame) => controller.frameRequirements(frame)));
  return {
    first_load_ms: first,
    reload_ms: median(reloads),
    requirements_ms: requirements / frames,
    ...(hasMovie && { audio_plan_ms: timed(() => controller.planAudio()) }),
  };
}

/** The documented `createLumenPreview` + `mountPreview` app, minified, for one build. */
async function payload(esbuild, packageDir, build) {
  const urlsFile = path.join(packageDir, build === "2d" ? "urls-2d.js" : "urls.js");
  const urls = await import(pathToFileURL(urlsFile).href);
  const runtime = urls.runtime ?? urls.runtime2d;
  const app =
    `import { createLumenPreview, mountPreview } from "@lumiscia/lumen-preview";\n` +
    `import * as urls from "@lumiscia/lumen-preview/urls";\n` +
    `mountPreview(document.body, { preview: createLumenPreview(), composition: {},` +
    ` runtime: urls.runtime ?? urls.runtime2d });\n`;
  const result = await esbuild.build({
    stdin: { contents: app, resolveDir: packageDir },
    alias: {
      "@lumiscia/lumen-preview": path.join(packageDir, "dist/index.js"),
      "@lumiscia/lumen-preview/urls": urlsFile,
    },
    bundle: true,
    minify: true,
    splitting: true,
    format: "esm",
    platform: "browser",
    outdir: "app",
    write: false,
    metafile: true,
    logLevel: "silent",
  });
  const outputs = result.metafile.outputs;
  const staticGraph = new Set();
  const visit = (key) => {
    if (staticGraph.has(key)) return;
    staticGraph.add(key);
    outputs[key].imports.filter((e) => e.kind === "import-statement").forEach((e) => visit(e.path));
  };
  visit(Object.keys(outputs).find((key) => outputs[key].entryPoint));
  const read = (file) => [fs.readFileSync(fileURLToPath(file.url))];
  const chunks = (isStatic) =>
    result.outputFiles
      .filter((file) => staticGraph.has(path.relative(process.cwd(), file.path)) === isStatic)
      .map((file) => Buffer.from(file.contents));
  const files = {
    "app JS, static graph": chunks(true),
    "app JS, dynamic graph": chunks(false),
    "worker (with WASM glue)": read(runtime.worker),
    "audio worklet": read(runtime.audioWorklet),
    WASM: read(runtime.wasm),
  };
  const row = { scene: build };
  const total = { raw: 0, gzip: 0 };
  for (const [name, buffers] of Object.entries(files)) {
    const raw = buffers.reduce((total, buffer) => total + buffer.length, 0);
    const gzip = buffers.reduce(
      (total, buffer) => total + gzipSync(buffer, { level: 9 }).length,
      0,
    );
    Object.assign(row, { [`${name}, raw`]: raw, [`${name}, gzip`]: gzip });
    total.raw += raw;
    total.gzip += gzip;
  }
  return { ...row, "total, raw": total.raw, "total, gzip": total.gzip };
}

const table = (header, rows) =>
  [header, header.map(() => "---"), ...rows].map((cells) => `| ${cells.join(" | ")} |`).join("\n");

/** Rows of scene, metric, each side's median over its samples and the change; raw samples go to JSON. */
function metricRows(samples, metrics) {
  const pick = (side, scene, key) => {
    const values = samples[side].filter((row) => row.scene === scene && row[key] != null);
    return values.length ? median(values.map((row) => row[key])) : null;
  };
  const show = (value, key) => {
    if (value == null) return "unavailable";
    if (key.endsWith("_ms")) return `${value.toFixed(2)} ms`;
    return key.endsWith("_mib") ? `${value.toFixed(1)} MiB` : `${value} B`;
  };
  const names = new Set(SIDES.flatMap((side) => samples[side].map((row) => row.scene)));
  return [...names].flatMap((scene) =>
    Object.entries(metrics)
      .filter(([key]) =>
        SIDES.some((side) => samples[side].some((r) => r.scene === scene && key in r)),
      )
      .map(([key, label]) => {
        const [a, b] = SIDES.map((side) => pick(side, scene, key));
        return [
          scene,
          label,
          show(a, key),
          show(b, key),
          a > 0 && b != null ? `${((b / a - 1) * 100).toFixed(1)}%` : "–",
        ];
      }),
  );
}

function parseArgs(argv) {
  const options = { samples: 3, base: {}, candidate: {} };
  for (let index = 0; index < argv.length; index += 2) {
    const [arg, value] = argv.slice(index, index + 2);
    const side = /^--(base|candidate)-(bin|preview|label)$/.exec(arg);
    if (value === undefined) throw new Error(`${arg} needs a value`);
    if (side) options[side[1]][side[2]] = side[2] === "label" ? value : path.resolve(value);
    else if (arg === "--samples") options.samples = Number.parseInt(value, 10);
    else if (arg === "--json") options.json = path.resolve(value);
    else throw new Error(`unknown argument ${arg}`);
  }
  if (!(options.samples > 0)) throw new Error("--samples takes a positive integer");
  for (const side of SIDES)
    if (!options[side].label) throw new Error(`--${side}-label is required`);
  return options;
}

/** Hashes of the files a side runs: equal hashes on both sides make a calibration. */
function fingerprints({ bin, preview }) {
  const hash = (dir, names) => {
    const files = names.map((name) => dir && path.join(dir, name));
    if (!files.every((file) => file && fs.existsSync(file))) return null;
    return sha256(...files.map((file) => fs.readFileSync(file))).digest("hex");
  };
  const files = ["dist/bindings/worker.js", "dist/bindings/worker-2d.js", "dist/audio-worklet.js"];
  for (const name of ["lumen_wasm", "lumen_wasm_2d"])
    files.push(`wasm/${name}.js`, `wasm/${name}_bg.wasm`);
  return { native: hash(bin, ["lumen-bench-frame-graph"]), preview: hash(preview, files) };
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  const work = fs.mkdtempSync(path.join(os.tmpdir(), "lumen-compare-"));
  try {
    const launch = path.join(work, "launch");
    fs.mkdirSync(path.join(launch, "fonts"), { recursive: true });
    const inputs = Object.entries(scenes()).map(([name, document], index) => {
      const text = JSON.stringify(document);
      const file = path.join(work, `${index}.json`);
      fs.writeFileSync(file, text);
      return {
        name,
        file,
        frames: document.timeline.duration_frames,
        sha256: sha256(text).digest("hex"),
      };
    });
    const prints = Object.fromEntries(SIDES.map((side) => [side, fingerprints(options[side])]));
    const missing = SIDES.flatMap((side) => [
      ...(prints[side].native ? [] : [`${side}: no lumen-bench-frame-graph (--${side}-bin)`]),
      ...(prints[side].preview ? [] : [`${side}: no complete preview package (--${side}-preview)`]),
    ]);
    const native = { base: [], candidate: [] };
    const preview = { base: [], candidate: [] };
    const payloads = { base: [], candidate: [] };
    const loadBefore = os.loadavg()[0];
    for (let sample = 0; sample < options.samples; sample++) {
      // Every run is a fresh process, and the side that goes first alternates.
      for (const side of sample % 2 ? SIDES.toReversed() : SIDES) {
        const { bin, preview: packageDir } = options[side];
        for (const scene of prints[side].native ? inputs.slice(0, -1) : []) {
          native[side].push({ scene: scene.name, ...nativeSample(bin, scene, launch) });
        }
        for (const build of prints[side].preview ? ["2d", "full"] : []) {
          for (const scene of inputs) {
            const args = [fileURLToPath(import.meta.url), "--preview-sample", packageDir, build];
            args.push(scene.file, `${scene === inputs.at(-1)}`);
            const row = JSON.parse(execFileSync(process.execPath, args, { encoding: "utf8" }));
            preview[side].push({ scene: `${scene.name} (${build})`, ...row });
          }
        }
      }
    }
    const loadAfter = os.loadavg()[0];
    const adapters = new Set(SIDES.flatMap((side) => native[side].map((row) => row.adapter)));
    if (adapters.size > 1) throw new Error(`the sides ran on different adapters: ${[...adapters]}`);

    const esbuild = SIDES.filter((side) => prints[side].preview)
      .map((side) => {
        try {
          return createRequire(path.join(options[side].preview, "package.json"))("esbuild");
        } catch {}
      })
      .find(Boolean);
    if (!esbuild) missing.push("payload: esbuild not found beside a preview package");
    for (const side of SIDES) {
      for (const build of esbuild && prints[side].preview ? ["full", "2d"] : []) {
        payloads[side].push(await payload(esbuild, options[side].preview, build));
      }
    }

    const same = ["native", "preview"].filter(
      (k) => prints.base[k] === prints.candidate[k] && prints.base[k],
    );
    const short = (side, kind) => prints[side][kind]?.slice(0, 12) ?? "missing";
    const header = ["scene", "metric", "base", "candidate", "Δ median"];
    const sections = [
      [
        "Native GPU frames",
        "First pass is the first loop over the scene; later passes are passes 2 and 3 on one renderer.",
        native,
        {
          first_frame_ms: "first frame",
          first_pass_ms: "first pass, median frame",
          later_passes_ms: "later passes, median frame",
          later_passes_bind_ms: "later passes, bind",
          max_sampled_rss_mib: "max sampled RSS",
        },
      ],
      [
        "Node, CPU-only WebAssembly",
        "Loads follow each build’s worker calls, using prepared compositions when supported. The movie also plans audio. Timings exclude worker messaging, decoding, playback and GPU work.",
        preview,
        {
          first_load_ms: "first load",
          reload_ms: "reload unchanged",
          requirements_ms: "frame requirements, mean per frame, fixed order",
          audio_plan_ms: "audio plan",
        },
      ],
      [
        "Preview payload",
        "Bundled `createLumenPreview` + `mountPreview` app, and the worker, worklet and WASM its runtime names; file bytes, gzip level 9.",
        payloads,
        Object.fromEntries(
          Object.keys(payloads.base[0] ?? payloads.candidate[0] ?? {})
            .slice(1)
            .map((name) => [name, name]),
        ),
      ],
    ];
    const out = [
      "## Lumen comparison",
      "",
      same.length
        ? `**Calibration applies only to ${same.join(" and ")} timings. Both sides use identical timing inputs. Payload sizes are measured separately.**\n`
        : "",
      ...SIDES.map(
        (side) =>
          `- ${side}: ${options[side].label} (declared label), native sha256 ${short(side, "native")}, preview sha256 ${short(side, "preview")}`,
      ),
      `- inputs sha256: ${inputs.map((input) => `${input.name} ${input.sha256.slice(0, 12)}`).join(", ")}`,
      `- ${os.cpus()[0]?.model} x${os.cpus().length}, node ${process.version}, GPU ${[...adapters][0] ?? "not measured"}`,
      `- ${options.samples} sample(s), fresh processes, alternating sides, load ${loadBefore.toFixed(1)} → ${loadAfter.toFixed(1)}`,
      "",
      ...sections.flatMap(([title, note, samples, metrics]) => [
        `### ${title}`,
        "",
        note,
        "",
        table(header, metricRows(samples, metrics)),
        "",
      ]),
    ];
    missing.push(
      "payload is file sizes: no download or load was observed",
      "no browser, WebGPU, playback, seek or media decoding was measured",
      "native scenes have no text, video or sound, so `movie` has no native counterpart",
    );
    out.push("### Not covered", "", ...missing.map((line) => `- ${line}`));
    console.log(out.join("\n"));
    if (options.json) {
      const files = inputs.map(({ name, frames, sha256 }) => ({ name, frames, sha256 }));
      const raw = { options, prints, files, native, preview, payloads, missing };
      fs.writeFileSync(options.json, JSON.stringify(raw, null, 2));
    }
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
}

if (process.argv[2] === "--preview-sample") {
  const [packageDir, build, file, hasMovie] = process.argv.slice(3);
  console.log(JSON.stringify(await previewSample(packageDir, build, file, hasMovie === "true")));
} else {
  await main();
}
