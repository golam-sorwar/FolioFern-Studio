/** Tables in the source: finding the one around the caret, changing it, and writing it again. */
import type { MdChange } from '@/bindings/MdChange';
import { put, type Lines } from './text';

export type Side = '' | 'left' | 'centre' | 'right';
export interface Table {
  /** Lines of the document it stands on. */
  from: number;
  to: number;
  /** Signs of quotes and room before each line. */
  lead: string;
  sides: Side[];
  /** The heading first. Every row has as many cells as there are columns. */
  rows: string[][];
}
const MOST_ROWS = 50_000;
export const MOST_COLUMNS = 500;

/** Cells of a line with where their words stand. A pipe divides unless a backslash stands before it, also in code. */
export function cells(line: string): { text: string; start: number; end: number }[] {
  const out: { text: string; start: number; end: number }[] = [];
  let from = 0,
    i = 0;
  const lead = /^[\s>]*/.exec(line)![0].length;
  if (line[lead] === '|') from = i = lead + 1;
  else from = i = lead;
  const add = (end: number) => {
    const raw = line.slice(from, end),
      text = raw.trim(),
      start = text ? from + raw.indexOf(text[0]!) : from + Math.min(1, raw.length);
    out.push({ text, start, end: start + text.length });
  };
  for (; i < line.length; i++) {
    if (line[i] === '\\') i++;
    else if (line[i] === '|') {
      add(i);
      from = i + 1;
    }
  }
  if (line.slice(from).trim()) add(line.length);
  return out;
}
const divider = (line: string) => /^[\s>]*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(line) && line.includes('-');
const side = (s: string): Side => {
  const a = s.startsWith(':'),
    z = s.endsWith(':');
  return a && z ? 'centre' : a ? 'left' : z ? 'right' : '';
};
const leadOf = (line: string) => /^(?:[ \t]*>[ ]?)*[ \t]*/.exec(line)![0];
const rowLike = (line: string | undefined, lead: string) =>
  line !== undefined &&
  line.startsWith(lead.trimEnd()) &&
  !!line.slice(lead.length).trim() &&
  !/^\s*(#{1,6}\s|```|~~~)/.test(line);

/** The table a line is part of. */
export function around(l: Lines, line: number): Table | null {
  const lead = leadOf(l.text[line] ?? '');
  let head = -1;
  for (let i = line; i >= 0 && line - i < MOST_ROWS && rowLike(l.text[i], lead); i--)
    if (i > 0 && divider(l.text[i]!) && l.text[i - 1]!.trim() && leadOf(l.text[i - 1]!).trimEnd() === lead.trimEnd()) {
      const count = cells(l.text[i]!).length;
      if (cells(l.text[i - 1]!).length === count && (count > 1 || l.text[i]!.includes('|'))) head = i - 1;
      break;
    }
  if (head < 0 && divider(l.text[line + 1] ?? '') && cells(l.text[line]!).length === cells(l.text[line + 1]!).length) head = line;
  if (head < 0) return null;
  let to = head + 1;
  while (to + 1 < l.count && to - head < MOST_ROWS && rowLike(l.text[to + 1], lead)) to++;
  if (line > to) return null;
  const sides = cells(l.text[head + 1]!).map((c) => side(c.text));
  if (sides.length > MOST_COLUMNS) return null;
  const rows: string[][] = [];
  for (let i = head; i <= to; i++) {
    if (i === head + 1) continue;
    const own = cells(l.text[i]!).map((c) => c.text);
    // Cells beyond the last column are not shown, but they are not thrown away silently either: see `repair`.
    while (own.length < sides.length) own.push('');
    rows.push(own);
  }
  return { from: head, to, lead: leadOf(l.text[head]!), sides, rows };
}
/** Whether some row has other cells than there are columns, so that writing the table anew would lose or shift something. */
export const uneven = (l: Lines, t: Table): boolean => {
  for (let i = t.from; i <= t.to; i++) if (i !== t.from + 1 && cells(l.text[i]!).length > t.sides.length) return true;
  return false;
};

/** Letters that take the room of two, so that columns stand in line in a font of one width. */
export function columns(s: string): number {
  let n = 0;
  for (const c of s) {
    const p = c.codePointAt(0)!;
    if (/\p{Mn}|\p{Me}|\p{Cf}/u.test(c)) continue;
    n +=
      (p >= 0x1100 && p <= 0x115f) ||
      (p >= 0x2e80 && p <= 0xa4cf) ||
      (p >= 0xac00 && p <= 0xd7a3) ||
      (p >= 0xf900 && p <= 0xfaff) ||
      (p >= 0xfe30 && p <= 0xfe6f) ||
      (p >= 0xff00 && p <= 0xff60) ||
      (p >= 0x1f300 && p <= 0x1faff) ||
      (p >= 0x20000 && p <= 0x3fffd)
        ? 2
        : 1;
  }
  return n;
}
/** Lines of a table. `wide` puts the columns in line, which is left out for very wide cells. */
export function print(t: Pick<Table, 'lead' | 'sides' | 'rows'>, wide = true): string[] {
  const most = t.sides.map((_, c) => Math.max(3, ...sample(t.rows, c)));
  const line = wide && most.reduce((a, b) => a + b, 0) < 400;
  const pad = (s: string, c: number) => {
    const room = line ? Math.max(0, most[c]! - columns(s)) : 0;
    if (t.sides[c] === 'right') return ' '.repeat(room) + s;
    if (t.sides[c] === 'centre') return ' '.repeat(room >> 1) + s + ' '.repeat(room - (room >> 1));
    return s + ' '.repeat(room);
  };
  const dash = (s: Side, c: number) => {
    const n = line ? most[c]! : 3;
    return (
      (s === 'left' || s === 'centre' ? ':' : '-') +
      '-'.repeat(Math.max(1, n - 2)) +
      (s === 'right' || s === 'centre' ? ':' : '-')
    );
  };
  const row = (r: string[]) => `${t.lead}| ${r.map((x, c) => (c < t.sides.length ? pad(x, c) : x)).join(' | ')} |`;
  const [head = [], ...rest] = t.rows;
  return [row(head), `${t.lead}| ${t.sides.map(dash).join(' | ')} |`, ...rest.map(row)];
}
function sample(rows: string[][], c: number): number[] {
  let n = 0;
  for (const r of rows) n = Math.max(n, columns(r[c] ?? ''));
  return [n];
}

/** Row and column of a place. Row 0 is the heading; the line below it counts to the heading. */
export function where(l: Lines, t: Table, offset: number): { row: number; column: number } {
  const [line, at] = l.place(offset);
  const row = Math.max(0, line - t.from - (line > t.from ? 1 : 0));
  const list = cells(l.text[line]!);
  let column = list.findIndex((c, i) => at <= c.end || (list[i + 1] ? at < list[i + 1]!.start - 1 : true));
  if (column < 0) column = 0;
  return { row, column: Math.min(column, t.sides.length - 1) };
}
/** Where the words of a cell stand once a table is written as `lines` from an offset on. */
function cellAt(lines: string[], start: number, br: string, row: number, column: number): [number, number] {
  const n = row === 0 ? 0 : row + 1;
  let at = start;
  for (let i = 0; i < n; i++) at += lines[i]!.length + br.length;
  const c = cells(lines[n] ?? '')[column];
  // An empty cell of a printed line stands behind its first space.
  const blank = c && !c.text;
  return c ? [at + c.start, at + (blank ? c.start : c.end)] : [at, at];
}
/** Writes a table in place of the one that was there, with a cell selected. */
export function write(l: Lines, old: Table, now: Pick<Table, 'lead' | 'sides' | 'rows'>, row: number, column: number): MdChange {
  const lines = print(now),
    br = l.ends[old.from] || '\n',
    start = l.start(old.from),
    end = l.start(old.to) + l.text[old.to]!.length;
  const [a, z] = cellAt(lines, start, br, Math.min(row, now.rows.length - 1), Math.min(column, now.sides.length - 1));
  return put(start, end, lines.join(br), a, z);
}
/** The next cell, or the one before. A new row comes after the last cell. */
export function step(l: Lines, offset: number, by: 1 | -1): MdChange | { start: number; end: number } | null {
  const t = around(l, l.line(offset));
  if (!t) return null;
  const { row, column } = where(l, t, offset),
    n = t.sides.length;
  const next = row * n + column + by;
  if (next < 0) return null;
  const [r, c] = [Math.floor(next / n), next % n];
  if (r >= t.rows.length) {
    if (uneven(l, t)) return null;
    return write(l, t, { ...t, rows: [...t.rows, Array<string>(n).fill('')] }, r, 0);
  }
  const line = t.from + (r === 0 ? 0 : r + 1),
    cell = cells(l.text[line]!)[c],
    s = l.start(line);
  if (!cell) return write(l, t, t, r, c);
  return { start: s + cell.start, end: s + cell.end };
}
/** Enter: the row below, a new one behind the last, and the end of the table from an empty last row. */
export function row(l: Lines, start: number, end: number): MdChange | { start: number; end: number } | null {
  const [line, at] = l.place(start),
    t = line === l.line(end) && l.text[line]!.includes('|') ? around(l, line) : null;
  // Before the heading there is still room for words above the table.
  if (!t || (line === t.from && at <= t.lead.length && start === end)) return null;
  const from = l.start(line),
    text = l.text[line]!,
    br = l.ends[t.from] || '\n';
  if (line === t.to && line > t.from + 1 && cells(text).every((c) => !c.text)) {
    // Words right below a table would become a row of it.
    const lead = /^(?:[ \t]*>[ ]?)*/.exec(t.lead)![0],
      before = lead.trimEnd() + br + lead;
    return put(from, from + text.length, before);
  }
  const column = at >= text.trimEnd().length ? 0 : where(l, t, start).column,
    below = Math.max(line, t.from + 1) + 1;
  if (below <= t.to) {
    const cell = cells(l.text[below]!)[column],
      s = l.start(below);
    return cell
      ? { start: s + cell.start, end: s + cell.end }
      : { start: s + l.text[below]!.length, end: s + l.text[below]!.length };
  }
  const last = l.start(t.to) + l.text[t.to]!.length;
  return put(last, last, `${br}${t.lead}|${'  |'.repeat(t.sides.length)}`, last + br.length + t.lead.length + 2 + 3 * column);
}
/** Shift and Enter: a new line inside of the cell. */
export function lineBreak(l: Lines, start: number, end: number): MdChange | null {
  const line = l.line(start),
    t = line === l.line(end) && l.text[line]!.includes('|') ? around(l, line) : null;
  return t && line !== t.from + 1 ? put(start, end, '<br>') : null;
}

export type Act =
  | 'format'
  | 'row-above'
  | 'row-below'
  | 'row-copy'
  | 'row-up'
  | 'row-down'
  | 'row-delete'
  | 'column-left'
  | 'column-right'
  | 'column-copy'
  | 'column-back'
  | 'column-on'
  | 'column-delete'
  | 'align-none'
  | 'align-left'
  | 'align-centre'
  | 'align-right'
  | 'sort-up'
  | 'sort-down'
  | 'heading-down'
  | 'heading-up';
/** Changes the table around the caret. Gives nothing when that makes no sense there, or says why it can't be done. */
export function act(l: Lines, offset: number, what: Act, language = 'en'): MdChange | string {
  const t = around(l, l.line(offset));
  if (!t) return 'Put the cursor into a table first.';
  if (uneven(l, t)) return 'Some rows have more cells than there are columns. Repair the table first, so that nothing is lost.';
  let { row, column } = where(l, t, offset);
  const rows = t.rows.map((r) => [...r]),
    sides = [...t.sides];
  const blank = () => Array<string>(sides.length).fill('');
  const swapColumns = (a: number, b: number) => {
    [sides[a], sides[b]] = [sides[b]!, sides[a]!];
    for (const r of rows) [r[a], r[b]] = [r[b]!, r[a]!];
  };
  switch (what) {
    case 'format':
      break;
    case 'row-above':
      if (!row) return 'A row can’t stand above the heading.';
      rows.splice(row, 0, blank());
      break;
    case 'row-below':
      rows.splice(++row, 0, blank());
      break;
    case 'row-copy':
      rows.splice(row + 1, 0, [...rows[row]!]);
      row++;
      break;
    case 'row-up':
    case 'row-down': {
      const to = row + (what === 'row-up' ? -1 : 1);
      if (!row || !to || to >= rows.length) return 'This row can’t move further. The heading stays on top.';
      [rows[row], rows[to]] = [rows[to]!, rows[row]!];
      row = to;
      break;
    }
    case 'row-delete':
      if (!row) return 'A table needs its heading. Delete the table, or make the first row the heading.';
      rows.splice(row, 1);
      row = Math.min(row, rows.length - 1);
      break;
    case 'column-left':
    case 'column-right':
      if (sides.length >= MOST_COLUMNS) return `A table can have ${MOST_COLUMNS} columns here.`;
      if (what === 'column-right') column++;
      sides.splice(column, 0, '');
      for (const r of rows) r.splice(column, 0, '');
      break;
    case 'column-copy':
      if (sides.length >= MOST_COLUMNS) return `A table can have ${MOST_COLUMNS} columns here.`;
      sides.splice(column + 1, 0, sides[column]!);
      for (const r of rows) r.splice(column + 1, 0, r[column]!);
      column++;
      break;
    case 'column-back':
    case 'column-on': {
      const to = column + (what === 'column-back' ? -1 : 1);
      if (to < 0 || to >= sides.length) return 'This column can’t move further.';
      swapColumns(column, to);
      column = to;
      break;
    }
    case 'column-delete':
      if (sides.length === 1) return 'This is the only column.';
      sides.splice(column, 1);
      for (const r of rows) r.splice(column, 1);
      column = Math.min(column, sides.length - 1);
      break;
    case 'align-none':
    case 'align-left':
    case 'align-centre':
    case 'align-right':
      sides[column] = what === 'align-none' ? '' : (what.slice(6) as Side);
      break;
    case 'sort-up':
    case 'sort-down': {
      const [head, ...rest] = rows;
      const sorted = sort(rest, column, what === 'sort-up' ? 1 : -1, language);
      rows.splice(0, rows.length, head!, ...sorted);
      row = Math.min(1, rows.length - 1);
      break;
    }
    case 'heading-down':
      rows.unshift(blank());
      row++;
      break;
    case 'heading-up':
      if (rows.length < 2) return 'There is no row that could become the heading.';
      if (rows[0]!.some(Boolean)) return 'The heading has words. Clear it first, so that nothing is lost.';
      rows.shift();
      row = 0;
      break;
  }
  return write(l, t, { ...t, rows, sides }, row, column);
}
/** The number a cell shows, when all of it is one. */
export function amount(s: string): number | null {
  const plain = s.replace(/[*_`~]/g, '').trim();
  const m =
    /^[(]?[-+−]?\s*[$€£¥₹]?\s*[-+−]?(\d{1,3}(?:([,. '’\u00a0\u202f])\d{3})+|\d+)(?:([.,])(\d+))?\s*(?:%|[$€£¥₹]|[A-Z]{3})?[)]?$/.exec(
      plain,
    );
  if (!m) return null;
  // One mark before three digits may be either: 1,234 or 1.234.
  if (m[2] && m[2] === m[3]) return null;
  const n = Number(m[1]!.replace(/\D/g, '') + (m[4] ? `.${m[4]}` : ''));
  return /[-−(]/.test(plain.slice(0, 3)) ? -n : n;
}
/** Whole rows in the order of one column. Numbers are compared as numbers when every filled cell is one. */
export function sort(rows: string[][], column: number, by: 1 | -1, language: string): string[][] {
  const words = rows.map((r) => r[column] ?? ''),
    filled = words.filter(Boolean),
    counts = filled.map(amount);
  const numeric = filled.length > 0 && counts.every((n) => n !== null);
  const names = new Intl.Collator(language, { numeric: true, sensitivity: 'base' });
  const list = rows.map((r, i) => ({ r, i, w: words[i]!, n: numeric ? amount(words[i]!) : null }));
  // Empty cells come last in both directions, and equal ones keep their order.
  list.sort((a, b) => {
    if (!a.w || !b.w) return a.w ? -1 : b.w ? 1 : a.i - b.i;
    return (numeric ? a.n! - b.n! : names.compare(a.w, b.w)) * by || a.i - b.i;
  });
  return list.map((x) => x.r);
}
/** Puts values into the cells from a place on, as a spreadsheet does. Missing rows and columns are added. */
export function fill(l: Lines, offset: number, values: string[][]): MdChange | string {
  const t = around(l, l.line(offset));
  if (!t) return 'Put the cursor into a table first.';
  if (uneven(l, t)) return 'Some rows have more cells than there are columns. Repair the table first, so that nothing is lost.';
  const { row, column } = where(l, t, offset),
    n = Math.max(t.sides.length, column + Math.max(...values.map((v) => v.length)));
  if (n > MOST_COLUMNS) return `A table can have ${MOST_COLUMNS} columns here.`;
  const sides = [...t.sides, ...Array<Side>(n - t.sides.length).fill('')];
  const rows = Array.from({ length: Math.max(t.rows.length, row + values.length) }, (_, r) =>
    Array.from({ length: n }, (_, c) => values[r - row]?.[c - column] ?? t.rows[r]?.[c] ?? ''),
  );
  return write(l, t, { ...t, rows, sides }, row, column);
}
