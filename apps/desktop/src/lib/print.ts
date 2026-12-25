/** Usual ways of printing, what a printer can do, and page pictures for the system dialog. */
import type { Operation } from '@/bindings/Operation';
import type { PrintLayout } from '@/bindings/PrintLayout';
import type { PrintOptions } from '@/bindings/PrintOptions';
import type { PrintQuality } from '@/bindings/PrintQuality';
import type { PrintScale } from '@/bindings/PrintScale';
import type { PrintSide } from '@/bindings/PrintSide';
import type { PrinterDetails } from '@/bindings/PrinterDetails';
import type { PrinterPaper } from '@/bindings/PrinterPaper';
import type { SavedPrint } from '@/bindings/SavedPrint';
import { draw, windowDo } from './bridge';
import { paint } from './tiles';
import { stem } from './format';
import { papers } from './tools';

/** Sheets a person can choose, in points. */
export const sheetSizes: Record<string, [number, number]> = {
  a4: papers.a4!,
  a3: papers.a3!,
  a5: papers.a5!,
  letter: papers.letter!,
  legal: papers.legal!,
  photo: [288, 432],
};
export const sheetNames: Record<string, string> = {
  a4: 'A4',
  a3: 'A3',
  a5: 'A5',
  letter: 'US Letter',
  legal: 'US Legal',
  photo: 'Photo 10 × 15 cm (4 × 6 in)',
};
export type Size = readonly [number, number];
/** The same paper, whichever way round. Printers round sizes, so a millimetre more or less doesn't matter. */
const alike = (a: Size, b: Size) => {
  const [p, q] = [[...a].sort((x, y) => x - y), [...b].sort((x, y) => x - y)];
  return Math.abs(p[0]! - q[0]!) < 3 && Math.abs(p[1]! - q[1]!) < 3;
};
export const sizeKey = (size: Size | undefined) =>
  size ? Object.entries(sheetSizes).find(([, s]) => alike(s, size))?.[0] : undefined;
/** What the printer calls a paper of this size. Paper without a white edge is only taken when asked for. */
export function paperFor(all: PrinterPaper[], size: Size | undefined, borderless: boolean): PrinterPaper | undefined {
  if (!size) return undefined;
  return all.find((p) => p.borderless === borderless && alike([p.width, p.height], size));
}
/** The widest white edge of a paper, in points. */
export const whiteEdge = (p: PrinterPaper | undefined) => (p?.margins ? Math.max(...p.margins) : 0);
export function standing(d: PrinterDetails): string {
  const state = { ready: 'Ready', printing: 'Printing', stopped: 'Stopped', unknown: 'State unknown' }[d.state];
  return [d.accepts ? state : `${state}, takes no new documents`, ...d.notes].join(' · ');
}

/** Page words such as odd, even, current and selected, with zero-based current and selected pages. */
export interface PageWhere {
  current?: number;
  selected?: Iterable<number>;
}
/** Parses 1-3, 5, odd, even, current or selected for printing; null when invalid. */
export function pageList(text: string, count: number, where: PageWhere = {}): number[] | null {
  const t = text.trim().toLowerCase(),
    out: number[] = [],
    all = () => Array.from({ length: Math.max(0, count) }, (_, i) => i);
  if (!t || t === 'all') return all();
  for (const raw of t.split(',')) {
    const part = raw.trim();
    if (!part) return null;
    if (part === 'all') {
      out.push(...all());
      continue;
    }
    if (part === 'odd') {
      out.push(...all().filter((i) => i % 2 === 0));
      continue;
    }
    if (part === 'even') {
      out.push(...all().filter((i) => i % 2 === 1));
      continue;
    }
    if (part === 'last') {
      if (count < 1) return null;
      out.push(count - 1);
      continue;
    }
    if (part === 'current') {
      const c = where.current;
      if (c === undefined || !Number.isInteger(c) || c < 0 || c >= count) return null;
      out.push(c);
      continue;
    }
    if (part === 'selected') {
      const s = [...(where.selected ?? [])];
      if (!s.length || s.some((p) => !Number.isInteger(p) || p < 0 || p >= count)) return null;
      out.push(...s.sort((a, b) => a - b));
      continue;
    }
    const m = /^(\d+)\s*(?:-\s*(\d+)\s*)?$/.exec(part);
    if (!m) return null;
    const a = Number(m[1]),
      b = Number(m[2] ?? m[1]);
    if (a < 1 || b > count || b < a) return null;
    for (let i = a; i <= b; i++) out.push(i - 1);
  }
  return [...new Set(out)];
}
/** Compact zero-based page numbers such as 1-3, 5, keeping their order. */
export function pagesText(pages: Iterable<number>): string {
  const list = [...pages],
    out: string[] = [];
  for (let i = 0; i < list.length;) {
    let j = i;
    while (j + 1 < list.length && list[j + 1] === list[j]! + 1) j++;
    out.push(i === j ? `${list[i]! + 1}` : `${list[i]! + 1}-${list[j]! + 1}`);
    i = j + 1;
  }
  return out.join(', ');
}

export type Orientation = 'auto' | 'portrait' | 'landscape';
/** The paper size and turn flag for an explicit or automatic orientation. */
export function orientedPaper(paper: Size | undefined, orientation: Orientation): { paper: Size | undefined; turn: boolean } {
  if (orientation === 'auto') return { paper, turn: true };
  if (!paper) return { paper: undefined, turn: false };
  const short = Math.min(paper[0], paper[1]),
    long = Math.max(paper[0], paper[1]);
  return { paper: orientation === 'portrait' ? [short, long] : [long, short], turn: false };
}

/** Collate copies into whole documents when more than one copy is printed. */
export function collateOption(copies: number, collate: boolean): boolean | undefined {
  return copies > 1 ? collate : undefined;
}
export interface PrintChoice {
  paper?: string;
  tray?: string;
  grey?: boolean;
  quality?: PrintQuality;
  collate?: boolean;
  copies?: number;
  cancel?: boolean;
}
export interface PrintOptionsWithCollate extends PrintOptions {
  collate?: boolean;
  cancel?: boolean;
}
/** The options sent with a direct print, including collation where it matters. */
export function printOptions(o: PrintChoice): PrintOptionsWithCollate {
  const out: PrintOptionsWithCollate = {
    paper: o.paper,
    tray: o.tray,
    grey: !!o.grey,
    quality: o.quality ?? 'normal',
  };
  if (o.cancel) out.cancel = true;
  const collate = o.collate === undefined ? undefined : collateOption(o.copies ?? 2, o.collate);
  if (collate !== undefined) out.collate = collate;
  return out;
}

/** Ready-made photo grids on 10 × 15 cm paper. */
export interface PhotoLayout {
  id: string;
  name: string;
  columns: number;
  rows: number;
  margin: number;
}
export const photoLayouts: readonly PhotoLayout[] = [
  { id: 'photo-2', name: 'Two photos on a sheet', columns: 2, rows: 1, margin: 0 },
  { id: 'photo-4', name: 'Four photos on a sheet', columns: 2, rows: 2, margin: 0 },
  { id: 'photo-6', name: 'Six photos on a sheet', columns: 3, rows: 2, margin: 0 },
];
export const photoPrints = (gap: number): SavedPrint[] =>
  photoLayouts.map((p) => ({
    name: p.name,
    setup: {
      paper: sheetSizes.photo,
      columns: p.columns,
      rows: p.rows,
      margin: p.margin,
      gap,
      scale: 'fit',
    },
    sides: 'one',
    options: { quality: 'high' },
  }));

/** How the sheets of a non-duplex printer should be turned, by hand-reload habits. */
export interface HandTurning {
  flip: boolean;
  reverse: boolean;
}
export type HandStage = 'front' | 'back';
export type PassState = 'idle' | 'sending' | 'sent' | 'failed' | 'uncertain';
export interface HandPasses {
  front: PassState;
  back: PassState;
}
/** Sheets and sides of a manual duplex run; an odd last side leaves a blank back. */
export function handPlan(sides: number): { fronts: number; backs: number; blankBack: boolean } {
  const n = Math.max(0, Math.floor(sides));
  return { fronts: Math.ceil(n / 2), backs: Math.ceil(n / 2), blankBack: n % 2 === 1 };
}
/** Only enough pages for a two-sheet test: four sides' worth of pages. */
export function calibrationPages(pages: readonly number[], each = 1, sheets = 2): number[] {
  return pages.slice(0, Math.max(0, Math.floor(each)) * Math.max(1, Math.floor(sheets)) * 2);
}
/** The pass and pile turning after a manual duplex attempt. A failed attempt is uncertain until checked. */
export function handAfterAttempt(stage: HandStage, current: HandPasses, ok: boolean): HandPasses {
  return { ...current, [stage]: ok ? 'sent' : 'uncertain' };
}

/**
 * Printing the backs on a printer that prints one side. The sheets lie in the output with the printed side down or up,
 * and the printer draws from the top of its tray and prints the upper or the lower side of what lies there.
 */
export function byHand(out: 'down' | 'up', prints: 'top' | 'under'): HandTurning {
  // Without turning the pile over, its last sheet lies on top and is drawn first.
  const asItLies = (out === 'down') === (prints === 'top');
  return { flip: !asItLies, reverse: asItLies };
}

/** Settings kept for one printer, including how its manual duplex was calibrated. */
export interface PrinterProfile {
  out: 'down' | 'up';
  prints: 'top' | 'under';
  calibrated: boolean;
  borderless: boolean;
  tray: string;
  quality: PrintQuality;
  collate: boolean;
  orientation: Orientation;
}
export const defaultProfile: PrinterProfile = {
  out: 'down',
  prints: 'top',
  calibrated: false,
  borderless: false,
  tray: '',
  quality: 'normal',
  collate: true,
  orientation: 'auto',
};
/** A printer's name and what it says it can take, so old settings do not follow paper changes. */
export function printerIdentity(name: string, details?: Pick<PrinterDetails, 'papers' | 'trays'> | null): string {
  if (!details) return name;
  const caps = [
    ...details.papers.map((p) => `p:${p.id}:${Math.round(p.width)}x${Math.round(p.height)}:${p.borderless ? 1 : 0}`).sort(),
    ...details.trays.map((t) => `t:${t.id}`).sort(),
  ].join('|');
  return caps ? `${name}::${caps}` : name;
}
export const profileStorageKey = (identity: string) => `quirehut.print.profile.${encodeURIComponent(identity)}`;
/** Reads stored settings defensively: anything odd is left at its default. */
export function readProfile(raw: string | null | undefined): Partial<PrinterProfile> | null {
  if (!raw) return null;
  try {
    const value = JSON.parse(raw) as unknown;
    if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
    const r = value as Record<string, unknown>,
      out: Partial<PrinterProfile> = {};
    if (r.out === 'down' || r.out === 'up') out.out = r.out;
    if (r.prints === 'top' || r.prints === 'under') out.prints = r.prints;
    if (typeof r.calibrated === 'boolean') out.calibrated = r.calibrated;
    if (typeof r.borderless === 'boolean') out.borderless = r.borderless;
    if (typeof r.tray === 'string' && r.tray.length <= 200 && !/[\r\n]/.test(r.tray)) out.tray = r.tray;
    if (r.quality === 'draft' || r.quality === 'normal' || r.quality === 'high') out.quality = r.quality;
    if (typeof r.collate === 'boolean') out.collate = r.collate;
    if (r.orientation === 'auto' || r.orientation === 'portrait' || r.orientation === 'landscape')
      out.orientation = r.orientation;
    return out;
  } catch {
    return null;
  }
}
export function loadProfile(
  storage: Pick<Storage, 'getItem'> | null | undefined,
  identity: string,
): Partial<PrinterProfile> | null {
  try {
    return readProfile(storage?.getItem(profileStorageKey(identity)));
  } catch {
    return null;
  }
}
export function saveProfile(
  storage: Pick<Storage, 'setItem'> | null | undefined,
  identity: string,
  profile: PrinterProfile,
): void {
  try {
    storage?.setItem(profileStorageKey(identity), JSON.stringify(profile));
  } catch {
    // Storage may be full or unavailable; printing still works.
  }
}

/** Ready-made ways of printing. `home` is the paper used in the person's country. */
export const usualPrints = (home: 'a4' | 'letter', gap: number): SavedPrint[] => [
  {
    name: 'Draft',
    setup: { paper: sheetSizes[home], grey: true, scale: 'shrink' },
    sides: 'long-edge',
    options: { grey: true, quality: 'draft' },
  },
  { name: 'Invoice', setup: { paper: sheetSizes[home], scale: 'shrink' }, sides: 'one', options: {} },
  { name: 'Booklet', setup: { layout: 'booklet', paper: sheetSizes[home], scale: 'fit' }, sides: 'short-edge', options: {} },
  {
    name: 'Two pages on a sheet',
    setup: { paper: sheetSizes[home], columns: 2, rows: 1, gap, scale: 'fit' },
    sides: 'one',
    options: {},
  },
  {
    name: 'Poster of four sheets',
    setup: { layout: 'poster', paper: sheetSizes[home], columns: 2, rows: 2, gap, scale: 'fit', cutMarks: true },
    sides: 'one',
    options: {},
  },
  {
    name: 'Photo without a white edge',
    setup: { paper: sheetSizes.photo, scale: 'fill' },
    sides: 'one',
    options: { quality: 'high' },
  },
];

/** Paper matches and nearby choices when the exact paper is not listed. */
export interface MediaMatch {
  exact: PrinterPaper | undefined;
  substitutes: PrinterPaper[];
}
export function mediaMatch(all: PrinterPaper[], size: Size | undefined, borderless: boolean): MediaMatch {
  const exact = paperFor(all, size, borderless);
  if (!size) return { exact, substitutes: [] };
  const [w, h] = size,
    landscape = w > h,
    score = (p: PrinterPaper) =>
      Math.abs(p.width - w) +
      Math.abs(p.height - h) +
      (p.borderless === borderless ? 0 : 1000) +
      (p.width > p.height === landscape ? 0 : 25);
  const substitutes = all
    .filter((p) => p.id !== exact?.id)
    .sort((a, b) => score(a) - score(b))
    .slice(0, 8);
  return { exact, substitutes };
}

/** One side of a laid-out print file, with its size and clipped pages. */
export interface PlanSide {
  size: [number, number];
  clipped: number[];
}
export interface PrintPlanPage {
  width: number;
  height: number;
}
export interface PrintPlanInput {
  pages: readonly number[];
  sizes: readonly PrintPlanPage[];
  layout: PrintLayout;
  paper?: Size;
  scale: PrintScale;
  percent?: number;
  margin?: number;
  columns?: number;
  rows?: number;
  gap?: number;
  turn?: boolean;
  side?: PrintSide;
  reverse?: boolean;
  duplex?: boolean;
}
export interface PrintPlan {
  pages: number;
  sides: number;
  outputSides: number;
  sheets: number;
  outputSizes: [number, number][];
  clipped: number[];
  blankBack: boolean;
  cells: number;
  /** Room for one page, after margins and gaps, in points. */
  cell?: [number, number];
}
const clippedNote = (plan: PrintPlan): string | null => {
  if (!plan.clipped.length) return null;
  const shown = plan.clipped.slice(0, 6).join(', ');
  const more = plan.clipped.length > 6 ? ' and more' : '';
  return `${plan.clipped.length === 1 ? 'Page' : 'Pages'} ${shown}${more} ${plan.clipped.length === 1 ? 'is' : 'are'} cut off on the paper.`;
};
export const clippingNote = clippedNote;
/** Works out the sheets, sides and clipped pages of a print without making a file. */
export function printPlan(input: PrintPlanInput): PrintPlan {
  const margin = Math.max(0, Number.isFinite(input.margin) ? (input.margin ?? 0) : 0),
    gap = Math.max(0, Number.isFinite(input.gap) ? (input.gap ?? 0) : 0),
    cols = Math.min(20, Math.max(1, Math.floor(input.columns ?? 1))),
    rows = Math.min(20, Math.max(1, Math.floor(input.rows ?? 1))),
    each = cols * rows,
    percent = Math.min(1000, Math.max(1, input.percent ?? 100)),
    chosen = input.pages
      .map((index) => ({ page: index + 1, size: input.sizes[index] }))
      .filter((p): p is { page: number; size: PrintPlanPage } => !!p.size);
  if (!chosen.length) {
    return {
      pages: 0,
      sides: 0,
      outputSides: 0,
      sheets: 0,
      outputSizes: [],
      clipped: [],
      blankBack: false,
      cells: each,
    };
  }
  const scaled = (rw: number, rh: number, pw: number, ph: number): { k: number; clipped: boolean } => {
    const fit = Math.min(rw / pw, rh / ph);
    switch (input.scale) {
      case 'fit':
        return { k: fit, clipped: false };
      case 'fill': {
        const k = Math.max(rw / pw, rh / ph);
        return { k, clipped: pw * k > rw + 0.05 || ph * k > rh + 0.05 };
      }
      case 'shrink':
        return { k: fit > 0.999 ? 1 : fit, clipped: false };
      case 'actual':
        return { k: 1, clipped: pw > rw + 0.05 || ph > rh + 0.05 };
      case 'custom': {
        const k = percent / 100;
        return { k, clipped: pw * k > rw + 0.05 || ph * k > rh + 0.05 };
      }
    }
  };
  const sides: PlanSide[] = [];
  let cell: [number, number] | undefined;
  if (input.layout === 'sheets') {
    for (let start = 0; start < chosen.length; start += each) {
      const chunk = chosen.slice(start, start + each),
        first = chunk[0]!.size;
      let [w, h] = input.paper ? [input.paper[0], input.paper[1]] : [first.width, first.height];
      const room = (ww: number, hh: number) => ({
        rw: (ww - margin * 2 - gap * (cols - 1)) / cols,
        rh: (hh - margin * 2 - gap * (rows - 1)) / rows,
      });
      if (input.turn !== false) {
        const a = room(w, h),
          b = room(h, w),
          share = (r: { rw: number; rh: number }) => Math.min(r.rw / first.width, r.rh / first.height);
        if (share(b) > share(a) * 1.001) [w, h] = [h, w];
      }
      const { rw, rh } = room(w, h),
        clipped: number[] = [];
      if (!cell && rw > 0 && rh > 0) cell = [rw, rh];
      if (rw >= 5 && rh >= 5)
        for (const p of chunk) if (scaled(rw, rh, p.size.width, p.size.height).clipped) clipped.push(p.page);
      sides.push({ size: [w, h], clipped });
    }
  } else if (input.layout === 'booklet') {
    const n = chosen.length,
      t = Math.ceil(n / 4) * 4,
      p = input.paper ?? [chosen[0]!.size.width * 2, chosen[0]!.size.height],
      w = Math.max(p[0], p[1]),
      h = Math.min(p[0], p[1]),
      rw = w / 2 - margin - gap / 2,
      rh = h - margin * 2;
    if (rw > 0 && rh > 0) cell = [rw, rh];
    for (let s = 0; s < t / 2; s++) {
      const pair = s % 2 === 0 ? [t - 1 - s, s] : [s, t - 1 - s],
        clipped: number[] = [];
      for (const i of pair) {
        const item = i < n ? chosen[i] : undefined;
        if (item && rw >= 5 && rh >= 5 && scaled(rw, rh, item.size.width, item.size.height).clipped) clipped.push(item.page);
      }
      sides.push({ size: [w, h], clipped });
    }
  } else {
    for (const item of chosen) {
      let [w, h] = input.paper ? [input.paper[0], input.paper[1]] : [item.size.width, item.size.height];
      const whole = (ww: number, hh: number) => ({
        tw: cols * (ww - margin * 2) - (cols - 1) * gap,
        th: rows * (hh - margin * 2) - (rows - 1) * gap,
      });
      if (input.turn !== false) {
        const a = whole(w, h),
          b = whole(h, w),
          share = (r: { tw: number; th: number }) => Math.min(r.tw / item.size.width, r.th / item.size.height);
        if (share(b) > share(a) * 1.001) [w, h] = [h, w];
      }
      const { tw, th } = whole(w, h),
        cw = w - margin * 2,
        ch = h - margin * 2;
      if (!cell && cw > 0 && ch > 0) cell = [cw, ch];
      let clipped = false;
      if (cw >= 5 && ch >= 5 && gap * 2 <= Math.min(cw, ch)) {
        if (input.scale === 'shrink') clipped = false;
        else clipped = scaled(tw, th, item.size.width, item.size.height).clipped;
      }
      const list: number[] = clipped ? [item.page] : [];
      for (let i = 0; i < each; i++) sides.push({ size: [w, h], clipped: list });
    }
  }
  const total = sides.length,
    side = input.side ?? 'both',
    blankBack = side !== 'both' && total % 2 === 1;
  let output = sides;
  if (side !== 'both') {
    const padded =
      total % 2 === 1 && sides.length ? [...sides, { size: sides[sides.length - 1]!.size, clipped: [] }] : [...sides];
    output = padded.filter((_, i) => i % 2 === (side === 'back' ? 1 : 0));
  }
  if (input.reverse) output = [...output].reverse();
  const clipped = [...new Set(sides.flatMap((s) => s.clipped))].sort((a, b) => a - b),
    duplex = input.duplex ?? true;
  const sheets = side === 'both' ? (duplex ? Math.ceil(total / 2) : total) : output.length;
  return {
    pages: chosen.length,
    sides: total,
    outputSides: output.length,
    sheets,
    outputSizes: output.map((s) => s.size),
    clipped,
    blankBack,
    cells: each,
    cell,
  };
}

export type PageAnchor =
  'centre' | 'top-left' | 'top' | 'top-right' | 'left' | 'right' | 'bottom-left' | 'bottom' | 'bottom-right';
export const pageAnchors: readonly { id: PageAnchor; name: string }[] = [
  { id: 'centre', name: 'Centre' },
  { id: 'top-left', name: 'Top left' },
  { id: 'top', name: 'Top' },
  { id: 'top-right', name: 'Top right' },
  { id: 'left', name: 'Left' },
  { id: 'right', name: 'Right' },
  { id: 'bottom-left', name: 'Bottom left' },
  { id: 'bottom', name: 'Bottom' },
  { id: 'bottom-right', name: 'Bottom right' },
];
/** Margins that move an actual-size page to an anchor inside its cell; the engine centres what is left. */
export function anchorMargins(
  page: PrintPlanPage,
  cell: readonly [number, number],
  anchor: PageAnchor,
  scale = 1,
): { left: number; top: number; right: number; bottom: number } | null {
  if (anchor === 'centre' || !Number.isFinite(scale) || scale <= 0) return null;
  if (![page.width, page.height, cell[0], cell[1]].every((v) => Number.isFinite(v) && v > 0)) return null;
  const w = page.width * scale,
    h = page.height * scale,
    sx = cell[0] - w,
    sy = cell[1] - h;
  if (sx < -0.5 || sy < -0.5) return null;
  const [x, y] = [Math.max(0, sx), Math.max(0, sy)];
  const left = anchor.includes('right') ? x : 0,
    right = anchor.includes('left') ? x : 0,
    top = anchor.includes('bottom') ? y : 0,
    bottom = anchor.includes('top') ? y : 0;
  const round = (v: number) => Math.round(Math.min(7200, v) * 100) / 100;
  const out = { left: round(left), top: round(top), right: round(right), bottom: round(bottom) };
  return Object.values(out).some((v) => v > 0) ? out : null;
}
/** Adds asymmetric margins before laying out pages so an actual-size page sits at the chosen anchor. */
export function anchorOperations(
  pages: readonly number[],
  sizes: readonly PrintPlanPage[],
  cell: readonly [number, number],
  anchor: PageAnchor,
  scale = 1,
): Operation[] {
  const out: Operation[] = [];
  for (const index of new Set(pages)) {
    const size = sizes[index],
      margins = size ? anchorMargins(size, cell, anchor, scale) : null;
    if (margins)
      out.push({
        op: 'add-margins',
        pages: String(index + 1),
        ...margins,
        alternate: false,
        keepPaper: false,
      });
  }
  return out;
}

/** A bounding box of several areas on one page. */
export interface PageArea {
  x: number;
  y: number;
  w: number;
  h: number;
}
export function boundingArea(areas: readonly PageArea[]): PageArea | null {
  const valid = areas.filter((a) => [a.x, a.y, a.w, a.h].every(Number.isFinite) && a.w > 0 && a.h > 0);
  if (!valid.length) return null;
  const x = Math.min(...valid.map((a) => a.x)),
    y = Math.min(...valid.map((a) => a.y)),
    r = Math.max(...valid.map((a) => a.x + a.w)),
    b = Math.max(...valid.map((a) => a.y + a.h));
  return { x, y, w: r - x, h: b - y };
}
/** Margins that crop a page to an area, in points from each edge. */
export function areaCrop(
  area: PageArea,
  width: number,
  height: number,
): { left: number; top: number; right: number; bottom: number } | null {
  if (![width, height, area.x, area.y, area.w, area.h].every(Number.isFinite) || width <= 0 || height <= 0) return null;
  const x = Math.max(0, Math.min(width, area.x)),
    y = Math.max(0, Math.min(height, area.y)),
    r = Math.min(width, Math.max(0, area.x + area.w)),
    b = Math.min(height, Math.max(0, area.y + area.h));
  if (r - x < 3 || b - y < 3) return null;
  const round = (v: number) => Math.round(v * 100) / 100;
  return { left: round(x), top: round(y), right: round(width - r), bottom: round(height - b) };
}
/** Border operations drawn after laying out the sheets. */
export function borderOperations(
  sizes: readonly (readonly [number, number])[],
  options: { inset?: number; colour?: string; width?: number } = {},
): Operation[] {
  const inset = Math.max(0, Number.isFinite(options.inset) ? (options.inset ?? 12) : 12),
    colour = options.colour ?? '#222222',
    width = Math.min(200, Math.max(0.1, options.width ?? 0.5));
  return sizes.map(([w, h], page): Operation => {
    const x = Math.min(inset, Math.max(0, w / 2 - 1)),
      y = Math.min(inset, Math.max(0, h / 2 - 1));
    return {
      op: 'add-shape',
      page,
      kind: 'rectangle',
      points: [
        { x, y },
        { x: Math.max(x + 1, w - x), y: Math.max(y + 1, h - y) },
      ],
      stroke: colour,
      width,
      breaks: [],
      opacity: 1,
    };
  });
}

/** Tiles that cover a page picture for the system dialog. */
export interface TileSpan {
  x: number;
  y: number;
  w: number;
  h: number;
}
export const PRINT_DPI = 200;
export const PRINT_TILE = 2048;
export function imageScale(page: { width: number; height: number }): number {
  return Math.min(PRINT_DPI / 72, 4096 / Math.max(1, page.width, page.height));
}
export function tileSpans(width: number, height: number, tile = PRINT_TILE): TileSpan[] {
  const spans: TileSpan[] = [],
    cols = Math.max(1, Math.ceil(width / tile)),
    rows = Math.max(1, Math.ceil(height / tile));
  for (let r = 0; r < rows; r++)
    for (let c = 0; c < cols; c++) {
      const x = c * tile,
        y = r * tile,
        w = Math.min(tile, width - x),
        h = Math.min(tile, height - y);
      if (w > 0 && h > 0) spans.push({ x, y, w, h });
    }
  return spans;
}
export function imagePlan(page: { width: number; height: number }, tile = PRINT_TILE) {
  const scale = imageScale(page),
    width = Math.max(1, Math.floor(page.width * scale)),
    height = Math.max(1, Math.floor(page.height * scale)),
    spans = tileSpans(width, height, tile);
  return { scale, width, height, tiles: spans.length, spans };
}

/** Batch printing in explicit order, with safe stopping and retries. */
export type PrintJobStatus = 'pending' | 'sending' | 'sent' | 'failed' | 'uncertain' | 'dialog' | 'skipped';
export interface PrintJob {
  id: string;
  name: string;
  pages: string;
  count: number;
  copies: number;
  paper?: string;
  tray?: string;
  substitute?: string;
  status: PrintJobStatus;
  error?: string;
  proof?: boolean;
  proofSent?: boolean;
}
export function queueTotals(
  jobs: readonly PrintJob[],
  each = 1,
): {
  files: number;
  pages: number;
  copies: number;
  sides: number;
} {
  let files = 0,
    pages = 0,
    copies = 0,
    sides = 0;
  for (const job of jobs) {
    if (job.status === 'skipped') continue;
    const list = pageList(job.pages, job.count, { current: 0, selected: [] });
    if (!list) continue;
    const n = Math.max(1, Math.min(999, Math.floor(job.copies) || 1));
    files++;
    pages += list.length;
    copies += n;
    sides += Math.ceil(list.length / Math.max(1, Math.floor(each))) * n;
  }
  return { files, pages, copies, sides };
}
export function queuePatch(jobs: readonly PrintJob[], id: string, patch: Partial<PrintJob>): PrintJob[] {
  return jobs.map((j) => (j.id === id ? { ...j, ...patch } : j));
}
export function queueMove(jobs: readonly PrintJob[], id: string, by: number): PrintJob[] {
  const i = jobs.findIndex((j) => j.id === id),
    to = i + by;
  if (i < 0 || to < 0 || to >= jobs.length) return [...jobs];
  const next = [...jobs],
    [job] = next.splice(i, 1);
  if (job) next.splice(to, 0, job);
  return next;
}
export function queueRemove(jobs: readonly PrintJob[], id: string): PrintJob[] {
  return jobs.filter((j) => j.id !== id);
}
export function queueNext(jobs: readonly PrintJob[], includeFailed = false): PrintJob | undefined {
  return jobs.find((j) => j.status === 'pending' || (includeFailed && (j.status === 'failed' || j.status === 'uncertain')));
}
export function queueDone(jobs: readonly PrintJob[], id: string, ok: boolean, error?: string, uncertain = false): PrintJob[] {
  return queuePatch(jobs, id, {
    status: ok ? 'sent' : uncertain ? 'uncertain' : 'failed',
    error: ok ? undefined : error,
  });
}
export function queueRetry(jobs: readonly PrintJob[], id?: string): PrintJob[] {
  const retry = (j: PrintJob) => j.status === 'failed' || j.status === 'uncertain';
  return jobs.map((j) =>
    (id === undefined ? retry(j) : j.id === id && retry(j)) ? { ...j, status: 'pending', error: undefined } : j,
  );
}
/** Saved fields of a queued job; handles and page pictures stay with the open document. */
export interface QueueDraftJob {
  name: string;
  pages: string;
  count: number;
  copies: number;
  paper?: string;
  tray?: string;
  substitute?: string;
  status: PrintJobStatus;
  error?: string;
  proofSent?: boolean;
}
export const QUEUE_STORAGE_KEY = 'quirehut.print.queue';
const queueStatuses: readonly PrintJobStatus[] = ['pending', 'sending', 'sent', 'failed', 'uncertain', 'dialog', 'skipped'];
const cleanText = (v: unknown, max: number): string | null => {
  if (typeof v !== 'string') return null;
  const t = v.trim();
  return t && t.length <= max && !/[\r\n\x00-\x1f]/.test(t) ? t : null;
};
const cleanInt = (v: unknown, min: number, max: number): number | null =>
  typeof v === 'number' && Number.isInteger(v) && v >= min && v <= max ? v : null;
const draftJob = (j: PrintJob): QueueDraftJob | null => {
  const name = cleanText(j.name, 200),
    pages = cleanText(j.pages, 200),
    count = cleanInt(j.count, 0, 100000),
    copies = cleanInt(j.copies, 1, 999),
    status = j.status === 'sending' ? 'uncertain' : queueStatuses.includes(j.status) ? j.status : null;
  if (!name || !pages || count === null || copies === null || !status) return null;
  const out: QueueDraftJob = { name, pages, count, copies, status };
  if (j.paper) out.paper = cleanText(j.paper, 80) ?? undefined;
  if (j.tray) out.tray = cleanText(j.tray, 80) ?? undefined;
  if (j.substitute) out.substitute = cleanText(j.substitute, 80) ?? undefined;
  if (j.error) out.error = cleanText(j.error, 300) ?? undefined;
  if (j.proofSent) out.proofSent = true;
  for (const k of ['paper', 'tray', 'substitute', 'error'] as const) if (out[k] === undefined) delete out[k];
  return out;
};
/** Only plain fields that can be safely read back from storage. */
export function queueDraft(jobs: readonly PrintJob[]): QueueDraftJob[] {
  return jobs
    .slice(0, 100)
    .map(draftJob)
    .filter((j): j is QueueDraftJob => !!j);
}
export function readQueueDraft(raw: string | null | undefined): QueueDraftJob[] | null {
  if (!raw) return null;
  try {
    const value = JSON.parse(raw) as unknown;
    if (!Array.isArray(value)) return null;
    const out: QueueDraftJob[] = [];
    for (const item of value.slice(0, 100)) {
      if (!item || typeof item !== 'object' || Array.isArray(item)) continue;
      const r = item as Record<string, unknown>,
        name = cleanText(r.name, 200),
        pages = cleanText(r.pages, 200),
        count = cleanInt(r.count, 0, 100000),
        copies = cleanInt(r.copies, 1, 999),
        status =
          r.status === 'sending'
            ? 'uncertain'
            : queueStatuses.includes(r.status as PrintJobStatus)
              ? (r.status as PrintJobStatus)
              : null;
      if (!name || !pages || count === null || copies === null || !status) continue;
      if (!pageList(pages, count, { current: 0, selected: [] })) continue;
      const d: QueueDraftJob = { name, pages, count, copies, status };
      const paper = cleanText(r.paper, 80),
        tray = cleanText(r.tray, 80),
        substitute = cleanText(r.substitute, 80),
        error = cleanText(r.error, 300);
      if (paper) d.paper = paper;
      if (tray) d.tray = tray;
      if (substitute) d.substitute = substitute;
      if (error) d.error = error;
      if (r.proofSent === true) d.proofSent = true;
      out.push(d);
    }
    return out;
  } catch {
    return null;
  }
}
export function loadQueueDraft(
  storage: Pick<Storage, 'getItem'> | null | undefined,
  key = QUEUE_STORAGE_KEY,
): QueueDraftJob[] | null {
  try {
    return readQueueDraft(storage?.getItem(key));
  } catch {
    return null;
  }
}
export function saveQueueDraft(
  storage: Pick<Storage, 'setItem'> | null | undefined,
  jobs: readonly PrintJob[],
  key = QUEUE_STORAGE_KEY,
): void {
  try {
    storage?.setItem(key, JSON.stringify(queueDraft(jobs)));
  } catch {
    // Storage may be full or unavailable; queued printing still works.
  }
}
/** One proof copy: the first chosen page, once. */
export function proofJob(job: PrintJob): PrintJob | null {
  const list = pageList(job.pages, job.count, { current: 0, selected: [] }),
    first = list?.[0];
  if (first === undefined) return null;
  return {
    ...job,
    id: `${job.id}:proof`,
    name: `${job.name} (proof)`,
    pages: String(first + 1),
    copies: 1,
    status: 'pending',
    error: undefined,
    proof: true,
    proofSent: false,
  };
}

/** What the printing system last said about a document this program sent. */
export interface SubmissionInfo {
  job: string;
  accepted: boolean;
  accepting?: boolean;
  state?: string;
}
export function submissionNote(last: SubmissionInfo | null | undefined): string {
  if (!last) return '';
  const state =
    {
      queued: 'waiting in the queue',
      printing: 'printing',
      completed: 'finished',
      cancelled: 'cancelled',
      aborted: 'stopped',
      failed: 'failed',
      held: 'held for attention',
      unknown: '',
    }[last.state ?? ''] ?? '';
  const parts = [`Last sent${last.job ? `: ${last.job}` : ''}${state ? `, ${state}` : ''}`];
  if (!last.accepted) parts.push('not accepted');
  else if (last.accepting === false) parts.push('printer takes no new documents');
  return parts.join(' · ');
}
export type RecoveryKind = 'offline' | 'paper' | 'stopped' | 'cancelled' | 'failed' | 'held' | 'uncertain';
export interface Recovery {
  kind: RecoveryKind;
  title: string;
  next: string;
}
/** What the last submission and printer say needs a person's check before sending again. */
export function recoveryFor(
  last: SubmissionInfo | null | undefined,
  details: Pick<PrinterDetails, 'state' | 'accepts' | 'notes'> | null | undefined,
): Recovery | null {
  const notes = (details?.notes ?? []).map((n) => n.toLowerCase()).join(' · '),
    offline = /offline|not connected|disconnected|unreachable|unavailable|switched off|turned off|not responding/.test(notes),
    paper =
      /(out of paper|paper out|paper jam|load paper|paper needed|paper empty|no paper|media empty|media-needed|media needed|input tray.*(empty|open|missing))/.test(
        notes,
      );
  if (offline)
    return {
      kind: 'offline',
      title: 'The printer is offline.',
      next: 'Check that it is switched on and connected, then try again.',
    };
  if (paper)
    return {
      kind: 'paper',
      title: 'The printer needs paper.',
      next: 'Fill or clear the tray, then try again.',
    };
  if (last?.state === 'cancelled' || last?.state === 'aborted')
    return {
      kind: 'cancelled',
      title: 'The last document was cancelled.',
      next: 'Check the printer, then send it again if you still need it.',
    };
  if (last && !last.accepted)
    return {
      kind: 'failed',
      title: 'The printer did not accept the last document.',
      next: 'Check the printer before trying again.',
    };
  if (last?.state === 'failed')
    return {
      kind: 'failed',
      title: 'The last document did not finish.',
      next: 'Check the printer before trying again.',
    };
  if (last?.state === 'held')
    return {
      kind: 'held',
      title: 'The last document is held at the printer.',
      next: 'Release it at the printer or cancel it before sending again.',
    };
  if (details && (details.state === 'stopped' || details.accepts === false))
    return {
      kind: 'stopped',
      title: 'The printer is not taking documents.',
      next: 'Check that it is ready, then try again.',
    };
  if (last?.state === 'unknown' && last.job)
    return {
      kind: 'uncertain',
      title: 'The printing system no longer reports the last document.',
      next: 'Check the printer before sending it again.',
    };
  return null;
}

let preparing = false;
let clearDialog: (() => void) | undefined;

/** Prints page pictures through the system dialog, without the application's name in headers. */
export async function printPages(
  session: string,
  pages: { width: number; height: number }[],
  list: number[],
  title: string,
  progress: (n: number) => boolean,
): Promise<void> {
  const host = document.createElement('div'),
    sheet = new CSSStyleSheet(),
    urls: string[] = [],
    first = pages[list[0] ?? 0];
  if (preparing) throw new Error('Another document is being prepared.');
  if (!list.length || !first) throw new Error('Choose a page to print.');
  host.id = 'sheets';
  sheet.replaceSync(`@page { size: ${first.width}pt ${first.height}pt; margin: 0 }`);
  preparing = true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let name = '';
  function clear() {
    clearTimeout(timer);
    window.removeEventListener('afterprint', clear);
    host.remove();
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== sheet);
    urls.splice(0).forEach((u) => URL.revokeObjectURL(u));
    if (clearDialog === clear) {
      document.title = name;
      clearDialog = undefined;
    }
  }
  function check(n: number) {
    if (!progress(n)) throw new Error('Print preparation cancelled.');
  }
  try {
    for (const [n, i] of list.entries()) {
      check(n);
      const p = pages[i];
      if (!p) throw new Error('Check the page numbers.');
      const plan = imagePlan(p),
        c = document.createElement('canvas');
      c.width = plan.width;
      c.height = plan.height;
      const ctx = c.getContext('2d');
      if (!ctx) throw new Error('print');
      for (const span of plan.spans) {
        check(n);
        const piece = paint(
          await draw('tile', {
            session,
            page: i,
            scale: plan.scale,
            x: span.x,
            y: span.y,
            w: span.w,
            h: span.h,
          }),
        );
        ctx.drawImage(piece, span.x, span.y);
        piece.width = 0;
      }
      const blob = await new Promise<Blob | null>((r) => c.toBlob(r, 'image/png'));
      c.width = 0;
      if (!blob) throw new Error('print');
      const img = new Image();
      img.src = URL.createObjectURL(blob);
      urls.push(img.src);
      host.append(img);
      await img.decode();
    }
    check(list.length - 1);
    // Native dialogs may return before printing or omit afterprint entirely.
    clearDialog?.();
    name = document.title;
    clearDialog = clear;
    window.addEventListener('afterprint', clear);
    document.adoptedStyleSheets.push(sheet);
    document.body.append(host);
    document.title = stem(title);
    await windowDo('print');
    if (clearDialog === clear) timer = setTimeout(clear, 60_000);
  } catch (e) {
    clear();
    throw e;
  } finally {
    preparing = false;
  }
}
