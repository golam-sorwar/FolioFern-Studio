<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue';
import { draw } from '@/lib/bridge';
import type { IconName } from '@/lib/icons';
import AppIcon from './AppIcon.vue';
const props = withDefaults(defineProps<{ handle: string; name: string; size?: number }>(), { size: 44 });
const host = useTemplateRef<HTMLCanvasElement>('host'),
  box = useTemplateRef<HTMLElement>('box'),
  ready = ref(false);
const kind = (): IconName =>
  /\.(mp4|mov|mkv|avi|webm|m4v|mpeg|mpg|ts|flv|m2ts|mts|ogv|wmv|3gp)$/i.test(props.name)
    ? 'video'
    : /\.(mp3|wav|flac|aac|ogg|opus|m4a|wma|mka|aiff?|oga|ac3)$/i.test(props.name)
      ? 'audio'
      : /\.(xlsx?|ods|csv)$/i.test(props.name)
        ? 'table'
        : /\.(pptx?|odp)$/i.test(props.name)
          ? 'slides'
          : /\.(docx?|odt|rtf|txt|md|markdown|mdown|html?)$/i.test(props.name)
            ? 'doc'
            : /\.pdf$/i.test(props.name)
              ? 'page'
              : 'image';
let seen: IntersectionObserver | null = null;
onMounted(() => {
  seen = new IntersectionObserver(async (e) => {
    if (!e.some((x) => x.isIntersecting)) return;
    seen?.disconnect();
    if (kind() === 'video' || kind() === 'audio' || kind() === 'doc' || kind() === 'table' || kind() === 'slides') return;
    try {
      const p = await draw('thumb', { handle: props.handle, max: Math.round(props.size * Math.min(2, devicePixelRatio)) }),
        c = host.value;
      if (!c) return;
      c.width = p.width;
      c.height = p.height;
      c.getContext('2d')?.putImageData(new ImageData(p.data, p.width, p.height), 0, 0);
      ready.value = true;
    } catch {
      /* The icon stays; the file's own row explains any problem. */
    }
  });
  if (box.value) seen.observe(box.value);
});
onBeforeUnmount(() => seen?.disconnect());
</script>
<template>
  <span ref="box" class="thumb" :style="{ width: `${size}px`, height: `${size}px` }"
    ><canvas v-show="ready" ref="host" /><AppIcon v-if="!ready" :name="kind()" :size="Math.min(26, size / 2)"
  /></span>
</template>
<style scoped>
.thumb {
  flex: none;
  display: grid;
  place-items: center;
  border-radius: var(--r-s);
  background: var(--sunken);
  color: var(--faint);
  overflow: hidden;
}
canvas {
  max-width: 100%;
  max-height: 100%;
  border-radius: 3px;
  box-shadow: 0 0 0 1px rgb(0 0 0 / 0.08);
}
</style>
