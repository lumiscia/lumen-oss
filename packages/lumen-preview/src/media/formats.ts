import {
  ADTS,
  AdtsInputFormat,
  FLAC,
  FlacInputFormat,
  HLS,
  HlsInputFormat,
  MATROSKA,
  MatroskaInputFormat,
  MP3,
  Mp3InputFormat,
  MP4,
  Mp4InputFormat,
  MPEG_TS,
  MpegTsInputFormat,
  OGG,
  OggInputFormat,
  QTFF,
  QuickTimeInputFormat,
  WAVE,
  WaveInputFormat,
  WEBM,
  WebMInputFormat,
  type InputFormat,
} from "mediabunny";

import type { PreviewMediaEntry } from "./dependencies.js";

// Subclasses come before the formats they extend, as WebM extends Matroska.
const INPUT_FORMATS = [
  ["webm", WebMInputFormat, WEBM],
  ["matroska", MatroskaInputFormat, MATROSKA],
  ["mp4", Mp4InputFormat, MP4],
  ["quicktime", QuickTimeInputFormat, QTFF],
  ["mpeg-ts", MpegTsInputFormat, MPEG_TS],
  ["hls", HlsInputFormat, HLS],
  ["wave", WaveInputFormat, WAVE],
  ["ogg", OggInputFormat, OGG],
  ["flac", FlacInputFormat, FLAC],
  ["mp3", Mp3InputFormat, MP3],
  ["adts", AdtsInputFormat, ADTS],
] as const;

export type InputFormatId = (typeof INPUT_FORMATS)[number][0];

/**
 * A media entry as it crosses to the worker. Structured clone drops the class of a Mediabunny
 * format, so its formats travel by name and are rebuilt on the other side.
 */
export type PreviewMediaMessageEntry = Omit<PreviewMediaEntry, "formats"> & {
  formats?: InputFormatId[];
};

export function toMediaMessageEntry(
  source: string,
  entry: PreviewMediaEntry,
): PreviewMediaMessageEntry {
  const { formats, ...rest } = entry;
  return formats === undefined
    ? rest
    : { ...rest, formats: formats.map((format) => inputFormatId(source, format)) };
}

export function fromMediaMessageEntry(entry: PreviewMediaMessageEntry): PreviewMediaEntry {
  const { formats, ...rest } = entry;
  return formats === undefined ? rest : { ...rest, formats: formats.map(inputFormat) };
}

function inputFormatId(source: string, format: InputFormat): InputFormatId {
  const known = INPUT_FORMATS.find(([, Format]) => format instanceof Format);
  if (!known) {
    throw new Error(
      `media "${source}" lists a format the preview can't send to its worker: pass Mediabunny's own formats, such as MP4 or WEBM`,
    );
  }
  return known[0];
}

function inputFormat(id: InputFormatId): InputFormat {
  const known = INPUT_FORMATS.find(([name]) => name === id);
  if (!known) {
    throw new Error(`unknown input format "${id}"`);
  }
  return known[2];
}
