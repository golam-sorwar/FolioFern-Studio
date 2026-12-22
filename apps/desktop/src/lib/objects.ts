/** Geometry for moving things that are already on a page. */
import type { Area } from '@/bindings/Area';
import type { ObjectKind } from '@/bindings/ObjectKind';
import type { ObjectRef } from '@/bindings/ObjectRef';
import type { PageContent } from '@/bindings/PageContent';

/** Pages drawn from thousands of strokes stay responsive; a dragged box still finds every one of them. */
export const SHOWN_SHAPES = 400;
const size = (a: Area) => a.w * a.h;

/** Everything that can be arranged, larger things first so that smaller ones stay reachable. */
export function things(c: PageContent): ObjectRef[] {
  const take = (kind: ObjectKind, l: { index: number; area: Area }[]) => l.map(({ index, area }) => ({ kind, index, area }));
  return [...take('shape', c.shapes), ...take('picture', c.images), ...take('text', c.blocks)].sort(
    (a, b) => size(b.area) - size(a.area),
  );
}
export function union(l: Area[]): Area {
  const x = Math.min(...l.map((a) => a.x)),
    y = Math.min(...l.map((a) => a.y));
  return { x, y, w: Math.max(...l.map((a) => a.x + a.w)) - x, h: Math.max(...l.map((a) => a.y + a.h)) - y };
}
export const inside = (a: Area, b: Area) =>
  a.x >= b.x - 0.5 && a.y >= b.y - 0.5 && a.x + a.w <= b.x + b.w + 0.5 && a.y + a.h <= b.y + b.h + 0.5;
export const isSame = (a: ObjectRef, b: ObjectRef) => a.kind === b.kind && a.index === b.index;

export interface Move {
  from: Area;
  to: Area;
  angle?: number;
  flipH?: boolean;
  flipV?: boolean;
}
/** Where the middle of something ends up. */
export function landed(a: Area, m: Move): { x: number; y: number } {
  const k = (v: number, w: number) => (w > 0.001 ? v / w : 1),
    x = (a.x + a.w / 2 - m.from.x - m.from.w / 2) * k(m.to.w, m.from.w) * (m.flipH ? -1 : 1),
    y = (a.y + a.h / 2 - m.from.y - m.from.h / 2) * k(m.to.h, m.from.h) * (m.flipV ? -1 : 1),
    t = ((m.angle ?? 0) * Math.PI) / 180;
  return {
    x: m.to.x + m.to.w / 2 + x * Math.cos(t) - y * Math.sin(t),
    y: m.to.y + m.to.h / 2 + x * Math.sin(t) + y * Math.cos(t),
  };
}
/** Finds the same things after a change, since their numbers may differ. */
export function follow(before: ObjectRef[], now: ObjectRef[], m: Move): ObjectRef[] {
  const left = [...now],
    out: ObjectRef[] = [];
  for (const b of before) {
    const p = landed(b.area, m),
      far = (o: ObjectRef) => Math.hypot(o.area.x + o.area.w / 2 - p.x, o.area.y + o.area.h / 2 - p.y);
    let best: ObjectRef | null = null;
    // Copies are drawn last, so of two equally close things the later one is meant.
    for (const o of left)
      if (
        o.kind === b.kind &&
        far(o) < 5 &&
        (!best || far(o) < far(best) - 0.05 || (far(o) < far(best) + 0.05 && o.index > best.index))
      )
        best = o;
    if (!best) continue;
    out.push(best);
    left.splice(left.indexOf(best), 1);
  }
  return out;
}

export type Align = 'left' | 'centre' | 'right' | 'top' | 'middle' | 'bottom';
/** New places that line things up inside a box. */
export function aligned(l: Area[], how: Align, box: Area = union(l)): Area[] {
  return l.map((a) => {
    switch (how) {
      case 'left':
        return { ...a, x: box.x };
      case 'centre':
        return { ...a, x: box.x + (box.w - a.w) / 2 };
      case 'right':
        return { ...a, x: box.x + box.w - a.w };
      case 'top':
        return { ...a, y: box.y };
      case 'middle':
        return { ...a, y: box.y + (box.h - a.h) / 2 };
      case 'bottom':
        return { ...a, y: box.y + box.h - a.h };
    }
  });
}
/** New places with equal gaps; the outer two stay where they are. */
export function spread(l: Area[], axis: 'x' | 'y'): Area[] {
  const size = axis === 'x' ? 'w' : 'h',
    order = l.map((_, i) => i).sort((a, b) => l[a]![axis] + l[a]![size] / 2 - l[b]![axis] - l[b]![size] / 2),
    box = union(l),
    gap = (box[size] - l.reduce((s, a) => s + a[size], 0)) / Math.max(1, l.length - 1),
    out = [...l];
  let at = box[axis];
  for (const i of order) {
    out[i] = { ...l[i]!, [axis]: at };
    at += l[i]![size] + gap;
  }
  return out;
}

/** A line shown while something snaps to it: upright at x, or level at y. */
export interface Guide {
  axis: 'x' | 'y';
  at: number;
}
/** Moves or sizes a box so that its edges or middle meet something close by. `edges` limits what may move when resizing. */
export function snap(
  a: Area,
  to: { x: number[]; y: number[] },
  near: number,
  edges?: { l: boolean; r: boolean; t: boolean; b: boolean },
): { area: Area; guides: Guide[] } {
  const area = { ...a },
    guides: Guide[] = [];
  const one = (axis: 'x' | 'y', size: 'w' | 'h', low: boolean, high: boolean) => {
    const from = a[axis],
      len = a[size],
      spots = edges ? [low && 0, high && 1].filter((v) => v !== false) : [0, 0.5, 1];
    let best: { d: number; at: number; k: number } | null = null;
    for (const k of spots)
      for (const at of to[axis]) {
        const d = at - (from + len * k);
        if (Math.abs(d) <= near && (!best || Math.abs(d) < Math.abs(best.d) - 1e-6)) best = { d, at, k };
      }
    if (!best) return;
    if (!edges) area[axis] = from + best.d;
    else if (best.k === 0) {
      if (len - best.d < 1) return;
      area[axis] = from + best.d;
      area[size] = len - best.d;
    } else {
      if (len + best.d < 1) return;
      area[size] = len + best.d;
    }
    guides.push({ axis, at: best.at });
  };
  one('x', 'w', !!edges?.l, !!edges?.r);
  one('y', 'h', !!edges?.t, !!edges?.b);
  return { area, guides };
}
/** Edges and middles that other things offer to snap to. */
export function magnets(l: Area[], width: number, height: number, own: { x: number[]; y: number[] } = { x: [], y: [] }) {
  const x = new Set([0, width / 2, width, ...own.x]),
    y = new Set([0, height / 2, height, ...own.y]);
  for (const a of l) {
    for (const v of [a.x, a.x + a.w / 2, a.x + a.w]) x.add(v);
    for (const v of [a.y, a.y + a.h / 2, a.y + a.h]) y.add(v);
  }
  return { x: [...x], y: [...y] };
}

/** Something remembered by every place it has had, so it is found again after undo and redo. */
export interface Known {
  kind: ObjectKind;
  areas: Area[];
}
export const known = (o: ObjectRef): Known => ({ kind: o.kind, areas: [o.area] });
const close = (a: Area, b: Area) =>
  Math.abs(a.x - b.x) + Math.abs(a.y - b.y) < 0.6 && Math.abs(a.w - b.w) + Math.abs(a.h - b.h) < 0.6;
export const matches = (k: Known, o: ObjectRef) => k.kind === o.kind && k.areas.some((a) => close(a, o.area));
