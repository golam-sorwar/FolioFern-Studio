import { describe, expect, it } from 'vitest';
import {
  apart,
  arriving,
  bothSides,
  cutting,
  dateIn,
  fromFeeder,
  grown,
  halves,
  interleave,
  lines,
  modeName,
  quick,
  receiptName,
  same,
  size,
  sourceName,
  steps,
  untouched,
  usual,
  waiting,
} from '@/lib/scan';
import { addLine, moveLine, putLine } from '@/lib/tables';

describe('scanned sheets', () => {
  it('puts the backs of a turned pile between their fronts', () => {
    expect(interleave(['1', '3', '5'], ['6', '4', '2'])).toEqual(['1', '2', '3', '4', '5', '6']);
    expect(interleave(['1', '3'], ['2', '4'], false)).toEqual(['1', '2', '3', '4']);
  });
  it('keeps every page when a side is missing', () => {
    expect(interleave(['1', '3', '5'], ['4', '2'])).toHaveLength(5);
    expect(interleave(['1'], ['x', '2'])).toEqual(['1', '2', 'x']);
  });
  it('leaves a gap where a back is known to be missing', () => {
    // The feeder took two of three backs, and the person saw that the second sheet has none.
    expect(interleave(['1', '3', '5'], ['6', '2'], true, [1], () => '?')).toEqual(['1', '2', '3', '?', '5', '6']);
    expect(interleave(['1', '3', '5'], ['4', '2'], true, [], () => '?')).toEqual(['1', '2', '3', '4', '5', '?']);
    expect(interleave(['1', '3', '5'], ['2', '4', '6'], false, [], () => '?')).toEqual(['1', '2', '3', '4', '5', '6']);
  });
  it('tells which backs come first', () => {
    expect([arriving(3, true), arriving(11, true), arriving(11, false), arriving(1, true), arriving(0, true)]).toEqual([
      [6, 4, 2],
      [22, 20, 18],
      [2, 4, 6],
      [2],
      [],
    ]);
  });
  it('keeps one pile together over a jam', () => {
    let p = grown(null, 2, 4, true, true);
    expect(p).toEqual({ from: 2, count: 4, backs: 0, broken: true });
    // Nothing arrived because the paper was still stuck.
    p = grown(p, 6, 0, true, true);
    p = grown(p, 6, 3, false, true);
    expect(p).toEqual({ from: 2, count: 7, backs: 0, broken: false });
    // A pile that ended by itself is complete, so the next one is another pile.
    expect(grown(p, 9, 5, false, true)).toEqual({ from: 9, count: 5, backs: 0, broken: false });
    expect(grown(p, 9, 6, false, false)).toBeNull();
    expect([waiting({ ...p!, backs: 3 }), waiting({ ...p!, backs: 7 }), waiting(p), waiting(null)]).toEqual([
      true,
      false,
      false,
      false,
    ]);
  });
  it('finds a scanner again after its cable was out', () => {
    const a = { id: 'usb:001:004', name: 'Flat 100' },
      b = { id: 'usb:001:009', name: 'Flat 100' },
      c = { id: 'usb:001:005', name: 'Feed 200' };
    expect(same([c, a], a)).toBe(a);
    expect(same([c, b], a)).toBe(b);
    expect(same([c, b, { ...b, id: 'usb:002:001' }], a)).toBeUndefined();
    expect(same([c], a)).toBeUndefined();
    expect(same([c], undefined)).toBeUndefined();
  });
  it('turns choices into steps, and none into none', () => {
    expect(steps(untouched())).toEqual([]);
    expect(steps({ ...untouched(), turn: -90, upright: true, level: true, look: 'grey' })).toEqual([
      { op: 'tidy-page', upright: true },
      { op: 'rotate', degrees: 270 },
      { op: 'tidy-page', level: true, edges: false, holes: false },
      { op: 'clean-page', look: 'grey' },
      { op: 'encode', format: 'png' },
    ]);
    expect(steps({ ...untouched(), turn: 360 })).toEqual([]);
  });
  it('cuts an open book in the middle', () => {
    const [l, r] = halves(false);
    expect([size(l!), size(r!), l![1]!.x, r![0]!.x]).toEqual([0.5, 0.5, 0.5, 0.5]);
    expect(halves(true)[0]).toEqual(r);
    expect(cutting(l!)[0]).toEqual({ op: 'straighten-page', corners: l });
  });
  it('names sources and colours in plain words', () => {
    expect(['Flatbed', 'ADF Front', 'ADF Duplex', 'Automatic Document Feeder', 'Tray'].map(sourceName)).toEqual([
      'Glass',
      'Feeder',
      'Feeder, both sides',
      'Feeder',
      'Tray',
    ]);
    expect(['Lineart', 'Gray', 'Color'].map(modeName)).toEqual(['Black and white', 'Greyscale', 'Colour']);
    expect(fromFeeder('Flatbed') || bothSides('ADF Front')).toBe(false);
    expect([usual([75, 150, 600]), usual([]), usual([200, 300, 400])]).toEqual([150, 0, 300]);
    expect([quick([50, 75, 300]), quick([30, 60]), quick([])]).toEqual([75, 60, 0]);
  });
});

describe('lines of a table', () => {
  const area = { page: 0, area: { x: 100, y: 0, w: 200, h: 50 }, columns: [150], rows: [] };
  it('splits the widest column', () => {
    expect(addLine(area, 'columns')).toEqual([150, 225]);
    expect(addLine({ ...area, area: { ...area.area, w: 6 }, columns: [] }, 'columns')).toEqual([]);
  });
  it('never moves a line past its neighbours', () => {
    const a = { ...area, columns: [150, 200] };
    expect(moveLine(a, 'columns', 0, 500)).toEqual([196, 200]);
    expect(moveLine(a, 'columns', 1, 0)).toEqual([150, 154]);
    expect(moveLine(a, 'columns', 0, -5)).toEqual([104, 200]);
  });
  it('changes rows in the same way', () => {
    const a = { ...area, rows: [10, 20] };
    expect(addLine(a, 'rows')).toEqual([10, 20, 35]);
    expect(moveLine(a, 'rows', 1, 90)).toEqual([10, 46]);
    expect(putLine(a, 'rows', 15)).toEqual([10, 15, 20]);
    expect(putLine(a, 'rows', 21)).toEqual([10, 20]);
  });
});

describe('names of receipts', () => {
  it('reads a date only when it has one meaning', () => {
    expect(dateIn('Date 2026-03-04 12:01')).toBe('2026-03-04');
    expect(dateIn('23/12/2026')).toBe('2026-12-23');
    expect(dateIn('12/23/2026')).toBe('2026-12-23');
    expect(dateIn('04.03.2026')).toBe('2026-03-04');
    expect(dateIn('3 Dec 2026')).toBe('2026-12-03');
    expect(dateIn('December 3, 2026')).toBe('2026-12-03');
    // The third of April or the fourth of March.
    expect(dateIn('03/04/2026')).toBeNull();
    expect(dateIn('31/02/2026')).toBeNull();
    expect(dateIn('Tel 0123-4567 890')).toBeNull();
  });
  it('uses the shop and the date, and nothing it did not read', () => {
    expect(receiptName(['* * *', 'Corner: Bakery', '12 Mill Lane 4455', '3 Dec 2026 09:14', 'Total 4.20'])).toBe(
      '2026-12-03 Corner Bakery',
    );
    expect(receiptName(['Corner Bakery', 'Total 4.20'])).toBe('Corner Bakery');
    expect(receiptName(['4.20', '--'])).toBeNull();
    expect(receiptName([])).toBeNull();
  });
  it('joins words into lines and keeps names apart', () => {
    const w = (text: string, line: number, space = true) => ({
      text,
      line,
      block: 0,
      space,
      confidence: 90,
      area: { x: 0, y: 0, w: 1, h: 1 },
    });
    expect(lines({ words: [w('Corner', 0), w('Bakery', 0, false), w('Total', 1)] })).toEqual(['Corner Bakery', 'Total']);
    expect(apart(['Shop', 'shop', 'Shop (2)', 'Shop'])).toEqual(['Shop', 'shop (2)', 'Shop (2) (2)', 'Shop (3)']);
  });
});
