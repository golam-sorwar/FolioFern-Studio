<script setup lang="ts">
/** Selects, moves and resizes text, pictures and shapes that are part of the page. */
import { computed, inject, onUnmounted, ref, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { ObjectRef } from '@/bindings/ObjectRef';
import AreaBox from '@/components/AreaBox.vue';
import { editorKey } from '@/lib/editor';
import { inside, isSame, SHOWN_SHAPES, things, union } from '@/lib/objects';
const props = defineProps<{ page: number; zoom: number; width: number; height: number }>();
const emit = defineEmits<{ write: [number, MouseEvent] }>();
const ed = inject(editorKey)!;
const all = computed(() => {
  const c = ed.contents.get(props.page);
  return c ? things(c) : [];
});
const shown = computed(() => {
  let n = 0;
  return all.value.filter((o) => o.kind !== 'shape' || n++ < SHOWN_SHAPES);
});
const mine = computed(() => (ed.things.value?.page === props.page ? ed.things.value.items : [])),
  from = computed(() => (mine.value.length ? union(mine.value.map((i) => i.area)) : null)),
  live = ref<Area | null>(null),
  lasso = ref<Area | null>(null);
const at = (a: Area) => ({
  left: `${a.x * props.zoom}px`,
  top: `${a.y * props.zoom}px`,
  // Hairlines still need something to click.
  width: `${Math.max(5, a.w * props.zoom)}px`,
  height: `${Math.max(5, a.h * props.zoom)}px`,
});
function name(o: ObjectRef) {
  const c = ed.contents.get(props.page);
  return o.kind === 'text'
    ? `Text: ${c?.blocks.find((b) => b.index === o.index)?.text.slice(0, 60)}`
    : `${o.kind === 'picture' ? 'Picture' : 'Shape'} ${o.index + 1}`;
}
function pick(o: ObjectRef, more: boolean) {
  const have = mine.value,
    on = have.some((i) => isSame(i, o));
  const items = !more ? [o] : on ? have.filter((i) => !isSame(i, o)) : [...have, o];
  ed.things.value = items.length ? { page: props.page, items } : null;
}
let timer = 0;
async function settle(): Promise<boolean> {
  clearTimeout(timer);
  if (ed.pendingText.value === settle) ed.pendingText.value = null;
  const a = live.value,
    b = from.value;
  if (!a || !b || (Math.abs(a.x - b.x) + Math.abs(a.y - b.y) < 0.05 && Math.abs(a.w - b.w) + Math.abs(a.h - b.h) < 0.05)) {
    live.value = null;
    return true;
  }
  const ok = await ed.arrange({ to: a });
  live.value = null;
  return ok;
}
function change(a: Area) {
  live.value = a;
  ed.pendingText.value = settle;
}
function done() {
  clearTimeout(timer);
  // Several presses of an arrow key become one step.
  timer = window.setTimeout(() => void settle(), 260);
}
onUnmounted(() => {
  if (live.value && ed.open.value) void settle();
  else clearTimeout(timer);
});
watch(
  () => ed.things.value,
  () => {
    live.value = null;
  },
);

function drag(e: PointerEvent, move: (dx: number, dy: number) => void, up: () => void) {
  const el = e.currentTarget as HTMLElement;
  el.setPointerCapture(e.pointerId);
  const go = (m: PointerEvent) => move((m.clientX - e.clientX) / props.zoom, (m.clientY - e.clientY) / props.zoom);
  const end = () => {
    el.removeEventListener('pointermove', go);
    el.removeEventListener('lostpointercapture', end);
    up();
  };
  el.addEventListener('pointermove', go);
  el.addEventListener('lostpointercapture', end);
}
/** A press selects; dragging on without letting go moves at once. */
function press(e: PointerEvent, o: ObjectRef) {
  if (e.button !== 0) return;
  e.stopPropagation();
  pick(o, e.shiftKey || e.ctrlKey || e.metaKey);
  if (e.shiftKey || e.ctrlKey || e.metaKey) return;
  let on = false;
  drag(
    e,
    (dx, dy) => {
      if (!on && Math.hypot(dx, dy) * props.zoom < 4) return;
      on = true;
      const a = o.area;
      change({
        ...a,
        x: Math.min(props.width - a.w, Math.max(0, a.x + dx)),
        y: Math.min(props.height - a.h, Math.max(0, a.y + dy)),
      });
    },
    () => on && done(),
  );
}
function sweep(e: PointerEvent) {
  if (e.button !== 0) return;
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect(),
    x = (e.clientX - r.left) / props.zoom,
    y = (e.clientY - r.top) / props.zoom,
    before = e.shiftKey ? mine.value : [];
  if (!e.shiftKey) ed.things.value = null;
  drag(
    e,
    (dx, dy) => {
      lasso.value = { x: Math.min(x, x + dx), y: Math.min(y, y + dy), w: Math.abs(dx), h: Math.abs(dy) };
    },
    () => {
      const b = lasso.value;
      lasso.value = null;
      if (!b || b.w + b.h < 4) return;
      const items = [...before, ...all.value.filter((o) => inside(o.area, b) && !before.some((i) => isSame(i, o)))];
      ed.things.value = items.length ? { page: props.page, items } : null;
    },
  );
}
const ratio = computed(() => {
  const a = from.value;
  return a && a.h > 1 && a.w > 1 && ed.style.ratio && mine.value.some((i) => i.kind !== 'shape') ? a.w / a.h : 0;
});
const only = computed(() => (mine.value.length === 1 && mine.value[0]!.kind === 'text' ? mine.value[0]! : null));
</script>
<template>
  <div class="arrange" @pointerdown.self="sweep">
    <button
      v-for="o in shown"
      :key="`${o.kind}${o.index}`"
      type="button"
      class="spot"
      :class="[o.kind, { on: mine.some((i) => isSame(i, o)) }]"
      :style="at(o.area)"
      :aria-label="name(o)"
      :aria-pressed="mine.some((i) => isSame(i, o))"
      @pointerdown="press($event, o)"
      @keydown.enter.prevent="pick(o, $event.shiftKey)"
      @keydown.space.prevent="pick(o, $event.shiftKey)"
      @dblclick="o.kind === 'text' && emit('write', o.index, $event)"
    />
    <AreaBox
      v-if="from"
      class="held"
      :area="live ?? from"
      :zoom="zoom"
      :max-w="width"
      :max-h="height"
      :min="Math.min(2, from.w, from.h)"
      :ratio="ratio"
      :label="mine.length > 1 ? `${mine.length} selected items` : name(mine[0]!)"
      @change="change"
      @done="live && done()"
      @dblclick="only && emit('write', only.index, $event)"
    />
    <i v-if="lasso" class="lasso" :style="at(lasso)" />
  </div>
</template>
<style scoped>
.arrange {
  position: absolute;
  inset: 0;
  touch-action: none;
}
.spot {
  position: absolute;
  border-radius: 2px;
  cursor: move;
  touch-action: none;
}
.text {
  box-shadow: 0 0 0 1px rgb(26 127 212 / 0.24);
}
.picture {
  box-shadow: 0 0 0 1px rgb(17 100 73 / 0.35);
}
.spot:hover,
.spot:focus-visible {
  background: rgb(26 127 212 / 0.1);
  box-shadow: 0 0 0 1.5px #1a7fd4;
}
.spot.on {
  box-shadow: 0 0 0 1px #1a7fd4;
}
.held {
  background: rgb(26 127 212 / 0.06);
}
.lasso {
  position: absolute;
  outline: 1.5px dashed #1a7fd4;
  background: rgb(26 127 212 / 0.1);
  pointer-events: none;
}
</style>
