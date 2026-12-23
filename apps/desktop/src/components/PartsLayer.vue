<script setup lang="ts">
/** Several four-sided parts of a picture, marked by pointer or keyboard. Positions are fractions of the parent. */
import { useTemplateRef } from 'vue';
import type { Point } from '@/bindings/Point';
import { simple } from '@/lib/studio';
const parts = defineModel<Point[][]>({ required: true }),
  on = defineModel<number>('on', { required: true });
const root = useTemplateRef<HTMLElement>('root'),
  corners = ['Top left', 'Top right', 'Bottom right', 'Bottom left'];
const put = (i: number, q: Point[]) => {
  parts.value = parts.value.map((p, n) => (n === i ? q : p));
};
/** Moves a part as a whole, as far as the picture reaches. */
function shift(i: number, q: Point[], dx: number, dy: number) {
  const x = q.map((p) => p.x),
    y = q.map((p) => p.y),
    mx = Math.max(-Math.min(...x), Math.min(1 - Math.max(...x), dx)),
    my = Math.max(-Math.min(...y), Math.min(1 - Math.max(...y), dy));
  put(
    i,
    q.map((p) => ({ x: p.x + mx, y: p.y + my })),
  );
}
function corner(i: number, n: number, x: number, y: number) {
  const q = parts.value[i]!.map((p, k) => (k === n ? { x: Math.min(1, Math.max(0, x)), y: Math.min(1, Math.max(0, y)) } : p));
  if (simple(q)) put(i, q);
}
function drag(e: PointerEvent, go: (x: number, y: number) => void, end?: () => void) {
  if (e.button !== 0) return;
  const el = root.value!;
  el.setPointerCapture(e.pointerId);
  const at = (m: PointerEvent) => {
    const r = el.getBoundingClientRect();
    return [(m.clientX - r.left) / r.width, (m.clientY - r.top) / r.height] as const;
  };
  const move = (m: PointerEvent) => go(...at(m));
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    end?.();
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
const spot = (e: PointerEvent) => {
  const r = root.value!.getBoundingClientRect();
  return { x: (e.clientX - r.left) / r.width, y: (e.clientY - r.top) / r.height };
};
/** A new part grows from where the pointer went down. */
function draw(e: PointerEvent) {
  if (e.button !== 0) return;
  const a = spot(e),
    before = parts.value,
    i = before.length;
  drag(e, (x, y) => {
    const [u, v] = [Math.min(1, Math.max(0, x)), Math.min(1, Math.max(0, y))],
      [l, r, t, b] = [Math.min(a.x, u), Math.max(a.x, u), Math.min(a.y, v), Math.max(a.y, v)];
    if (r - l < 0.02 || b - t < 0.02) return;
    parts.value = [
      ...before,
      [
        { x: l, y: t },
        { x: r, y: t },
        { x: r, y: b },
        { x: l, y: b },
      ],
    ];
    on.value = i;
  });
}
function pick(e: PointerEvent, i: number) {
  on.value = i;
  const a = spot(e),
    q = parts.value[i]!;
  drag(e, (x, y) => shift(i, q, x - a.x, y - a.y));
}
function hold(e: PointerEvent, n: number) {
  const a = spot(e),
    p = parts.value[on.value]![n]!;
  drag(e, (x, y) => corner(on.value, n, p.x + x - a.x, p.y + y - a.y));
}
const way = (e: KeyboardEvent) => {
  const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key],
    k = e.shiftKey ? 0.02 : 0.004;
  if (d) e.preventDefault();
  return d && [d[0]! * k, d[1]! * k];
};
function key(e: KeyboardEvent, i: number) {
  if (e.key === 'Enter' || e.key === ' ') {
    e.preventDefault();
    on.value = i;
  }
  const d = way(e);
  if (d) shift(i, parts.value[i]!, d[0]!, d[1]!);
}
function nudge(e: KeyboardEvent, n: number) {
  const d = way(e),
    p = parts.value[on.value]![n]!;
  if (d) corner(on.value, n, p.x + d[0]!, p.y + d[1]!);
}
const shape = (q: Point[]) => q.map((p) => `${p.x * 100},${p.y * 100}`).join(' ');
const middle = (q: Point[], k: 'x' | 'y') => `${q.reduce((n, p) => n + p[k], 0) * 25}%`;
</script>
<template>
  <div ref="root" class="parts" @pointerdown.prevent="draw">
    <svg viewBox="0 0 100 100" preserveAspectRatio="none">
      <polygon
        v-for="(q, i) in parts"
        :key="i"
        :points="shape(q)"
        :class="{ on: on === i }"
        tabindex="0"
        role="button"
        :aria-pressed="on === i"
        :aria-label="`Part ${i + 1}. Use arrow keys to move`"
        @pointerdown.stop.prevent="pick($event, i)"
        @focus="on = i"
        @keydown="key($event, i)"
      />
    </svg>
    <span v-for="(q, i) in parts" :key="i" class="n" :style="{ left: middle(q, 'x'), top: middle(q, 'y') }" aria-hidden="true">{{
      i + 1
    }}</span>
    <template v-if="parts[on]">
      <button
        v-for="(p, n) in parts[on]"
        :key="`${on}-${n}`"
        type="button"
        :aria-label="`${corners[n]} corner of part ${on + 1}`"
        :style="{ left: `${p.x * 100}%`, top: `${p.y * 100}%` }"
        @pointerdown.stop.prevent="
          ($event.currentTarget as HTMLElement).focus();
          hold($event, n);
        "
        @keydown="nudge($event, n)"
      />
    </template>
  </div>
</template>
<style scoped>
.parts,
svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
}
.parts {
  cursor: crosshair;
  touch-action: none;
}
svg {
  overflow: visible;
}
polygon {
  fill: rgb(26 127 212 / 0.14);
  stroke: #1a7fd4;
  stroke-width: 1.5;
  vector-effect: non-scaling-stroke;
  cursor: move;
}
polygon.on {
  stroke-width: 3;
}
polygon:focus-visible {
  outline: none;
  fill: rgb(26 127 212 / 0.28);
}
.n {
  position: absolute;
  translate: -50% -50%;
  min-width: 24px;
  padding: 2px 6px;
  border-radius: 12px;
  background: #1a7fd4;
  color: #fff;
  font-size: 13px;
  font-weight: 600;
  text-align: center;
  pointer-events: none;
}
button {
  position: absolute;
  width: 28px;
  height: 28px;
  translate: -50% -50%;
  cursor: move;
  touch-action: none;
  border-radius: 50%;
}
button::after {
  content: '';
  position: absolute;
  inset: 8px;
  border-radius: 50%;
  background: #fff;
  border: 2px solid #1a7fd4;
  box-shadow: 0 1px 3px rgb(0 0 0 / 0.4);
}
</style>
