/** Finds what is wrong with a table and offers ways to mend it. Nothing is written before somebody chooses. */
import { cells, print, type Side } from './table';
import type { Lines } from './text';

export interface Way {
  label: string;
  /** Lines that take the place of the one with the trouble. */
  lines: string[];
}
export interface Trouble {
  /** Line of the document. */
  line: number;
  /** How many lines the ways replace. */
  count: number;
  what: string;
  ways: Way[];
  /** The way that shows the same as before, or the only sensible one. Nothing when a person has to decide. */
  sure: number | null;
}
const leadOf = (s: string) => /^(?:[ \t]*>[ ]?)*[ \t]*/.exec(s)![0];
const good = (s: string) => /^[\s>]*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(s);
/** A line somebody meant to stand below the heading: dashes of any kind, `=` or `_`, with pipes or plus signs. */
const meant = (s: string) => /^[\s>|+:=_\-–—−]*$/.test(s) && /[-–—−=_]/.test(s) && /[|+]/.test(s);
const bars = (s: string) => s.replace(/\\./g, '').includes('|');

/** The stretch of lines that looks like a table around a line. */
export function stretch(l: Lines, line: number): [number, number] | null {
  const near = (i: number) => i >= 0 && i < l.count && !!l.text[i]!.slice(leadOf(l.text[i]!).length).trim();
  if (!near(line)) return null;
  let a = line,
    z = line;
  while (line - a < 5000 && near(a - 1)) a--;
  while (z - line < 50_000 && near(z + 1)) z++;
  while (a < z && !bars(l.text[a]!)) a++;
  // Words behind the last row may belong to it, so they stay for a person to decide.
  return bars(l.text[a]!) && z > a ? [a, z] : null;
}
/** Pipes inside code, links and formulas, which divide cells although nobody means them to. */
function hidden(s: string): string {
  const mask = (x: string) => x.replace(/\\\||\|/g, '\\|');
  return s
    .replace(/(`+)(?!`)(.+?)\1(?!`)/g, mask)
    .replace(/\[\[[^\]]*\]\]/g, mask)
    .replace(/\[[^\]|]*\|[^\]]*\]\([^)]*\)/g, mask)
    .replace(/\$[^$\s][^$]*\$/g, mask);
}
const joined = (lead: string, list: string[]) => `${lead}| ${list.join(' | ')} |`;

export function examine(l: Lines, a: number, z: number): Trouble[] {
  const out: Trouble[] = [],
    head = l.text[a]!,
    lead = leadOf(head);
  let n = cells(head).length;
  const tried = cells(hidden(head)).length;
  const second = l.text[a + 1] ?? '',
    own = good(second),
    count = own || meant(second) ? cells(second.replace(/\+/g, '|')).length : 0;
  if (tried !== n && (tried === count || !count)) {
    out.push({
      line: a,
      count: 1,
      what: 'A pipe inside code or a link divides the heading.',
      ways: [{ label: 'Write it as \\|', lines: [hidden(head)] }],
      sure: 0,
    });
    n = tried;
  }
  const line = (sides: Side[]) => print({ lead, sides, rows: [sides.map(() => '---')] })[1]!;
  let from = a + 2;
  if (!own || count !== n) {
    const old = own || meant(second) ? cells(second.replace(/\+/g, '|')).map((c) => c.text) : [];
    const sides = Array.from({ length: n }, (_, i): Side => {
      const s = old[i] ?? '';
      return s.startsWith(':') && s.endsWith(':') && s.length > 1
        ? 'centre'
        : s.startsWith(':')
          ? 'left'
          : s.endsWith(':')
            ? 'right'
            : '';
    });
    if (own || meant(second)) {
      const more = own && count > n;
      const ways: Way[] = [{ label: `Write it for ${n} columns`, lines: [line(sides)] }];
      out.push({
        line: a + 1,
        count: 1,
        what: own
          ? `The line below the heading has ${count} columns, the heading has ${n}.`
          : 'The line below the heading has other signs than dashes, colons and pipes.',
        ways,
        // More columns may also mean that the heading lost a cell.
        sure: more ? null : 0,
      });
    } else {
      from = a + 1;
      out.push({
        line: a + 1,
        count: 0,
        what: 'The line of dashes below the heading is missing, so this is not read as a table.',
        ways: [{ label: 'Add the line', lines: [line(sides)] }],
        sure: 0,
      });
    }
  }
  for (let i = from; i <= z && out.length < 2000; i++) {
    const s = l.text[i]!,
      k = cells(s).length;
    if (!bars(s) && n > 1) {
      const above = l.text[i - 1]!,
        list = cells(above).map((c) => c.text),
        words = s.slice(leadOf(s).length).trim();
      if (i > from && bars(above) && list.length) {
        const last = [...list.slice(0, -1), `${list.at(-1)!}<br>${words}`];
        out.push({
          line: i - 1,
          count: 2,
          what: 'A line without pipes follows this row. It may be the rest of a cell, or text behind the table.',
          ways: [
            { label: 'Put it into the last cell', lines: [joined(leadOf(above), last)] },
            { label: 'Set it apart as text', lines: [above, leadOf(s).trimEnd(), s] },
          ],
          sure: null,
        });
      }
      continue;
    }
    if (k === n) continue;
    if (k < n) {
      const list = [...cells(s).map((c) => c.text), ...Array<string>(n - k).fill('')];
      out.push({
        line: i,
        count: 1,
        what: `This row has ${k} of ${n} cells.`,
        ways: [{ label: 'Add empty cells at the end', lines: [joined(leadOf(s), list)] }],
        // It shows the same, but the missing one may have stood further to the left.
        sure: 0,
      });
      continue;
    }
    const mended = hidden(s);
    if (cells(mended).length === n) {
      out.push({
        line: i,
        count: 1,
        what: 'A pipe inside code or a link divides this row.',
        ways: [{ label: 'Write it as \\|', lines: [mended] }],
        sure: 0,
      });
      continue;
    }
    const list = cells(s).map((c) => c.text);
    const ways: Way[] = [
      {
        label: 'Join the last cells with \\|',
        lines: [joined(leadOf(s), [...list.slice(0, n - 1), list.slice(n - 1).join(' \\| ')])],
      },
    ];
    if (n > 1)
      ways.push({
        label: 'Join the first cells with \\|',
        lines: [joined(leadOf(s), [list.slice(0, k - n + 1).join(' \\| '), ...list.slice(k - n + 1)])],
      });
    out.push({
      line: i,
      count: 1,
      what: `This row has ${k} cells for ${n} columns. The ones behind are not shown.`,
      ways,
      sure: null,
    });
  }
  return out;
}
/** The lines after the chosen ways. A choice of nothing leaves the lines as they are. */
export function mended(l: Lines, a: number, z: number, list: Trouble[], choice: (number | null)[]): string[] {
  const out: string[] = [];
  let i = a;
  list.forEach((t, k) => {
    const way = choice[k] === null || choice[k] === undefined ? undefined : t.ways[choice[k]!];
    // Two troubles on one line: the later one starts from what the earlier left.
    if (!way || t.line < i) return;
    while (i < t.line) out.push(l.text[i++]!);
    out.push(...way.lines);
    i = t.line + t.count;
  });
  while (i <= z) out.push(l.text[i++]!);
  return out;
}
