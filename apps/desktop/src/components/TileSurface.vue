<script setup lang="ts">
/** One page or picture drawn from tiles that cover only what is visible. */
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import { TILE, tile } from '@/lib/tiles';
const props = defineProps<{
  session: string;
  version: number;
  /** A paragraph being typed: a number for its state, and the part of the page that may differ. */
  draft?: { n: number; area: Area } | null;
  /** Shows the page as it was when the document was opened. */
  before?: boolean;
  page: number;
  width: number;
  height: number;
  zoom: number;
  root?: HTMLElement | null;
  label: string;
}>();
const emit = defineEmits<{ painted: [number] }>();
const box = useTemplateRef<HTMLElement>('box'),
  layer = useTemplateRef<HTMLElement>('layer');
const failed = ref(false),
  near = shallowRef(false);
const ratio = Math.min(2, window.devicePixelRatio || 1);
const scale = computed(() => props.zoom * ratio);
let round = 0,
  alive = true,
  watcher: IntersectionObserver | null = null,
  timer = 0;

async function refresh() {
  const el = box.value,
    host = layer.value;
  if (!el || !host || !near.value) return;
  const mine = ++round,
    s = scale.value,
    W = Math.max(1, Math.round(props.width * s)),
    H = Math.max(1, Math.round(props.height * s));
  const r = el.getBoundingClientRect(),
    v = props.root?.getBoundingClientRect() ?? new DOMRect(0, 0, innerWidth, innerHeight);
  const pad = 160,
    k = W / Math.max(1, r.width);
  const x0 = Math.max(0, Math.floor(((v.left - r.left - pad) * k) / TILE)),
    x1 = Math.min(Math.ceil(W / TILE), Math.ceil(((v.right - r.left + pad) * k) / TILE));
  const y0 = Math.max(0, Math.floor(((v.top - r.top - pad) * k) / TILE)),
    y1 = Math.min(Math.ceil(H / TILE), Math.ceil(((v.bottom - r.top + pad) * k) / TILE));
  const draft = props.draft?.n ?? 0,
    stamp = `${props.session}/${props.version}/${props.page}/${s.toFixed(4)}`,
    a = props.draft?.area,
    // Tiles that the typing does not reach stay as they are.
    settled = (x: number, y: number, w: number, h: number) =>
      !a || a.x * s >= x + w + 2 || (a.x + a.w) * s <= x - 2 || a.y * s >= y + h + 2 || (a.y + a.h) * s <= y - 2;
  const jobs: Promise<void>[] = [];
  const keep = new Set<string>();
  for (let ty = y0; ty < y1; ty++)
    for (let tx = x0; tx < x1; tx++) {
      const x = tx * TILE,
        y = ty * TILE,
        w = Math.min(TILE, W - x),
        h = Math.min(TILE, H - y),
        same = settled(x, y, w, h),
        id = `${stamp}/${tx}/${ty}/${same ? 0 : draft}`;
      if (w <= 0 || h <= 0) continue;
      keep.add(id);
      if ([...host.children].some((c) => (c as HTMLElement).dataset.id === id)) continue;
      jobs.push(
        tile(
          {
            session: props.session,
            version: props.version,
            draft: same ? 0 : draft,
            before: props.before,
            page: props.page,
            scale: s,
            x,
            y,
            w,
            h,
          },
          () => alive && mine === round,
        ).then((c) => {
          if (!c || !alive || mine !== round) return;
          // A canvas can only be in one place; views showing the same tile twice get a copy.
          const n = c.isConnected ? copy(c) : c;
          n.dataset.id = id;
          Object.assign(n.style, {
            left: `${(x / W) * 100}%`,
            top: `${(y / H) * 100}%`,
            width: `${(w / W) * 100}%`,
            height: `${(h / H) * 100}%`,
          });
          host.append(n);
        }),
      );
    }
  try {
    await Promise.all(jobs);
    failed.value = false;
  } catch {
    if (alive && mine === round) failed.value = true;
  }
  // Old tiles stay underneath until their replacements have arrived.
  if (!alive || mine !== round) return;
  for (const c of [...host.children]) if (!keep.has((c as HTMLElement).dataset.id ?? '')) c.remove();
  emit('painted', draft);
}
function copy(c: HTMLCanvasElement) {
  const n = document.createElement('canvas');
  n.width = c.width;
  n.height = c.height;
  n.getContext('2d')?.drawImage(c, 0, 0);
  return n;
}
function soon(ms = 60) {
  clearTimeout(timer);
  timer = window.setTimeout(() => void refresh(), ms);
}
const onScroll = () => soon(40);
onMounted(() => {
  watcher = new IntersectionObserver(
    (e) => {
      near.value = e.some((x) => x.isIntersecting);
      if (near.value) soon(0);
      else {
        round++;
        layer.value?.replaceChildren();
      }
    },
    { root: props.root ?? null, rootMargin: '300px' },
  );
  if (box.value) watcher.observe(box.value);
  props.root?.addEventListener('scroll', onScroll, { passive: true });
});
watch(
  () => props.root,
  (r, old) => {
    old?.removeEventListener('scroll', onScroll);
    r?.addEventListener('scroll', onScroll, { passive: true });
  },
);
watch(
  () => [props.session, props.version, props.page, props.draft?.n],
  () => soon(0),
);
watch(
  () => [props.zoom, props.width, props.height],
  () => soon(120),
);
onBeforeUnmount(() => {
  alive = false;
  round++;
  watcher?.disconnect();
  props.root?.removeEventListener('scroll', onScroll);
  clearTimeout(timer);
  // The picture cache holds these canvases; one left in place would keep the whole closed page alive.
  layer.value?.replaceChildren();
});
defineExpose({ refresh: () => soon(0) });
</script>
<template>
  <div
    ref="box"
    class="surface"
    role="group"
    :aria-label="label"
    :style="{ width: `${width * zoom}px`, height: `${height * zoom}px` }"
  >
    <div ref="layer" class="layer" role="img" :aria-label="label" />
    <div v-if="failed" class="failed">
      <span>This page couldn’t be drawn.</span><button type="button" class="btn" @click="soon(0)">Try again</button>
    </div>
    <slot />
  </div>
</template>
<style scoped>
.surface {
  position: relative;
  background: #fff;
}
.layer {
  position: absolute;
  inset: 0;
  overflow: hidden;
}
.layer :deep(canvas) {
  position: absolute;
}
.failed {
  position: absolute;
  inset: 0;
  display: grid;
  place-content: center;
  justify-items: center;
  gap: 10px;
  background: var(--panel);
  color: var(--muted);
}
</style>
