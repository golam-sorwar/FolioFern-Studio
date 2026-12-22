/** Order of scanned pages, and what the settings of a scanner mean. */
import type { OpenedFile } from '@/bindings/OpenedFile';
export interface Sheet {
  file: OpenedFile;
  blank: boolean;
}
export const fromFeeder = (source: string) => /feed|adf|duplex/i.test(source);
export const bothSides = (source: string) => /duplex|both/i.test(source);
/**
 * Puts the backs of a pile between its fronts. A pile that is turned over as a whole
 * comes out last sheet first.
 */
export function interleave<T>(fronts: T[], backs: T[], reversed = true): T[] {
  const b = reversed ? [...backs].reverse() : backs;
  return fronts.flatMap((f, i) => (b[i] === undefined ? [f] : [f, b[i]])).concat(b.slice(fronts.length));
}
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
