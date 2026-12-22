import type { HistoryItem } from '@/bindings/HistoryItem';

const start = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
/** Entries under the day they belong to, by the clock of this computer. */
export function byDay(list: HistoryItem[], now: Date): { name: string; list: HistoryItem[] }[] {
  const out: { name: string; list: HistoryItem[] }[] = [];
  const today = start(now),
    before = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  for (const h of list) {
    const d = start(new Date(h.at * 1000));
    const name = !h.at
      ? 'Earlier'
      : +d === +today
        ? 'Today'
        : +d === +before
          ? 'Yesterday'
          : d.toLocaleDateString(undefined, {
              weekday: 'long',
              day: 'numeric',
              month: 'long',
              ...(d.getFullYear() === now.getFullYear() ? {} : { year: 'numeric' }),
            });
    const last = out.at(-1);
    if (last?.name === name) last.list.push(h);
    else out.push({ name, list: [h] });
  }
  return out;
}
