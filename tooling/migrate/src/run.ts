import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";

import type { Finding } from "./edits.js";
import { migrateJson } from "./json.js";
import { loadReferenceFields, loadSurface, sharedModule } from "./surface.js";
import { migrateSource } from "./typescript.js";

export interface RunOptions {
  /** Write the changes; without it nothing on disk changes. */
  readonly write?: boolean;
}

export interface RunResult {
  /** Files that changed, or would change without `write`, including new bindings files. */
  readonly changed: readonly string[];
  readonly findings: readonly (Finding & { readonly file: string })[];
}

const sourceExtensions = new Set([".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"]);
const skippedDirectories = new Set(["node_modules", ".git", "dist"]);
const bindingsSuffix = ".assets.json";

/** Migrates the modules and compositions in these files and directories. */
export function migrateFiles(paths: readonly string[], options: RunOptions = {}): RunResult {
  let surface: ReturnType<typeof loadSurface> | undefined;
  let fields: ReturnType<typeof loadReferenceFields> | undefined;
  const changed: string[] = [];
  const findings: (Finding & { file: string })[] = [];
  const checkedPackages = new Set<string>();
  const save = (file: string, before: string | undefined, after: string) => {
    if (before === after) return;
    changed.push(file);
    if (options.write) writeFileSync(file, after);
  };

  for (const file of paths.flatMap(walk)) {
    const extension = path.extname(file);
    if (
      !sourceExtensions.has(extension) &&
      (extension !== ".json" || file.endsWith(bindingsSuffix))
    )
      continue;
    const text = readFileSync(file, "utf8");
    if (sourceExtensions.has(extension)) {
      const result = migrateSource(file, text, (surface ??= loadSurface()));
      findings.push(...result.findings.map((finding) => ({ file, ...finding })));
      save(file, text, result.text);
      if (result.importsShared) {
        const manifest = nearestPackageJson(file);
        if (manifest && !checkedPackages.has(manifest)) {
          checkedPackages.add(manifest);
          if (!declaresShared(manifest)) {
            findings.push({
              file: manifest,
              line: 1,
              column: 1,
              kind: "manual",
              message: `Add ${sharedModule} to the dependencies, at the version of @lumiscia/lumen-sdk.`,
            });
          }
        }
      }
    } else {
      const bindingsFile = file.slice(0, -".json".length) + bindingsSuffix;
      const previous = existsSync(bindingsFile) ? readFileSync(bindingsFile, "utf8") : undefined;
      let bindings: Record<string, unknown> | undefined;
      try {
        bindings = previous === undefined ? {} : JSON.parse(previous);
      } catch {}
      if (typeof bindings !== "object" || bindings === null || Array.isArray(bindings)) {
        findings.push({
          file: bindingsFile,
          line: 1,
          column: 1,
          kind: "ambiguous",
          message: "Not a JSON object of bindings, so its composition is left as it is.",
        });
        continue;
      }
      const result = migrateJson(text, (fields ??= loadReferenceFields()), bindings);
      findings.push(...result.findings.map((finding) => ({ file, ...finding })));
      save(file, text, result.text);
      if (result.bindings) {
        save(bindingsFile, previous, formatBindings(result.bindings));
      }
    }
  }
  return { changed, findings };
}

/** One binding a line, as `"name": { "media": "m_..." }`. */
function formatBindings(bindings: Readonly<Record<string, unknown>>): string {
  const inline = (value: unknown): string => {
    if (Array.isArray(value)) return `[${value.map(inline).join(", ")}]`;
    if (typeof value !== "object" || value === null) return JSON.stringify(value);
    const members = Object.entries(value).map(
      ([key, child]) => `${JSON.stringify(key)}: ${inline(child)}`,
    );
    return members.length === 0 ? "{}" : `{ ${members.join(", ")} }`;
  };
  const lines = Object.entries(bindings).map(
    ([name, value]) => `  ${JSON.stringify(name)}: ${inline(value)}`,
  );
  return `{\n${lines.join(",\n")}\n}\n`;
}

function walk(entry: string): string[] {
  if (!statSync(entry).isDirectory()) return [entry];
  return readdirSync(entry, { withFileTypes: true })
    .filter((child) => !(child.isDirectory() && skippedDirectories.has(child.name)))
    .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))
    .flatMap((child) => walk(path.join(entry, child.name)));
}

function nearestPackageJson(file: string): string | undefined {
  for (let directory = path.dirname(path.resolve(file)); ; directory = path.dirname(directory)) {
    const candidate = path.join(directory, "package.json");
    if (existsSync(candidate)) return candidate;
    if (path.dirname(directory) === directory) return undefined;
  }
}

function declaresShared(manifest: string): boolean {
  try {
    const json = JSON.parse(readFileSync(manifest, "utf8")) as Record<string, unknown>;
    return ["dependencies", "devDependencies", "peerDependencies"].some((field) => {
      const dependencies = json[field];
      return (
        typeof dependencies === "object" && dependencies !== null && sharedModule in dependencies
      );
    });
  } catch {
    return false;
  }
}
