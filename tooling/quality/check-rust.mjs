import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";

const base = process.argv[2];
if (!base) throw new Error("Usage: pnpm lint:rust <base revision>");

function git(...args) {
  return execFileSync("git", args, { encoding: "utf8" });
}

function scan(cwd, paths) {
  if (!paths.length) return [];
  const args = ["scan", "-c", resolve("sgconfig.yml"), "--json=compact", ...paths];
  return JSON.parse(
    execFileSync("ast-grep", args, { cwd, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }),
  );
}

const changes = git(
  "diff",
  "-M",
  "--diff-filter=AMR",
  "--name-status",
  "-z",
  base,
  "--",
  "crates/*.rs",
).split("\0");
const paths = git("ls-files", "-oz", "--exclude-standard", "--", "crates/*.rs")
  .split("\0")
  .filter(Boolean);
const before = new Map();
const hunks = new Map();

// Match the same occurrence, even if another function contains identical code.
function originalLine(path, line) {
  let offset = 0;
  for (const [, removed = "1", start, added = "1"] of hunks.get(path) ?? []) {
    if (line < Number(start) + (added === "0" ? 1 : 0)) break;
    if (line < Number(start) + Number(added)) return null;
    offset += Number(removed) - Number(added);
  }
  return line + offset;
}

const dir = mkdtempSync(join(tmpdir(), "lumen-lint-"));
try {
  for (let i = 0; changes[i];) {
    const status = changes[i++];
    const old = changes[i++];
    const path = status.startsWith("R") ? changes[i++] : old;
    paths.push(path);
    if (status === "A") continue;
    before.set(old, path);
    const patch = git("diff", "--no-color", "-M", "-U0", base, "--", old, path);
    hunks.set(path, Array.from(patch.matchAll(/^@@ -\d+(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/gm)));
    mkdirSync(join(dir, dirname(old)), { recursive: true });
    writeFileSync(join(dir, old), git("show", `${base}:${old}`));
  }

  // Compare findings, including duplicates. Removing a justification can introduce a
  // violation without adding any lines. Scan old paths so rule scope survives renames.
  const existing = new Map();
  for (const [cwd, files] of [
    [dir, [...before.keys()]],
    [process.cwd(), paths],
  ]) {
    for (const { file, range, ruleId, message, text, metaVariables } of scan(cwd, files)) {
      const module = metaVariables?.single.MODULE?.text;
      if (text === "main" && !module && /\/src\/(main|bin\/[^/]+(\/main)?)\.rs$/.test(file))
        continue;
      const current = range.start.line + 1;
      const path = cwd === dir ? before.get(file) : file;
      const line = cwd === dir ? current : originalLine(file, current);
      const key = JSON.stringify([path, line, module, ruleId, text]);
      const count = existing.get(key) ?? 0;
      if (cwd === dir) existing.set(key, count + 1);
      else if (count) existing.set(key, count - 1);
      else {
        console.error(`${file}:${range.start.line + 1}: ${message} (${ruleId})`);
        process.exitCode = 1;
      }
    }
  }
} finally {
  rmSync(dir, { recursive: true, force: true });
}
