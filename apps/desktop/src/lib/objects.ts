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
