/** Sections of a document: the one around a place, moving one with everything in it, and a list of contents. */
import type { MdChange } from '@/bindings/MdChange';
import type { MdHeading } from '@/bindings/MdHeading';
import { change, put, type Lines } from './text';

/** Which heading a place belongs to, or -1 before the first. */
export function current(list: MdHeading[], at: number): number {
  let a = -1,
    z = list.length - 1;
  while (a < z) {
    const m = (a + z + 1) >> 1;
    if (list[m]!.start <= at) a = m;
    else z = m - 1;
  }
  return a;
}
/** The first heading after a section with everything inside of it. */
const over = (list: MdHeading[], i: number) => {
  let k = i + 1;
  while (k < list.length && list[k]!.level > list[i]!.level) k++;
  return k;
};
/** The section that a section would change places with. */
export function neighbour(list: MdHeading[], i: number, by: 1 | -1): number | null {
  const own = list[i];
  if (!own) return null;
  if (by > 0) {
    const k = over(list, i);
    return list[k]?.level === own.level ? k : null;
  }
  for (let k = i - 1; k >= 0 && list[k]!.level >= own.level; k--) if (list[k]!.level === own.level) return k;
  return null;
}
/** Swaps a section with the one of its level before or after it. The cursor stays at its heading. */
export function move(l: Lines, list: MdHeading[], i: number, by: 1 | -1): MdChange | null {
  const other = neighbour(list, i, by);
  if (other === null) return null;
  const [a, b] = by < 0 ? [other, i] : [i, other],
    line = (k: number) => (list[k] ? l.start(l.line(list[k].start)) : l.length);
  const [from, middle, to] = [line(a), line(b), line(over(list, b))];
  // The empty lines between and after the two stay where they are, so that no heading runs into a paragraph.
  const parted = (x: string) => {
    const gap = x.slice(x.trimEnd().length).replace(/^[ \t]+/, '');
    return [x.slice(0, x.length - gap.length), gap] as const;
  };
  const [first, between] = parted(l.slice(from, middle)),
    [second, after] = parted(l.slice(middle, to)),
    br = l.ends[0] || '\n';
  const gap = /(\r\n|\r|\n)[ \t]*(\r\n|\r|\n)/.test(between) || first.startsWith('#') ? between || br : br + br;
  return put(from, to, second + gap + first + after, by < 0 ? from : from + second.length + gap.length);
}

const START = '<!-- contents -->',
  END = '<!-- /contents -->';
/** The lines of a list with a link to every heading behind the title. */
export function contents(list: MdHeading[], br: string, deep = 3): string {
  const own = list.filter((h) => h.words.trim()),
    title = own[0]?.level === 1 && own.filter((h) => h.level === 1).length === 1;
  const shown = title ? own.slice(1) : own,
    top = Math.min(6, ...shown.map((h) => h.level));
  const words = (s: string) => s.replace(/([\\[\]`*_<])/g, '\\$1');
  return [
    START,
    '',
    ...shown.filter((h) => h.level < top + deep).map((h) => `${'  '.repeat(h.level - top)}- [${words(h.words)}](#${h.anchor})`),
    '',
    END,
  ].join(br);
}
/** Writes the list of contents anew where it was, or at the cursor when there is none. */
export function refresh(l: Lines, list: MdHeading[], at: number): MdChange {
  const br = l.ends[0] || '\n';
  let a = -1;
  for (let i = 0; i < l.count; i++) {
    const t = l.text[i]!.trim();
    if (t === START) a = i;
    else if (t === END && a >= 0) {
      const from = l.start(a),
        to = l.start(i) + l.text[i]!.length;
      const text = contents(list, br);
      return change([{ range: { start: from, end: to }, text }], from);
    }
  }
  const line = l.line(at),
    start = l.start(line);
  if (!l.text[line]!.trim()) return put(start, start + l.text[line]!.length, contents(list, br));
  return put(start, start, contents(list, br) + br + br);
}
