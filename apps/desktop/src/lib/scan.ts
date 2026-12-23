/** Order of scanned pages, names for receipts, and what the settings of a scanner mean. */
import type { OcrPage } from '@/bindings/OcrPage';
import type { Operation } from '@/bindings/Operation';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Point } from '@/bindings/Point';
import type { ScanLook } from '@/bindings/ScanLook';
import type { Scanner } from '@/bindings/Scanner';

/** How a page is put in order. The scan itself never changes. */
export interface Edit {
  /** Clockwise degrees chosen by the person. */
  turn: number;
  upright: boolean;
  level: boolean;
  edges: boolean;
  holes: boolean;
  look: ScanLook;
}
export const untouched = (): Edit => ({ turn: 0, upright: false, level: false, edges: false, holes: false, look: 'keep' });
export interface Sheet {
  id: number;
  /** The page as the scanner gave it. A side that is known to be missing has none. */
  file: OpenedFile | null;
  blank: boolean;
  edit: Edit;
  /** The page after its edit. */
  clean: OpenedFile | null;
  notes: string[];
  /** An earlier scan of the same page. */
  earlier: OpenedFile | null;
  /** The page this one was cut from. */
  whole: Sheet | null;
}
export const shown = (s: Sheet) => s.clean ?? s.file;

export const fromFeeder = (source: string) => /feed|adf|duplex/i.test(source);
export const bothSides = (source: string) => /duplex|both/i.test(source);
/**
 * Puts the backs of a pile between its fronts. A pile that is turned over as a whole comes out last sheet first.
 * `without` names the sheets whose back is missing, counted from 0, and `gap` fills their place.
 */
export function interleave<T>(fronts: T[], backs: T[], reversed = true, without: number[] = [], gap?: () => T): T[] {
  const b = reversed ? [...backs].reverse() : [...backs],
    out: T[] = [];
  fronts.forEach((f, i) => {
    out.push(f);
    const back = without.includes(i) ? undefined : b.shift();
    if (back !== undefined) out.push(back);
    else if (gap) out.push(gap());
  });
  return out.concat(b);
}

/** A pile scanned on one side, whose backs may follow. Its pages lie together, fronts before backs. */
export interface Pile {
  from: number;
  count: number;
  backs: number;
  /** The scan ended before the paper did. */
  broken: boolean;
}
/** What is known about the pile after more pages arrived. After a jam, the remaining sheets belong to the same pile. */
export function grown(old: Pile | null, from: number, got: number, broken: boolean, oneSided: boolean): Pile | null {
  if (!got) return old;
  if (!oneSided) return null;
  const goesOn = old?.broken && !old.backs && old.from + old.count === from;
  return goesOn ? { ...old, count: old.count + got, broken } : { from, count: got, backs: 0, broken };
}
/** The numbers of the first backs in the order in which a pile delivers them. */
export const arriving = (sheets: number, reversed: boolean): number[] =>
  Array.from({ length: Math.min(3, sheets) }, (_, i) => 2 * (reversed ? sheets - i : i + 1));
/** Some backs have arrived, but not all. */
export const waiting = (p: Pile | null) => !!p && p.backs > 0 && p.backs < p.count;

/** The steps that turn a scan into the page a person sees. Empty when it stays as it is. */
export function steps(e: Edit): Operation[] {
  const turn = ((e.turn % 360) + 360) % 360;
  const s: Operation[] = [
    ...(e.upright ? [{ op: 'tidy-page', upright: true } satisfies Operation] : []),
    ...(turn ? [{ op: 'rotate', degrees: turn } satisfies Operation] : []),
    ...(e.level || e.edges || e.holes
      ? [{ op: 'tidy-page', level: e.level, edges: e.edges, holes: e.holes } satisfies Operation]
      : []),
    ...(e.look === 'keep' ? [] : [{ op: 'clean-page', look: e.look } satisfies Operation]),
  ];
  return s.length ? [...s, { op: 'encode', format: 'png' }] : [];
}
/** Cuts one part out of a scan and straightens it. */
export const cutting = (corners: Point[]): Operation[] => [
  { op: 'straighten-page', corners },
  { op: 'encode', format: 'png' },
];
/** The pages of an open book, left and right. */
export const halves = (rightFirst: boolean): Point[][] => {
  const half = (l: number, r: number): Point[] => [
      { x: l, y: 0 },
      { x: r, y: 0 },
      { x: r, y: 1 },
      { x: l, y: 1 },
    ],
    both = [half(0, 0.5), half(0.5, 1)];
  return rightFirst ? both.reverse() : both;
};
export const size = (q: Point[]) =>
  Math.abs(q.reduce((n, a, i) => n + a.x * q[(i + 1) % q.length]!.y - a.y * q[(i + 1) % q.length]!.x, 0)) / 2;

/** Words that drivers use, in the words of this application. */
export function sourceName(s: string): string {
  if (/duplex|both/i.test(s)) return 'Feeder, both sides';
  if (/back/i.test(s) && fromFeeder(s)) return 'Feeder, back sides';
  if (/feed|adf/i.test(s)) return 'Feeder';
  if (/flat|platen|glass/i.test(s)) return 'Glass';
  return s;
}
export function modeName(s: string): string {
  if (/^colou?r/i.test(s)) return 'Colour';
  if (/^gr[ae]y/i.test(s)) return 'Greyscale';
  if (/lineart|binary|black/i.test(s)) return 'Black and white';
  return s;
}
/** The resolution that suits text: 300, or the nearest one there is. */
export const usual = (all: number[]) => all.reduce((a, b) => (Math.abs(b - 300) < Math.abs(a - 300) ? b : a), all[0] ?? 0);
/** The lowest resolution at which things on the glass can still be recognised. */
export const quick = (all: number[]) => all.find((r) => r >= 75) ?? all.at(-1) ?? 0;
/** The same scanner after it was unplugged and connected again. Its address can change, its name does not. */
export function same(all: Scanner[], was: Scanner | undefined): Scanner | undefined {
  const named = all.filter((d) => d.name === was?.name);
  return all.find((d) => d.id === was?.id) ?? (named.length === 1 ? named[0] : undefined);
}

const months = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];
/** A date that can be read in only one way, as 2026-12-31. */
export function dateIn(text: string): string | null {
  const real = (y: number, m: number, d: number) => {
    const t = new Date(Date.UTC(y, m - 1, d));
    if (y < 1990 || y > 2099 || t.getUTCMonth() !== m - 1 || t.getUTCDate() !== d) return null;
    return `${y}-${String(m).padStart(2, '0')}-${String(d).padStart(2, '0')}`;
  };
  let m = /(?<!\d)(\d{4})([-/.])(\d{1,2})\2(\d{1,2})(?!\d)/.exec(text);
  if (m) return real(Number(m[1]), Number(m[3]), Number(m[4]));
  m = /(?<!\d)(\d{1,2})([-/.])(\d{1,2})\2(\d{4})(?!\d)/.exec(text);
  if (m) {
    const [a, b, y] = [Number(m[1]), Number(m[3]), Number(m[4])];
    // Dots are only used with the day first. Otherwise 03/04 is a different day in different countries.
    if (m[2] === '.' || a > 12 || a === b) return real(y, b, a);
    return b > 12 ? real(y, a, b) : null;
  }
  const word = `(${months.join('|')})[a-z]*\\.?`;
  m = new RegExp(`(?<!\\d)(\\d{1,2})\\.?[ -]${word},?[ -](\\d{4})(?!\\d)`, 'i').exec(text);
  if (m) return real(Number(m[3]), months.indexOf(m[2]!.toLowerCase()) + 1, Number(m[1]));
  m = new RegExp(`\\b${word} (\\d{1,2}),? (\\d{4})(?!\\d)`, 'i').exec(text);
  return m ? real(Number(m[3]), months.indexOf(m[1]!.toLowerCase()) + 1, Number(m[2])) : null;
}
/** The lines of a recognised page. */
export function lines(p: Pick<OcrPage, 'words'>): string[] {
  const out: string[] = [];
  let line = NaN,
    block = NaN;
  for (const w of p.words) {
    if (w.line !== line || w.block !== block) out.push('');
    [line, block] = [w.line, w.block];
    out[out.length - 1] += w.text + (w.space ? ' ' : '');
  }
  return out.map((l) => l.trim()).filter(Boolean);
}
/** Letters that no file system refuses. */
export const plain = (s: string) =>
  s
    .replace(/[<>:"/\\|?*\p{Cc}{}]/gu, ' ')
    .replace(/\s+/g, ' ')
    .trim()
    .replace(/[. ]+$/, '');
/** A name for a receipt from its date and the first line with a name in it. Nothing is guessed: without them, null. */
export function receiptName(text: string[]): string | null {
  const date = text.map(dateIn).find(Boolean),
    shop = text
      .slice(0, 6)
      .map(plain)
      .find((l) => (l.match(/\p{L}/gu)?.length ?? 0) >= 3 && (l.match(/\d/g)?.length ?? 0) < 3 && !dateIn(l));
  return [date, shop?.slice(0, 40).trim()].filter(Boolean).join(' ') || null;
}
/** Every name once, ignoring case as most computers do. */
export function apart(names: string[]): string[] {
  const used = new Set<string>();
  return names.map((n) => {
    let own = n;
    for (let i = 2; used.has(own.toLowerCase()); i++) own = `${n} (${i})`;
    used.add(own.toLowerCase());
    return own;
  });
}
export const today = (d = new Date()) =>
  `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
