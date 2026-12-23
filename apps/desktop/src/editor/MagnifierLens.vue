<script setup lang="ts">
/** A lens that shows the page under the pointer a little larger. */
import { computed, inject, onUnmounted, ref, useTemplateRef, watch } from 'vue';
import { draw } from '@/lib/bridge';
import { editorKey, fromDisplayPoint, turnSize } from '@/lib/editor';
import { paint } from '@/lib/tiles';
const props = defineProps<{ root: HTMLElement | null }>();
const ed = inject(editorKey)!,
  canvas = useTemplateRef<HTMLCanvasElement>('canvas'),
  dpr = Math.min(2, window.devicePixelRatio || 1),
  lens = 168,
  pixels = Math.round(lens * dpr),
  factor = 2.5;
const view = ref<{ page: number; x: number; y: number; px: number; py: number; scale: number } | null>(null);
let timer = 0,
  round = 0,
  waiting = false;
const place = computed(() => {
  const v = view.value;
  if (!v) return {};
  const left = Math.max(8, Math.min(innerWidth - lens - 8, v.x + 24)),
    top = Math.max(8, Math.min(innerHeight - lens - 8, v.y + 24));
  return { left: `${left}px`, top: `${top}px`, width: `${lens}px`, height: `${lens}px` };
});
async function paintLens() {
  waiting = false;
  const v = view.value;
  if (!v) return;
  const mine = ++round,
    zoom = Math.min(64, Math.max(0.25, v.scale * factor * dpr)),
    radius = lens / 2 / (v.scale * factor),
    x = Math.max(0, Math.round((v.px - radius) * zoom)),
    y = Math.max(0, Math.round((v.py - radius) * zoom));
  try {
    const shot = await draw('tile', {
      session: ed.id,
      page: v.page,
      scale: zoom,
      x,
      y,
      w: pixels,
      h: pixels,
      draft: false,
      before: false,
    });
    if (mine !== round || !view.value || !canvas.value) return;
    const ctx = canvas.value.getContext('2d');
    if (!ctx) return;
    ctx.clearRect(0, 0, pixels, pixels);
    ctx.drawImage(paint(shot), 0, 0);
  } catch {
    // The tile queue may refuse a few requests while the page changes; the next pointer move tries again.
  }
}
function move(e: PointerEvent) {
  const sheet = (e.target as Element | null)?.closest?.('.sheet') as HTMLElement | null;
  if (!sheet) {
    view.value = null;
    return;
  }
  const page = Number(sheet.dataset.page);
  const p = ed.info.value.pages[page];
  if (!p) {
    view.value = null;
    return;
  }
  const rect = sheet.getBoundingClientRect(),
    turn = ed.turnOf(page),
    shown = turnSize(p.width, p.height, turn),
    scale = rect.width / Math.max(1, shown.width);
  if (!(scale > 0) || e.clientX < rect.left || e.clientX > rect.right || e.clientY < rect.top || e.clientY > rect.bottom) {
    view.value = null;
    return;
  }
  const at = fromDisplayPoint((e.clientX - rect.left) / scale, (e.clientY - rect.top) / scale, p.width, p.height, turn);
  if (at.x < 0 || at.y < 0 || at.x > p.width || at.y > p.height) {
    view.value = null;
    return;
  }
  view.value = { page, x: e.clientX, y: e.clientY, px: at.x, py: at.y, scale };
  if (!waiting) {
    waiting = true;
    timer = window.setTimeout(() => void paintLens(), 60);
  }
}
function leave() {
  view.value = null;
  clearTimeout(timer);
  waiting = false;
  round++;
}
watch(
  () => props.root,
  (root, old) => {
    old?.removeEventListener('pointermove', move);
    old?.removeEventListener('pointerleave', leave);
    root?.addEventListener('pointermove', move);
    root?.addEventListener('pointerleave', leave);
  },
  { immediate: true },
);
onUnmounted(() => {
  props.root?.removeEventListener('pointermove', move);
  props.root?.removeEventListener('pointerleave', leave);
  clearTimeout(timer);
  round++;
});
</script>
<template>
  <Teleport to="body">
    <div v-if="view" class="lens" :style="place" role="img" aria-label="Magnified view of the page">
      <canvas ref="canvas" :width="pixels" :height="pixels" />
    </div>
  </Teleport>
</template>
<style scoped>
.lens {
  position: fixed;
  z-index: 70;
  border-radius: 50%;
  overflow: hidden;
  border: 3px solid var(--raised);
  box-shadow: var(--shadow-3);
  background: #fff;
  pointer-events: none;
}
.lens canvas {
  width: 100%;
  height: 100%;
}
</style>
