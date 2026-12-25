<script setup lang="ts">
/** A look at finished files before they are saved. */
import { computed, onUnmounted, ref, useTemplateRef, watch } from 'vue';
import type { OutputFile } from '@/bindings/OutputFile';
import { call, draw } from '@/lib/bridge';
import AppIcon from './AppIcon.vue';
const props = defineProps<{ outputs: OutputFile[] }>();
const at = ref(0),
  canvas = useTemplateRef<HTMLCanvasElement>('canvas'),
  state = ref<'loading' | 'ready' | 'failed'>('loading');
const list = computed(() => props.outputs.filter((o) => /\.(pdf|jpe?g|png|webp|avif|tiff?|bmp|gif)$/i.test(o.name))),
  now = computed(() => list.value[at.value]);
let turn = 0;
// Saving moves the file, so the preview asks for it again.
watch(
  [() => now.value && `${now.value.handle}/${now.value.saved}`, canvas],
  async ([key, c]) => {
    const h = now.value?.handle;
    const mine = ++turn;
    state.value = 'loading';
    if (!key || !h || !c) return;
    let own = '';
    try {
      own = (await call('useOutput', { handle: h })).handle;
      if (mine !== turn) return;
      const p = await draw('thumb', { handle: own, max: 1024 });
      if (mine !== turn) return;
      c.width = p.width;
      c.height = p.height;
      c.getContext('2d')?.putImageData(new ImageData(p.data, p.width, p.height), 0, 0);
      state.value = 'ready';
    } catch {
      if (mine === turn) state.value = 'failed';
    } finally {
      if (own) void call('forget', { handles: [own] }).catch(() => undefined);
    }
  },
  { immediate: true },
);
onUnmounted(() => {
  turn++;
});
</script>
<template>
  <figure v-if="now" class="preview">
    <div class="stage">
      <canvas v-show="state === 'ready'" ref="canvas" role="img" :aria-label="`Preview of ${now.name}`" />
      <p v-if="state === 'loading'" class="muted" role="status">Preparing preview…</p>
      <p v-if="state === 'failed'" class="muted">No preview is available for this file.</p>
    </div>
    <figcaption>
      <span class="clip">{{
        /\.pdf$/i.test(now.name) && (now.facts.pages ?? 1) > 1 ? `First page of ${now.name}` : now.name
      }}</span><template v-if="list.length > 1"
        ><button type="button" class="icon-btn back" aria-label="Previous file" :disabled="at === 0" @click="at--">
          <AppIcon name="chevron" :size="17" /></button
        ><span class="num">{{ at + 1 }} of {{ list.length }}</span
        ><button type="button" class="icon-btn" aria-label="Next file" :disabled="at >= list.length - 1" @click="at++">
          <AppIcon name="chevron" :size="17" /></button
      ></template>
    </figcaption>
  </figure>
</template>
<style scoped>
.preview {
  flex: 1;
  min-height: 220px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.stage {
  flex: 1;
  min-height: 0;
  position: relative;
  border-radius: var(--r-l);
  background: var(--stage);
  display: grid;
  place-items: center;
}
canvas {
  position: absolute;
  inset: 20px;
  margin: auto;
  max-width: calc(100% - 40px);
  max-height: calc(100% - 40px);
  box-shadow: var(--shadow-2);
  background: repeating-conic-gradient(#e4e8e6 0 25%, #fff 0 50%) 0 0 / 18px 18px;
}
figcaption {
  display: flex;
  justify-content: center;
  align-items: center;
  gap: 6px;
  min-height: 32px;
  font-size: 13px;
  color: var(--muted);
}
.back {
  margin-left: 8px;
}
.back svg {
  transform: scaleX(-1);
}
</style>
