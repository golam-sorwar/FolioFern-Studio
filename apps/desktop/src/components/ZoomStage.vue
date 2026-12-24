<script setup lang="ts">
/** Neutral stage with fit, zoom about the pointer, and panning by wheel, Space or middle button. */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue';
import { typing, useVisible } from '@/lib/shortcuts';
import AppIcon from './AppIcon.vue';
const props = withDefaults(
  defineProps<{
    width: number;
    height: number;
    pan?: boolean;
    pad?: number;
    /** Another stage decides the scale. */ led?: boolean;
  }>(),
  {
    pan: false,
    led: false,
    pad: 28,
  },
);
const zoom = defineModel<number>('zoom', { required: true });
const emit = defineEmits<{ scrolled: [] }>();
const root = useTemplateRef<HTMLElement>('root'),
  size = ref({ w: 0, h: 0 }),
  fitted = ref(!props.led),
  space = ref(false),
  drag = ref(false);
const fitZoom = computed(() =>
  Math.min(
    1,
    Math.max(0.01, Math.min((size.value.w - props.pad * 2) / props.width, (size.value.h - props.pad * 2) / props.height)),
  ),
);
const grab = computed(() => props.pan || space.value);
const visible = useVisible();
let watcher: ResizeObserver | null = null;
function fit() {
  fitted.value = true;
  zoom.value = fitZoom.value;
}
/** Keeps the picture point under (cx, cy) still while the scale changes. */
function zoomTo(z: number, cx = size.value.w / 2, cy = size.value.h / 2) {
  const el = root.value,
    next = Math.min(32, Math.max(Math.min(0.05, fitZoom.value), z));
  if (!el || next === zoom.value) return;
  const k = next / zoom.value,
    off = (box: number, len: number) => Math.max(props.pad, (box - len) / 2);
  const ox = off(size.value.w, props.width * zoom.value),
    oy = off(size.value.h, props.height * zoom.value);
  const px = (el.scrollLeft + cx - ox) * k,
    py = (el.scrollTop + cy - oy) * k;
  fitted.value = false;
  zoom.value = next;
  void nextTick(() => {
    el.scrollLeft = px - cx + off(size.value.w, props.width * next);
    el.scrollTop = py - cy + off(size.value.h, props.height * next);
  });
}
function wheel(e: WheelEvent) {
  if (!e.ctrlKey && !e.metaKey) return;
  e.preventDefault();
  const r = root.value!.getBoundingClientRect();
  zoomTo(zoom.value * Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.0025)), e.clientX - r.left, e.clientY - r.top);
}
function down(e: PointerEvent) {
  const el = root.value;
  if (!el || !(e.button === 1 || (e.button === 0 && grab.value))) return;
  e.preventDefault();
  e.stopPropagation();
  const at = { x: e.clientX, y: e.clientY, l: el.scrollLeft, t: el.scrollTop };
  drag.value = true;
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    el.scrollLeft = at.l - m.clientX + at.x;
    el.scrollTop = at.t - m.clientY + at.y;
  };
  const up = () => {
    drag.value = false;
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
const key = (e: KeyboardEvent) => {
  if (!visible.value || e.code !== 'Space' || typing(e.target) || (e.target as HTMLElement).tagName === 'BUTTON') return;
  e.preventDefault();
  space.value = e.type === 'keydown';
};
onMounted(() => {
  watcher = new ResizeObserver(() => {
    const el = root.value;
    if (!el?.clientWidth) return;
    size.value = { w: el.clientWidth, h: el.clientHeight };
  });
  if (root.value) watcher.observe(root.value);
  window.addEventListener('keydown', key);
  window.addEventListener('keyup', key);
});
onBeforeUnmount(() => {
  watcher?.disconnect();
  window.removeEventListener('keydown', key);
  window.removeEventListener('keyup', key);
});
watch(
  fitZoom,
  (z) => {
    if (fitted.value) zoom.value = z;
  },
  { immediate: true },
);
defineExpose({ root, fit, zoomTo, fitted, size });
</script>
<template>
  <div class="stage">
    <div
      ref="root"
      class="view scroll"
      :class="{ grab, drag }"
      tabindex="0"
      aria-label="Picture area"
      @wheel="wheel"
      @pointerdown.capture="down"
      @scroll.passive="emit('scrolled')"
    >
      <div class="mid" :style="{ padding: `${pad}px` }">
        <div class="sheet" :style="{ width: `${width * zoom}px`, height: `${height * zoom}px` }">
          <slot :root="root" :zoom="zoom" />
        </div>
      </div>
    </div>
    <slot name="over" :size="size" />
    <div v-if="!led" class="zoom" role="group" aria-label="Zoom">
      <button type="button" class="icon-btn" aria-label="Zoom out" title="Zoom out" @click="zoomTo(zoom / 1.25)">
        <AppIcon name="minus" :size="16" />
      </button>
      <button type="button" class="pct num" title="Show at actual size" @click="zoomTo(1)">{{ Math.round(zoom * 100) }}%</button>
      <button type="button" class="icon-btn" aria-label="Zoom in" title="Zoom in" @click="zoomTo(zoom * 1.25)">
        <AppIcon name="plus" :size="16" />
      </button>
      <button type="button" class="fit" :aria-pressed="fitted" @click="fit">Fit</button>
    </div>
  </div>
</template>
<style scoped>
.stage {
  position: relative;
  min-width: 0;
  min-height: 0;
  height: 100%;
  background: var(--stage);
  overflow: hidden;
}
.view {
  position: absolute;
  inset: 0;
}
.view:focus-visible {
  outline-offset: -3px;
}
.mid {
  display: grid;
  place-content: center;
  min-width: 100%;
  min-height: 100%;
  width: max-content;
}
.sheet {
  position: relative;
  box-shadow: var(--shadow-2);
}
.grab {
  cursor: grab;
}
.drag {
  cursor: grabbing;
}
.zoom {
  position: absolute;
  left: 50%;
  bottom: 14px;
  translate: -50% 0;
  display: flex;
  align-items: center;
  padding: 3px;
  border-radius: 12px;
  background: var(--raised);
  box-shadow: var(--shadow-2);
  border: 1px solid var(--line);
  z-index: 5;
}
.pct,
.fit {
  height: 30px;
  padding: 0 8px;
  min-width: 52px;
  border-radius: 8px;
  font-size: 13px;
  font-weight: 550;
}
.fit {
  min-width: 0;
  padding: 0 12px;
  color: var(--muted);
}
.pct:hover,
.fit:hover {
  background: var(--sunken);
}
.fit[aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
}
</style>
