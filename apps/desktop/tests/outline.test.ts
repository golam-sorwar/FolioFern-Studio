import { describe, expect, it } from 'vitest';
import type { OutlineItem } from '../src/bindings/OutlineItem';
import { flatten, indent, outdent, remove, shift } from '../src/lib/outline';

const m = (title: string, ...children: OutlineItem[]): OutlineItem => ({ title, page: 0, children });
const tree = () => [m('a', m('b'), m('c')), m('d')];
const names = (items: OutlineItem[]) => flatten(items).map((r) => '>'.repeat(r.depth) + r.item.title);

describe('bookmark tree', () => {
  it('counts through the whole tree', () => {
    expect(names(tree())).toEqual(['a', '>b', '>c', 'd']);
    expect(flatten(tree()).map((r) => r.at)).toEqual([0, 1, 2, 3]);
  });
  it('swaps neighbours on one level only and takes children along', () => {
    const r = shift(tree(), 0, 1)!;
    expect(names(r.items)).toEqual(['d', 'a', '>b', '>c']);
    expect(r.at).toBe(1);
    expect(shift(tree(), 1, -1)).toBeNull();
    expect(shift(tree(), 3, 1)).toBeNull();
  });
  it('moves in and out', () => {
    const r = indent(tree(), 3)!;
    expect(names(r.items)).toEqual(['a', '>b', '>c', '>d']);
    expect(r.at).toBe(3);
    const o = outdent(tree(), 1)!;
    expect(names(o.items)).toEqual(['a', '>c', 'b', 'd']);
    expect(o.at).toBe(2);
    expect(indent(tree(), 0)).toBeNull();
    expect(outdent(tree(), 0)).toBeNull();
  });
  it('keeps the children of a removed bookmark, and never changes what it was given', () => {
    const t = tree();
    expect(names(remove(t, 0))).toEqual(['b', 'c', 'd']);
    expect(names(t)).toEqual(['a', '>b', '>c', 'd']);
    expect(remove(t, 9)).toBe(t);
  });
});
