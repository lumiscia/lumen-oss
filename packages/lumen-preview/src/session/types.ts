import type {
  AssetNameRecord,
  DeclaredAssetName,
  LumenComposition,
  MediaSourceKind,
} from "@lumiscia/lumen-types";

import type { LumenAudioEngineOptions } from "../audio-engine.js";
import type { LumenLogLevel } from "../runtime.js";
import type { MediaInputFormat, MediaSourceInput } from "../media/index.js";
import type { LumenPreviewRange } from "../playback-range.js";
import type { LumenPreviewContext, LumenPreviewError } from "../preview.js";
import type { LumenPreviewStatsCallback, LumenPreviewTimeUpdateCallback } from "./stats.js";

export type LumenPreviewComposition = LumenComposition | { toJSON(): LumenComposition };

/**
 * `model` is a binary glTF (`.glb`) file, which a `model_3d` reads, and `environment` a Radiance
 * `.hdr` or OpenEXR `.exr` file, which a `render_3d` lights with. `lut` is an Adobe/Resolve `.cube`
 * 3D table, which a `color_grade` reads through `lut_source`.
 */
export type LumenPreviewMediaKind = MediaSourceKind;

export interface LumenPreviewMediaEntry {
  /** The rate source frames are numbered at, for a video. Defaults to the stream's own rate. */
  fps?: number | null;
  /** Limit the video to these container formats. */
  formats?: readonly MediaInputFormat[];
  /**
   * Disambiguates the source when a node can read several kinds. An incompatible kind
   * fails as `media.wrong_kind`.
   */
  kind?: LumenPreviewMediaKind;
  source: MediaSourceInput;
  /** Which track of a video to read. */
  track?: number | "primary";
}

/**
 * The media of each source the composition names, under the source as written: a name or path such
 * as `media_in.source`, `model_3d.source`, `render_3d.environment_map` or an audio clip's
 * `source_id` holds, or an `asset:<id>`. Entries the composition doesn't name aren't loaded.
 */
export type LumenPreviewMedia = Readonly<Record<string, MediaSourceInput | LumenPreviewMediaEntry>>;

/**
 * The file each name the composition uses binds to, kept outside the composition: a source such as
 * `media_in.source` holds, or a font family. The composition says which: a name it uses as a font
 * family is read as a font, and any other as media. Each value is what `media` takes. A name may not
 * also be in `media` or `fonts`, nor be empty, an `asset:` or `lumen:` reference or start with `=`.
 * `Name` limits it to those names, each required.
 */
export type LumenPreviewAssets<Name extends string = string> = AssetNameRecord<
  Name,
  MediaSourceInput | LumenPreviewMediaEntry
>;

/**
 * `Options` for `Composition`: one that declared its assets with `composition({ assets })` needs
 * an `assets` entry for each of their names, and no other.
 */
export type WithDeclaredAssets<
  Options extends LumenPreviewSessionInputs,
  Composition extends LumenPreviewComposition,
> = Omit<Options, "assets" | "composition"> & {
  composition?: Composition | null | undefined;
} & DeclaredAssetsInput<DeclaredAssetName<Composition>>;

type DeclaredAssetsInput<Name extends string> = string extends Name
  ? { assets?: LumenPreviewAssets | undefined }
  : [Name] extends [never]
    ? { assets?: LumenPreviewAssets<never> | undefined }
    : { assets: LumenPreviewAssets<Name> };

/** Bytes or a URL for each font family the composition names. */
export type LumenPreviewFonts = Readonly<Record<string, MediaSourceInput>>;

export interface LumenPreviewSessionInputs {
  assets?: LumenPreviewAssets | undefined;
  composition?: LumenPreviewComposition | null | undefined;
  fonts?: LumenPreviewFonts | undefined;
  /**
   * Plays on from the start of the range after reaching its end, without a gap, audio included.
   * Without it, playback stops at the end and `onEnded` is called. Defaults to false.
   */
  loop?: boolean | undefined;
  /** How many frames past the playhead to decode ahead. Defaults to 8. */
  lookaheadCount?: number | undefined;
  /** Defaults to "off". */
  logLevel?: LumenLogLevel | undefined;
  /**
   * Renders at this fraction of the composition's size, such as 0.5 for half, which the canvas
   * backing follows; above 1 renders larger. Frames look like the full render scaled, and
   * expressions still see the composition's own size. Changing it re-renders the frame on screen
   * without loading the composition again. Defaults to 1.
   */
  renderScale?: number | undefined;
  media?: LumenPreviewMedia | undefined;
  /** Silences the audio without changing `volume`, so un-muting restores it. Defaults to false. */
  muted?: boolean | undefined;
  /**
   * Called once when playback reaches the end of the range without `loop`. Not called when the user
   * pauses or seeks there, nor on each pass of a loop.
   */
  onEnded?: (() => void) | null | undefined;
  /**
   * Called with each failure the preview state's `error` also shows, once the preview has updated
   * for it. Like every callback, what it throws is thrown again on a task of its own.
   */
  onError?: ((error: LumenPreviewError) => void) | null | undefined;
  onStats?: LumenPreviewStatsCallback | null | undefined;
  /**
   * Called at most once for each frame shown, with the frame and its start time. Costs nothing
   * while unset, and unlike the preview state it doesn't re-render anything by itself.
   */
  onTimeUpdate?: LumenPreviewTimeUpdateCallback | null | undefined;
  /**
   * Plays only the frames from `start` up to `end`, which is exclusive; null plays the whole
   * composition. Seeks land inside it. An `end` past the end of the composition is cut to it, with
   * a console warning; a `start` past it is ignored, which plays the whole composition.
   */
  range?: LumenPreviewRange | null | undefined;
  /**
   * How fast playback runs, from 0.25 to 4, where 1 is real time. Audio follows, with its pitch.
   * Defaults to 1.
   */
  rate?: number | undefined;
  /** The audio level from 0 to 1. Defaults to 1. */
  volume?: number | undefined;
}

/** One runtime file: where it is served, and its name in a `runtimeUrl` directory. */
export interface LumenRuntimeFile {
  file: string;
  url: string | URL;
}

/**
 * The files the preview runs on: `runtime` from `@lumiscia/lumen-preview/urls`, or `runtime2d`
 * from `@lumiscia/lumen-preview/urls-2d` for the 2D-only build.
 */
export interface LumenRuntime {
  worker: LumenRuntimeFile;
  wasm: LumenRuntimeFile;
  audioWorker: LumenRuntimeFile;
  audioWorklet: LumenRuntimeFile;
}

export interface LumenPreviewSessionOptions extends LumenPreviewSessionInputs {
  audio?: LumenAudioEngineOptions;
  preview: LumenPreviewContext;
  runtime: LumenRuntime;
  /**
   * A directory holding every file of `runtime` under its `file` name. Without it, each file is
   * loaded from its `url`.
   */
  runtimeUrl?: string | URL | undefined;
}
