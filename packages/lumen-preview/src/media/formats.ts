import type { MediaInputFormat } from "./types.js";

const MEDIA_INPUT_FORMATS = {
  adts: true,
  flac: true,
  hls: true,
  matroska: true,
  mp3: true,
  mp4: true,
  "mpeg-ts": true,
  ogg: true,
  quicktime: true,
  wave: true,
  webm: true,
} satisfies Record<MediaInputFormat, true>;

export function isMediaInputFormat(id: unknown): id is MediaInputFormat {
  return typeof id === "string" && Object.hasOwn(MEDIA_INPUT_FORMATS, id);
}

/** Throws for a format the preview doesn't read, so the page reports it before the worker. */
export function checkMediaFormats(source: string, formats: readonly unknown[] | undefined): void {
  const index = formats?.findIndex((format) => !isMediaInputFormat(format)) ?? -1;
  if (index >= 0) {
    const id = formats?.[index];
    const named = typeof id === "string" ? `the format "${id}"` : `a ${typeof id} as a format`;
    const known = Object.keys(MEDIA_INPUT_FORMATS).map((format) => `"${format}"`);
    throw new Error(
      `media "${source}" lists ${named}, which the preview doesn't read: use ${known.join(", ")}`,
    );
  }
}

export function sameFormats(
  left: readonly MediaInputFormat[] | undefined,
  right: readonly MediaInputFormat[] | undefined,
): boolean {
  if (left === right) {
    return true;
  }
  if (!left || !right || left.length !== right.length) {
    return false;
  }
  return left.every((format, index) => format === right[index]);
}
