<script setup lang="ts">
import { ref } from 'vue';
import type { Point } from '@/bindings/Point';
import ModalDialog from '@/components/ModalDialog.vue';
const emit = defineEmits<{ close: []; done: [{ points: Point[]; breaks: number[] }] }>();
const points = ref<Point[]>([]),
  breaks = ref<number[]>([]);
function down(e: PointerEvent) {
  const el = e.currentTarget as SVGElement,
    r = el.getBoundingClientRect(),
    add = (m: PointerEvent) => points.value.push({ x: m.clientX - r.left, y: m.clientY - r.top });
  el.setPointerCapture(e.pointerId);
  if (points.value.length) breaks.value.push(points.value.length);
  add(e);
  const move = (m: PointerEvent) => {
    const l = points.value.at(-1)!;
    if (Math.hypot(m.clientX - r.left - l.x, m.clientY - r.top - l.y) > 1.5) add(m);
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
}
const path = () =>
  points.value.map((p, i) => `${i === 0 || breaks.value.includes(i) ? 'M' : 'L'}${p.x.toFixed(1)} ${p.y.toFixed(1)}`).join('');
</script>
<template>
  <ModalDialog title="Draw your signature" class="pad" @close="emit('close')">
    <svg class="sheet" role="img" aria-label="Signature area" @pointerdown="down"><path :d="path()" /></svg>
    <p class="muted">
      This adds a picture of your signature. It doesn’t certify who signed or protect the document from changes.
    </p>
    <div class="actions">
      <button
        type="button"
        class="btn quiet"
        :disabled="!points.length"
        @click="
          points = [];
          breaks = [];
        "
      >
        Clear</button
      ><button type="button" class="btn" @click="emit('close')">Cancel</button
      ><button type="button" class="btn primary" :disabled="points.length < 3" @click="emit('done', { points, breaks })">
        Use signature
      </button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.pad :deep(.dialog) {
  width: 560px;
}
.sheet {
  width: 100%;
  height: 200px;
  background: linear-gradient(transparent 150px, #c9d3ce 150px 151px, transparent 151px) #fff;
  border-radius: var(--r);
  border: 1px solid var(--line-strong);
  touch-action: none;
  cursor: crosshair;
}
path {
  fill: none;
  stroke: #16325c;
  stroke-width: 2.5;
  stroke-linecap: round;
  stroke-linejoin: round;
}
</style>
