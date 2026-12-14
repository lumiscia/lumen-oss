import type { AssetKind, MediaFailure, MediaInventory, MediaLocation } from "@lumiscia/lumen-types";
import { sameFormats } from "./formats.js";
import type { MediaDependency } from "./lifecycle.js";
import { sameMediaInput, wrapMediaInput } from "./source.js";
import type { VideoSourceRegistration } from "./types.js";

/** What the wasm lists a composition needing, with the kind each asset is declared as. */
export type PreviewInventory = MediaInventory & {
  readonly assets?: Readonly<Record<string, AssetKind>>;
  readonly timing?: Readonly<Record<string, readonly AssetKind[]>>;
};

/** What a dependency loads: the host's source, with how to read it for a video. */
export type PreviewMediaInput = VideoSourceRegistration & { movieAudio?: boolean };

/** One entry of the host's `assets`, with its source made absolute. */
export interface PreviewInput extends PreviewMediaInput {
  name: string;
}

export type PreviewMediaDependency = MediaDependency<PreviewMediaInput>;

/**
 * Why a source is refused whatever the host passes, as `lumen-server` refuses it before looking in
 * its media root: a remote URL, a URI scheme other than `file://`, an empty path or one that goes
 * up with `..`. Null for a source that is looked up by its name in `assets`.
 */
export function refusedSource(source: string): string | null {
  if (/^https?:\/\//i.test(source)) {
    return "remote media sources aren't read: name the source, and pass its URL in `assets` under that name";
  }
  if (source.includes("://") && !source.startsWith("file://")) {
    return "this URI scheme isn't a media source";
  }
  const path = source.startsWith("file://") ? source.slice("file://".length) : source;
  if (path === "") {
    return "the path is empty";
  }
  if (path.split("/").includes("..")) {
    return "a source may not go up a directory with `..`";
  }
  return null;
}

/**
 * The dependencies of a composition, from what the engine lists it needing and the host's
 * `assets`: one for each source and kind it is read as, and one for each declared asset as its
 * declared kind whatever reads it. Throws for a binding of a name the composition doesn't declare.
 */
export function previewDependencies(
  inventory: PreviewInventory,
  assets: ReadonlyMap<string, PreviewMediaInput>,
): PreviewMediaDependency[] {
  const declared = inventory.assets ?? {};
  const undeclared = [...assets.keys()].filter((name) => !Object.hasOwn(declared, name));
  if (undeclared.length > 0) {
    const names = undeclared.map((name) => `\`${name}\``).join(", ");
    const them = undeclared.length === 1 ? "it" : "them";
    throw new Error(
      `\`assets\` binds ${names}, which the composition doesn't declare: declare ${them} in the composition's \`assets\`, or leave ${them} out`,
    );
  }

  const dependencies = new Map<string, PreviewMediaDependency>();
  const add = (source: string, kind: AssetKind, at?: MediaLocation) => {
    const added = dependency(source, kind, at, assets.get(source));
    // A URL movie's sound shares its picture reader only while the declaration keeps it alive.
    if (dependencies.has(added.key)) return;
    if (
      kind === "audio" &&
      declared[source] === "video" &&
      "input" in added.load &&
      wrapMediaInput(added.load.input.source).kind === "url"
    ) {
      dependencies.set(added.key, {
        ...added,
        load: { input: { ...added.load.input, movieAudio: true } },
      });
    } else {
      dependencies.set(added.key, added);
    }
  };
  for (const { source, uses } of inventory.media) {
    for (const { at, kinds } of uses) {
      for (const kind of kinds) {
        add(source, kind, at);
      }
    }
  }
  // A video read only for its sound or its metadata still has its frames, and a declared font is
  // required whether or not a family names it.
  for (const [name, kind] of Object.entries(declared)) {
    add(name, kind);
  }
  return [...dependencies.values()];
}

export function samePreviewMediaInput(left: PreviewMediaInput, right: PreviewMediaInput): boolean {
  return (
    sameMediaInput(left.source, right.source) &&
    left.movieAudio === right.movieAudio &&
    left.fps === right.fps &&
    left.track === right.track &&
    sameFormats(left.formats, right.formats)
  );
}

function dependency(
  source: string,
  kind: AssetKind,
  at: MediaLocation | undefined,
  input: PreviewMediaInput | undefined,
): PreviewMediaDependency {
  const base = { key: `${kind}:${source}`, kind, source, ...(at && { at }) };
  if (!input) {
    const details = refusedSource(source) ?? "`assets` has no entry by this name";
    const failure: MediaFailure = {
      code: "media.not_found",
      details,
      source,
      wanted: [kind],
      ...(at && { at }),
    };
    return { ...base, load: { failure } };
  }
  return { ...base, load: { input } };
}
