/** What keys do in the source: several cursors, pairs of brackets, and letters as people count them. */
import type { MdChange } from '@/bindings/MdChange';
import { change, moved, type Lines, type Span } from './text';

/** Orders cursors and joins those that touch. The first of the list stays first. */
export function tidied(list: Span[]): Span[] {
  const [main] = list;
  if (!main) return [];
  const out: Span[] = [main];
  for (const s of list.slice(1)) if (!out.some((o) => s.start <= o.end && o.start <= s.end)) out.push(s);
  return out;
}
/** The same change at every cursor. Gives where all of them are afterwards, the main one first. */
export function several(
  list: Span[],
  f: (s: Span) => { start: number; end: number; text: string },
): { change: MdChange; extras: Span[] } {
  const all = list.map((s, i) => ({ i, ...f(s) })).sort((a, b) => a.start - b.start || a.end - b.end);
  // Places that would overlap are changed once.
  const own = all.filter((e, k) => k === 0 || e.start >= all[k - 1]!.end);
  const edits = own.map((e) => ({ range: { start: e.start, end: e.end }, text: e.text }));
  const ends = new Map<number, number>();
  let by = 0;
  for (const e of own) {
    ends.set(e.i, e.start + by + e.text.length);
    by += e.text.length - (e.end - e.start);
  }
  const at = list.map((s, i) => ends.get(i) ?? moved(s.end, edits));
  const spans = tidied(at.map((n) => ({ start: n, end: n })));
  return { change: change(edits, at[0]!), extras: spans.slice(1) };
}

const letters = typeof Intl.Segmenter === 'function' ? new Intl.Segmenter(undefined, { granularity: 'grapheme' }) : null;
/** Where the letter before or after a place ends. A flag or a letter with marks counts as one. */
export function beside(l: Lines, at: number, by: 1 | -1): number {
  const [line, column] = l.place(at),
    text = l.text[line]!;
  if (by < 0 && column === 0) return line ? l.start(line - 1) + l.text[line - 1]!.length : 0;
  if (by > 0 && column === text.length) return line + 1 < l.count ? l.start(line + 1) : at;
  const near = by < 0 ? text.slice(Math.max(0, column - 40), column) : text.slice(column, column + 40);
  const list = letters ? [...letters.segment(near)].map((s) => s.segment) : [...near];
  return at + by * (by < 0 ? list.at(-1)! : list[0]!).length;
}
/** Start of the word before a place, or end of the one behind it. */
export function word(l: Lines, at: number, by: 1 | -1): number {
  const [line, column] = l.place(at),
    text = l.text[line]!;
  if (by < 0 ? column === 0 : column === text.length) return beside(l, at, by);
  const m =
    by < 0
      ? /[\p{L}\p{N}_]*[^\p{L}\p{N}_]*$/u.exec(text.slice(0, column))
      : /^[^\p{L}\p{N}_]*[\p{L}\p{N}_]*/u.exec(text.slice(column));
  return at + by * Math.max(1, m![0].length);
}
/** The word around a place. */
export function wordAt(l: Lines, at: number): Span | null {
  const [line, column] = l.place(at),
    text = l.text[line]!;
  const a = /[\p{L}\p{N}_]*$/u.exec(text.slice(0, column))![0].length,
    z = /^[\p{L}\p{N}_]*/u.exec(text.slice(column))![0].length;
  return a + z ? { start: at - a, end: at + z } : null;
}

const pairs = ['()', '[]', '{}'];
const FAR = 20_000;
/** The bracket at a place and the one that belongs to it. Those after a backslash don't count. */
export function brackets(l: Lines, at: number): [number, number] | null {
  const [line] = l.place(at);
  const a = l.start(Math.max(0, line - 200)),
    from = Math.max(a, at - FAR),
    text = l.slice(from, Math.min(l.length, at + FAR));
  const own = at - from;
  for (const i of [own, own - 1]) {
    const c = text[i];
    if (!c || text[i - 1] === '\\') continue;
    const p = pairs.find((x) => x.includes(c));
    if (!p) continue;
    const by = p[0] === c ? 1 : -1;
    let deep = 0;
    for (let k = i; k >= 0 && k < text.length; k += by) {
      if (text[k - 1] === '\\') continue;
      if (text[k] === c) deep++;
      else if (text[k] === (by > 0 ? p[1] : p[0]) && --deep === 0) return [from + Math.min(i, k), from + Math.max(i, k)];
    }
  }
  return null;
}

/** Lines that can be folded away: those of a section, a fence, or an item with something inside. */
export function foldable(l: Lines, mood: (line: number) => string, line: number): number | null {
  const text = l.text[line] ?? '',
    m = mood(line);
  let last = line;
  if (!m && /^\s*(?:>\s?)*(`{3,}|~{3,})/.test(text) && mood(line + 1)) {
    last = line + 1;
    while (last < l.count - 1 && mood(last + 1)) last++;
    return last;
  }
  const level = m ? 0 : /^(#{1,6})(?=\s|$)/.exec(text)?.[1]!.length;
  if (!level) return null;
  for (let i = line + 1; i < l.count; i++) {
    const h = /^(#{1,6})(?=\s|$)/.exec(l.text[i]!);
    if (h && h[1]!.length <= level && !mood(i)) break;
    if (l.text[i]!.trim()) last = i;
  }
  return last > line ? last : null;
}
