/** Diagrams, charts and maps of a document: what is asked of the engine, and where a mistake stands. */
import type { MdBlock } from '@/bindings/MdBlock';
import type { MdDrawingNote } from '@/bindings/MdDrawingNote';
import type { MdDrawingTemplate } from '@/bindings/MdDrawingTemplate';
import type { MdFence } from '@/bindings/MdFence';
import type { Warning } from '@/bindings/Warning';
import type { IconName } from '@/lib/icons';
import { ask } from './desk';

/** Size of ordinary text on the page that drawings are made for, in points. */
export const LETTERS = 11;
/** The room on an A4 page with the usual margins, so that a drawing looks here as it does on paper. */
export const fence = (block: number, language: string, info: string, source: string): MdFence => ({
  block,
  language,
  info,
  source,
  width: 482,
  height: 728,
  size: LETTERS,
});
let known: Promise<MdDrawingTemplate[]> | null = null;
export function templates(): Promise<MdDrawingTemplate[]> {
  known ??= ask<MdDrawingTemplate[]>({ act: 'templates' }).catch((e: unknown) => {
    known = null;
    throw e;
  });
  return known;
}
export const written = (t: MdDrawingTemplate): string => `\`\`\`${t.language}\n\u0001${t.source.trimEnd()}\n\`\`\``;
export const icons: Record<string, IconName> = { Charts: 'ruler', Maps: 'image', Plans: 'checklist', Software: 'code' };

/** Where a mistake stands in the text the block was read from. Marks of quotes and lists don't count in the source. */
export function placeOf(b: MdBlock, n: MdDrawingNote): number {
  let at = 0;
  for (const x of b.inlines) {
    let skip = 0;
    for (const line of x.text.split(/(?<=\n)/)) {
      if (at === n.line) {
        const column = [...line.trimEnd()].slice(0, n.column).join('').length;
        return Math.min(x.range.end, x.range.start + skip + column);
      }
      skip += line.length;
      if (line.endsWith('\n')) at++;
    }
  }
  return b.content.end;
}
/** Drawings that are printed as their source because of a mistake, with their lines counted from 1. */
export function mistakes(all: Warning[]): { line: number; words: string }[] {
  return all
    .filter((w) => w.code === 'md-drawing-failed')
    .flatMap((w) => w.detail.split(/; (?=line \d+: )/))
    .map((t) => ({ line: Number(/^line (\d+)/.exec(t)?.[1] ?? 1), words: t.charAt(0).toUpperCase() + t.slice(1) }));
}
/** The source with another name for a file it reads. Nothing when the name isn't there as a whole. */
export function renamed(source: string, from: string, to: string): string | null {
  const own = JSON.stringify(from);
  return source.includes(own) ? source.replaceAll(own, () => JSON.stringify(to)) : null;
}
