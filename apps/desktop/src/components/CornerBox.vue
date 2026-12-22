<script setup lang="ts">
/** Four corners of a sheet of paper, each moved by pointer or arrow keys. Positions are fractions of the parent. */
import { computed, useTemplateRef } from 'vue';
import type { Point } from '@/bindings/Point';
import { simple } from '@/lib/studio';
const props = defineProps<{ corners: Point[] }>();
const emit = defineEmits<{ change: [Point[]]; done: [] }>();
const names = ['Top left', 'Top right', 'Bottom right', 'Bottom left'],
  root = useTemplateRef<HTMLElement>('root');
const pct = (n: number) => `${n * 100}%`,
  shape = computed(() => props.corners.map((p) => `${p.x * 100},${p.y * 100}`).join(' '));
function move(i: number, x: number, y: number) {
  const next = props.corners.map((p, n) => (n === i ? { x: Math.min(1, Math.max(0, x)), y: Math.min(1, Math.max(0, y)) } : p));
  // A sheet cannot fold over itself.
  if (simple(next)) emit('change', next);
}
function drag(e: PointerEvent, i: number) {
  if (e.button !== 0) return;
  const el = e.currentTarget as HTMLElement,
    r = root.value!.getBoundingClientRect(),
    p = props.corners[i]!,
    dx = p.x - (e.clientX - r.left) / r.width,
    dy = p.y - (e.clientY - r.top) / r.height;
  el.setPointerCapture(e.pointerId);
  const go = (m: PointerEvent) => move(i, (m.clientX - r.left) / r.width + dx, (m.clientY - r.top) / r.height + dy);
  const up = () => {
    el.removeEventListener('pointermove', go);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    emit('done');
  };
  el.addEventListener('pointermove', go);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
function key(e: KeyboardEvent, i: number) {
  const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key],
    p = props.corners[i]!,
    k = e.shiftKey ? 0.02 : 0.002;
  if (!d) return;
  e.preventDefault();
  move(i, p.x + d[0]! * k, p.y + d[1]! * k);
}
</script>
<template>
  <div ref="root" class="corners">
    <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
      <path fill-rule="evenodd" class="shade" :d="`M0 0H100V100H0ZM${shape.replaceAll(' ', 'L')}Z`" />
      <polygon :points="shape" />
    </svg>
    <button
      v-for="(p, i) in corners"
      :key="i"
      type="button"
      :aria-label="`${names[i]} corner`"
      :style="{ left: pct(p.x), top: pct(p.y) }"
      @pointerdown.stop.prevent="
        ($event.currentTarget as HTMLElement).focus();
        drag($event, i);
      "
      @keydown="key($event, i)"
      @keyup="emit('done')"
    />
  </div>
</template>
<style scoped>
.corners,
svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
}
.shade {
  fill: rgb(10 18 14 / 0.5);
}
polygon {
  fill: none;
  stroke: #fff;
  stroke-width: 2;
  vector-effect: non-scaling-stroke;
  filter: drop-shadow(0 0 1px rgb(0 0 0 / 0.7));
}
button {
  position: absolute;
  width: 32px;
  height: 32px;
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
  border: 3px solid var(--action);
  box-shadow: 0 1px 4px rgb(0 0 0 / 0.5);
}
</style>
