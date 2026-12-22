/** Recognised lines of a scan, on their way to becoming text that can be edited. */
import type { Area } from '@/bindings/Area';
import type { OcrPage } from '@/bindings/OcrPage';
import type { Operation } from '@/bindings/Operation';
import type { RebuildFont } from '@/bindings/RebuildFont';
import { union } from './objects';

/** Below this mark a word deserves a look. */
export const SURE = 75;

export interface Part {
  area: Area;
  lines: { text: string; area: Area }[];
  /** Words the engine was not sure of. */
  unsure: string[];
  /** What will be written, one line per line. */
  text: string;
}
export interface Scan {
  page: number;
  parts: Part[];
  chosen: number[];
  font: RebuildFont | '';
  weight: 'scan' | 'regular' | 'bold';
}

/** Lines that belong together become one part, in the order they are read. */
export function partsOf(p: OcrPage): Part[] {
  const blocks = new Map<number, Map<number, OcrPage['words']>>();
  for (const w of p.words) {
    if (!w.text.trim()) continue;
    const lines = blocks.get(w.block) ?? new Map<number, OcrPage['words']>();
    blocks.set(w.block, lines);
    lines.set(w.line, [...(lines.get(w.line) ?? []), w]);
  }
  return [...blocks.values()].map((b) => {
    const lines = [...b.values()].map((words) => ({
      text: words
        .map((w, i) => w.text + (w.space && i < words.length - 1 ? ' ' : ''))
        .join('')
        .trim(),
      area: union(words.map((w) => w.area)),
    }));
    return {
      area: union(lines.map((l) => l.area)),
      lines,
      unsure: [...b.values()].flat().flatMap((w) => (w.confidence < SURE ? [w.text] : [])),
      text: lines.map((l) => l.text).join('\n'),
    };
  });
}

/** The change that writes the chosen parts. Lines that were added continue below the last one. */
export function rebuild(s: Scan): Operation {
  const parts = s.chosen.map((i) => s.parts[i]!);
  return {
    op: 'rebuild-text',
    page: s.page,
    clear: parts.flatMap((p) => p.lines.map((l) => l.area)),
    paragraphs: parts.map((p) => {
      const last = p.lines.at(-1)!.area,
        step = p.lines.length > 1 ? (last.y - p.lines[0]!.area.y) / (p.lines.length - 1) : last.h * 1.5;
      return p.text.split('\n').map((text, i) => {
        const was = p.lines[i];
        return {
          text,
          area: was?.area ?? { ...last, x: p.area.x, y: last.y + step * (i - p.lines.length + 1) },
          // A corrected letter leaves the length nearly as it was; other words say nothing about the size.
          recognised: !!was && Math.abs(text.length - was.text.length) <= Math.max(1, was.text.length * 0.12),
        };
      });
    }),
    font: s.font || undefined,
    bold: s.weight === 'scan' ? undefined : s.weight === 'bold',
  };
}
