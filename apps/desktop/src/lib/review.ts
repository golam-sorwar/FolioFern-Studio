/** Checking recognised words: which ones need a look, and what is written afterwards. */
import type { OcrPage } from '@/bindings/OcrPage';
import type { OcrWord } from '@/bindings/OcrWord';

/** Below this mark the engine itself had doubts. The same line is used when words are counted. */
export const UNSURE = 60;
export const unsure = (w: OcrWord): boolean => w.confidence < UNSURE && !!w.text.trim();
/** The nearest uncertain word before or after a place, going round the end of the page. */
export function nextUnsure(p: OcrPage, from: number, by: 1 | -1): number {
  const n = p.words.length;
  for (let k = 1; k <= n; k++) {
    const i = (((from + by * k) % n) + n) % n;
    if (unsure(p.words[i]!)) return i;
  }
  return -1;
}
/** Somebody has read this word, so it is no longer uncertain. */
export function settle(p: OcrPage, i: number, text: string): OcrPage {
  return { ...p, words: p.words.map((w, k) => (k === i ? { ...w, text: text.trim(), confidence: 100 } : w)) };
}
/** Words that were emptied are left out. */
export const checked = (pages: Iterable<OcrPage>): OcrPage[] =>
  [...pages].map((p) => ({ ...p, words: p.words.filter((w) => w.text.trim()) })).sort((a, z) => a.page - z.page);
