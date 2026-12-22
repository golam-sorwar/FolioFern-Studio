import { describe, expect, it } from 'vitest';
import type { OcrPage } from '@/bindings/OcrPage';
import { addWord } from '@/lib/review';

const page = (patch: Partial<OcrPage> = {}): OcrPage => {
  const word = (text: string, x: number, y: number, line: number) => ({
    text,
    area: { x, y, w: 40, h: 10 },
    confidence: 90,
    line,
    block: 1,
    space: true,
  });
  const words = [word('one', 10, 10, 1), word('three', 110, 10, 1), word('last', 10, 50, 2)];
  return { page: 0, width: 200, height: 100, turn: 0, script: '', languages: ['eng'], vertical: false, words, ...patch };
};

describe('a word that was missed', () => {
  it('joins the line it stands on', () => {
    const r = addWord(page(), { x: 60, y: 12, w: 40, h: 9 });
    expect([r.at, r.page.words[1]!.line]).toEqual([1, 1]);
  });
  it('gets a line of its own between two lines', () => {
    const r = addWord(page(), { x: 60, y: 30, w: 40, h: 10 });
    expect([r.at, r.page.words[2]!.line]).toEqual([2, 3]);
  });
  it('comes later the further left it stands in text that reads from the right', () => {
    const p = page();
    p.words = p.words.slice(0, 1).map((w) => ({ ...w, text: 'שלום', area: { ...w.area, x: 150 } }));
    expect(addWord(p, { x: 90, y: 10, w: 40, h: 10 }).at).toBe(1);
  });
  it('is placed as the reader sees it on a page scanned sideways', () => {
    // Turned a quarter to the right, the text below another word stands before it.
    const p = page({ turn: 90 });
    p.words = p.words.slice(0, 1).map((w) => ({ ...w, area: { x: 20, y: 50, w: 10, h: 40 } }));
    expect(addWord(p, { x: 20, y: 5, w: 10, h: 40 }).at).toBe(1);
  });
});
