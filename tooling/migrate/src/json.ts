import ts from "typescript";

import { applyEdits, mapOffset, position, type Edit, type Finding } from "./edits.js";
import type { ReferenceFields } from "./surface.js";

/** Uploaded media bound to a name, as the render and check requests' `assets` take it. */
export type Bindings = Record<string, { media: string }>;

export interface JsonResult {
  /** A composition, a request body with a `composition`, or neither, which is left alone. */
  readonly document: "composition" | "request" | undefined;
  readonly text: string;
  /** For a composition, the bindings with the ones this migration added, or undefined when it added none. */
  readonly bindings: Readonly<Record<string, unknown>> | undefined;
  readonly findings: readonly Finding[];
}

const referencePrefix = /^(asset|lumen):/;
const reservedName = /^(=|asset:|lumen:)/;

/**
 * Rewrites `asset:<id>` and `lumen:<id>` media and font references in a composition to plain names
 * bound to the same media. A composition's bindings come back separately, merged into `bindings`;
 * a request body's go into its `assets`.
 */
export function migrateJson(
  text: string,
  fields: ReferenceFields,
  bindings: Readonly<Record<string, unknown>> = {},
): JsonResult {
  const unchanged = { text, bindings: undefined, findings: [] };
  let data: unknown;
  try {
    data = JSON.parse(text);
  } catch {
    return { document: undefined, ...unchanged };
  }
  const isComposition = (value: unknown) =>
    isObject(value) && Array.isArray((value as { nodes?: unknown }).nodes);
  const document: JsonResult["document"] = isComposition(data)
    ? "composition"
    : isObject(data) && isComposition((data as { composition?: unknown }).composition)
      ? "request"
      : undefined;
  if (!document) return { document, ...unchanged };

  const file = ts.createSourceFile(
    "document.json",
    text,
    ts.ScriptTarget.Latest,
    true,
    ts.ScriptKind.JSON,
  );
  const root = (file.statements[0] as ts.ExpressionStatement)
    .expression as ts.ObjectLiteralExpression;
  const composition = document === "request" ? member(root, "composition")! : root;
  const findings: (Omit<Finding, "line" | "column"> & { offset: number })[] = [];
  const report = (node: ts.Node, kind: Finding["kind"], message: string) =>
    findings.push({ offset: node.getStart(file), kind, message });
  const finish = (
    edits: readonly Edit[],
    added: Readonly<Record<string, unknown>> | undefined,
  ): JsonResult => {
    const output = applyEdits(text, edits);
    return {
      document,
      text: output,
      bindings: added,
      findings: findings.map(({ offset, ...finding }) => ({
        ...position(output, mapOffset(edits, offset)),
        ...finding,
      })),
    };
  };

  const fieldNodes = new Set<ts.Node>();
  const templates = member(composition, "compositions");
  const scenes = [composition, ...entries(templates).map(([, template]) => template)];
  for (const scene of scenes) {
    for (const node of items(member(scene, "nodes"))) {
      const type = stringOf(member(node, "type"));
      const params = member(node, "params");
      const mediaParams = fields.nodeParams.get(type ?? "");
      for (const [key, value] of entries(params)) {
        if (mediaParams?.has(key)) fieldNodes.add(value);
      }
      const visit = (value: ts.Node | undefined) => {
        for (const [key, child] of entries(value)) {
          if (fields.fontKeys.has(key)) fieldNodes.add(child);
          else visit(child);
        }
        for (const child of items(value)) visit(child);
      };
      visit(params);
      if (type === "clip") {
        const template = member(templates, stringOf(member(params, "composition")) ?? "");
        for (const [name, value] of entries(member(params, "props"))) {
          const declared = stringOf(member(member(member(template, "props"), name), "type"));
          if (declared === "asset") fieldNodes.add(value);
        }
      }
    }
    for (const clip of items(member(member(scene, "audio"), "clips"))) {
      for (const key of fields.audioClip) {
        const value = member(clip, key);
        if (value) fieldNodes.add(value);
      }
    }
  }

  const references: ts.StringLiteral[] = [];
  const taken = new Set<string>();
  const visit = (node: ts.Node) => {
    const key = ts.isPropertyAssignment(node.parent) && node.parent.name === node;
    if (ts.isStringLiteral(node) && !key) {
      const value = node.text;
      const field = fieldNodes.has(node);
      if (referencePrefix.test(value)) {
        if (field) references.push(node);
        else
          report(
            node,
            "ambiguous",
            `\`${value}\` isn't in a media or font field, so it is left as it is.`,
          );
      } else if (value.startsWith("=") && /(asset|lumen):/.test(value)) {
        report(
          node,
          "dynamic",
          "Expression names media by `asset:` or `lumen:`; bind a plain name instead.",
        );
      } else if (field) {
        taken.add(value);
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(composition);
  if (references.length === 0) return finish([], undefined);

  let existing: Readonly<Record<string, unknown>> = bindings;
  const assets = document === "request" ? member(root, "assets") : undefined;
  if (assets) {
    if (!ts.isObjectLiteralExpression(assets)) {
      report(assets, "ambiguous", "`assets` isn't an object, so references are left as they are.");
      return finish([], undefined);
    }
    existing = (data as { assets: Record<string, unknown> }).assets;
  }
  if (document === "request") {
    const media = (data as { media?: unknown }).media;
    for (const name of isObject(media) ? Object.keys(media) : []) taken.add(name);
  }
  const bound = new Map<string, string>();
  for (const [name, value] of Object.entries(existing)) {
    taken.add(name);
    const media = isObject(value) ? (value as { media?: unknown }).media : undefined;
    if (typeof media === "string") bound.set(name, media);
  }

  const edits: Edit[] = [];
  const added: Bindings = {};
  for (const node of references) {
    const id = node.text.replace(referencePrefix, "");
    const names = [...bound].filter(([, media]) => media === id).map(([name]) => name);
    let name = names[0];
    if (names.length > 1) {
      report(
        node,
        "ambiguous",
        `Several names bind \`${id}\` (${names.join(", ")}); pick one by hand.`,
      );
      continue;
    }
    if (name === undefined) {
      if (id === "" || reservedName.test(id) || taken.has(id)) {
        report(
          node,
          "ambiguous",
          id === "" || reservedName.test(id)
            ? `\`${node.text}\` has no usable media ID to name.`
            : `\`${id}\` already names other media here; bind \`${id}\` under a free name by hand.`,
        );
        continue;
      }
      name = id;
      added[name] = { media: id };
      bound.set(name, id);
      taken.add(name);
    }
    edits.push({ start: node.getStart(file), end: node.end, text: JSON.stringify(name) });
  }

  const additions = Object.entries(added);
  if (document === "composition") {
    return finish(edits, additions.length > 0 ? { ...bindings, ...added } : undefined);
  }
  if (additions.length > 0) edits.push(insertAssets(text, file, root, assets, additions));
  return finish(edits, undefined);
}

/** Adds bindings to a request body's `assets`, creating it after the body's last property if needed. */
function insertAssets(
  source: string,
  file: ts.SourceFile,
  root: ts.ObjectLiteralExpression,
  assets: ts.ObjectLiteralExpression | undefined,
  additions: readonly [string, { media: string }][],
): Edit {
  const unit = /^([ \t]+)\S/m.exec(source)?.[1] ?? "  ";
  const entryTexts = additions.map(
    ([name, { media }]) => `${JSON.stringify(name)}: { "media": ${JSON.stringify(media)} }`,
  );
  const indentOf = (node: ts.Node) => {
    const start = node.getStart(file);
    const lineStart = source.lastIndexOf("\n", start - 1) + 1;
    return /^[ \t]*/.exec(source.slice(lineStart, start))![0];
  };
  const multiline = (object: ts.ObjectLiteralExpression) =>
    source.slice(object.getStart(file), object.end).includes("\n");

  const target = assets ?? root;
  const last = target.properties[target.properties.length - 1];
  if (assets && !last) {
    const indent = indentOf(assets.parent);
    const body = entryTexts.map((entry) => `\n${indent}${unit}${entry}`).join(",");
    return { start: assets.getStart(file), end: assets.end, text: `{${body}\n${indent}}` };
  }
  if (!multiline(target)) {
    const inserted = assets ? entryTexts.join(", ") : `"assets": { ${entryTexts.join(", ")} }`;
    return { start: last!.end, end: last!.end, text: `, ${inserted}` };
  }
  const indent = indentOf(last!);
  if (assets) {
    return {
      start: last!.end,
      end: last!.end,
      text: entryTexts.map((entry) => `,\n${indent}${entry}`).join(""),
    };
  }
  const body = entryTexts.map((entry) => `${indent}${unit}${entry}`).join(",\n");
  return { start: last!.end, end: last!.end, text: `,\n${indent}"assets": {\n${body}\n${indent}}` };
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function entries(node: ts.Node | undefined): [string, ts.Expression][] {
  if (!node || !ts.isObjectLiteralExpression(node)) return [];
  return node.properties
    .filter(ts.isPropertyAssignment)
    .map((property) => [(property.name as ts.StringLiteral).text, property.initializer]);
}

/** A property's value; the last one when a key repeats, as `JSON.parse` reads it. */
function member(node: ts.Node | undefined, key: string): ts.Expression | undefined {
  return entries(node)
    .filter(([name]) => name === key)
    .at(-1)?.[1];
}

function items(node: ts.Node | undefined): readonly ts.Expression[] {
  return node && ts.isArrayLiteralExpression(node) ? node.elements : [];
}

function stringOf(node: ts.Node | undefined): string | undefined {
  return node && ts.isStringLiteral(node) ? node.text : undefined;
}
