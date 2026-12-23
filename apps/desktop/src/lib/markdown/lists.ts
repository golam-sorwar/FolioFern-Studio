/** Lists and quotes while writing: what Enter, Tab and moving a line do. Every function gives one change or nothing. */
import type { MdChange } from '@/bindings/MdChange';
import type { MdEdit } from '@/bindings/MdEdit';
import { change, moved, put, type Lines } from './text';

const MOST = 5000;
interface Item {
  /** Signs of quotes and the room before the sign. */
  lead: string;
  quote: string;
  indent: number;
  sign: string;
  number: number | null;
  /** Room after the sign. */
  gap: string;
  task: string;
  words: string;
}
export const width = (s: string): number => {
  let n = 0;
  for (const c of s) n = c === '\t' ? n + 4 - (n % 4) : n + 1;
  return n;
};
export function item(line: string): Item | null {
  const m = /^((?:[ \t]*>[ ]?)*)([ \t]*)([-+*]|\d{1,9}[.)])([ \t]+|$)(\[[ xX]\](?:[ \t]+|$))?(.*)$/.exec(line);
  // A line across the page is no item.
  if (!m || /^\s*([-*])([ \t]*\1){2,}[ \t]*$/.test(line)) return null;
  const [, quote, room, sign, gap, task, words] = m as unknown as string[];
  return {
    lead: quote! + room!,
    quote: quote!,
    indent: width(room!),
    sign: sign!,
    number: /\d/.test(sign!) ? parseInt(sign!) : null,
    gap: gap || ' ',
    task: task ?? '',
    words: words!,
  };
}
const quoteOf = (line: string) => /^((?:[ \t]*>[ ]?)*)/.exec(line)![1]!;
const bare = (line: string) => line.slice(quoteOf(line).length);
const indentOf = (line: string) => width(/^[ \t]*/.exec(bare(line))![0]);

/** The last line that belongs to an item, with everything inside of it. */
export function lastOf(l: Lines, line: number): number {
  const own = item(l.text[line]!)!;
  let last = line;
  for (let i = line + 1; i < l.count && i < line + MOST; i++) {
    const t = l.text[i]!;
    if (!bare(t).trim()) continue;
    // A line straight below may be written without its room and still belongs to the words above.
    const lazy = i === last + 1 && !item(t) && !/^\s*(#{1,6}\s|```|~~~|\|)/.test(bare(t)) && indentOf(t) <= own.indent;
    if (indentOf(t) <= own.indent && !lazy) break;
    last = i;
  }
  return last;
}
/** The item a line belongs to, which may start above it. */
function holder(l: Lines, line: number): number | null {
  if (item(l.text[line]!)) return line;
  if (!bare(l.text[line]!).trim()) return null;
  for (let i = line - 1; i >= 0 && i > line - 500; i--) if (item(l.text[i]!)) return lastOf(l, i) >= line ? i : null;
  return null;
}
/** The item before or after one, in the same list. */
function beside(l: Lines, line: number, by: -1 | 1): number | null {
  const own = item(l.text[line]!)!;
  for (let i = by > 0 ? lastOf(l, line) + 1 : line - 1; i >= 0 && i < l.count && Math.abs(i - line) < MOST; i += by) {
    const t = l.text[i]!;
    if (!bare(t).trim()) continue;
    const it = item(t),
      n = indentOf(t);
    if (it && it.indent === own.indent) return it.quote === own.quote ? i : null;
    if (n < own.indent || (!it && n <= own.indent && i !== line - 1)) return null;
  }
  return null;
}

/** Numbers of the list around a line. The way it is numbered stays: always the same number, or one after the other. */
export function numbers(l: Lines, line: number, strict = false, from?: number): MdEdit[] {
  if (!item(l.text[line]!)) return [];
  let top = line;
  for (let i = beside(l, top, -1); i !== null; i = beside(l, top, -1)) top = i;
  const list: number[] = [];
  for (let i: number | null = top; i !== null && list.length < MOST; i = beside(l, i, 1)) list.push(i);
  const first = item(l.text[list[0]!]!)!;
  if (first.number === null) return [];
  const second = list[1] === undefined ? null : item(l.text[list[1]]!)!.number,
    third = list[2] === undefined ? null : item(l.text[list[2]]!)!.number;
  const begin = from ?? first.number;
  const same = !strict && from === undefined && second === first.number && (third === null || third === first.number);
  const out: MdEdit[] = [];
  list.forEach((i, k) => {
    const it = item(l.text[i]!)!;
    if (it.number === null) return;
    const want = `${same ? begin : begin + k}${it.sign.slice(-1)}`;
    const start = l.start(i) + it.lead.length;
    if (want !== it.sign) out.push({ range: { start, end: start + it.sign.length }, text: want });
  });
  return out;
}
/** Joins edits made one after the other into a change of the first text. */
class Draft {
  done = false;
  constructor(
    readonly l: Lines,
    /** What is selected. */
    public at: [number, number],
  ) {}
  make(edits: MdEdit[], at?: [number, number]): void {
    if (!edits.length) return;
    this.l.apply(edits);
    this.at = at ?? [moved(this.at[0], edits), moved(this.at[1], edits)];
    this.done = true;
  }
}
/** Runs steps on a copy of some lines and gives them as one change of the whole text. */
function drafted(l: Lines, from: number, to: number, at: [number, number], f: (d: Draft, base: number) => void): MdChange | null {
  const start = l.start(from),
    end = l.start(to) + l.text[to]!.length,
    old = l.slice(start, end);
  const own = new Draft(new (l.constructor as new (s: string) => Lines)(old), [at[0] - start, at[1] - start]);
  f(own, from);
  if (!own.done) return null;
  const now = own.l.all();
  const [a, b] = own.at;
  let head = 0;
  const most = Math.min(old.length, now.length);
  while (head < most && old[head] === now[head]) head++;
  let tail = 0;
  while (tail < most - head && old[old.length - 1 - tail] === now[now.length - 1 - tail]) tail++;
  return change(
    [{ range: { start: start + head, end: end - tail }, text: now.slice(head, now.length - tail) }],
    start + Math.max(0, a),
    start + Math.max(0, b),
  );
}
/** First and last line of the whole list a line is in. */
function whole(l: Lines, line: number): [number, number] {
  let a = line,
    z = line;
  const inside = (i: number) => {
    const t = l.text[i]!;
    return !!item(t) || (indentOf(t) > 0 && !!bare(t).trim());
  };
  for (let i = line - 1; i >= 0 && line - i < MOST; i--) {
    if (inside(i)) a = i;
    else if (bare(l.text[i]!).trim()) break;
  }
  for (let i = line + 1; i < l.count && i - line < MOST; i++) {
    if (inside(i)) z = i;
    else if (bare(l.text[i]!).trim()) break;
  }
  return [a, z];
}

const nl = (l: Lines, line: number) => l.ends[line] || l.ends[Math.max(0, line - 1)] || '\n';

/** Numbers behind an item, raised only as far as they would come before it or stand twice. */
function pushed(l: Lines, line: number): MdEdit[] {
  const out: MdEdit[] = [];
  let last = item(l.text[line]!)?.number ?? null;
  for (let i = beside(l, line, 1); i !== null && last !== null && out.length < MOST; i = beside(l, i, 1)) {
    const it = item(l.text[i]!)!;
    if (it.number === null || it.number > last) break;
    last++;
    const start = l.start(i) + it.lead.length;
    out.push({ range: { start, end: start + it.sign.length }, text: `${last}${it.sign.slice(-1)}` });
  }
  return out;
}
/** Ends a list or quote. Without an empty line the next words would still belong to what stands above. */
function leave(l: Lines, line: number, quote: string): MdChange {
  const start = l.start(line),
    br = nl(l, line),
    bound = quote.trimEnd(),
    full = (i: number) => !!bare(l.text[i] ?? '').trim();
  const before = line > 0 && full(line - 1) ? bound + br : '',
    after = full(line + 1) ? br + bound : '';
  return put(start, start + l.text[line]!.length, before + quote + after, start + before.length + quote.length);
}
/** An empty item inside of another becomes the next one of the list around it. */
function outward(l: Lines, line: number, it: Item): MdChange | null {
  if (lastOf(l, line) > line) return null;
  for (let i = line - 1; i >= 0 && line - i < MOST; i--) {
    const p = item(l.text[i]!);
    if (!p || p.indent >= it.indent) continue;
    if (p.quote !== it.quote) return null;
    const end = whole(l, line)[1],
      after = beside(l, i, 1),
      same = after !== null && p.number !== null && item(l.text[after]!)!.number === p.number,
      sign = p.number === null || same ? p.sign : `${p.number + 1}${p.sign.slice(-1)}`,
      start = l.start(line);
    return drafted(l, i, Math.max(end, line), [start, start], (d, base) => {
      const s = l.start(base),
        text = p.lead + sign + p.gap + (p.task ? '[ ] ' : ''),
        at = start - s + text.length;
      d.make([{ range: { start: start - s, end: start - s + l.text[line]!.length }, text }], [at, at]);
      if (!same) d.make(pushed(d.l, line - base));
    });
  }
  return null;
}

/** Enter: goes on with the list or quote, and leaves it from an empty item. */
export function enter(l: Lines, start: number, to: number): MdChange | null {
  const [line, column] = l.place(start),
    text = l.text[line]!,
    it = item(text),
    br = nl(l, line);
  // Room at the place where words are divided would stand before the words of the new line.
  const [last, till] = l.place(to),
    end = to + /^[ \t]*/.exec(l.text[last]!.slice(till))![0].length;
  if (!it) {
    const quote = quoteOf(text),
      own = bare(text);
    if (quote && column >= quote.length) {
      if (!own.trim() && start === to) return leave(l, line, '');
      return put(start, end, br + quote.replace(/ ?$/, ' ') + /^[ \t]*/.exec(own)![0]);
    }
    const room = /^[ \t]+/.exec(text)?.[0];
    return room && column >= room.length && text.trim() ? put(start, end, br + room) : null;
  }
  const signs = it.lead.length + it.sign.length + (text.length > it.lead.length + it.sign.length ? it.gap.length : 0);
  if (column < signs) return null;
  if (!it.words.trim() && start === to) {
    return (it.indent ? (outward(l, line, it) ?? shift(l, start, to, -1)) : null) ?? leave(l, line, it.quote);
  }
  const next = it.number === null ? it.sign : `${it.number + 1}${it.sign.slice(-1)}`;
  const own = it.lead + next + it.gap + (it.task ? '[ ] ' : '');
  const plain = put(start, end, br + own);
  if (it.number === null) return plain;
  const [a, z] = [Math.min(line, l.line(end)), whole(l, l.line(end))[1]];
  const after = beside(l, line, 1),
    before = beside(l, line, -1);
  // A list in which every item has the same number goes on like that.
  const near = after ?? before;
  const same = near !== null && item(l.text[near]!)!.number === it.number;
  const from = Math.min(a, whole(l, line)[0]);
  return (
    drafted(l, from, Math.max(z, l.line(end)), [end, end], (d, base) => {
      const s = l.start(base);
      const text2 = br + it.lead + (same ? it.sign : next) + it.gap + (it.task ? '[ ] ' : '');
      d.make([{ range: { start: start - s, end: end - s }, text: text2 }]);
      if (!same) d.make(pushed(d.l, line - base + 1));
    }) ?? plain
  );
}

/** Tab in a list: items go one level in or out together with everything inside of them. */
export function shift(l: Lines, start: number, end: number, by: 1 | -1): MdChange | null {
  const first = holder(l, l.line(start));
  if (first === null) return null;
  const [a, z] = whole(l, first),
    until = l.line(end);
  return drafted(l, a, Math.max(z, until), [start, end], (d, base) => {
    let i = first - base;
    while (i <= until - base) {
      const it = item(d.l.text[i]!);
      if (!it) {
        i++;
        continue;
      }
      const last = lastOf(d.l, i),
        prev = beside(d.l, i, -1);
      let want: number;
      if (by > 0) {
        // Below the words of the item before it, which is what makes it part of that item.
        if (prev === null) {
          i = last + 1;
          continue;
        }
        const p = item(d.l.text[prev]!)!;
        want = p.indent + p.sign.length + Math.min(4, width(p.gap));
      } else {
        want = -1;
        for (let k = i - 1; k >= 0 && want < 0; k--) {
          const p = item(d.l.text[k]!);
          if (p && p.indent < it.indent) want = p.indent;
        }
        if (want < 0) want = 0;
        if (!it.indent) {
          i = last + 1;
          continue;
        }
      }
      const add = want - it.indent,
        edits: MdEdit[] = [];
      for (let k = i; k <= last; k++) {
        const t = d.l.text[k]!,
          q = quoteOf(t).length,
          room = /^[ \t]*/.exec(t.slice(q))![0];
        if (!t.slice(q).trim()) continue;
        const at = d.l.start(k) + q,
          now = ' '.repeat(Math.max(0, width(room) + add));
        if (now !== room) edits.push({ range: { start: at, end: at + room.length }, text: now });
      }
      d.make(edits);
      // An item that starts a list of its own counts from one again.
      const moved = item(d.l.text[i]!)!;
      if (moved.number !== null && by > 0 && beside(d.l, i, -1) === null && moved.number !== 1) {
        const at = d.l.start(i) + moved.lead.length;
        d.make([{ range: { start: at, end: at + moved.sign.length }, text: `1${moved.sign.slice(-1)}` }]);
      }
      d.make(numbers(d.l, i));
      if (prev !== null) d.make(numbers(d.l, prev));
      const next = item(d.l.text[last + 1] ?? '') ? last + 1 : null;
      if (next !== null) d.make(numbers(d.l, next));
      i = last + 1;
    }
  });
}
/** Ticks or clears the tasks a selection touches. All get what the first one lacks. */
export function tick(l: Lines, start: number, end: number): MdChange | null {
  const edits: MdEdit[] = [];
  let on: boolean | null = null;
  for (let i = l.line(start); i <= l.line(end); i++) {
    const it = item(l.text[i]!);
    if (!it?.task) continue;
    on ??= /\[ \]/.test(it.task);
    const at = l.start(i) + it.lead.length + it.sign.length + it.gap.length + 1;
    edits.push({ range: { start: at, end: at + 1 }, text: on ? 'x' : ' ' });
  }
  return edits.length ? change(edits, start, end) : null;
}
export function renumber(l: Lines, start: number): MdChange | null {
  const line = holder(l, l.line(start));
  const edits = line === null ? [] : numbers(l, line, true);
  return edits.length ? change(edits, moved(start, edits)) : null;
}

/** Moves the lines of a selection, an item with everything in it, over what stands next to them. */
export function moveLines(l: Lines, start: number, end: number, by: 1 | -1): MdChange | null {
  let a = l.line(start),
    z = l.line(end);
  if (z > a && end === l.start(z)) z--;
  const own = item(l.text[a]!);
  let c: number, d: number;
  if (own) {
    for (let i = a; i <= z; i++) if (item(l.text[i]!)?.indent === own.indent) z = Math.max(z, lastOf(l, i));
    const other = by < 0 ? beside(l, a, -1) : beside(l, lastItem(l, a, z), 1);
    if (other === null) return null;
    [c, d] = by < 0 ? [other, a - 1] : [z + 1, lastOf(l, other)];
    if (by < 0) while (d > c && !bare(l.text[d]!).trim()) d--;
  } else {
    c = d = by < 0 ? a - 1 : z + 1;
    if (c < 0 || c >= l.count) return null;
  }
  const [top, topEnd, low, lowEnd] = by < 0 ? [c, d, a, z] : [a, z, c, d];
  const range = (x: number, y: number) => l.slice(l.start(x), l.start(y) + l.text[y]!.length);
  const middle = l.slice(l.start(topEnd) + l.text[topEnd]!.length, l.start(low));
  const from = l.start(top),
    to = l.start(lowEnd) + l.text[lowEnd]!.length;
  const [one, two] = [range(top, topEnd), range(low, lowEnd)];
  const shift = by < 0 ? -(one.length + middle.length) : two.length + middle.length;
  const swap: MdEdit = { range: { start: from, end: to }, text: two + middle + one };
  if (own?.number == null) return change([swap], start + shift, end + shift);
  const [x, y] = whole(l, a);
  let head = a;
  for (let i = beside(l, head, -1); i !== null; i = beside(l, head, -1)) head = i;
  const first = item(l.text[head]!)!.number,
    second = beside(l, head, 1);
  // Items that all have one number keep it.
  const same = second !== null && item(l.text[second]!)!.number === first;
  return drafted(l, Math.min(x, top), Math.max(y, lowEnd), [start, end], (dr, base) => {
    const s = l.start(base);
    dr.make([{ range: { start: from - s, end: to - s }, text: swap.text }], [start + shift - s, end + shift - s]);
    if (!same && first !== null) dr.make(numbers(dr.l, top - base, false, first));
  });
}
function lastItem(l: Lines, a: number, z: number): number {
  const own = item(l.text[a]!)!.indent;
  for (let i = z; i > a; i--) if (item(l.text[i]!)?.indent === own) return i;
  return a;
}
/** The selected lines once more below. */
export function copyLines(l: Lines, start: number, end: number): MdChange {
  const a = l.line(start),
    z = l.line(end),
    text = l.slice(l.start(a), l.start(z) + l.text[z]!.length),
    at = l.start(z) + l.text[z]!.length,
    br = nl(l, z);
  return put(at, at, br + text, start + text.length + br.length, end + text.length + br.length);
}
export function dropLines(l: Lines, start: number, end: number): MdChange {
  const a = l.line(start),
    z = l.line(end);
  const last = z === l.count - 1;
  const from = last && a > 0 ? l.start(a) - l.ends[a - 1]!.length : l.start(a),
    to = last ? l.length : l.start(z + 1);
  return put(from, to, '');
}
/** Room at the start of lines outside of a list. */
export function indent(l: Lines, start: number, end: number, by: 1 | -1): MdChange | null {
  const a = l.line(start),
    z = l.line(end);
  if (a === z && by > 0 && start === end) return put(start, end, '  ');
  const edits: MdEdit[] = [];
  for (let i = a; i <= z; i++) {
    const s = l.start(i),
      n = Math.min(2, /^ */.exec(l.text[i]!)![0].length) || (l.text[i]![0] === '\t' ? 1 : 0);
    if (by > 0 && l.text[i]) edits.push({ range: { start: s, end: s }, text: '  ' });
    else if (by < 0 && n) edits.push({ range: { start: s, end: s + n }, text: '' });
  }
  return edits.length ? change(edits, moved(start, edits), moved(end, edits)) : null;
}
