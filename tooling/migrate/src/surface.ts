import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import ts from "typescript";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");

export const sdkModule = "@lumiscia/lumen-sdk";
export const sharedModule = "@lumiscia/lumen-shared";

/** What the current packages export, read from their sources in this repository. */
export interface Surface {
  /** Names `@lumiscia/lumen-sdk` exports, values and types. */
  readonly sdk: ReadonlySet<string>;
  /** Names `@lumiscia/lumen-shared` exports, values and types. */
  readonly shared: ReadonlySet<string>;
}

/** The media and font reference fields of a composition, read from its JSON schema. */
export interface ReferenceFields {
  /** Params of each node type that name media. */
  readonly nodeParams: ReadonlyMap<string, ReadonlySet<string>>;
  /** Keys that name a font family at any depth of a node's params. */
  readonly fontKeys: ReadonlySet<string>;
  /** Keys of an audio clip that name media. */
  readonly audioClip: ReadonlySet<string>;
}

export function loadSurface(): Surface {
  const index = (name: string) => path.join(repoRoot, "packages", name, "src/index.ts");
  const program = ts.createProgram([index("lumen-sdk"), index("lumen-shared")], {
    module: ts.ModuleKind.NodeNext,
    moduleResolution: ts.ModuleResolutionKind.NodeNext,
    noEmit: true,
    skipLibCheck: true,
    types: [],
    paths: {
      "@lumiscia/lumen-types": [index("lumen-types")],
      [sharedModule]: [index("lumen-shared")],
    },
  });
  const checker = program.getTypeChecker();
  const exportsOf = (name: string) => {
    const file = program.getSourceFile(index(name));
    const module = file && checker.getSymbolAtLocation(file);
    if (!module) throw new Error(`Couldn't read the exports of packages/${name}.`);
    return new Set(checker.getExportsOfModule(module).map((symbol) => symbol.name));
  };
  return { sdk: exportsOf("lumen-sdk"), shared: exportsOf("lumen-shared") };
}

export function loadReferenceFields(): ReferenceFields {
  const schema = JSON.parse(
    readFileSync(path.join(repoRoot, "definitions/composition.schema.json"), "utf8"),
  ) as SchemaObject;
  const isReference = (property: SchemaObject) =>
    property["x-lumen-media"] !== undefined ||
    (property["x-lumen-constraints"] as SchemaObject | undefined)?.format === "font_family";

  const fontKeys = new Set<string>();
  const visit = (value: unknown) => {
    if (typeof value !== "object" || value === null) return;
    for (const child of Object.values(value)) visit(child);
    const properties = (value as SchemaObject).properties as
      | Record<string, SchemaObject>
      | undefined;
    for (const [key, property] of Object.entries(properties ?? {})) {
      const format = (property["x-lumen-constraints"] as SchemaObject | undefined)?.format;
      if (format === "font_family") fontKeys.add(key);
    }
  };
  visit(schema);

  const nodeParams = new Map<string, Set<string>>();
  const nodes = (schema.properties as SchemaObject).nodes as SchemaObject;
  for (const node of (nodes.items as SchemaObject).oneOf as SchemaObject[]) {
    const properties = node.properties as Record<string, SchemaObject>;
    const type = properties.type?.const;
    const params = properties.params?.properties as Record<string, SchemaObject> | undefined;
    if (typeof type !== "string" || !params) continue;
    const media = Object.keys(params).filter((key) => isReference(params[key]!));
    if (media.length > 0) nodeParams.set(type, new Set(media));
  }

  const defs = schema.$defs as Record<string, SchemaObject>;
  const clip = defs.audioClip?.properties as Record<string, SchemaObject> | undefined;
  const audioClip = new Set(Object.keys(clip ?? {}).filter((key) => isReference(clip![key]!)));

  return { nodeParams, fontKeys, audioClip };
}

type SchemaObject = Record<string, unknown>;
