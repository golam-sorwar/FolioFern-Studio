<script setup lang="ts">
/** Every page as a card: choose, drag to reorder, and act on the chosen pages. */
import { computed, inject, nextTick, ref, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import TileSurface from '@/components/TileSurface.vue';
import { carried as travelling, send } from '@/lib/carry';
import { editorKey, moved, ranges } from '@/lib/editor';
const ed = inject(editorKey)!,
  root = useTemplateRef<HTMLElement>('root'),
  before = ref(-1),
  anchor = ref(0),
  dragging = ref(false),
  carried = ref(new Set<number>());
const pages = computed(() => ed.info.value.pages);
const fit = (w: number, h: number) => Math.min(148 / w, 186 / h);
function pick(e: MouseEvent | KeyboardEvent, i: number) {
  const s = new Set(e.ctrlKey || e.metaKey || e.shiftKey ? ed.chosen.value : []);
  if (e.shiftKey) for (let k = Math.min(anchor.value, i); k <= Math.max(anchor.value, i); k++) s.add(k);
  else {
    if (ed.chosen.value.has(i) && (s.size > 0 || ed.chosen.value.size === 1)) s.delete(i);
    else s.add(i);
    anchor.value = i;
  }
  ed.chosen.value = s;
}
function lift(e: DragEvent, i: number) {
  if (!ed.chosen.value.has(i)) ed.chosen.value = new Set([i]);
  carried.value = new Set(ed.chosen.value);
  dragging.value = true;
  travelling.value = { from: ed, pages: new Set(ed.chosen.value) };
  e.dataTransfer?.setData('text/plain', '');
}
function over(e: DragEvent, i: number) {
  if (!dragging.value && !travelling.value) return;
  e.preventDefault();
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  before.value = e.clientX > r.left + r.width / 2 ? i + 1 : i;
}
async function drop() {
  const at = before.value,
    set = carried.value,
    guest = travelling.value;
  travelling.value = null;
  if (guest && guest.from.id !== ed.id) {
    before.value = -1;
    await send(guest.from, ed, guest.pages, at < 0 ? undefined : at);
    return;
  }
  dragging.value = false;
  before.value = -1;
  if (at >= 0) await reorder(set, at);
}
async function reorder(set: Set<number>, at: number) {
  const order = moved(pages.value.length, set, at);
  if (order.some((v, i) => v !== i)) await ed.edit({ op: 'reorder-pages', order });
}
async function shift(i: number, by: number) {
  const to = by < 0 ? i - 1 : i + 2;
  if (to < 0 || to > pages.value.length) return;
  await reorder(new Set([i]), to);
  // Focus stays with the page that moved.
  await nextTick();
  root.value?.querySelectorAll<HTMLElement>('.pick')[i + by]?.focus();
}
const list = computed(() => ranges(ed.chosen.value));
defineExpose({ list });
</script>
<template>
  <div
    ref="root"
    class="grid scroll"
    @dragend="
      dragging = false;
      travelling = null;
      before = -1;
    "
    @click.self="ed.chosen.value = new Set()"
  >
    <div
      v-for="(p, i) in pages"
      :key="i"
      class="card"
      :class="{ on: ed.chosen.value.has(i), before: before === i, after: before === i + 1 && i === pages.length - 1 }"
      draggable="true"
      @dragstart="lift($event, i)"
      @dragover="over($event, i)"
      @drop.prevent.stop="drop"
    >
      <button
        type="button"
        class="pick"
        :aria-pressed="ed.chosen.value.has(i)"
        :aria-label="`Page ${i + 1}`"
        @click="pick($event, i)"
        @keydown.left.alt.prevent="shift(i, -1)"
        @keydown.right.alt.prevent="shift(i, 1)"
      >
        <span class="sheet"
          ><TileSurface
            :session="ed.id"
            :version="ed.tab.session.version"
            :page="i"
            :width="p.width"
            :height="p.height"
            :zoom="fit(p.width, p.height)"
            :root="root"
            :label="`Page ${i + 1}`"
        /></span>
        <span class="n num"
          ><AppIcon v-if="ed.chosen.value.has(i)" name="check" :size="14" />{{
            p.label && p.label !== String(i + 1) ? `${p.label} (${i + 1})` : i + 1
          }}</span
        >
      </button>
    </div>
  </div>
</template>
<style scoped>
.grid {
  height: 100%;
  padding: 24px;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(176px, 1fr));
  gap: 12px;
  align-content: start;
  background: var(--stage);
}
.card {
  position: relative;
}
.pick {
  display: grid;
  justify-items: center;
  gap: 8px;
  width: 100%;
  padding: 12px 8px 8px;
  border-radius: 12px;
}
.pick:hover {
  background: color-mix(in srgb, var(--panel) 55%, transparent);
}
.on .pick {
  background: var(--tint);
  box-shadow: inset 0 0 0 2px var(--action);
}
.sheet {
  display: grid;
  place-items: center;
  height: 188px;
  pointer-events: none;
}
.sheet > * {
  box-shadow:
    var(--shadow-1),
    0 0 0 1px rgb(0 0 0 / 0.08);
}
.n {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 13px;
  font-weight: 550;
}
.before::before,
.after::after {
  content: '';
  position: absolute;
  top: 10px;
  bottom: 34px;
  width: 3px;
  border-radius: 3px;
  background: var(--focus);
  left: -8px;
}
.after::after {
  left: auto;
  right: -8px;
}
</style>
