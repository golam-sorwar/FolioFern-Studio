<script setup lang="ts">
/** Lies over a picture or a video of it: drag to choose an area, then move or resize it. In picture pixels. */
import { onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue';
import type { Area } from '@/bindings/Area';
import AreaBox from './AreaBox.vue';

const props = defineProps<{ size: [number, number]; label: string }>();
const area = defineModel<Area | null>({ required: true });
const region = useTemplateRef<HTMLElement>('region'),
  zoom = ref(1);
const within = (v: number, most: number) => Math.min(most, Math.max(0, Math.round(v)));
const fit = () => {
  const width = region.value?.getBoundingClientRect().width;
  if (width) zoom.value = width / props.size[0];
};
let watcher: ResizeObserver | undefined;
onMounted(() => {
  fit();
  if (typeof ResizeObserver === 'undefined') return;
  watcher = new ResizeObserver(fit);
  watcher.observe(region.value!);
});
onBeforeUnmount(() => watcher?.disconnect());
/** Keeps a moved or resized box on whole pixels inside the picture. */
function put(a: Area) {
  const [W, H] = props.size,
    x = within(a.x, W - 1),
    y = within(a.y, H - 1);
  area.value = { x, y, w: Math.max(1, within(a.w, W - x)), h: Math.max(1, within(a.h, H - y)) };
}
function draw(e: PointerEvent) {
  const el = region.value!,
    r = el.getBoundingClientRect(),
    [W, H] = props.size;
  if (e.button !== 0 || !r.width || !r.height) return;
  e.preventDefault();
  zoom.value = r.width / W;
  const at = (m: PointerEvent) => ({
    x: within(((m.clientX - r.left) / r.width) * W, W),
    y: within(((m.clientY - r.top) / r.height) * H, H),
  });
  const from = at(e);
  el.setPointerCapture?.(e.pointerId);
  const move = (m: PointerEvent) => {
    const to = at(m);
    area.value = { x: Math.min(from.x, to.x), y: Math.min(from.y, to.y), w: Math.abs(to.x - from.x), h: Math.abs(to.y - from.y) };
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    if (area.value && (!area.value.w || !area.value.h)) area.value = null;
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
</script>

<template>
  <div ref="region" class="region" @pointerdown="draw" @click.stop>
    <AreaBox
      v-if="area"
      :area="area"
      :zoom="zoom"
      :max-w="size[0]"
      :max-h="size[1]"
      :min="1"
      :label="label"
      shade
      @change="put"
    />
  </div>
</template>

<style scoped>
.region {
  position: absolute;
  inset: 0;
  overflow: hidden;
  cursor: crosshair;
  touch-action: none;
}
</style>
