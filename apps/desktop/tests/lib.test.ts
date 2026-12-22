import { describe, expect, it } from 'vitest';
import { asError, unpack } from '@/lib/bridge';
import { describe as say } from '@/lib/describe';
import { areasOf, moved, ranges, textOf, wordAt } from '@/lib/editor';
import { byteLimit, bytes, change, explain, stem, toPt } from '@/lib/format';
import { follow, inside, union } from '@/lib/objects';
import { pageList } from '@/lib/print';
import { behind, changes, joined, restyle, screenFont, split } from '@/lib/richtext';
import { clamp, cropped, flat, fresh, inscribed, moved as turnedSheet, operations, simple, output, turned } from '@/lib/studio';
import { findTools, problems, start, toolById, tools } from '@/lib/tools';

describe('sizes', () => {
  it('uses decimal units and never rounds a change to all or nothing', () => {
    expect(bytes(999)).toBe('999 B');
    expect(bytes(200_000)).toBe('200 KB');
    expect(bytes(999_960)).toBe('1 MB');
    expect(change(1_000_000, 1)).toBe('99.9% smaller');
    expect(change(100, 100)).toBe('Same size');
    expect(change(100, 150)).toBe('50% larger');
  });
  it('turns a limit into whole bytes', () => {
    expect(byteLimit(200, 'KB')).toBe(200_000);
    expect(byteLimit(200, 'KiB')).toBe(204_800);
    expect(byteLimit(1, 'KB', true)).toBe(999);
    expect(byteLimit(0, 'KB')).toBeNull();
    expect(byteLimit(NaN, 'MB')).toBeNull();
  });
  it('converts paper lengths', () => {
    expect(toPt(1, 'in')).toBe(72);
    expect(toPt(25.4, 'mm')).toBeCloseTo(72);
  });
  it('keeps the name before the last extension', () => {
    expect(stem('a.b.pdf')).toBe('a.b');
    expect(stem('.hidden')).toBe('.hidden');
  });
});

describe('image settings', () => {
  const s = () => fresh('jpeg', false);
  it('swaps sides for quarter turns', () => {
    expect(turned(400, 300, { ...s(), turn: 90 })).toEqual([300, 400]);
    expect(turned(400, 300, { ...s(), turn: 180 })).toEqual([400, 300]);
  });
  it('gives the exact size an ID photo asks for', () => {
    expect(output(4000, 3000, { ...s(), size: { w: 600, h: 600 }, mode: 'cover' })).toEqual([600, 600]);
  });
  it('does not enlarge when told not to', () => {
    expect(output(100, 80, { ...s(), size: { w: 1000, h: 800 }, upscale: false })).toEqual([100, 80]);
  });
  it('keeps the straightened crop inside the picture', () => {
    for (const straighten of [-45, -10, 0.5, 30]) {
      const x = { ...s(), straighten },
        a = inscribed(400, 300, x)!,
        [W, H] = turned(400, 300, x);
      expect(a.x >= 0 && a.y >= 0 && a.x + a.w <= W && a.y + a.h <= H).toBe(true);
      expect(a.w / a.h).toBeCloseTo(4 / 3, 1);
    }
  });
  it('orders steps so a crop applies after turning and before resizing', () => {
    const o = operations({ ...s(), turn: 90, crop: { x: 1, y: 2, w: 30, h: 40 }, size: { w: 15, h: 20 } }).map((x) => x.op);
    expect(o).toEqual(['orient', 'rotate', 'crop', 'resize', 'metadata', 'encode']);
  });
  it('removes personal details unless asked otherwise', () => {
    expect(operations(s())).toContainEqual({ op: 'metadata', policy: 'remove-personal' });
  });
  it('clamps areas to whole pixels inside', () => {
    expect(clamp({ x: -5.4, y: 90, w: 50.6, h: 50 }, 100, 100)).toEqual({ x: 0, y: 50, w: 51, h: 50 });
    expect(cropped(10, 20, s())).toEqual([10, 20]);
  });
});

describe('page text', () => {
  const w = (text: string, line: number, x: number) => ({ text, line, area: { x, y: line * 20, w: 30, h: 10 } });
  const words = [w('One', 0, 0), w('two', 0, 40), w('three', 1, 0)] as Parameters<typeof textOf>[0];
  it('copies lines and boxes in either direction', () => {
    expect(textOf(words, 2, 0)).toBe('One two\nthree');
    expect(areasOf(words, 0, 2)).toEqual([
      { x: 0, y: 0, w: 70, h: 10 },
      { x: 0, y: 20, w: 30, h: 10 },
    ]);
  });
  it('finds the word under the pointer', () => {
    expect(wordAt(words, 45, 5)).toBe(1);
    expect(wordAt(words, 300, 5)).toBe(-1);
    expect(wordAt(words, 300, 5, true)).toBe(1);
  });
  it('writes and reads page lists', () => {
    expect(ranges([4, 0, 1, 2])).toBe('1-3, 5');
    expect(pageList('1-3, 5', 6)).toEqual([0, 1, 2, 4]);
    expect(pageList('0', 6)).toBeNull();
    expect(pageList('3-1', 6)).toBeNull();
    expect(pageList('7', 6)).toBeNull();
  });
  it('moves chosen pages without losing any', () => {
    const o = moved(6, new Set([1, 4]), 0);
    expect(o).toEqual([1, 4, 0, 2, 3, 5]);
    expect([...moved(6, new Set([0, 5]), 3)].sort()).toEqual([0, 1, 2, 3, 4, 5]);
  });
});

describe('catalogue', () => {
  it('finds tools by everyday words', () => {
    for (const [q, id] of [
      ['shrink', 'compress-image'],
      ['under 200 KB', 'compress-pdf'],
      ['join', 'merge'],
      ['make searchable', 'ocr'],
    ] as const)
      expect(
        findTools(q).map((t) => t.id),
        q,
      ).toContain(id);
    expect(findTools('HEIC').length).toBeGreaterThan(0);
    expect(findTools('zzzz')).toEqual([]);
  });
  it('has unique tools whose first settings are complete or explained', () => {
    expect(new Set(tools.map((t) => t.id)).size).toBe(tools.length);
    for (const t of tools)
      if (t.view === 'form') {
        const v = start(t.fields),
          p = problems(t.fields, v);
        if (!Object.keys(p).length && !t.min) {
          const plan = t.build(v, []);
          expect(plan.steps.length, t.id).toBeGreaterThan(0);
          expect(plan.pattern).not.toMatch(/folio/i);
          for (const s of plan.steps) expect(say(s).length).toBeGreaterThan(3);
        }
      }
  });
  it('explains missing values', () => {
    const t = toolById('protect');
    if (t?.view === 'form') expect(Object.keys(problems(t.fields, start(t.fields))).length).toBeGreaterThan(0);
  });
});

describe('messages', () => {
  it('reads pixel replies', () => {
    const warn = new TextEncoder().encode('[]'),
      b = new Uint8Array(20 + 2 + 4),
      v = new DataView(b.buffer);
    [1, 1, 10, 20, 2].forEach((n, i) => v.setUint32(i * 4, n, true));
    b.set(warn, 20);
    b.set([1, 2, 3, 255], 22);
    const p = unpack(b.buffer);
    expect([p.width, p.height, p.full, [...p.data]]).toEqual([1, 1, [10, 20], [1, 2, 3, 255]]);
  });
  it('always gives a next step', () => {
    expect(asError(new Error('x'))).toEqual({ code: 'workerCrashed' });
    expect(explain({ code: 'diskFull' }).next).not.toBe('');
    expect(explain({ code: 'sizeUnreachable', maxBytes: 1, smallestBytes: 51_000, width: 1, height: 1 }).title).toContain(
      '51 KB',
    );
  });
});

describe('photographed pages', () => {
  const q = [
    { x: 0.2, y: 0.1 },
    { x: 0.8, y: 0.2 },
    { x: 0.9, y: 0.9 },
    { x: 0.1, y: 0.8 },
  ];
  const near = (a: typeof q, b: typeof q) =>
    a.forEach((p, i) => {
      expect(p.x).toBeCloseTo(b[i]!.x);
      expect(p.y).toBeCloseTo(b[i]!.y);
    });
  it('keeps corners in order through every turn and mirror', () => {
    for (const f of Object.values(turnedSheet)) expect(simple(f(q))).toBe(true);
    near(turnedSheet.left(turnedSheet.right(q)), q);
    near(turnedSheet.h(turnedSheet.h(q)), q);
    near(turnedSheet.right(turnedSheet.right(q)), turnedSheet.h(turnedSheet.v(q)));
  });
  it('swaps the size after a quarter turn', () => {
    const s = { ...fresh('jpeg', false), sheet: q },
      [w, h] = flat(1500, 2000, s);
    expect(flat(1500, 2000, { ...s, turn: 90, sheet: turnedSheet.right(q) })).toEqual([h, w]);
    expect(operations(s)[1]).toEqual({ op: 'straighten-page', corners: q });
  });
  it('refuses crossed corners', () => {
    expect(simple([q[0]!, q[2]!, q[1]!, q[3]!])).toBe(false);
  });
});

describe('text with looks', () => {
  const span = (from: number, to: number, bold = false) => ({
    from,
    to,
    font: 'Serif',
    size: 12,
    colour: '#000000',
    bold,
    italic: false,
    underline: false,
    strike: false,
  });
  const spans = [span(0, 6), span(6, 10, true), span(10, 14)],
    text = 'Hello bold end';
  it('changes only the chosen part', () => {
    const p = restyle(split(text, spans), 8, 12, { italic: true }, spans);
    expect(joined(p)).toBe(text);
    expect(changes(p)).toEqual([
      { from: 8, to: 10, italic: true },
      { from: 10, to: 12, italic: true },
    ]);
  });
  it('sees going back as no change', () => {
    const p = restyle(restyle(split(text, spans), 0, 14, { bold: true }, spans), 0, 14, { bold: false }, spans);
    expect(changes(p)).toEqual([{ from: 6, to: 10, bold: false }]);
    expect(changes(restyle(p, 6, 10, { bold: true }, spans))).toEqual([]);
  });
  it('counts characters the way the engine does', () => {
    const s = [span(0, 4)];
    expect(changes(restyle(split('a😀b', s), 3, 4, { size: 20 }, s))).toEqual([{ from: 3, to: 4, size: 20 }]);
  });
  it('keeps text readable while typing', () => {
    expect(behind('#ffffff')).not.toBe('#ffffff');
    expect(behind('#102030')).toBe('#ffffff');
    expect(screenFont('ABCDEF+TimesNewRomanPS-BoldMT')).toContain('serif');
  });
});

describe('things on a page', () => {
  const box = (x: number, y: number, w = 10, h = 10) => ({ x, y, w, h }),
    ref = (index: number, a: ReturnType<typeof box>) => ({ kind: 'shape' as const, index, area: a });
  it('follows them through a change', () => {
    const before = [ref(0, box(0, 0)), ref(1, box(20, 0))],
      from = union(before.map((b) => b.area));
    // A quarter turn puts the left one on top.
    const now = [ref(4, box(10, 10)), ref(5, box(10, -10)), ref(6, box(90, 90))];
    expect(follow(before, now, { from, to: from, angle: 90 }).map((f) => f.index)).toEqual([5, 4]);
    expect(follow(before, [ref(9, box(0, 0)), ref(10, box(0, 0))], { from, to: from }).map((f) => f.index)).toEqual([10]);
  });
  it('knows what lies inside a dragged box', () => {
    expect(inside(box(1, 1), box(0, 0, 20, 20))).toBe(true);
    expect(inside(box(15, 1), box(0, 0, 20, 20))).toBe(false);
  });
});

it('passes PDF quality controls through target searches and requires reconstruction consent', () => {
  const t = toolById('compress-pdf');
  if (t?.view !== 'form') throw Error('missing compression tool');
  const v = { ...start(t.fields), preset: 'target', dpi: 110, quality: 64, limit: 500000 };
  expect(t.build(v, []).steps[0]).toMatchObject({ preset: 'screen', maxBytes: 500000, dpi: 110, quality: 64 });
  expect(problems(t.fields, { ...v, limit: null })).toHaveProperty('limit');
  expect(problems(t.fields, { ...v, preset: 'reconstruct' })).toHaveProperty('approve');
  expect(byteLimit(1.25, 'GB')).toBe(1250000000);
});
