/** Column and row lines inside a marked table area. */
import type { TableArea } from '@/bindings/TableArea';
export type Lines = 'columns' | 'rows';
/** The least width of a column and height of a row, in points. */
const LEAST = 4;
const span = ({ area: a }: TableArea, of: Lines): [number, number] => (of === 'columns' ? [a.x, a.x + a.w] : [a.y, a.y + a.h]);
/** Splits the widest column or the highest row in the middle. */
export function addLine(a: TableArea, of: Lines): number[] {
  const [from, to] = span(a, of),
    all = [from, ...(a[of] ?? []), to];
  let at = 1;
  for (let i = 1; i < all.length; i++) if (all[i]! - all[i - 1]! > all[at]! - all[at - 1]!) at = i;
  if (all[at]! - all[at - 1]! < 2 * LEAST) return all.slice(1, -1);
  all.splice(at, 0, (all[at]! + all[at - 1]!) / 2);
  return all.slice(1, -1);
}
/** Adds a line at a place, unless another one is already there. */
export function putLine(a: TableArea, of: Lines, at: number): number[] {
  const all = a[of] ?? [];
  if ([...span(a, of), ...all].some((x) => Math.abs(x - at) < LEAST)) return all;
  return [...all, at].sort((x, y) => x - y);
}
/** Moves one line, never past its neighbours. */
export function moveLine(a: TableArea, of: Lines, k: number, to: number): number[] {
  const c = [...(a[of] ?? [])],
    [from, end] = span(a, of),
    low = (c[k - 1] ?? from) + LEAST,
    high = (c[k + 1] ?? end) - LEAST;
  if (c[k] !== undefined && low <= high) c[k] = Math.min(high, Math.max(low, to));
  return c;
}
