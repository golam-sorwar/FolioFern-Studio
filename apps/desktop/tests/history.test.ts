import { describe, expect, it } from 'vitest';
import type { HistoryItem } from '@/bindings/HistoryItem';
import { byDay } from '@/lib/history';

const now = new Date(2026, 2, 1, 9, 0);
const item = (id: string, d: Date | null): HistoryItem => ({
  id,
  name: `${id}.pdf`,
  folder: 'Work',
  at: d ? d.getTime() / 1000 : 0,
  what: 'opened',
  file: null,
});
describe('days of the history', () => {
  it('follows the calendar and not twenty-four hours', () => {
    const d = byDay(
      [
        item('a', new Date(2026, 2, 1, 0, 1)),
        item('b', new Date(2026, 1, 28, 23, 59)),
        item('c', new Date(2026, 1, 28, 0, 0)),
        item('d', new Date(2025, 11, 24, 12, 0)),
        item('e', null),
      ],
      now,
    );
    expect(d.map((x) => x.list.map((h) => h.id).join())).toEqual(['a', 'b,c', 'd', 'e']);
    expect([d[0]!.name, d[1]!.name, d[3]!.name]).toEqual(['Today', 'Yesterday', 'Earlier']);
    expect(d[2]!.name).toContain('2025');
  });
});
