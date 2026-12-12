import { cpSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { afterEach, expect, test } from "vitest";

import { migrateFiles, type RunOptions, type RunResult } from "../src/run.js";

// `output` holds the files a default run changes and `expressions` the ones `--expressions` changes further.
const fixtures = fileURLToPath(new URL("./fixtures", import.meta.url));
const directories: string[] = [];

afterEach(() => {
  for (const directory of directories.splice(0)) rmSync(directory, { recursive: true });
});

function project(): string {
  const directory = mkdtempSync(path.join(tmpdir(), "lumen-migrate-"));
  directories.push(directory);
  cpSync(path.join(fixtures, "input"), directory, { recursive: true });
  return directory;
}

function tree(...roots: string[]): Record<string, string> {
  const files: Record<string, string> = {};
  for (const root of roots) {
    for (const entry of readdirSync(root, { recursive: true, withFileTypes: true })) {
      if (!entry.isFile()) continue;
      const file = path.join(entry.parentPath, entry.name);
      files[path.relative(root, file)] = readFileSync(file, "utf8");
    }
  }
  return files;
}

function summary(result: RunResult, root: string) {
  return {
    changed: result.changed.map((file) => path.relative(root, file)).sort(),
    findings: result.findings.map(
      (finding) =>
        `${path.relative(root, finding.file)}:${finding.line}:${finding.column} ${finding.kind}`,
    ),
  };
}

const modes: [string, RunOptions, string[]][] = [
  ["imports and media references", {}, ["output"]],
  ["with the expression namespace", { expressions: true }, ["output", "expressions"]],
];

test.each(modes)("migrates %s, and a second run changes nothing", (_, options, expected) => {
  const root = project();
  const first = summary(migrateFiles([root], { ...options, write: true }), root);
  expect(tree(root)).toEqual(
    tree(...["input", ...expected].map((directory) => path.join(fixtures, directory))),
  );

  const migrated = tree(root);
  const second = summary(migrateFiles([root], { ...options, write: true }), root);
  expect(second.changed).toEqual([]);
  expect(second.findings).toEqual(first.findings);
  expect(tree(root)).toEqual(migrated);
});

test("reports what it leaves for review, and writes nothing without write", () => {
  const root = project();
  const result = summary(migrateFiles([root], { expressions: true }), root);
  expect(tree(root)).toEqual(tree(path.join(fixtures, "input")));
  expect(result.changed).toEqual([
    "compositions/intro.assets.json",
    "compositions/intro.json",
    "requests/check.json",
    "requests/render.json",
    "src/partial.ts",
    "src/render.ts",
    "src/title.ts",
  ]);
  expect(result.findings).toEqual([
    // Text that only looks like a reference, an expression, a prop that isn't an asset and a name in use.
    "compositions/intro.json:8:17 ambiguous",
    "compositions/intro.json:16:29 dynamic",
    "compositions/intro.json:23:49 ambiguous",
    "compositions/intro.json:26:58 ambiguous",
    // Media bound under two names, and an ID that is already a URL alias.
    "requests/render.json:5:60 ambiguous",
    "requests/render.json:7:60 ambiguous",
    // A namespace import and a dynamic import of the SDK.
    "src/namespace.ts:1:1 manual",
    "src/namespace.ts:4:27 manual",
    // A builder the module re-exports.
    "src/partial.ts:5:10 manual",
    "package.json:1:1 manual",
    // The removed assetSource import, its call and an `asset:` template string.
    "src/render.ts:3:17 manual",
    "src/render.ts:15:34 manual",
    "src/render.ts:16:21 manual",
    // `e` is a parameter where `lerp` is used.
    "src/shadowed.ts:3:41 ambiguous",
  ]);
});
