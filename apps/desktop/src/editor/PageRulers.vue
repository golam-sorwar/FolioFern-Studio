<script setup lang="ts">
/** Rulers along a page. Dragging out of one leaves a guide that things snap to; dragging it back removes it. */
import { computed, inject, ref } from 'vue';
import { editorKey } from '@/lib/editor';
import { toPt } from '@/lib/format';
import { settings } from '@/lib/store';
const props = defineProps<{ page: number; zoom: number; width: number; height: number }>();
const ed = inject(editorKey)!;
const own = computed(() => ed.guides.get(props.page) ?? { x: [], y: [] });
/** Marks at round distances that stay readable at any size. */
const step = computed(() => {
  const one = toPt(1, settings.units);
  const choices =
    settings.units === 'in' ? [0.125, 0.25, 0.5, 1, 2, 5] : settings.units === 'cm' ? [0.5, 1, 2, 5, 10] : [5, 10, 20, 50, 100];
  const by = choices.find((c) => c * one * props.zoom >= 34) ?? choices.at(-1)!;
  return { by, one };
});
const marks = (size: number) =>
  Array.from({ length: Math.floor(size / (step.value.by * step.value.one)) + 1 }, (_, i) => ({
    at: i * step.value.by * step.value.one,
    label: String(Math.round(i * step.value.by * 1000) / 1000),
  }));
const across = computed(() => marks(props.width)),
  down = computed(() => marks(props.height));
const moving = ref<{ axis: 'x' | 'y'; index: number } | null>(null);
function put(axis: 'x' | 'y', index: number, at: number | null) {
  const g = { x: [...own.value.x], y: [...own.value.y] };
  if (at === null) g[axis].splice(index, 1);
  else g[axis][index] = Math.round(at * 10) / 10;
  ed.guides.set(props.page, g);
}
function start(e: PointerEvent, axis: 'x' | 'y', index = own.value[axis].length) {
  if (e.button !== 0) return;
  e.preventDefault();
  e.stopPropagation();
  const el = e.currentTarget as HTMLElement,
    box = el.closest('.layer')!.getBoundingClientRect(),
    size = axis === 'x' ? props.width : props.height;
  const where = (m: PointerEvent) => (axis === 'x' ? m.clientX - box.left : m.clientY - box.top) / props.zoom;
  el.setPointerCapture(e.pointerId);
  moving.value = { axis, index };
  const move = (m: PointerEvent) => put(axis, index, where(m));
  const end = (m: PointerEvent) => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', end);
    el.removeEventListener('pointercancel', end);
    const at = own.value[axis][index];
    if (at !== undefined && (at < 0 || at > size || m.type === 'pointercancel')) put(axis, index, null);
    moving.value = null;
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', end);
  el.addEventListener('pointercancel', end);
}
function nudge(e: KeyboardEvent, axis: 'x' | 'y', index: number) {
  const at = own.value[axis][index]!,
    by = e.shiftKey ? 10 : 1,
    d = { x: { ArrowLeft: -by, ArrowRight: by }, y: { ArrowUp: -by, ArrowDown: by } }[axis] as Record<string, number>;
  if (e.key === 'Delete' || e.key === 'Backspace') put(axis, index, null);
  else if (d[e.key]) put(axis, index, Math.min(axis === 'x' ? props.width : props.height, Math.max(0, at + d[e.key]!)));
  else return;
  e.preventDefault();
  e.stopPropagation();
}
</script>
<template>
  <div class="ruler x num" title="Drag down for a level guide" @pointerdown="start($event, 'y')">
    <span v-for="m in across" :key="m.at" :style="{ left: `${m.at * zoom}px` }">{{ m.label }}</span>
  </div>
  <div class="ruler y num" title="Drag right for an upright guide" @pointerdown="start($event, 'x')">
    <span v-for="m in down" :key="m.at" :style="{ top: `${m.at * zoom}px` }">{{ m.label }}</span>
  </div>
  <template v-for="axis in ['x', 'y'] as const" :key="axis"
    ><div
      v-for="(g, i) in own[axis]"
      :key="i"
      class="guide"
      :class="[axis, { on: moving?.axis === axis && moving.index === i }]"
      :style="axis === 'x' ? { left: `${g * zoom}px` } : { top: `${g * zoom}px` }"
      tabindex="0"
      role="separator"
      :aria-orientation="axis === 'x' ? 'vertical' : 'horizontal'"
      :aria-label="`Guide at ${Math.round(g)} points. Use arrow keys to move, Delete to remove`"
      @pointerdown="start($event, axis, i)"
      @keydown="nudge($event, axis, i)"
  /></template>
</template>
<style scoped>
.ruler {
  position: absolute;
  background: var(--panel);
  color: var(--muted);
  font-size: 9px;
  line-height: 14px;
  overflow: hidden;
  user-select: none;
  touch-action: none;
}
.ruler.x {
  left: 0;
  right: 0;
  top: -16px;
  height: 14px;
  cursor: row-resize;
}
.ruler.y {
  top: 0;
  bottom: 0;
  left: -20px;
  width: 18px;
  cursor: col-resize;
}
.ruler span {
  position: absolute;
  padding-left: 2px;
}
.x span {
  top: 0;
  bottom: 0;
  border-left: 1px solid var(--line-strong);
}
.y span {
  left: 0;
  right: 0;
  padding: 0;
  text-align: center;
  border-top: 1px solid var(--line-strong);
}
.guide {
  position: absolute;
  z-index: 3;
  touch-action: none;
}
.guide::before {
  content: '';
  position: absolute;
  background: #0f8fb3;
}
.guide.x {
  top: 0;
  bottom: 0;
  width: 7px;
  translate: -3px 0;
  cursor: col-resize;
}
.guide.x::before {
  left: 3px;
  top: 0;
  bottom: 0;
  width: 1px;
}
.guide.y {
  left: 0;
  right: 0;
  height: 7px;
  translate: 0 -3px;
  cursor: row-resize;
}
.guide.y::before {
  top: 3px;
  left: 0;
  right: 0;
  height: 1px;
}
.guide:focus-visible::before,
.guide.on::before {
  background: #d6336c;
}
</style>
