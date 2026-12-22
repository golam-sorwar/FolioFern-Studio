<script setup lang="ts">
/** A rectangle that can be moved and resized by pointer or keyboard, in the units of its parent. */
import type { Area } from '@/bindings/Area';
const props = withDefaults(
  defineProps<{
    area: Area;
    zoom: number;
    maxW: number;
    maxH: number;
    ratio?: number;
    label: string;
    shade?: boolean;
    selected?: boolean;
    min?: number;
    fixed?: boolean;
  }>(),
  { ratio: 0, min: 4 },
);
const emit = defineEmits<{ change: [Area, string, boolean]; done: []; pick: [] }>();
const spots = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'] as const;
type Spot = (typeof spots)[number] | 'move';
function apply(a: Area, spot: Spot, dx: number, dy: number): Area {
  const { maxW: W, maxH: H, min } = props;
  if (spot === 'move') return { ...a, x: Math.min(W - a.w, Math.max(0, a.x + dx)), y: Math.min(H - a.h, Math.max(0, a.y + dy)) };
  let l = a.x,
    t = a.y,
    r = a.x + a.w,
    b = a.y + a.h;
  if (spot.includes('w')) l = Math.max(0, Math.min(r - min, l + dx));
  if (spot.includes('e')) r = Math.min(W, Math.max(l + min, r + dx));
  if (spot.includes('n')) t = Math.max(0, Math.min(b - min, t + dy));
  if (spot.includes('s')) b = Math.min(H, Math.max(t + min, b + dy));
  const k = props.ratio;
  if (!k) return { x: l, y: t, w: r - l, h: b - t };
  // Hold the ratio by growing from the corner or edge opposite the handle.
  let w = r - l,
    h = b - t;
  if (spot === 'n' || spot === 's') w = h * k;
  else if (spot === 'e' || spot === 'w') h = w / k;
  else if (w / h > k) w = h * k;
  else h = w / k;
  const cx = a.x + a.w / 2,
    cy = a.y + a.h / 2,
    roomX = spot.includes('w') ? a.x + a.w : spot.includes('e') ? W - a.x : 2 * Math.min(cx, W - cx),
    roomY = spot.includes('n') ? a.y + a.h : spot.includes('s') ? H - a.y : 2 * Math.min(cy, H - cy);
  const s = Math.min(1, roomX / w, roomY / h);
  w *= s;
  h *= s;
  return {
    w,
    h,
    x: spot.includes('w') ? a.x + a.w - w : spot.includes('e') ? a.x : cx - w / 2,
    y: spot.includes('n') ? a.y + a.h - h : spot.includes('s') ? a.y : cy - h / 2,
  };
}
function start(e: PointerEvent, spot: Spot) {
  if (e.button !== 0) return;
  e.preventDefault();
  e.stopPropagation();
  emit('pick');
  const el = e.currentTarget as HTMLElement,
    a = { ...props.area },
    x = e.clientX,
    y = e.clientY;
  el.focus({ preventScroll: true });
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) =>
    emit('change', apply(a, spot, (m.clientX - x) / props.zoom, (m.clientY - y) / props.zoom), spot, !m.altKey);
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    emit('done');
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
function key(e: KeyboardEvent, spot: Spot) {
  const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  if (!d) return;
  e.preventDefault();
  e.stopPropagation();
  const n = e.shiftKey ? 10 : 1;
  emit('change', apply(props.area, spot, d[0]! * n, d[1]! * n), spot, false);
  emit('done');
}
const names: Record<string, string> = { n: 'top', s: 'bottom', e: 'right', w: 'left' };
const said = (s: string) => `${label(s)} handle`,
  label = (s: string) => [...s].map((c) => names[c]).join(' ');
</script>
<template>
  <div
    class="box"
    :class="{ shade, selected }"
    tabindex="0"
    role="group"
    :aria-label="`${props.label}. Use arrow keys to move`"
    :style="{ left: `${area.x * zoom}px`, top: `${area.y * zoom}px`, width: `${area.w * zoom}px`, height: `${area.h * zoom}px` }"
    @pointerdown="start($event, 'move')"
    @keydown="key($event, 'move')"
  >
    <slot />
    <template v-if="!fixed"
      ><span
        v-for="s in spots"
        :key="s"
        class="h"
        :class="s"
        tabindex="0"
        role="button"
        :aria-label="said(s)"
        @pointerdown="start($event, s)"
        @keydown="key($event, s)"
    /></template>
  </div>
</template>
<style scoped>
.box {
  position: absolute;
  cursor: move;
  touch-action: none;
  outline: 1.5px solid var(--focus);
  outline-offset: 0;
}
.box:focus-visible {
  outline: 2.5px solid var(--focus);
  outline-offset: 0;
}
.shade {
  outline: 1.5px solid #fff;
  box-shadow: 0 0 0 9999px rgb(10 18 15 / 0.55);
}
.shade::before {
  content: '';
  position: absolute;
  inset: 0;
  background:
    linear-gradient(
      90deg,
      transparent calc(33.33% - 0.5px),
      rgb(255 255 255 / 0.55) 33.33%,
      transparent calc(33.33% + 0.5px),
      transparent calc(66.66% - 0.5px),
      rgb(255 255 255 / 0.55) 66.66%,
      transparent calc(66.66% + 0.5px)
    ),
    linear-gradient(
      transparent calc(33.33% - 0.5px),
      rgb(255 255 255 / 0.55) 33.33%,
      transparent calc(33.33% + 0.5px),
      transparent calc(66.66% - 0.5px),
      rgb(255 255 255 / 0.55) 66.66%,
      transparent calc(66.66% + 0.5px)
    );
  pointer-events: none;
}
.h {
  position: absolute;
  width: 22px;
  height: 22px;
  translate: -50% -50%;
  display: grid;
  place-items: center;
}
.h::before {
  content: '';
  width: 11px;
  height: 11px;
  border-radius: 50%;
  background: #fff;
  border: 2px solid #116449;
  box-shadow: 0 1px 3px rgb(0 0 0 / 0.35);
}
.h:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: -3px;
  border-radius: 50%;
}
.nw {
  left: 0;
  top: 0;
  cursor: nwse-resize;
}
.n {
  left: 50%;
  top: 0;
  cursor: ns-resize;
}
.ne {
  left: 100%;
  top: 0;
  cursor: nesw-resize;
}
.e {
  left: 100%;
  top: 50%;
  cursor: ew-resize;
}
.se {
  left: 100%;
  top: 100%;
  cursor: nwse-resize;
}
.s {
  left: 50%;
  top: 100%;
  cursor: ns-resize;
}
.sw {
  left: 0;
  top: 100%;
  cursor: nesw-resize;
}
.w {
  left: 0;
  top: 50%;
  cursor: ew-resize;
}
</style>
