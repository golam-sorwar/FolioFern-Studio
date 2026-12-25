<script setup lang="ts">
/**
 * One captured email, drawn in a frame that can run nothing. The frame gets no clicks to pass on, so a control of
 * the page lies over each link. It says where the link goes and works from the keyboard.
 */
import { computed, nextTick, onUnmounted, ref, useTemplateRef, watch } from 'vue';
import type { MailLink } from '@/bindings/MailLink';
import { linkAddress } from '@/lib/emailSandbox';

const props = defineProps<{ html: string; width: number; zoom: number; links: MailLink[]; label: string }>();
const emit = defineEmits<{ copy: [index: number] }>();

interface Spot {
  key: string;
  index: number;
  anchor: string;
  name: string;
  address: string;
  first: boolean;
  box: { x: number; y: number; width: number; height: number };
}
const frame = useTemplateRef<HTMLIFrameElement>('frame');
const spots = ref<Spot[]>([]);
const height = ref(0);
const TALLEST = 100_000;

function measure() {
  const doc = frame.value?.contentDocument;
  if (!doc?.body) return;
  height.value = Math.min(
    TALLEST,
    Math.ceil(Math.max(doc.documentElement.getBoundingClientRect().height, doc.body.scrollHeight)),
  );
  const found: Spot[] = [];
  doc.querySelectorAll<HTMLElement>('[data-qh-link], [data-qh-anchor]').forEach((el, n) => {
    const index = Number(el.dataset.qhLink ?? -1);
    const anchor = el.dataset.qhAnchor ?? '';
    const link = props.links[index];
    if (!link && !anchor) return;
    const inner = [...el.querySelectorAll('img, table, div, span, button')].flatMap((c) => [...c.getClientRects()]);
    const boxes = [...el.getClientRects(), ...inner]
      .filter((r) => r.width > 1 && r.height > 1)
      // What lies inside another part of the same link needs no control of its own.
      .filter(
        (r, i, all) =>
          !all.some(
            (o, j) =>
              i !== j &&
              o.left <= r.left &&
              o.top <= r.top &&
              o.right >= r.right &&
              o.bottom >= r.bottom &&
              (j < i || o.width * o.height > r.width * r.height),
          ),
      );
    const image = el.querySelector('img')?.alt ?? '';
    const name = (el.textContent ?? '').replace(/\s+/g, ' ').trim().slice(0, 120) || image;
    boxes.forEach((r, part) =>
      found.push({
        key: `${n}-${part}`,
        index,
        anchor,
        name: name || 'Link without text',
        address: link ? linkAddress(link.url) : '',
        first: part === 0,
        box: { x: r.left, y: r.top, width: r.width, height: r.height },
      }),
    );
  });
  spots.value = found.slice(0, 2000);
}

const target = useTemplateRef<HTMLElement>('target');
const targetTop = ref(0);
async function use(spot: Spot) {
  if (!spot.anchor) return emit('copy', spot.index);
  const doc = frame.value?.contentDocument;
  const part = doc?.getElementById(spot.anchor) ?? doc?.getElementsByName(spot.anchor)[0];
  if (!part) return;
  targetTop.value = part.getBoundingClientRect().top * props.zoom;
  await nextTick();
  target.value?.scrollIntoView({ block: 'start', behavior: 'smooth' });
}

let watcher: ResizeObserver | null = null;
watch(frame, (el) => {
  watcher?.disconnect();
  if (!el || typeof ResizeObserver === 'undefined') return;
  watcher = new ResizeObserver(measure);
  watcher.observe(el);
});
watch(
  () => props.html,
  () => (spots.value = []),
);
onUnmounted(() => watcher?.disconnect());

const stage = computed(() => ({
  width: `${Math.max(1, props.width * props.zoom)}px`,
  minHeight: `${height.value * props.zoom}px`,
}));
const place = (b: Spot['box']) => ({
  left: `${b.x * props.zoom}px`,
  top: `${b.y * props.zoom}px`,
  width: `${b.width * props.zoom}px`,
  height: `${b.height * props.zoom}px`,
});
</script>

<template>
  <div class="mail-page" :style="stage">
    <iframe
      ref="frame"
      class="mail-frame"
      data-testid="mail-preview-frame"
      :title="label"
      sandbox="allow-same-origin"
      tabindex="-1"
      :style="{ width: width + 'px', '--zoom': zoom }"
      :srcdoc="html"
      @load="measure"
    />
    <span ref="target" class="mail-target" :style="{ top: targetTop + 'px' }" />
    <button
      v-for="s in spots"
      :key="s.key"
      type="button"
      class="mail-spot"
      data-testid="mail-link"
      :style="place(s.box)"
      :aria-label="s.anchor ? `Go to ${s.name}` : `Copy link: ${s.name}`"
      :title="s.address || undefined"
      :aria-hidden="s.first ? undefined : 'true'"
      :tabindex="s.first ? 0 : -1"
      @click="use(s)"
    />
  </div>
</template>

<style scoped>
.mail-page {
  position: relative;
  overflow: hidden;
  border-radius: 8px;
  background: #fff;
  box-shadow: var(--shadow-2);
}
.mail-frame {
  position: absolute;
  top: 0;
  left: 0;
  height: calc(100% / var(--zoom));
  border: 0;
  background: #fff;
  transform: scale(var(--zoom));
  transform-origin: top left;
}
.mail-target {
  position: absolute;
}
.mail-spot {
  position: absolute;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: transparent;
  cursor: pointer;
}
.mail-spot:hover {
  background: rgb(18 110 75 / 10%);
  box-shadow: 0 0 0 1px rgb(18 110 75 / 35%);
}
.mail-spot:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 1px;
}
</style>
