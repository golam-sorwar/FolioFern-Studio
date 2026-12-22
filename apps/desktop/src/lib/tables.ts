/** Column lines inside a marked table area. */
import type { TableArea } from '@/bindings/TableArea';
/** The least width of a column, in points. */
const LEAST = 4;
/** Splits the widest column in the middle. */
export function addColumn(a: TableArea): number[] {
  const all = [a.area.x, ...(a.columns ?? []), a.area.x + a.area.w];
  let at = 1;
  for (let i = 1; i < all.length; i++) if (all[i]! - all[i - 1]! > all[at]! - all[at - 1]!) at = i;
  if (all[at]! - all[at - 1]! < 2 * LEAST) return all.slice(1, -1);
  all.splice(at, 0, (all[at]! + all[at - 1]!) / 2);
  return all.slice(1, -1);
}
/** Moves one line, never past its neighbours. */
export function moveColumn(a: TableArea, k: number, x: number): number[] {
  const c = [...(a.columns ?? [])],
    low = (c[k - 1] ?? a.area.x) + LEAST,
    high = (c[k + 1] ?? a.area.x + a.area.w) - LEAST;
  if (c[k] !== undefined && low <= high) c[k] = Math.min(high, Math.max(low, x));
  return c;
}
