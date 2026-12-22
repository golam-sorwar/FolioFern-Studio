<script setup lang="ts">
/** A tone curve with points to drag. Every point is a control of its own, so the arrow keys work too. */
import { computed, ref, useTemplateRef } from 'vue';
import type { Point } from '@/bindings/Point';
import { bent } from '@/lib/studio';
const props = defineProps<{ label: string; colour: string }>();
const model = defineModel<Point[]>({ required: true });
const box = useTemplateRef<SVGSVGElement>('box'),
  chosen = ref(-1);
const points = computed<Point[]>(() =>
  model.value.length
    ? model.value
    : [
        { x: 0, y: 0 },
        { x: 1, y: 1 },
      ],
);
const line = computed(() => {
  const f = bent(points.value);
  return Array.from({ length: 65 }, (_, i) => `${i ? 'L' : 'M'}${(i / 64) * 100} ${100 - f(i / 64) * 100}`).join('');
});
const round = (v: number) => Math.round(Math.min(1, Math.max(0, v)) * 1000) / 1000;
/** Points keep their order, because a curve cannot turn back. */
function place(i: number, x: number, y: number) {
  const p = points.value,
    low = i ? p[i - 1]!.x + 0.01 : 0,
    high = i < p.length - 1 ? p[i + 1]!.x - 0.01 : 1;
  model.value = p.with(i, { x: round(Math.min(high, Math.max(low, x))), y: round(y) });
}
const at = (e: PointerEvent): [number, number] => {
  const r = box.value!.getBoundingClientRect();
  return [(e.clientX - r.left) / r.width, 1 - (e.clientY - r.top) / r.height];
};
function drag(i: number, e: PointerEvent) {
  const el = e.currentTarget as Element;
  chosen.value = i;
  el.setPointerCapture(e.pointerId);
  const move = (m: Event) => place(i, ...at(m as PointerEvent)),
    up = () => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      el.removeEventListener('pointercancel', up);
    };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
function add(x: number, y: number) {
  const p = points.value;
  if (p.length >= 12 || p.some((q) => Math.abs(q.x - x) < 0.02)) return;
  const i = p.findIndex((q) => q.x > x),
    k = i < 0 ? p.length : i;
  model.value = p.toSpliced(k, 0, { x: round(x), y: round(y) });
  chosen.value = k;
}
const middle = () => {
  const p = points.value,
    gaps = p.slice(1).map((q, i) => q.x - p[i]!.x),
    i = gaps.indexOf(Math.max(...gaps)),
    x = p[i]!.x + gaps[i]! / 2;
  add(x, bent(p)(x));
};
function remove(i: number) {
  if (points.value.length <= 2 || i < 0) return;
  model.value = points.value.toSpliced(i, 1);
  chosen.value = -1;
}
function key(i: number, e: KeyboardEvent) {
  const p = points.value[i]!,
    n = e.shiftKey ? 0.05 : 0.01,
    by: Record<string, [number, number]> = { ArrowLeft: [-n, 0], ArrowRight: [n, 0], ArrowUp: [0, n], ArrowDown: [0, -n] },
    d = by[e.key];
  if (d) place(i, p.x + d[0], p.y + d[1]);
  else if (e.key === 'Delete' || e.key === 'Backspace') remove(i);
  else return;
  e.preventDefault();
  e.stopPropagation();
}
const said = (v: number) => Math.round(v * 255);
</script>
<template>
  <div class="curve">
    <div class="area">
      <svg ref="box" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true" @pointerdown="add(...at($event))">
        <path class="grid" d="M25 0V100M50 0V100M75 0V100M0 25H100M0 50H100M0 75H100M0 100L100 0" />
        <path class="line" :d="line" :style="{ stroke: props.colour }" />
      </svg>
      <button
        v-for="(p, i) in points"
        :key="i"
        type="button"
        class="knob"
        :class="{ on: chosen === i }"
        :style="{ left: `${p.x * 100}%`, top: `${100 - p.y * 100}%` }"
        :aria-label="`${label}, point ${i + 1}: ${said(p.x)} becomes ${said(p.y)}`"
        @pointerdown.prevent="drag(i, $event)"
        @focus="chosen = i"
        @dblclick="remove(i)"
        @keydown="key(i, $event)"
      />
    </div>
    <div class="row">
      <button type="button" class="link" :disabled="points.length >= 12" @click="middle">Add a point</button
      ><button type="button" class="link" :disabled="chosen < 0 || points.length <= 2" @click="remove(chosen)">
        Remove point</button
      ><button type="button" class="link" :disabled="!model.length" @click="model = []">Reset</button>
    </div>
  </div>
</template>
<style scoped>
.curve {
  display: grid;
  gap: 8px;
}
.area {
  position: relative;
  height: 170px;
  margin: 6px;
  border: 1px solid var(--line-strong);
  background: var(--sunken);
}
svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  touch-action: none;
  cursor: crosshair;
}
path {
  fill: none;
  vector-effect: non-scaling-stroke;
}
.grid {
  stroke: var(--line);
}
.line {
  stroke-width: 2;
}
.knob {
  position: absolute;
  width: 16px;
  height: 16px;
  translate: -50% -50%;
  border-radius: 50%;
  border: 2px solid var(--panel);
  background: var(--ink);
  box-shadow: 0 0 0 1px var(--line-strong);
  touch-action: none;
}
.knob.on {
  background: var(--action);
}
.row {
  gap: 14px;
}
</style>
