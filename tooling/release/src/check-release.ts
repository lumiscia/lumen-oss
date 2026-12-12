import { parseChangesetFile } from "@changesets/parse";
import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync, readdirSync } from "node:fs";

const read = (path: string) => readFileSync(path, "utf8");
const git = (...args: string[]) => execFileSync("git", args, { encoding: "utf8" });
const manifest = "packages/lumen-types/package.json";
const version: string = JSON.parse(read(manifest)).version;
const packages: string[] = JSON.parse(read(".changeset/config.json")).fixed[0];

function checkVersions() {
  for (const name of packages) {
    const path = `packages/${name.split("/")[1]}/package.json`;
    if (JSON.parse(read(path)).version !== version) {
      throw new Error(`Expected ${path} to be at ${version}.`);
    }
  }

  const cargo = /\[workspace\.package\]\s+version\s*=\s*"([^"]+)"/.exec(read("Cargo.toml"));
  const schema = /pub const SCHEMA_VERSION: &str = "([^"]+)"/.exec(
    read("crates/engine/src/json/mod.rs"),
  );
  if (cargo?.[1] !== version || schema?.[1] !== version.split(".").slice(0, 2).join(".")) {
    throw new Error(`Cargo and the composition schema must match package version ${version}.`);
  }
}

function integrationVersion(branch: string) {
  if (branch === "0.7.1" || branch === "0.8.0") return branch;
  if (!branch.startsWith("integration/")) return;
  const target = branch.slice("integration/".length);
  if (!/^\d+\.\d+\.\d+$/.test(target)) throw new Error("Use integration/X.Y.Z.");
  return target;
}

function checkPullRequest(base: string, head: string) {
  const integration = integrationVersion(base);
  if (base !== "main" && !integration) return;

  const internal = process.env.HEAD_REPOSITORY === process.env.GITHUB_REPOSITORY;
  if (internal && base === "main" && head === "changeset-release/main") return;
  if (internal && integration && (head === "main" || head === `sync/main-into-${integration}`))
    return;

  const previous = JSON.parse(git("show", `HEAD^1:${manifest}`)).version;
  if (previous !== version) throw new Error("Leave version bumps to Version Packages.");

  const files = git("diff", "--no-renames", "--name-only", "-z", "HEAD^1", "HEAD")
    .split("\0")
    .filter(Boolean);
  if (files.includes(".changeset/pre.json") && (base !== "main" || files.length !== 1)) {
    throw new Error("Enter or exit prerelease mode in a dedicated PR to main.");
  }

  const promotion = internal && base === "main" ? integrationVersion(head) : undefined;
  const target = promotion ?? integration;
  const pending = readdirSync(".changeset")
    .filter((file) => file.endsWith(".md") && file !== "README.md" && !file.startsWith("."))
    .map((file) => `.changeset/${file}`);
  const changed = pending.filter((file) => files.includes(file));
  const source = files.some((file) => /^(crates|packages)\/[^/]+\/(src\/|build\.rs$)/.test(file));
  if (source && !changed.length) {
    throw new Error(
      "Add a changeset for the source changes. Use pnpm changeset --empty for internal work.",
    );
  }

  const bumps = ["none", "patch", "minor", "major"];
  let highest = 0;
  for (const file of promotion ? pending : changed) {
    const { releases } = parseChangesetFile(read(file));
    for (const { name, type } of releases) {
      if (!packages.includes(name))
        throw new Error(`${file} names an unknown release package ${name}.`);
      highest = Math.max(highest, bumps.indexOf(type));
    }
  }

  if (!target) {
    if (highest > 1) throw new Error("Send minor and major changes to their integration branch.");
    return;
  }

  const [major, minor, patch] = version.split(".").map(Number) as [number, number, number];
  const next = [
    version,
    `${major}.${minor}.${patch + 1}`,
    `${major}.${minor + 1}.0`,
    `${major + 1}.0.0`,
  ];
  const expected = next.indexOf(target);
  if (expected < 1 || highest > expected || (promotion && highest !== expected)) {
    throw new Error(
      `Changesets would release ${next[highest]} from ${version}. Check the target ${target}.`,
    );
  }
}

checkVersions();
let full = true;
if (process.env.GITHUB_EVENT_NAME === "pull_request") {
  const { GITHUB_BASE_REF: base, GITHUB_HEAD_REF: head } = process.env;
  if (!base || !head) throw new Error("Missing pull request branches.");
  checkPullRequest(base, head);
  full = !integrationVersion(base);
}
if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `full=${full}\n`);
