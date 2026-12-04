const EBML_HEADER = 0x1a45dfa3;
const SEGMENT = 0x18538067;
const TRACKS = 0x1654ae6b;
const CLUSTER = 0x1f43b675;
const TRACK_ENTRY = 0xae;
const TRACK_NUMBER = 0xd7;
const CODEC_DELAY = 0x56aa;

/** The longest an element's id and size take, 4 and 8 bytes. */
const ELEMENT_HEADER_BYTES = 12;

type Element = { id: number; contentStart: number; contentEnd: number };

/**
 * The seconds of encoder padding a Matroska or WebM file's track starts with, by which its
 * timestamps run late. 0 for any other file.
 */
export async function matroskaCodecDelay(file: Blob, trackNumber: number): Promise<number> {
  let position = 0;
  let element = await readElementAt(file, position);
  if (element?.id !== EBML_HEADER) {
    return 0;
  }
  while (element && element.id !== TRACKS && element.id !== CLUSTER) {
    position = element.id === SEGMENT ? element.contentStart : element.contentEnd;
    element = await readElementAt(file, position);
  }
  if (element?.id !== TRACKS) {
    return 0;
  }
  const tracks = new DataView(
    await file.slice(element.contentStart, element.contentEnd).arrayBuffer(),
  );
  for (const entry of children(tracks, 0, tracks.byteLength)) {
    if (entry.id !== TRACK_ENTRY) {
      continue;
    }
    const fields = [...children(tracks, entry.contentStart, entry.contentEnd)];
    if (uintField(tracks, fields, TRACK_NUMBER) === trackNumber) {
      return uintField(tracks, fields, CODEC_DELAY) / 1e9;
    }
  }
  return 0;
}

async function readElementAt(file: Blob, position: number): Promise<Element | null> {
  const bytes = await file.slice(position, position + ELEMENT_HEADER_BYTES).arrayBuffer();
  const element = readElement(new DataView(bytes), 0);
  return (
    element && {
      id: element.id,
      contentStart: position + element.contentStart,
      contentEnd: position + element.contentEnd,
    }
  );
}

function* children(view: DataView, start: number, end: number): Generator<Element> {
  for (let position = start; position < end;) {
    const element = readElement(view, position);
    if (!element || element.contentEnd > end) {
      return;
    }
    yield element;
    position = element.contentEnd;
  }
}

function readElement(view: DataView, position: number): Element | null {
  const id = readVarInt(view, position, true);
  const size = id && readVarInt(view, id.end, false);
  return size && { id: id.value, contentStart: size.end, contentEnd: size.end + size.value };
}

/** An EBML integer, whose leading zero bits count the bytes that follow the first. */
function readVarInt(
  view: DataView,
  position: number,
  keepMarker: boolean,
): { value: number; end: number } | null {
  if (position >= view.byteLength) {
    return null;
  }
  const first = view.getUint8(position);
  const length = Math.clz32(first) - 23;
  const end = position + length;
  if (length > 8 || end > view.byteLength) {
    return null;
  }
  let value = keepMarker ? first : first & (0xff >> length);
  for (let at = position + 1; at < end; at += 1) {
    value = value * 256 + view.getUint8(at);
  }
  return { value, end };
}

function uintField(view: DataView, fields: readonly Element[], id: number): number {
  const field = fields.find((candidate) => candidate.id === id);
  let value = 0;
  for (let at = field?.contentStart ?? 0; at < (field?.contentEnd ?? 0); at += 1) {
    value = value * 256 + view.getUint8(at);
  }
  return value;
}
