/** Moving bookmarks around in their tree. Positions count through the whole tree from the top. */
import type { OutlineItem } from '@/bindings/OutlineItem';

export interface Row {
  item: OutlineItem;
  depth: number;
  at: number;
}
export function flatten(items: OutlineItem[]): Row[] {
  const out: Row[] = [];
  const go = (l: OutlineItem[], depth: number) => {
    for (const item of l) {
      out.push({ item, depth, at: out.length });
      go(item.children, depth + 1);
    }
  };
  go(items, 0);
  return out;
}
interface Place {
  items: OutlineItem[];
  item: OutlineItem;
  /** The list that holds it, and its place there. */
  list: OutlineItem[];
  n: number;
  up: { item: OutlineItem; list: OutlineItem[]; n: number } | null;
}
function find(from: OutlineItem[], at: number): Place | null {
  const items = JSON.parse(JSON.stringify(from)) as OutlineItem[];
  let k = -1,
    found: Place | null = null;
  const go = (list: OutlineItem[], up: Place['up']) => {
    for (const [n, item] of list.entries()) {
      if (++k === at) found = { items, item, list, n, up };
      if (!found) go(item.children, { item, list, n });
    }
  };
  go(items, null);
  return found;
}
type Change = { items: OutlineItem[]; at: number } | null;
const done = (p: Place): Change => ({ items: p.items, at: flatten(p.items).findIndex((r) => r.item === p.item) });

/** Changes places with the neighbour on the same level. */
export function shift(items: OutlineItem[], at: number, by: 1 | -1): Change {
  const p = find(items, at);
  if (!p || !p.list[p.n + by]) return null;
  p.list.splice(p.n, 1);
  p.list.splice(p.n + by, 0, p.item);
  return done(p);
}
/** Becomes the last child of the one before it. */
export function indent(items: OutlineItem[], at: number): Change {
  const p = find(items, at),
    before = p?.list[p.n - 1];
  if (!p || !before) return null;
  p.list.splice(p.n, 1);
  before.children.push(p.item);
  return done(p);
}
/** Stands after its parent; those that followed it stay with the parent. */
export function outdent(items: OutlineItem[], at: number): Change {
  const p = find(items, at);
  if (!p?.up) return null;
  p.list.splice(p.n, 1);
  p.up.list.splice(p.up.n + 1, 0, p.item);
  return done(p);
}
/** Children take the place of the one that goes. */
export function remove(items: OutlineItem[], at: number): OutlineItem[] {
  const p = find(items, at);
  if (!p) return items;
  p.list.splice(p.n, 1, ...p.item.children);
  return p.items;
}
