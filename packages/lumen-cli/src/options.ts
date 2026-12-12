import type {
  CheckReport,
  CompositionSource,
  FrameRange,
  VideoBitDepth,
  VideoCodec,
} from "@lumiscia/lumen-types";

export type { CheckReport, CompositionSource, FrameRange };

export interface CommandOptions {
  /** Directory media sources must stay inside. Defaults to the current directory. */
  readonly mediaRoot?: string;
  /**
   * Path of a JSON file binding names the composition uses as sources or font families to files
   * under the media root, as `{ "interview": { "file": "clips/a.mp4" } }`.
   */
  readonly assets?: string;
  /** Directory of fonts, which must exist. */
  readonly fontDir?: string;
  /** Hides what `lumen` prints, which is otherwise passed through to this process. */
  readonly quiet?: boolean;
  /** Stops `lumen` when aborted, and rejects with the signal's reason. */
  readonly signal?: AbortSignal;
}

export interface RenderOptions extends CommandOptions {
  /** `.mp4`, `.mov`, `.webm`, `.png`, `.jpg`, or a `%d` name for an image per frame. */
  readonly output: string;
  /** The frames to render. Defaults to the whole timeline. */
  readonly frames?: FrameRange;
  /** The frame an image output shows. Defaults to 0. */
  readonly frame?: number;
  /** Most glyph, stroke and decoration instances one text node may draw. */
  readonly maxTextGlyphs?: number;
  /** `h264`, `hevc` or `av1` in an `.mp4`, `prores` in a `.mov`, `vp9` in a `.webm`. */
  readonly codec?: VideoCodec;
  /** A preset: `draft`, `standard`, `high`, `lossless`, or one the quality config defines. */
  readonly quality?: string;
  /** Path of a quality config JSON file. */
  readonly qualityConfig?: string;
  /** 10 for `hevc` and `av1`; ProRes is always 10-bit. */
  readonly bitDepth?: VideoBitDepth;
  /** Keeps transparency as an alpha channel in a `.mov` or `.webm`. */
  readonly alpha?: boolean;
  /** Pins one encoder, with no fallback. */
  readonly encoder?: string;
  /** Bits per second, as `14000000`, `"14000k"` or `"14M"`. */
  readonly bitrate?: number | string;
  readonly crf?: number;
  readonly qp?: number;
  /** The encoder's own speed preset. */
  readonly preset?: string | number;
  /** 1 to 100, for a `.jpg` output. */
  readonly jpegQuality?: number;
  /** Renders at this fraction of the composition's size, such as 0.5 for half. */
  readonly scale?: number;
  /** Prints each node's own bind time per frame, slowest first, after the summary. */
  readonly profileNodes?: boolean;
}

export type CheckOptions = CommandOptions;

export interface PreviewOptions extends CommandOptions {
  /** `.png` or `.jpg`. */
  readonly output: string;
  /** How many frames the contact sheet shows. */
  readonly count?: number;
  readonly columns?: number;
  /** Width of the sheet in pixels. */
  readonly width?: number;
  /** The frames the sheet is taken from. Defaults to the whole timeline. */
  readonly frames?: FrameRange;
  readonly maxTextGlyphs?: number;
}

/** What a finished `render()` or `preview()` wrote. */
export interface OutputResult {
  /** The output path, as given. */
  readonly output: string;
  /**
   * Each file written, in the order written, named as `output` is: the output itself for a
   * video, an image or a contact sheet, and one name per frame for a `%d` sequence.
   */
  readonly files: string[];
}
