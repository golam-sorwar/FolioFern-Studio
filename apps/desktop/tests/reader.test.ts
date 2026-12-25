import { describe, expect, it } from 'vitest';
import { toolById } from '@/lib/tools';
import type { Area } from '@/bindings/Area';
import type { SearchHit } from '@/bindings/SearchHit';
import type { Word } from '@/bindings/Word';
import {
  calloutPlacement,
  fromDisplayPoint,
  groupSearchHits,
  handoffPageList,
  handoffValues,
  handoffRequest,
  linkedScrollTop,
  measureLabel,
  normTurn,
  readingOrderBlocks,
  reflowBlocks,
  reflowRisks,
  sentenceArea,
  splitSentences,
  textInArea,
  toDisplayPoint,
  trailPush,
  trailStep,
  turnSize,
  wordsInArea,
  type ReflowPage,
} from '@/lib/editor';

const box = (x: number, y: number, w: number, h: number): Area => ({ x, y, w, h });

describe('reading aloud in sentences', () => {
  it('splits after punctuation and keeps where each sentence stands', () => {
    const text = 'First line. Second one!\n\nA third? Dr. Smith wrote 3.14, then left.';
    const parts = splitSentences(text);
    expect(parts.map((s) => s.text)).toEqual(['First line.', 'Second one!', 'A third?', 'Dr. Smith wrote 3.14, then left.']);
    for (const s of parts) expect(text.slice(s.from, s.to)).toBe(s.text);
  });
  it('keeps very long sentences in pieces a voice can read', () => {
    const text = Array.from({ length: 120 }, (_, i) => `word${i}`).join(' ');
    const parts = splitSentences(text);
    expect(parts.length).toBeGreaterThan(1);
    expect(parts.every((s) => s.text.length <= 280)).toBe(true);
    expect(parts.map((s) => s.text).join(' ')).toBe(text);
  });
  it('finds the lines of a paragraph where a sentence sits', () => {
    const block = { text: 'one two three four five six', lines: 3, area: box(10, 20, 100, 30) };
    expect(sentenceArea(block, 0, 7)).toEqual({ x: 10, y: 20, w: 100, h: 10 });
    expect(sentenceArea(block, 14, 25)).toEqual({ x: 10, y: 30, w: 100, h: 20 });
  });
});

describe('reading order of a page', () => {
  it('reads a title, then the left column before the right one', () => {
    const title = { id: 'title', area: box(40, 10, 400, 20) },
      left1 = { id: 'left1', area: box(40, 50, 150, 60) },
      left2 = { id: 'left2', area: box(40, 150, 150, 60) },
      right1 = { id: 'right1', area: box(260, 50, 150, 60) },
      right2 = { id: 'right2', area: box(260, 150, 150, 60) },
      footer = { id: 'footer', area: box(40, 250, 370, 15) };
    const order = readingOrderBlocks([right2, left2, footer, right1, title, left1]).map((b) => b.id);
    expect(order).toEqual(['title', 'left1', 'left2', 'right1', 'right2', 'footer']);
  });
  it('keeps diagonal blocks in the order of their height', () => {
    const topLeft = { id: 'a', area: box(40, 20, 100, 20) },
      lowerRight = { id: 'b', area: box(260, 120, 120, 30) };
    expect(readingOrderBlocks([lowerRight, topLeft]).map((b) => b.id)).toEqual(['a', 'b']);
  });
  it('orders blocks side by side on one line from left to right', () => {
    const a = { id: 'left', area: box(20, 10, 100, 20) },
      b = { id: 'right', area: box(150, 12, 100, 20) };
    expect(readingOrderBlocks([b, a]).map((x) => x.id)).toEqual(['left', 'right']);
  });
});

describe('search results and copied areas', () => {
  const hit = (page: number, context: string): SearchHit => ({ page, areas: [box(0, 0, 10, 10)], context });
  it('groups matches by page and keeps their place in the full list', () => {
    const groups = groupSearchHits([hit(2, 'c'), hit(0, 'a'), hit(2, 'd'), hit(1, 'b')]);
    expect(groups.map((g) => g.page)).toEqual([0, 1, 2]);
    expect(groups[2]!.items.map((x) => [x.index, x.hit.context])).toEqual([
      [0, 'c'],
      [2, 'd'],
    ]);
  });
  const word = (text: string, x: number, y: number, line: number): Word => ({
    text,
    area: box(x, y, 40, 10),
    line,
  });
  const words = [word('second', 10, 30, 2), word('first', 10, 10, 1), word('line', 60, 10, 1)];
  it('takes the words whose middle lies in the area, in line order', () => {
    expect(wordsInArea(words, box(0, 0, 120, 25)).map((w) => w.text)).toEqual(['first', 'line']);
    expect(wordsInArea(words, box(0, 0, 50, 50)).map((w) => w.text)).toEqual(['first', 'second']);
  });
  it('joins words on a line with spaces and keeps lines apart', () => {
    expect(textInArea(words, box(0, 0, 120, 50))).toBe('first line\nsecond');
  });
});

describe('turning a page for reading', () => {
  it('swaps width and height and folds quarter turns', () => {
    expect(turnSize(600, 800, 90)).toEqual({ width: 800, height: 600 });
    expect(turnSize(600, 800, 270)).toEqual({ width: 800, height: 600 });
    expect(turnSize(600, 800, 180)).toEqual({ width: 600, height: 800 });
    expect(normTurn(-90)).toBe(270);
    expect(normTurn(450)).toBe(90);
  });
  it('maps points to and from the turned page', () => {
    for (const turn of [0, 90, 180, 270]) {
      const shown = toDisplayPoint(120, 40, 600, 800, turn),
        back = fromDisplayPoint(shown.x, shown.y, 600, 800, turn);
      expect([Math.round(back.x), Math.round(back.y)]).toEqual([120, 40]);
    }
    expect(toDisplayPoint(0, 0, 600, 800, 90)).toEqual({ x: 800, y: 0 });
    expect(fromDisplayPoint(800, 0, 600, 800, 90)).toEqual({ x: 0, y: 0 });
  });
});

describe('places visited while moving around', () => {
  it('moves back and forward, and forgets the road not taken', () => {
    let trail = trailPush({ list: ['a'], at: 0 }, 'b');
    trail = trailPush(trail, 'c');
    const back = trailStep(trail, -1)!;
    expect(back.item).toBe('b');
    const branched = trailPush(back.trail, 'd');
    expect(branched.list).toEqual(['a', 'b', 'd']);
    expect(branched.at).toBe(2);
    expect(trailStep(branched, 1)).toBeNull();
  });
  it('keeps only the newest places', () => {
    let trail = { list: [0], at: 0 };
    for (let i = 1; i <= 5; i++) trail = trailPush(trail, i, 3);
    expect(trail.list).toEqual([3, 4, 5]);
    expect(trail.at).toBe(2);
  });
});

describe('accessible reflow', () => {
  const block = (
    text: string,
    area: Area,
    lines = 4,
    spans: ReflowPage['blocks'][number]['spans'] = [],
  ): ReflowPage['blocks'][number] => ({
    text,
    area,
    lines,
    spans,
  });
  const page = (blocks: ReflowPage['blocks'], extra: Partial<ReflowPage> = {}): ReflowPage => ({
    kind: 'text',
    blocks,
    ...extra,
  });
  it('does not flag a clean page of prose', () => {
    const clean = page([
      block('A paragraph that runs over several lines and is read as one.', box(40, 40, 400, 80), 4),
      block('A second paragraph below the first one.', box(40, 140, 400, 70), 3),
    ]);
    expect(reflowRisks(clean)).toEqual([]);
  });
  it('keeps clean two-column prose in column order', () => {
    const left = block('Left column text over several lines.', box(40, 50, 150, 120), 6),
      right = block('Right column text over several lines.', box(260, 50, 150, 120), 6),
      source = page([right, left]);
    expect(reflowRisks(source)).toEqual([]);
    expect(reflowBlocks([right, left], 'auto').map((b) => b.text)).toEqual([left.text, right.text]);
    expect(reflowBlocks([right, left], 'top-bottom').map((b) => b.text)).toEqual([left.text, right.text]);
  });
  it('falls back to the original for forms, tables, formulas, empty pages and unclear columns', () => {
    expect(reflowRisks(page([block('Name', box(40, 40, 100, 20), 1)], { fields: [{ name: 'name' }] }))).toContain('forms');
    const table = page(['A', 'B', 'C', 'D'].map((t, i) => block(t, box(i % 2 === 0 ? 40 : 220, i < 2 ? 40 : 120, 100, 24), 1)));
    expect(reflowRisks(table)).toContain('table');
    const formula = page([block('x2 + y2', box(40, 40, 160, 24), 1, [{ font: 'CMSY10', script: 'normal' }])]);
    expect(reflowRisks(formula)).toContain('formula');
    expect(reflowRisks(page([]))).toContain('empty');
    const crossing = block('A heading that crosses both columns', box(40, 80, 380, 30), 2),
      left = block('Left column text over several lines.', box(40, 60, 150, 160), 6),
      right = block('Right column text over several lines.', box(260, 60, 150, 160), 6);
    expect(reflowRisks(page([left, right, crossing]))).toContain('columns');
    const overlap = page([
      block('One block of words.', box(40, 40, 200, 60), 3),
      block('Another block over it.', box(80, 50, 200, 60), 3),
    ]);
    expect(reflowRisks(overlap)).toContain('overlap');
  });
  it('leaves empty blocks out of the flowing text', () => {
    const a = block('First', box(40, 90, 100, 20), 1),
      b = block('   ', box(40, 40, 100, 20), 1),
      c = block('Second', box(40, 60, 100, 20), 1);
    expect(reflowBlocks([a, b, c], 'auto').map((x) => x.text)).toEqual(['Second', 'First']);
  });
});

describe('session handoff', () => {
  it('only promises page and word settings the receiving tool accepts', () => {
    const context = { page: 3, chosen: [1, 2], selectedText: 'private' };
    const request = (id: string) => handoffRequest(toolById(id)!, context);
    expect(request('compress-pdf')).toEqual({ label: 'Compress entire PDF', values: {} });
    expect(request('extract')).toEqual({ label: 'Extract pages 2-3', values: { pages: '2-3' } });
    expect(request('sign').label).toContain('page 4');
    expect(request('find-replace').label).toContain('Use selected words for Find');
    expect(request('find-replace').label).not.toContain('private');
    expect(request('find-replace').values).toEqual({ find: 'private', pages: '2-3' });
  });
  it('carries chosen pages first and otherwise the current page', () => {
    expect(handoffPageList({ page: 3, chosen: [] })).toBe('4');
    expect(handoffPageList({ page: 3, chosen: [4, 0, 1, 1] })).toBe('1-2, 5');
  });
  it('fills only values the tool understands', () => {
    const fields = [
      { key: 'pages', type: 'pages' },
      { key: 'page', type: 'number' },
      { key: 'text', type: 'text' },
      { key: 'pages', type: 'page-languages' },
    ];
    expect(handoffValues(fields, { page: 2, chosen: [4, 5] })).toEqual({ page: 3, pages: '5-6' });
    expect(handoffValues([{ key: 'page', type: 'number' }], { page: 0, chosen: [] })).toEqual({ page: 1 });
    expect(
      handoffValues(
        [
          { key: 'find', type: 'text' },
          { key: 'replace', type: 'text' },
        ],
        { page: 0, chosen: [], selectedText: '  amount due  ' },
      ),
    ).toEqual({ find: 'amount due' });
  });
});

describe('linked comparison and review marks', () => {
  it('keeps both linked panes at the same part of the page', () => {
    expect(linkedScrollTop(0, 1000, 2000)).toBe(0);
    expect(linkedScrollTop(1000, 1000, 2000)).toBe(2000);
    expect(linkedScrollTop(500, 1000, 1500)).toBe(750);
    expect(linkedScrollTop(400, 0, 900)).toBe(400);
    expect(linkedScrollTop(900, 500, 0)).toBe(0);
  });
  it('writes measured lengths in the chosen units', () => {
    expect(measureLabel({ x: 0, y: 0 }, { x: 72, y: 0 }, 'in')).toBe('1 in');
    expect(measureLabel({ x: 0, y: 0 }, { x: 72, y: 0 }, 'mm')).toBe('25.4 mm');
    expect(measureLabel({ x: 0, y: 0 }, { x: 3, y: 4 }, 'cm')).toBe('0.18 cm');
  });
  it('puts a callout box and arrow clear of the page edges', () => {
    const above = calloutPlacement(box(100, 120, 80, 30), 600, 800);
    expect(above.label.y + above.label.h).toBeLessThan(120);
    expect(above.arrow[1]).toEqual({ x: 140, y: 120 });
    expect(above.label.x).toBeGreaterThanOrEqual(0);
    expect(above.label.x + above.label.w).toBeLessThanOrEqual(600);
    const below = calloutPlacement(box(100, 10, 80, 30), 600, 800);
    expect(below.label.y).toBeGreaterThan(40);
    expect(below.arrow[1]).toEqual({ x: 140, y: 40 });
    const edge = calloutPlacement(box(560, 120, 30, 30), 600, 800);
    expect(edge.label.x + edge.label.w).toBeLessThanOrEqual(600);
  });
});
