import type { RenderRequest } from "./generated/api.js";

/**
 * A quality preset name. Every host defines `draft`, `standard`, `high` and `lossless`; a quality
 * config can define others.
 */
export type QualityPreset = "draft" | "standard" | "high" | "lossless" | (string & {});

/**
 * The video and size settings every host's render takes alike: the `lumen` CLI, the CLI package's
 * `render()` and a render request to an API. `quality`, `codec`, `bitDepth` and `alpha` apply to
 * the video formats only, and a host rejects them with an image output.
 */
export interface RenderConfig extends Pick<
  RenderRequest,
  "codec" | "bitDepth" | "alpha" | "scale"
> {
  /** Unset, the host's default applies. */
  readonly quality?: QualityPreset;
}
