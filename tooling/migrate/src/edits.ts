export interface Finding {
  /** 1-based. */
  readonly line: number;
  /** 1-based. */
  readonly column: number;
  /** `manual` needs a code change the tool can't make; `dynamic` and `ambiguous` were left as they are. */
  readonly kind: "manual" | "dynamic" | "ambiguous";
  readonly message: string;
}

export interface Edit {
  readonly start: number;
  readonly end: number;
  readonly text: string;
}

export function applyEdits(text: string, edits: readonly Edit[]): string {
  const sorted = [...edits].sort((a, b) => b.start - a.start || b.end - a.end);
  let output = text;
  let limit = Infinity;
  for (const edit of sorted) {
    if (edit.end > limit) throw new Error("Overlapping edits.");
    output = output.slice(0, edit.start) + edit.text + output.slice(edit.end);
    limit = edit.start;
  }
  return output;
}

/** 1-based line and column of an offset. */
export function position(text: string, offset: number): { line: number; column: number } {
  const before = text.slice(0, offset);
  const line = before.split("\n").length;
  return { line, column: offset - before.lastIndexOf("\n") };
}

/** Where an offset into the edits' input lands in their output; an insertion at the offset stays after it. */
export function mapOffset(edits: readonly Edit[], offset: number): number {
  let shift = 0;
  for (const edit of edits) {
    if (edit.end <= offset && !(edit.start === edit.end && edit.start === offset)) {
      shift += edit.text.length - (edit.end - edit.start);
    }
  }
  return offset + shift;
}
