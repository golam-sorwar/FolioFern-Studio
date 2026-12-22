import { describe, expect, it } from 'vitest';
import { bothSides, fromFeeder, interleave, modeName, sourceName, usual } from '@/lib/scan';
import { addColumn, moveColumn } from '@/lib/tables';

describe('scanned sheets', () => {
  it('puts the backs of a turned pile between their fronts', () => {
    expect(interleave(['1', '3', '5'], ['6', '4', '2'])).toEqual(['1', '2', '3', '4', '5', '6']);
    expect(interleave(['1', '3'], ['2', '4'], false)).toEqual(['1', '2', '3', '4']);
  });
  it('keeps every page when a side is missing', () => {
    expect(interleave(['1', '3', '5'], ['4', '2'])).toHaveLength(5);
    expect(interleave(['1'], ['x', '2'])).toEqual(['1', '2', 'x']);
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
  });
});

describe('column lines', () => {
  const area = { page: 0, area: { x: 100, y: 0, w: 200, h: 50 }, columns: [150], rows: [] };
  it('splits the widest column', () => {
    expect(addColumn(area)).toEqual([150, 225]);
    expect(addColumn({ ...area, area: { ...area.area, w: 6 }, columns: [] })).toEqual([]);
  });
  it('never moves a line past its neighbours', () => {
    const a = { ...area, columns: [150, 200] };
    expect(moveColumn(a, 0, 500)).toEqual([196, 200]);
    expect(moveColumn(a, 1, 0)).toEqual([150, 154]);
    expect(moveColumn(a, 0, -5)).toEqual([104, 200]);
  });
});
