/** The text of an open document as lines, so that a key stroke touches one line however long the text is. */
import type { MdChange } from '@/bindings/MdChange';
import type { MdEdit } from '@/bindings/MdEdit';

export interface Span {
  start: number;
  end: number;
}
/** Lines that were replaced by a change: from where, how many went, how many came. */
export interface Touched {
  from: number;
  gone: number;
  came: number;
}

export class Lines {
  /** Words of each line without its end. */
  text: string[] = [''];
  /** How each line ends. The last one has no end. */
  ends: string[] = [''];
  /** Where lines start; right up to `sure`. */
  private starts: number[] = [0];
  private sure = 0;
  constructor(all = '') {
    this.set(all);
  }
  set(all: string): void {
    const found = split(all);
    this.text = found.text;
    this.ends = found.ends;
    this.starts = [0];
    this.sure = 0;
  }
  get count(): number {
    return this.text.length;
  }
  get length(): number {
    const last = this.count - 1;
    return this.start(last) + this.text[last]!.length;
  }
  start(line: number): number {
    for (let i = this.sure; i < line; i++) this.starts[i + 1] = this.starts[i]! + this.text[i]!.length + this.ends[i]!.length;
    this.sure = Math.max(this.sure, line);
    return this.starts[line]!;
  }
  /** The line an offset is in. One inside a line end belongs to the line before it. */
  line(offset: number): number {
    this.start(this.count - 1);
    let a = 0,
      z = this.count - 1;
    while (a < z) {
      const m = (a + z + 1) >> 1;
      if (this.starts[m]! <= offset) a = m;
      else z = m - 1;
    }
    return a;
  }
  /** Line and column, where the column never leaves the words of the line. */
  place(offset: number): [number, number] {
    const l = this.line(offset);
    return [l, Math.min(offset - this.start(l), this.text[l]!.length)];
  }
  offset(line: number, column: number): number {
    const l = Math.max(0, Math.min(line, this.count - 1));
    return this.start(l) + Math.max(0, Math.min(column, this.text[l]!.length));
  }
  slice(start: number, end: number): string {
    if (end <= start) return '';
    const a = this.line(start),
      z = this.line(end);
    let out = '';
    for (let i = a; i <= z; i++) {
      const own = this.text[i]! + this.ends[i]!,
        s = this.start(i);
      out += own.slice(Math.max(0, start - s), end - s);
    }
    return out;
  }
  all(): string {
    const parts: string[] = [];
    for (let i = 0; i < this.count; i++) parts.push(this.text[i]!, this.ends[i]!);
    return parts.join('');
  }
  /** Makes edits that count in the text before them. Gives what leads back and the lines that changed. */
  apply(edits: MdEdit[]): { back: MdEdit[]; touched: Touched[] } {
    const back: MdEdit[] = [],
      touched: Touched[] = [];
    for (let k = edits.length - 1; k >= 0; k--) {
      const { range, text } = edits[k]!;
      let a = this.line(range.start),
        z = this.line(range.end);
      // What is written may join with a line end beside it: a `\n` after a `\r` makes one end of two.
      if (a > 0 && range.start === this.start(a) && this.ends[a - 1] === '\r') a--;
      if (z < this.count - 1 && range.end >= this.start(z) + this.text[z]!.length) z++;
      const s = this.start(a),
        whole = this.slice(s, this.start(z) + this.text[z]!.length + this.ends[z]!.length),
        old = whole.slice(range.start - s, range.end - s),
        now = split(whole.slice(0, range.start - s) + text + whole.slice(range.end - s));
      // A piece that ends with a line end leaves an empty line, which is the start of the next one.
      if (z < this.count - 1) {
        now.text.pop();
        now.ends.pop();
      }
      splice(this.text, a, z - a + 1, now.text);
      splice(this.ends, a, z - a + 1, now.ends);
      this.sure = Math.min(this.sure, a);
      back.unshift({ range: { start: range.start, end: range.start + text.length }, text: old });
      touched.unshift({ from: a, gone: z - a + 1, came: now.text.length });
    }
    // The edits that lead back count in the new text.
    let by = 0;
    edits.forEach((e, i) => {
      const b = back[i]!;
      b.range = { start: b.range.start + by, end: b.range.end + by };
      by += e.text.length - (e.range.end - e.range.start);
    });
    let lines = 0;
    for (const t of touched) {
      t.from += lines;
      lines += t.came - t.gone;
    }
    return { back, touched };
  }
}
/** Puts many items in place without handing them over as arguments, of which there can only be so many. */
function splice(list: string[], at: number, gone: number, items: string[]): void {
  if (items.length < 5000) list.splice(at, gone, ...items);
  else {
    const rest = list.splice(at).slice(gone);
    for (const i of items) list.push(i);
    for (const i of rest) list.push(i);
  }
}
function split(all: string): { text: string[]; ends: string[] } {
  const text: string[] = [],
    ends: string[] = [];
  let from = 0;
  for (const m of all.matchAll(/\r\n|\n|\r/g)) {
    text.push(all.slice(from, m.index));
    ends.push(m[0]);
    from = m.index + m[0].length;
  }
  text.push(all.slice(from));
  ends.push('');
  return { text, ends };
}

/** Where a place is after some edits. One inside of an edit moves to its end, or to its start. */
export function moved(at: number, edits: MdEdit[], after = true): number {
  let by = 0;
  for (const { range: r, text } of edits) {
    if (at > r.end || (at === r.end && (r.start < r.end || after))) by += text.length - (r.end - r.start);
    else if (at > r.start) return r.start + by + (after ? text.length : 0);
    else break;
  }
  return at + by;
}
export const change = (edits: MdEdit[], start: number, end = start): MdChange => ({ edits, selection: { start, end } });
/** One edit with a selection counted in the new text. */
export const put = (start: number, end: number, text: string, from = start + text.length, to = from): MdChange =>
  change([{ range: { start, end }, text }], from, to);

/** What was typed, found from two texts and the caret behind it. */
export function typed(old: string, now: string, caret: number, before: number): { start: number; end: number; text: string } {
  const tail = now.length - caret;
  let end = Math.max(0, old.length - tail),
    start = Math.min(before, end, caret);
  if (old.slice(end) !== now.slice(caret) || old.slice(0, start) !== now.slice(0, start)) {
    // Something else than typing at the caret, such as a word put in by the spelling check.
    start = 0;
    const most = Math.min(old.length, now.length);
    while (start < most && old[start] === now[start]) start++;
    let same = 0;
    while (same < most - start && old[old.length - 1 - same] === now[now.length - 1 - same]) same++;
    end = old.length - same;
    return { start, end, text: now.slice(start, now.length - same) };
  }
  return { start, end, text: now.slice(start, caret) };
}
