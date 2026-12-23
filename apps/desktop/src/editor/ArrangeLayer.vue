<script setup lang="ts">
/** Selects, moves and resizes text, pictures and shapes that are part of the page. */
import { computed, inject, onUnmounted, ref, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { ObjectRef } from '@/bindings/ObjectRef';
import AreaBox from '@/components/AreaBox.vue';
import { editorKey } from '@/lib/editor';
import { inside, isSame, magnets, SHOWN_SHAPES, snap, things, union, type Guide } from '@/lib/objects';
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
  lasso = ref<Area | null>(null),
  lines = ref<Guide[]>([]);
const locked = (o: ObjectRef) => ed.isLocked(props.page, o),
  held = computed(() => mine.value.some(locked));
/** What the chosen things can snap to. */
const spots = computed(() =>
  magnets(
    all.value
      .filter((o) => !mine.value.some((i) => isSame(i, o)) && o.area.w * o.area.h > 0 && o.kind !== 'shape')
      .map((o) => o.area),
    props.width,
    props.height,
    ed.guides.get(props.page),
  ),
);
function pull(a: Area, spot: string, on: boolean): Area {
  lines.value = [];
  // Holding the ratio and snapping one edge would contradict each other.
  if (!on || !ed.style.snap || (spot !== 'move' && ratio.value)) return a;
  const r = snap(
    a,
    spots.value,
    6 / props.zoom,
    spot === 'move' ? undefined : { l: spot.includes('w'), r: spot.includes('e'), t: spot.includes('n'), b: spot.includes('s') },
  );
  lines.value = r.guides;
  return r.area;
}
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
  // A group is chosen as one.
  const set = ed.whole(props.page, o),
    rest = have.filter((i) => !set.some((s) => isSame(i, s)));
  const items = !more ? set : on ? rest : [...rest, ...set];
  ed.things.value = items.length ? { page: props.page, items } : null;
}
let timer = 0;
let running: Promise<boolean> | null = null;
function settle(): Promise<boolean> {
  return (running ??= apply().finally(() => {
    running = null;
    if (ed.moving.value === settle) ed.moving.value = null;
  }));
}
async function apply(): Promise<boolean> {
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
  ed.moving.value = settle;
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

function drag(e: PointerEvent, move: (dx: number, dy: number, free: boolean) => void, up: () => void) {
  const el = e.currentTarget as HTMLElement;
  el.setPointerCapture(e.pointerId);
  const go = (m: PointerEvent) => move((m.clientX - e.clientX) / props.zoom, (m.clientY - e.clientY) / props.zoom, m.altKey);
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
  if (e.shiftKey || e.ctrlKey || e.metaKey || held.value) return;
  let on = false;
  const start = from.value!;
  drag(
    e,
    (dx, dy, free) => {
      if (!on && Math.hypot(dx, dy) * props.zoom < 4) return;
      on = true;
      const a = start;
      change(
        pull(
          {
            ...a,
            x: Math.min(props.width - a.w, Math.max(0, a.x + dx)),
            y: Math.min(props.height - a.h, Math.max(0, a.y + dy)),
          },
          'move',
          !free,
        ),
      );
    },
    () => {
      lines.value = [];
      if (on) done();
    },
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
      const items = [...before, ...all.value.filter((o) => inside(o.area, b) && !locked(o) && !before.some((i) => isSame(i, o)))];
      ed.things.value = items.length ? { page: props.page, items } : null;
    },
  );
}
const ratio = computed(() => {
  const a = from.value;
  return a && a.h > 1 && a.w > 1 && ed.style.ratio && mine.value.some((i) => i.kind !== 'shape') ? a.w / a.h : 0;
});
const crop = computed(() => (ed.cropping.value?.page === props.page ? ed.cropping.value : null));
/** Cropping can only choose from what the picture shows now. */
function trim(a: Area) {
  const k = ed.cropping.value;
  if (!k) return;
  const b = k.item.area,
    x = Math.max(b.x, Math.min(a.x, b.x + b.w - 4)),
    y = Math.max(b.y, Math.min(a.y, b.y + b.h - 4));
  k.area = { x, y, w: Math.min(a.x + a.w, b.x + b.w) - x, h: Math.min(a.y + a.h, b.y + b.h) - y };
}
const only = computed(() => (mine.value.length === 1 && mine.value[0]!.kind === 'text' ? mine.value[0]! : null));
</script>
<template>
  <div class="arrange" @pointerdown.self="sweep">
    <button
      v-for="o in shown"
      :key="`${o.kind}${o.index}`"
      type="button"
      class="spot"
      :class="[o.kind, { on: mine.some((i) => isSame(i, o)), fixed: locked(o) }]"
      :style="at(o.area)"
      :aria-label="name(o)"
      :aria-pressed="mine.some((i) => isSame(i, o))"
      @pointerdown="press($event, o)"
      @keydown.enter.prevent="pick(o, $event.shiftKey)"
      @keydown.space.prevent="pick(o, $event.shiftKey)"
      @dblclick="o.kind === 'text' && emit('write', o.index, $event)"
    />
    <AreaBox
      v-if="crop"
      class="cropping"
      :area="crop.area"
      :zoom="zoom"
      :max-w="width"
      :max-h="height"
      :min="4"
      label="Visible part of the picture"
      @change="trim"
      ><i v-if="crop.round" class="oval"
    /></AreaBox>
    <AreaBox
      v-else-if="from"
      class="held"
      :area="live ?? from"
      :zoom="zoom"
      :max-w="width"
      :max-h="height"
      :min="Math.min(2, from.w, from.h)"
      :ratio="ratio"
      :label="mine.length > 1 ? `${mine.length} selected items` : name(mine[0]!)"
      :fixed="held"
      @change="(a, spot, on) => !held && change(pull(a, spot, on))"
      @done="
        lines = [];
        live && done();
      "
      @dblclick="only && emit('write', only.index, $event)"
    />
    <i
      v-for="(g, i) in lines"
      :key="`g${i}`"
      class="guide"
      :class="g.axis"
      :style="g.axis === 'x' ? { left: `${g.at * zoom}px` } : { top: `${g.at * zoom}px` }"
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
/* Drawn over any page colour, as a line with a light edge. */
.guide {
  position: absolute;
  background: #d6336c;
  box-shadow: 0 0 0 0.5px rgb(255 255 255 / 0.8);
  pointer-events: none;
}
.guide.x {
  top: 0;
  bottom: 0;
  width: 1px;
}
.guide.y {
  left: 0;
  right: 0;
  height: 1px;
}
.fixed {
  cursor: default;
  box-shadow: 0 0 0 1px rgb(120 120 120 / 0.45);
}
.cropping {
  outline: 2px dashed #1a7fd4;
  box-shadow: 0 0 0 1px rgb(255 255 255 / 0.8);
}
.oval {
  position: absolute;
  inset: 0;
  border: 1.5px solid #1a7fd4;
  border-radius: 50%;
  pointer-events: none;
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
