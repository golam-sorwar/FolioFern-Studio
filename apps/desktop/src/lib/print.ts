/** Usual ways of printing, what a printer can do, and page pictures for the system dialog. */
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
type Size = readonly [number, number];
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

/**
 * Printing the backs on a printer that prints one side. The sheets lie in the output with the printed side down or up,
 * and the printer draws from the top of its tray and prints the upper or the lower side of what lies there.
 */
export function byHand(out: 'down' | 'up', prints: 'top' | 'under'): { flip: boolean; reverse: boolean } {
  // Without turning the pile over, its last sheet lies on top and is drawn first.
  const asItLies = (out === 'down') === (prints === 'top');
  return { flip: !asItLies, reverse: asItLies };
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
  if (!first) return;
  host.id = 'sheets';
  sheet.replaceSync(`@page { size: ${first.width}pt ${first.height}pt; margin: 0 }`);
  const name = document.title;
  try {
    for (const [n, i] of list.entries()) {
      if (!progress(n)) return;
      const p = pages[i];
      if (!p) continue;
      const scale = Math.min(200 / 72, 4096 / Math.max(p.width, p.height)),
        c = paint(
          await draw('tile', {
            session,
            page: i,
            scale,
            x: 0,
            y: 0,
            w: Math.floor(p.width * scale),
            h: Math.floor(p.height * scale),
          }),
        );
      const blob = await new Promise<Blob | null>((r) => c.toBlob(r, 'image/png'));
      c.width = 0;
      if (!blob) throw new Error('print');
      const img = new Image();
      img.src = URL.createObjectURL(blob);
      urls.push(img.src);
      host.append(img);
      await img.decode();
    }
    document.adoptedStyleSheets.push(sheet);
    document.body.append(host);
    document.title = stem(title);
    await windowDo('print');
  } finally {
    // Some systems return before the pages have been handed over.
    setTimeout(() => {
      host.remove();
      document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== sheet);
      urls.forEach((u) => URL.revokeObjectURL(u));
    }, 60_000);
    setTimeout(() => {
      document.title = name;
    }, 1500);
  }
}
/** Parses 1-3, 5 for printing; null when invalid. */
export function pageList(text: string, count: number): number[] | null {
  const t = text.trim().toLowerCase(),
    out = new Set<number>();
  if (!t || t === 'all') return Array.from({ length: count }, (_, i) => i);
  for (const part of t.split(',')) {
    const m = /^\s*(\d+)\s*(?:-\s*(\d+)\s*)?$/.exec(part);
    if (!m) return null;
    const a = Number(m[1]),
      b = Number(m[2] ?? m[1]);
    if (a < 1 || b > count || b < a) return null;
    for (let i = a; i <= b; i++) out.add(i - 1);
  }
  return [...out];
}
