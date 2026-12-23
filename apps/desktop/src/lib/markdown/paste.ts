/** Tables from and to the clipboard. Every value stays what it was: nothing becomes a number, a date or a formula. */
import { MOST_COLUMNS, cells, print, type Table } from './table';

export type Divider = '\t' | ',' | ';' | '|';
export interface Pasted {
  rows: string[][];
  divider: Divider;
  /** A quote was opened and never closed, so the rows may be cut wrongly. */
  open: boolean;
  /** There were more rows than can be taken. */
  cut: boolean;
}
const MOST = 50_000;

/** Values divided by one sign. Quotes keep signs, line breaks and doubled quotes inside of a value. */
export function values(text: string, divider: Divider): Pasted {
  const rows: string[][] = [];
  let row: string[] = [],
    own = '',
    quoted = false,
    i = 0;
  const cell = () => {
    row.push(own);
    own = '';
  };
  const line = () => {
    cell();
    rows.push(row);
    row = [];
  };
  while (i < text.length && rows.length < MOST) {
    const c = text[i]!;
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        own += '"';
        i++;
      } else if (c === '"') quoted = false;
      else own += c;
    } else if (c === '"' && !own) quoted = true;
    else if (c === divider) cell();
    else if (c === '\n' || c === '\r') {
      if (c === '\r' && text[i + 1] === '\n') i++;
      line();
    } else own += c;
    i++;
  }
  if (own || row.length) line();
  return { rows, divider, open: quoted, cut: i < text.length };
}
/** Whether a text is a table in Markdown. */
export function markdown(text: string): string[][] | null {
  const lines = text.trim().split(/\r\n|\n|\r/);
  if (lines.length < 2 || !/^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(lines[1]!) || !lines[1]!.includes('|')) return null;
  return lines.filter((_, i) => i !== 1).map((l) => cells(l).map((c) => c.text));
}
const pairs: [string, string][] = [
  ['(', ')'],
  ['[', ']'],
  ['{', '}'],
];
/** Whether rows with equally many values look like a table and not like sentences or code. */
function steady(rows: string[][], d: Divider): boolean {
  const n = rows[0]!.length,
    share = (f: (r: string[]) => boolean) => rows.filter(f).length / rows.length,
    closed = share((r) => !r[n - 1]!.trim()) === 1,
    opened = share((r) => !r[0]!.trim()) === 1;
  // Lines of code start with tabs, and one tab in a line of code is only its room.
  if (d === '\t') return !(opened && (n === 2 || share((r) => r.slice(0, -1).every((c) => !c.trim())) === 1));
  // Words in a sentence have commas too, so one line is only a table when tabs divide it.
  if (rows.length < 2 || (closed && !(d === '|' && opened))) return false;
  // Two lines with one comma each are far more often sentences or code.
  if (d === ',' && n === 2 && rows.length < 3) return false;
  // A bracket that is open where a value ends: the sign stood inside of a call or a list.
  const cut = (r: string[]) => r.some((c) => pairs.some(([a, z]) => c.split(a).length !== c.split(z).length));
  const code = (r: string[]) =>
    cut(r) || /[;{]\s*$/.test(r[n - 1]!) || /[=:]=|=>|&&|\|\||^\s*(const|let|var|return|import)\s/.test(r.join(d));
  if (share(code) >= 0.5) return false;
  if (d !== ',') return true;
  const counts = rows.flat().map((c) => c.trim().split(/\s+/).length),
    words = counts.reduce((a, b) => a + b, 0) / counts.length;
  // A comma with a space behind it divides parts of a sentence.
  const spaced = share((r) => r.slice(1).every((c) => /^\s/.test(c))) >= 0.5;
  return words <= (spaced ? 2 : 8);
}
/** The sign that divides a text best, or nothing when it does not look like a table. */
export function guess(text: string): Divider | null {
  if (text.length > 8 << 20) return null;
  let best: Divider | null = null,
    most = 0;
  for (const d of ['\t', ';', ',', '|'] as const) {
    const { rows, open } = values(text.slice(0, 200_000), d);
    const full = text.length > 200_000 ? rows.slice(0, -1) : rows;
    if (open && text.length <= 200_000) continue;
    const n = full[0]?.length ?? 0;
    if (n < 2 || !full.every((r) => r.length === n)) continue;
    if (!steady(full, d)) continue;
    const score = n + (d === '\t' ? 1000 : 0);
    if (score > most) [best, most] = [d, score];
  }
  return best;
}

/** A value as the words of a cell: it is read back as exactly these letters. */
export function toCell(value: string): string {
  let s = value.replace(/\\(?=[!-/:-@[-`{-~])/g, '\\\\').replace(/\|/g, '\\|');
  const twice = (c: string) => s.split(c).length > 2;
  if (twice('*')) s = s.replace(/\*/g, '\\*');
  s = s.replace(/_/g, (c, at: number) => (/\w/.test(s[at - 1] ?? ' ') && /\w/.test(s[at + 1] ?? ' ') ? c : '\\_'));
  if (twice('`')) s = s.replace(/`/g, '\\`');
  if (twice('$')) s = s.replace(/\$/g, '\\$');
  if (twice('~~') || twice('==')) s = s.replace(/([~=])\1/g, '\\$1$1');
  s = s.replace(/\[(?=[^\]]*\])/g, '\\[').replace(/<(?=[a-zA-Z/!?])/g, '\\<');
  s = s.replace(/&(?=#?\w+;)/g, '\\&');
  return s.trim().replace(/\r\n|\n|\r/g, '<br>');
}
/** The letters a cell shows, without its marks for line breaks and signs. */
export const fromCell = (s: string): string => s.replace(/<br\s*\/?>/gi, '\n').replace(/\\([!-/:-@[-`{-~])/g, '$1');

export function toTable(rows: string[][], lead = '', plain = true): Table {
  const n = Math.min(MOST_COLUMNS, Math.max(1, ...rows.slice(0, 1000).map((r) => r.length)));
  const own = rows.map((r) => Array.from({ length: n }, (_, c) => (plain ? toCell(r[c] ?? '') : (r[c] ?? ''))));
  if (own.length === 1) own.unshift(Array<string>(n).fill(''));
  return { from: 0, to: 0, lead, sides: Array<''>(n).fill(''), rows: own };
}
export const lines = (t: Table, br: string): string => print(t).join(br);

/** Rows for other programs. A value with signs that divide is put in quotes. */
export function divided(rows: string[][], divider: '\t' | ','): string {
  const one = (s: string) => {
    const v = fromCell(s);
    return /["\r\n]/.test(v) || v.includes(divider) || /^\s|\s$/.test(v) ? `"${v.replace(/"/g, '""')}"` : v;
  };
  return rows.map((r) => r.map(one).join(divider)).join('\n');
}
const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
/** Words of a cell as HTML. Only the plainest marks are carried over; anything else stays as it is written. */
function rich(s: string): string {
  const kept: string[] = [];
  const keep = (h: string) => `\u0001${kept.push(h) - 1}\u0001`;
  let t = s
    .replace(/`([^`]+)`/g, (_, c: string) => keep(`<code>${esc(c)}</code>`))
    .replace(/<br\s*\/?>/gi, () => keep('<br>'))
    .replace(/\\([!-/:-@[-`{-~])/g, (_, c: string) => keep(esc(c)))
    .replace(/\[([^\]]+)\]\(([^()\s]+)\)/g, (_, w: string, to: string) => keep(`<a href="${esc(to)}">${esc(w)}</a>`));
  t = esc(t)
    .replace(/\*\*(\S(?:.*?\S)?)\*\*/g, '<strong>$1</strong>')
    .replace(/\*(\S(?:.*?\S)?)\*/g, '<em>$1</em>');
  // What was kept may hold something kept earlier.
  for (let i = 0; i < 3; i++) t = t.replace(/\u0001(\d+)\u0001/g, (_, n: string) => kept[Number(n)] ?? '');
  return t;
}
/** The table as written HTML, which can hold what Markdown can't, such as joined cells. */
export function html(t: Table): string[] {
  const look = (c: number) => (t.sides[c] ? ` align="${t.sides[c] === 'centre' ? 'center' : t.sides[c]}"` : '');
  const row = (r: string[], tag: string) => [
    '    <tr>',
    ...r.map((x, c) => `      <${tag}${look(c)}>${rich(x)}</${tag}>`),
    '    </tr>',
  ];
  const [head = [], ...rest] = t.rows;
  return [
    '<table>',
    '  <thead>',
    ...row(head, 'th'),
    '  </thead>',
    '  <tbody>',
    ...rest.flatMap((r) => row(r, 'td')),
    '  </tbody>',
    '</table>',
  ].map((x) => t.lead + x);
}
