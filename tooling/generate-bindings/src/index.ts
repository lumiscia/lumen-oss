import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { spawn } from "node:child_process";

const dirnamePath = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(dirnamePath, "../../..");
const wasmCrate = "lumen-wasm";
const wasmName = "lumen_wasm";
const wasmTarget = "wasm32-unknown-unknown";

const { mode, outDir } = parseArgs();
const profile = mode === "release" ? "release" : "debug";
const targetDir = resolve(repoRoot, process.env.CARGO_TARGET_DIR || "target");
const wasmPath = join(targetDir, wasmTarget, profile, `${wasmName}.wasm`);

// Everything is written beside the output and swapped in last, so a failed build leaves it intact.
const tmpDir = `${outDir}.tmp-${process.pid}`;
await mkdir(tmpDir);
try {
  // wasm-bindgen numbers some glue functions per build, so each build keeps its own glue. Both
  // land at the same cargo path, so each is generated before the next build replaces it.
  await buildWasm([]);
  await bindgen(wasmName);
  await buildWasm(["--no-default-features"]);
  await bindgen(`${wasmName}_2d`);

  const wasm = join(tmpDir, `${wasmName}_bg.wasm`);
  const wasm2d = join(tmpDir, `${wasmName}_2d_bg.wasm`);

  if (mode === "release") {
    await Promise.all(
      [wasm, wasm2d].map((file) =>
        run("pnpm", [
          "-C",
          "tooling/generate-bindings",
          "exec",
          process.env.WASM_OPT ?? "wasm-opt",
          "-Oz",
          "-o",
          file,
          file,
        ]),
      ),
    );
  }

  await rm(outDir, { recursive: true, force: true });
  await rename(tmpDir, outDir);
} finally {
  await rm(tmpDir, { recursive: true, force: true });
}
console.log(
  `Generated ${mode} bindings in ${outDir}. Run \`pnpm --filter @lumiscia/lumen-preview build\` to bundle them into the preview worker.`,
);

function buildWasm(features: string[]) {
  return run("cargo", [
    "build",
    ...(mode === "release" ? ["--release"] : []),
    "--package",
    wasmCrate,
    "--target",
    wasmTarget,
    "--target-dir",
    targetDir,
    ...features,
  ]);
}

async function bindgen(outName: string) {
  await run("wasm-bindgen", [
    ...(mode === "debug" ? ["--debug", "--keep-debug"] : []),
    "--target",
    "web",
    "--out-dir",
    tmpDir,
    "--out-name",
    outName,
    wasmPath,
  ]);

  // A synchronous caller can install an instance while async init awaits instantiation.
  // Keep the first instance so its live controllers still reference the right memory.
  const glue = join(tmpDir, `${outName}.js`);
  const source = await readFile(glue, "utf8");
  const finalize = "function __wbg_finalize_init(instance, module) {";
  if (!source.includes(finalize)) {
    throw new Error("wasm-bindgen changed its initializer. Check the overlapping init guard.");
  }
  await writeFile(
    glue,
    source.replace(finalize, `${finalize}\n    if (wasm !== undefined) return wasm;`),
  );
}

function parseArgs() {
  let mode: "debug" | "release" | undefined;
  let outDir: string | undefined;
  const args = process.argv.slice(2);

  for (let index = 0; index < args.length; index += 1) {
    const arg = args[index];
    if (arg === "--") {
      continue;
    }
    if (arg === "--out-dir") {
      outDir = resolve(repoRoot, requiredValue(args, index));
      index += 1;
      continue;
    }
    if (arg === "--mode") {
      mode = readMode(requiredValue(args, index));
      index += 1;
      continue;
    }
    if (arg === "debug" || arg === "release") {
      mode = arg;
      continue;
    }

    throw new Error(`Unknown argument: ${arg}`);
  }

  if (!outDir) {
    throw new Error("Missing required --out-dir <path>.");
  }

  return { mode: mode ?? "release", outDir };
}

function readMode(requested: string) {
  if (requested === "debug" || requested === "release") {
    return requested;
  }

  throw new Error(`Unknown binding mode "${requested}". Expected "debug" or "release".`);
}

function requiredValue(args: string[], index: number) {
  const value = args[index + 1];
  if (!value) {
    throw new Error(`Missing value for ${args[index]}.`);
  }
  return value;
}

function run(command: string, args: string[]) {
  return new Promise<void>((resolvePromise, reject) => {
    const child = spawn(command, args, { cwd: repoRoot, stdio: "inherit" });

    child.on("error", reject);
    child.on("exit", (code, signal) => {
      if (code === 0) {
        resolvePromise();
        return;
      }
      reject(
        new Error(`${command} ${args.join(" ")} failed with ${signal ?? `exit code ${code}`}`),
      );
    });
  });
}
