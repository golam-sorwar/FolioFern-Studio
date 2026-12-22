<script setup lang="ts">
/** Choosing the part of one picture that is kept, with a fixed shape. */
import { computed, onMounted, ref, useTemplateRef } from 'vue';
import type { Area } from '@/bindings/Area';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { draw } from '@/lib/bridge';
import { report } from '@/lib/store';
import AreaBox from './AreaBox.vue';
import ModalDialog from './ModalDialog.vue';
const props = defineProps<{ file: OpenedFile; width: number; height: number; ratio: number; crop: Area | null }>();
const emit = defineEmits<{ close: []; done: [Area | null] }>();
const canvas = useTemplateRef<HTMLCanvasElement>('canvas'),
  frame = useTemplateRef<HTMLElement>('frame'),
  zoom = ref(0);
const whole = (): Area => {
  const w = Math.min(props.width, props.height * props.ratio),
    h = w / props.ratio;
  return { x: (props.width - w) / 2, y: (props.height - h) / 2, w, h };
};
const area = ref<Area>(props.crop ?? whole());
const size = computed(() => `${Math.round(area.value.w)} × ${Math.round(area.value.h)} pixels`);
onMounted(async () => {
  try {
    const p = await draw('thumb', { handle: props.file.handle, max: 1200 }),
      c = canvas.value,
      room = frame.value;
    if (!c || !room) return;
    c.width = p.width;
    c.height = p.height;
    c.getContext('2d')?.putImageData(new ImageData(p.data, p.width, p.height), 0, 0);
    zoom.value = Math.min(room.clientWidth / props.width, (window.innerHeight * 0.55) / props.height);
  } catch (e) {
    report(e);
    emit('close');
  }
});
/** Whole pixels inside the picture. */
function finish() {
  const a = area.value,
    x = Math.max(0, Math.round(a.x)),
    y = Math.max(0, Math.round(a.y));
  emit('done', {
    x,
    y,
    w: Math.max(1, Math.min(props.width - x, Math.round(a.w))),
    h: Math.max(1, Math.min(props.height - y, Math.round(a.h))),
  });
}
</script>
<template>
  <ModalDialog :title="`Crop ${file.name}`" class="wide" @close="emit('close')">
    <div ref="frame" class="frame">
      <div class="sheet" :style="{ width: `${width * zoom}px`, height: `${height * zoom}px` }">
        <canvas ref="canvas" role="img" :aria-label="file.name" />
        <AreaBox
          v-if="zoom"
          :area="area"
          :zoom="zoom"
          :max-w="width"
          :max-h="height"
          :ratio="ratio"
          label="Part to keep"
          shade
          @change="area = $event"
        />
      </div>
    </div>
    <p class="hint num">{{ size }}. Drag the frame or its corners, or use the arrow keys.</p>
    <div class="actions">
      <button type="button" class="btn quiet" @click="emit('done', null)">Use the middle</button
      ><button type="button" class="btn" @click="emit('close')">Cancel</button
      ><button type="button" class="btn primary" @click="finish">Use this crop</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.frame {
  display: grid;
  place-items: center;
}
.sheet {
  position: relative;
  overflow: hidden;
  border-radius: var(--r-s);
}
canvas {
  width: 100%;
  height: 100%;
  display: block;
}
.wide :deep(.dialog) {
  width: min(720px, 100%);
}
</style>
