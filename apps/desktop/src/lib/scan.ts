/** Order of scanned pages, names for receipts, and what the settings of a scanner mean. */
import type { FfError } from '@/bindings/FfError';
import type { OcrPage } from '@/bindings/OcrPage';
import type { OcrProfile } from '@/bindings/OcrProfile';
import type { Operation } from '@/bindings/Operation';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Point } from '@/bindings/Point';
import type { ScanLook } from '@/bindings/ScanLook';
import type { Scanner } from '@/bindings/Scanner';
import type { ScannerAbilities } from '@/bindings/ScannerAbilities';
import { papers } from './papers';

/** How a page is put in order. The scan itself never changes. */
export interface Edit {
  /** Clockwise degrees chosen by the person. */
  turn: number;
  upright: boolean;
  level: boolean;
  edges: boolean;
  holes: boolean;
  look: ScanLook;
  /** -100..100, or 0 for unchanged. */
  brightness?: number;
  contrast?: number;
  /** Four corners of the sheet, as fractions of the picture. */
  corners?: Point[];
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
  /** Somebody marked this page for another look. */
  flagged?: boolean;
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

const adjustValue = (v: number | undefined) => (Number.isFinite(v) ? Math.max(-100, Math.min(100, Math.round(v ?? 0))) : 0);
/** Four corners must form the same simple shape the worker accepts. */
export function quadValid(q: Point[]): boolean {
  if (q.length !== 4) return false;
  if (q.some((p) => !Number.isFinite(p.x) || !Number.isFinite(p.y) || p.x < 0 || p.x > 1 || p.y < 0 || p.y > 1)) return false;
  let area = 0;
  for (let i = 0; i < 4; i++) {
    const a = q[i]!,
      b = q[(i + 1) % 4]!,
      c = q[(i + 2) % 4]!;
    if ((b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x) <= 1e-5) return false;
    area += a.x * b.y - b.x * a.y;
  }
  return Math.abs(area) / 2 > 0.001;
}
/** The steps that turn a scan into the page a person sees. Empty when it stays as it is. */
export function steps(e: Edit): Operation[] {
  const turn = ((e.turn % 360) + 360) % 360;
  const corners = e.corners?.length === 4 && quadValid(e.corners) ? e.corners : null;
  const brightness = adjustValue(e.brightness),
    contrast = adjustValue(e.contrast);
  const s: Operation[] = [
    ...(corners ? [{ op: 'straighten-page', corners } satisfies Operation] : []),
    ...(e.upright ? [{ op: 'tidy-page', upright: true } satisfies Operation] : []),
    ...(turn ? [{ op: 'rotate', degrees: turn } satisfies Operation] : []),
    ...(e.level || e.edges || e.holes
      ? [{ op: 'tidy-page', level: e.level, edges: e.edges, holes: e.holes } satisfies Operation]
      : []),
    ...(brightness || contrast
      ? [
          {
            op: 'adjust',
            settings: { ...(brightness ? { brightness } : {}), ...(contrast ? { contrast } : {}) },
          } satisfies Operation,
        ]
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
const clampedSplit = (fraction: number) => (Number.isFinite(fraction) ? Math.min(0.95, Math.max(0.05, fraction)) : 0.5);
/** A boundary across a page, as a percentage from the left or top, kept clear of the edge. */
export const splitPercent = (fraction: number) => Math.round(clampedSplit(fraction) * 100);
/** Cuts a page at a chosen boundary. `across` runs the line from left to right instead of top to bottom. */
export function splitAt(fraction: number, rightFirst = false, across = false): Point[][] {
  const f = clampedSplit(fraction),
    part = (a: number, b: number): Point[] =>
      across
        ? [
            { x: 0, y: a },
            { x: 1, y: a },
            { x: 1, y: b },
            { x: 0, y: b },
          ]
        : [
            { x: a, y: 0 },
            { x: b, y: 0 },
            { x: b, y: 1 },
            { x: a, y: 1 },
          ],
    both = [part(0, f), part(f, 1)];
  return rightFirst ? both.reverse() : both;
}
/** The pages of an open book, left and right. */
export const halves = (rightFirst: boolean): Point[][] => splitAt(0.5, rightFirst);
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

/** Paper choices a scanner can be asked for. Sizes are in points on the wire and millimetres in the interface. */
export const scanPapers: { id: string; label: string }[] = [
  { id: '', label: 'Whole scan area' },
  { id: 'a4', label: 'A4' },
  { id: 'a3', label: 'A3' },
  { id: 'letter', label: 'US Letter' },
  { id: 'legal', label: 'US Legal' },
  { id: 'a5', label: 'A5' },
  { id: 'custom', label: 'Custom size' },
];
export interface SizeMm {
  width: number;
  height: number;
}
/** Largest sheet a scanner says it accepts, in millimetres, when it gives a size. */
export function maxSheet(can?: Pick<ScannerAbilities, 'width' | 'height'> | null): SizeMm | null {
  if (!can || !(can.width > 0) || !(can.height > 0)) return null;
  return {
    width: Math.floor(((can.width * 25.4) / 72) * 10) / 10,
    height: Math.floor(((can.height * 25.4) / 72) * 10) / 10,
  };
}
export function clampSheet(size: SizeMm, can?: Pick<ScannerAbilities, 'width' | 'height'> | null): SizeMm {
  const limit = maxSheet(can),
    width = Number.isFinite(size.width) && size.width > 0 ? size.width : 210,
    height = Number.isFinite(size.height) && size.height > 0 ? size.height : 297;
  return {
    width: Math.min(limit?.width ?? 1000, Math.max(10, Math.round(width * 10) / 10)),
    height: Math.min(limit?.height ?? 1000, Math.max(10, Math.round(height * 10) / 10)),
  };
}
/** Paper in points for the scan order; nothing means the scanner's whole area. */
export function scanPaper(
  paper: string,
  custom: SizeMm,
  can?: Pick<ScannerAbilities, 'width' | 'height'> | null,
): [number, number] | undefined {
  if (!paper) return undefined;
  if (paper === 'custom') {
    const s = clampSheet(custom, can);
    return [(s.width * 72) / 25.4, (s.height * 72) / 25.4];
  }
  const p = papers[paper];
  return p ? [p[0], p[1]] : undefined;
}

const models: Record<string, string> = {
  epson: 'Epson',
  epson2: 'Epson',
  epsonds: 'Epson',
  genesys: 'Genesys',
  pixma: 'Canon',
  canon: 'Canon',
  canon_dr: 'Canon',
  hp: 'HP',
  hpaio: 'HP',
  fujitsu: 'Fujitsu',
  brother: 'Brother',
  snapscan: 'SnapScan',
  mustek: 'Mustek',
  plustek: 'Plustek',
  test: 'Test',
};
/** How the scanner is connected, as far as its device address says. */
export function deviceTransport(id: string, name = ''): string {
  const t = `${id} ${name}`.toLowerCase();
  if (/usb/.test(t)) return 'USB';
  if (/scsi/.test(t)) return 'SCSI';
  if (/parallel|\blpt\b/.test(t)) return 'Parallel port';
  if (/net|airscan|escl/.test(t)) return 'Network';
  if (/^test\b|\btest:/.test(t)) return 'Test device';
  return 'Scanner';
}
/** Vendor and model in plain words, taken from the scanner's name and driver address. */
export function deviceModel(d: Scanner): string {
  const name = d.name.split(/\s+/).filter(Boolean).join(' '),
    backend = /^([a-z0-9_-]+):/i.exec(d.id)?.[1]?.toLowerCase(),
    brand = backend ? models[backend] : undefined,
    shown = name || d.id;
  return brand && !new RegExp(`(^|\\s)${brand}(\\s|$)`, 'i').test(shown) ? `${brand} ${shown}` : shown;
}
export function capabilitySummary(
  can: Pick<ScannerAbilities, 'sources' | 'modes' | 'resolutions' | 'width' | 'height'> | null,
): string {
  if (!can) return '';
  const out: string[] = [];
  if (can.sources.length) out.push(`Sources: ${can.sources.map(sourceName).join(', ')}`);
  if (can.modes.length) out.push(`Colour: ${can.modes.map(modeName).join(', ')}`);
  const res = can.resolutions.filter((r) => Number.isFinite(r) && r > 0);
  if (res.length === 1) out.push(`Resolution: ${res[0]} DPI`);
  else if (res.length === 2) out.push(`Resolution: ${res[0]} and ${res[1]} DPI`);
  else if (res.length > 2) out.push(`Resolution: ${res[0]}–${res[res.length - 1]} DPI (${res.length} choices)`);
  const max = maxSheet(can);
  if (max) out.push(`Largest sheet: ${Math.round(max.width)} × ${Math.round(max.height)} mm`);
  return out.join(' · ');
}
/** Plain words for scanner faults. */
export function scannerTrouble(e: Pick<FfError, 'code'> & { detail?: string }): { title: string; next: string } | null {
  if (e.code !== 'invalidRequest' && e.code !== 'io') return null;
  const d = (e.detail ?? '').toLowerCase();
  if (/busy|using the scanner/.test(d))
    return { title: 'The scanner is busy', next: 'Close other programs that use it, or wait until it is free, then try again.' };
  if (/disconnected|not connected|does not answer|stopped answering|i\/o/.test(d))
    return {
      title: 'The scanner does not answer',
      next: 'Check that it is switched on and its cable is firm, then test the connection again.',
    };
  if (/jam/.test(d))
    return { title: 'The paper is jammed', next: 'Clear the jam, put the paper back, then scan the remaining sheets.' };
  if (/cover/.test(d)) return { title: 'The cover is open', next: 'Close the scanner cover, then try again.' };
  if (/access|permission/.test(d))
    return {
      title: 'This account may not use the scanner',
      next: 'Ask for access to it, or add this account to its user group, then try again.',
    };
  if (/no paper|out of documents/.test(d))
    return { title: 'There is no paper in the feeder', next: 'Load paper in the feeder, then scan again.' };
  if (/delivered no page|no page/.test(d))
    return { title: 'The scanner delivered no page', next: 'Check that it is switched on and not busy, then try again.' };
  if (/ended early|stopped before/.test(d))
    return { title: 'The scan ended early', next: 'Check the last page, then scan the remaining sheets.' };
  const detail = e.detail?.trim();
  if (!detail) return null;
  return {
    title: detail.charAt(0).toUpperCase() + detail.slice(1),
    next: 'Check the scanner connection, then test the connection again.',
  };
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

/** How a scanned page needs a person's attention. */
export type Suspect = 'missing' | 'flagged' | 'empty';
export function suspectOf(s: { file: OpenedFile | null; blank: boolean; flagged?: boolean }): Suspect | null {
  if (!s.file) return 'missing';
  if (s.flagged) return 'flagged';
  if (s.blank) return 'empty';
  return null;
}
export const suspects = <T extends { file: OpenedFile | null; blank: boolean; flagged?: boolean }>(all: T[]): T[] =>
  all.filter((s) => suspectOf(s));
export const suspectWords: Record<Suspect, string> = {
  missing: 'This side is missing',
  flagged: 'Check this page',
  empty: 'Looks empty',
};

/** What kind of file a scan can become. Every choice has an operation behind it in the worker. */
export type OutputFormat = 'pdf' | 'searchable-pdf' | 'pdfa' | 'jpeg' | 'png' | 'webp' | 'txt' | 'docx' | 'csv' | 'xlsx';
export interface OutputChoice {
  id: OutputFormat;
  label: string;
  hint: string;
}
export const outputs: OutputChoice[] = [
  { id: 'pdf', label: 'PDF', hint: 'One document' },
  { id: 'searchable-pdf', label: 'Searchable PDF', hint: 'Recognised text you can search' },
  { id: 'pdfa', label: 'PDF/A-2b (checked)', hint: 'Archive copy, checked against PDF/A rules' },
  { id: 'jpeg', label: 'JPG pictures', hint: 'One picture for each page' },
  { id: 'png', label: 'PNG pictures', hint: 'Lossless, one picture for each page' },
  { id: 'webp', label: 'WebP pictures', hint: 'Small pictures, one for each page' },
  { id: 'txt', label: 'Text (OCR)', hint: 'Recognised words as plain text' },
  { id: 'docx', label: 'Word document (OCR)', hint: 'Editable words and pictures' },
  { id: 'csv', label: 'Tables as CSV (OCR)', hint: 'One file for each table found' },
  { id: 'xlsx', label: 'Tables as Excel (OCR)', hint: 'Tables in a spreadsheet' },
];
export const outputById = (id: OutputFormat): OutputChoice => outputs.find((o) => o.id === id) ?? outputs[0]!;
const outputExt: Record<OutputFormat, string> = {
  pdf: 'pdf',
  'searchable-pdf': 'pdf',
  pdfa: 'pdf',
  jpeg: 'jpg',
  png: 'png',
  webp: 'webp',
  txt: 'txt',
  docx: 'docx',
  csv: 'csv',
  xlsx: 'xlsx',
};
const isPicture = (f: OutputFormat): f is 'jpeg' | 'png' | 'webp' => f === 'jpeg' || f === 'png' || f === 'webp';
const stemOf = (n: string) => n.replace(/(.)\.[^.]{1,8}$/, '$1');
export interface Reading {
  languages: string[];
  profile?: OcrProfile;
}
const ocrStep = (reading?: Reading): Operation => ({
  op: 'ocr',
  languages: reading?.languages?.length ? reading.languages : ['eng'],
  ...(reading?.profile ? { profile: reading.profile } : {}),
  mode: 'missing',
});
const qualityOf = (f: OutputFormat) => (f === 'jpeg' ? 92 : f === 'webp' ? 90 : undefined);
const pictureOptions = (f: 'jpeg' | 'png' | 'webp') => {
  const q = qualityOf(f);
  return q === undefined ? {} : { quality: q };
};
const encodeStep = (f: 'jpeg' | 'png' | 'webp'): Operation => ({
  op: 'encode',
  format: f,
  ...pictureOptions(f),
});
const renderStep = (f: 'jpeg' | 'png' | 'webp', one = false): Operation => ({
  op: 'render-pages',
  pages: one ? '1' : 'all',
  dpi: 300,
  format: f,
  ...pictureOptions(f),
});
const converts = (format: OutputFormat, base: Operation[], reading?: Reading, one = false): Operation[] => {
  if (format === 'pdf') return base;
  if (format === 'searchable-pdf') return [...base, ocrStep(reading)];
  if (format === 'pdfa') return [...base, { op: 'archive-pdf' }];
  if (isPicture(format)) return base.length ? [...base, renderStep(format, one)] : [encodeStep(format)];
  const read = [...base, ocrStep(reading)];
  if (format === 'txt') return [...read, { op: 'pdf-to-text' }];
  if (format === 'docx') return [...read, { op: 'pdf-to-docx', look: 'flow' }];
  if (format === 'csv') return [...read, { op: 'pdf-to-csv', tables: {} }];
  return [...read, { op: 'pdf-to-xlsx', tables: {} }];
};
export interface OutputAsk {
  format: OutputFormat;
  pages: number;
  /** Each page becomes a file of its own, such as receipts. */
  apart?: boolean;
  /** Lay both sides of a card on one sheet. */
  card?: boolean;
  cardPaper?: 'a4' | 'letter';
  /** Names for the inputs, such as receipt names. */
  names?: string[];
  /** Source file names, so picture names can be shown before saving. */
  inputs?: string[];
  reading?: Reading;
}
export interface OutputPlan {
  steps: Operation[];
  pattern: string;
  combine: boolean;
  names: string[];
  /** The files this makes, or the first of several when `several` is true. */
  files: string[];
  count: number;
  several: boolean;
  format: OutputFormat;
  reads: boolean;
  archived: boolean;
}
export function outputPlan(ask: OutputAsk): OutputPlan {
  const format = ask.format,
    apart = !!ask.apart,
    card = !!ask.card && !apart,
    picture = isPicture(format),
    ext = outputExt[format],
    count = Math.max(0, ask.pages),
    names = apart ? (ask.names ?? []) : [],
    reads = format === 'searchable-pdf' || format === 'txt' || format === 'docx' || format === 'csv' || format === 'xlsx',
    archived = format === 'pdfa';
  const fixed = (e: string, suffix = '') => `${card ? 'ID card' : 'Scan'}${suffix}.${e}`;
  if (card) {
    const sheet = papers[ask.cardPaper ?? 'a4'] ?? papers.a4!;
    const base: Operation[] = [
      { op: 'assemble', items: Array.from({ length: count }, (_, input) => ({ input, pages: 'all', rotate: 0 })) },
      {
        op: 'print-sheets',
        setup: { paper: sheet, columns: 1, rows: 2, scale: 'actual', turn: false, margin: 36 },
      },
    ];
    const pattern = fixed(ext, format === 'searchable-pdf' ? '-searchable' : format === 'pdfa' ? '-archive' : '');
    const first = picture ? `ID card-page-001.${ext}` : pattern;
    return {
      steps: converts(format, base, ask.reading, true),
      pattern,
      combine: true,
      names: [],
      files: [first],
      count: 1,
      several: format === 'csv',
      format,
      reads,
      archived,
    };
  }
  if (picture) {
    const files = Array.from({ length: count }, (_, i) => {
      const own = apart ? plain(names[i] ?? '') : '';
      if (own) return `${own}.${ext}`;
      const input = ask.inputs?.[i];
      return input ? `${stemOf(input)}.${ext}` : `Scan ${i + 1}.${ext}`;
    });
    return {
      steps: [encodeStep(format)],
      pattern: `{stem}.{ext}`,
      combine: false,
      names,
      files,
      count,
      several: false,
      format,
      reads,
      archived,
    };
  }
  const items = apart
    ? [{ input: 0, pages: 'all', rotate: 0 }]
    : Array.from({ length: count }, (_, input) => ({ input, pages: 'all', rotate: 0 }));
  const pattern = apart
    ? `{stem}.{ext}`
    : fixed(ext, format === 'searchable-pdf' ? '-searchable' : format === 'pdfa' ? '-archive' : '');
  const files = apart ? Array.from({ length: count }, (_, i) => `${plain(names[i] ?? '') || `Scan ${i + 1}`}.${ext}`) : [pattern];
  return {
    steps: converts(format, [{ op: 'assemble', items }], ask.reading),
    pattern,
    combine: !apart,
    names,
    files,
    count: apart ? count : 1,
    several: format === 'csv',
    format,
    reads,
    archived,
  };
}
/** Files in a request can be turned into a reading, a PDF, a picture or a table. */
export function sourceType(name: string): 'pdf' | 'image' | null {
  if (/\.pdf$/i.test(name)) return 'pdf';
  if (/\.(jpe?g|png|webp|avif|tiff?|bmp|gif)$/i.test(name)) return 'image';
  return null;
}
export function alternates(source: 'pdf' | 'image', current: OutputFormat | null = null): OutputChoice[] {
  return outputs.filter((o) => o.id !== current && !(source === 'pdf' && o.id === 'pdf'));
}
export interface ConvertAsk {
  source: 'pdf' | 'image';
  format: OutputFormat;
  pages: number;
  inputs?: string[];
  reading?: Reading;
}
export function convertPlan(ask: ConvertAsk): OutputPlan {
  const { format, source } = ask,
    count = Math.max(0, ask.pages),
    ext = outputExt[format],
    reads = format === 'searchable-pdf' || format === 'txt' || format === 'docx' || format === 'csv' || format === 'xlsx',
    archived = format === 'pdfa';
  if (source === 'image') {
    if (isPicture(format)) {
      const files = Array.from({ length: count }, (_, i) => {
        const name = ask.inputs?.[i];
        return `${name ? stemOf(name) : `Scan ${i + 1}`}.${ext}`;
      });
      return {
        steps: [encodeStep(format)],
        pattern: `{stem}.{ext}`,
        combine: false,
        names: [],
        files,
        count,
        several: false,
        format,
        reads: false,
        archived: false,
      };
    }
    return outputPlan({ format, pages: count, inputs: ask.inputs, reading: ask.reading });
  }
  const patterns: Record<OutputFormat, string> = {
    pdf: '{stem}.pdf',
    'searchable-pdf': '{stem}-searchable.pdf',
    pdfa: '{stem}-archive.pdf',
    jpeg: '{stem}-{part}.jpg',
    png: '{stem}-{part}.png',
    webp: '{stem}-{part}.webp',
    txt: '{stem}.txt',
    docx: '{stem}.docx',
    csv: '{stem}.csv',
    xlsx: '{stem}.xlsx',
  };
  const steps: Operation[] =
    format === 'searchable-pdf'
      ? [ocrStep(ask.reading)]
      : format === 'pdfa'
        ? [{ op: 'archive-pdf' }]
        : isPicture(format)
          ? [renderStep(format)]
          : format === 'txt'
            ? [ocrStep(ask.reading), { op: 'pdf-to-text' }]
            : format === 'docx'
              ? [ocrStep(ask.reading), { op: 'pdf-to-docx', look: 'flow' }]
              : format === 'csv'
                ? [ocrStep(ask.reading), { op: 'pdf-to-csv', tables: {} }]
                : format === 'xlsx'
                  ? [ocrStep(ask.reading), { op: 'pdf-to-xlsx', tables: {} }]
                  : [{ op: 'assemble', items: [{ input: 0, pages: 'all', rotate: 0 }] }];
  const files = Array.from({ length: count }, (_, i) => {
    const stem = stemOf(ask.inputs?.[i] ?? `Scan ${i + 1}.pdf`);
    if (format === 'searchable-pdf') return `${stem}-searchable.pdf`;
    if (format === 'pdfa') return `${stem}-archive.pdf`;
    if (format === 'jpeg') return `${stem}-page-001.jpg`;
    if (format === 'png') return `${stem}-page-001.png`;
    if (format === 'webp') return `${stem}-page-001.webp`;
    if (format === 'txt') return `${stem}.txt`;
    if (format === 'docx') return `${stem}.docx`;
    if (format === 'csv') return `${stem}.csv`;
    if (format === 'xlsx') return `${stem}.xlsx`;
    return `${stem}.pdf`;
  });
  return {
    steps,
    pattern: patterns[format],
    combine: false,
    names: [],
    files,
    count,
    several: isPicture(format) || format === 'csv',
    format,
    reads,
    archived,
  };
}
export function nameSummary(names: string[], limit = 3): string {
  const clean = names.filter(Boolean);
  if (clean.length <= limit) return clean.join(', ');
  return `${clean.slice(0, limit).join(', ')} and ${clean.length - limit} more`;
}
export function createWords(apart: boolean, format: OutputFormat, count: number): string {
  const n = Math.max(0, count);
  if (format === 'pdf' || format === 'searchable-pdf' || format === 'pdfa') {
    const what = format === 'searchable-pdf' ? 'searchable PDF' : format === 'pdfa' ? 'PDF/A file' : 'PDF';
    if (format === 'pdfa') return apart && n > 1 ? `Create ${n} PDF/A files` : 'Create PDF/A';
    return apart && n > 1 ? `Create ${n} ${what}s` : `Create ${what}`;
  }
  if (isPicture(format)) {
    const label = format === 'jpeg' ? 'JPG' : format === 'png' ? 'PNG' : 'WebP';
    return `Save ${n} ${label} ${n === 1 ? 'picture' : 'pictures'}`;
  }
  const what =
    format === 'txt' ? 'text file' : format === 'docx' ? 'Word document' : format === 'csv' ? 'CSV file' : 'Excel workbook';
  return apart && n > 1 ? `Create ${n} ${what}s` : `Create ${what}`;
}

/** What people often scan, kept apart from the output format. */
export type BaseProfile = 'document' | 'card' | 'receipts' | 'photos' | 'book';
export const baseProfiles: Record<BaseProfile, string> = {
  document: 'Document',
  card: 'ID card, both sides',
  receipts: 'Receipts, a file for each',
  photos: 'Photos on the glass',
  book: 'Book, page after page',
};
export interface CleanSettings {
  upright: boolean;
  level: boolean;
  edges: boolean;
  holes: boolean;
  look: ScanLook;
  brightness: number;
  contrast: number;
}
export interface BookSettings {
  seconds: number | null;
  split: boolean;
  rightFirst: boolean;
  /** Where the split line lies, as a percentage from the left. */
  gutter: number;
}
export interface ScanProfile {
  name: string;
  base: BaseProfile;
  source: string;
  mode: string;
  resolution: number;
  paper: string;
  format: OutputFormat;
  cardPaper: 'a4' | 'letter';
  customWidth: number;
  customHeight: number;
  book: BookSettings;
  clean: CleanSettings;
}
export const profileKey = 'quirehut.scan.profiles.1';
export const PROFILE_LIMIT = 20;
export const profileName = (s: string) => plain(s).slice(0, 60).trim();
const bases = Object.keys(baseProfiles) as BaseProfile[];
const papersAllowed = ['', 'a4', 'a3', 'letter', 'legal', 'a5', 'custom'];
const looks: ScanLook[] = ['keep', 'colour', 'grey', 'black-white'];
const numOr = (v: unknown, fallback: number, min: number, max: number) =>
  typeof v === 'number' && Number.isFinite(v) ? Math.min(max, Math.max(min, Math.round(v))) : fallback;
const validProfile = (x: unknown): ScanProfile | null => {
  if (!x || typeof x !== 'object') return null;
  const o = x as Record<string, unknown>,
    name = typeof o.name === 'string' ? profileName(o.name) : '';
  if (!name || !bases.includes(o.base as BaseProfile)) return null;
  const format = (outputs.find((c) => c.id === o.format)?.id ?? null) as OutputFormat | null;
  if (!format) return null;
  const b = o.book && typeof o.book === 'object' ? (o.book as Record<string, unknown>) : ({} as Record<string, unknown>),
    c = o.clean && typeof o.clean === 'object' ? (o.clean as Record<string, unknown>) : ({} as Record<string, unknown>),
    seconds = b.seconds === null || b.seconds === undefined ? null : numOr(b.seconds, 8, 1, 120),
    paper = typeof o.paper === 'string' && papersAllowed.includes(o.paper) ? o.paper : 'a4',
    cardPaper = o.cardPaper === 'letter' ? 'letter' : 'a4',
    look = looks.includes(c.look as ScanLook) ? (c.look as ScanLook) : 'keep';
  return {
    name,
    base: o.base as BaseProfile,
    source: typeof o.source === 'string' ? o.source.slice(0, 160) : '',
    mode: typeof o.mode === 'string' ? o.mode.slice(0, 160) : '',
    resolution: numOr(o.resolution, 0, 0, 2400),
    paper,
    format,
    cardPaper,
    customWidth: numOr(o.customWidth, 210, 10, 1000),
    customHeight: numOr(o.customHeight, 297, 10, 1000),
    book: {
      seconds,
      split: b.split !== false,
      rightFirst: b.rightFirst === true,
      gutter: numOr(b.gutter, 50, 5, 95),
    },
    clean: {
      upright: c.upright !== false,
      level: c.level !== false,
      edges: c.edges !== false,
      holes: c.holes === true,
      look,
      brightness: numOr(c.brightness, 0, -100, 100),
      contrast: numOr(c.contrast, 0, -100, 100),
    },
  };
};
/** Reads saved profiles without trusting anything in storage. */
export function parseProfiles(raw: string | null): ScanProfile[] {
  if (!raw) return [];
  let json: unknown;
  try {
    json = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(json)) return [];
  const out: ScanProfile[] = [],
    seen = new Set<string>();
  for (const entry of json.slice(0, 200)) {
    const p = validProfile(entry);
    if (!p || seen.has(p.name.toLowerCase())) continue;
    seen.add(p.name.toLowerCase());
    out.push(p);
    if (out.length >= PROFILE_LIMIT) break;
  }
  return out;
}
export function profileList(list: ScanProfile[]): string {
  return JSON.stringify(list.slice(0, PROFILE_LIMIT));
}
