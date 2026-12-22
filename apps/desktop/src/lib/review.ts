/** Checking recognised words: which ones need a look, and what is written afterwards. */
import type { Area } from '@/bindings/Area';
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
/** An area as it stands once the page is turned upright. */
function upright(a: Area, p: OcrPage): Area {
  if (p.turn === 90) return { x: p.height - a.y - a.h, y: a.x, w: a.h, h: a.w };
  if (p.turn === 180) return { x: p.width - a.x - a.w, y: p.height - a.y - a.h, w: a.w, h: a.h };
  if (p.turn === 270) return { x: a.y, y: p.width - a.x - a.w, w: a.h, h: a.w };
  return a;
}
const backwards = (text: string) => /[\u0590-\u08FF\uFB1D-\uFDFF\uFE70-\uFEFC]/.test(text);
/** Adds a word that was missed, at its place in the line it stands on. Gives the page and the number of the word. */
export function addWord(p: OcrPage, area: Area): { page: OcrPage; at: number } {
  const boxes = p.words.map((w) => upright(w.area, p)),
    a = upright(area, p);
  // Lines run across, or down the page in vertical writing; `along` is the direction of reading.
  const [along, across] = p.vertical
    ? ([
        ['y', 'h'],
        ['x', 'w'],
      ] as const)
    : ([
        ['x', 'w'],
        ['y', 'h'],
      ] as const);
  const mid = (b: Area, [at, size]: typeof along | typeof across) => b[at] + b[size] / 2;
  const shared = (b: Area) => {
    const [at, size] = across;
    return Math.min(a[at] + a[size], b[at] + b[size]) - Math.max(a[at], b[at]) >= Math.min(a[size], b[size]) / 2;
  };
  let at: number, line: number, block: number;
  const beside = boxes.flatMap((b, i) => (shared(b) ? [i] : []));
  if (beside.length) {
    const near = beside.reduce((m, i) =>
      Math.abs(mid(boxes[i]!, along) - mid(a, along)) < Math.abs(mid(boxes[m]!, along) - mid(a, along)) ? i : m,
    );
    const before = mid(a, along) < mid(boxes[near]!, along) !== (!p.vertical && backwards(p.words[near]!.text));
    at = before ? near : near + 1;
    ({ line, block } = p.words[near]!);
  } else {
    // A line of its own, after everything that is read earlier.
    const earlier = (b: Area) => (p.vertical ? mid(b, across) > mid(a, across) : mid(b, across) < mid(a, across));
    at = boxes.reduce((n, b, i) => (earlier(b) ? i + 1 : n), 0);
    line = Math.max(0, ...p.words.map((w) => w.line)) + 1;
    block = Math.max(0, ...p.words.map((w) => w.block)) + 1;
  }
  const word: OcrWord = { text: '', area, confidence: 100, line, block, space: true };
  return { page: { ...p, words: p.words.toSpliced(at, 0, word) }, at };
}
