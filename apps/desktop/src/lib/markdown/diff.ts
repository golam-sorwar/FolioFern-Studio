/** Changes as pairs of lines, for looking at them before anything is written. */
import type { MdEdit } from '@/bindings/MdEdit';
import type { Lines } from './text';

export interface Hunk {
  /** The first line it touches, counted from one. */
  line: number;
  before: string[];
  after: string[];
  /** Which edits it is made of. */
  edits: number[];
}
/** Puts edits that touch the same or neighbouring lines together. */
export function hunks(l: Lines, edits: MdEdit[], most = 500): Hunk[] {
  const out: Hunk[] = [];
  let i = 0;
  while (i < edits.length && out.length < most) {
    const a = l.line(edits[i]!.range.start);
    let z = l.line(edits[i]!.range.end),
      k = i + 1;
    while (k < edits.length && l.line(edits[k]!.range.start) <= z) z = Math.max(z, l.line(edits[k++]!.range.end));
    const from = l.start(a),
      to = l.start(z) + l.text[z]!.length;
    let text = '',
      at = from;
    for (const e of edits.slice(i, k)) {
      text += l.slice(at, e.range.start) + e.text;
      at = e.range.end;
    }
    text += l.slice(at, to);
    const before = l.text.slice(a, z + 1),
      after = text.split(/\r\n|\n|\r/);
    let head = 0;
    while (head < Math.min(before.length, after.length) - 1 && before[head] === after[head]) head++;
    let tail = 0;
    while (tail < Math.min(before.length, after.length) - head - 1 && before.at(-1 - tail) === after.at(-1 - tail)) tail++;
    out.push({
      line: a + head + 1,
      before: before.slice(head, before.length - tail),
      after: after.slice(head, after.length - tail),
      edits: Array.from({ length: k - i }, (_, n) => i + n),
    });
    i = k;
  }
  return out;
}
