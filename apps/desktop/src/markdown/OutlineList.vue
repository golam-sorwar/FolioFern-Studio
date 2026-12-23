<script setup lang="ts">
/** Headings as a tree of buttons, with the one that is being read or written. */
import { computed, nextTick, useTemplateRef, watch } from 'vue';
import type { MdHeading } from '@/bindings/MdHeading';
import AppIcon from '@/components/AppIcon.vue';
import { neighbour } from '@/lib/markdown/sections';
const props = defineProps<{ headings: MdHeading[]; active: number; locked: boolean }>();
const emit = defineEmits<{ go: [MdHeading]; move: [number, 1 | -1] }>();
const list = useTemplateRef<HTMLElement>('list');
/** Of a very long list only the part around the active heading is made. */
const from = computed(() =>
    props.headings.length > 600
      ? Math.max(0, Math.min(Math.floor(props.active / 100) * 100 - 200, props.headings.length - 500))
      : 0,
  ),
  shown = computed(() => props.headings.slice(from.value, from.value + (props.headings.length > 600 ? 500 : 600)));
const least = computed(() => Math.min(6, ...props.headings.map((h) => h.level)));
watch(
  () => props.active,
  () => void nextTick(() => list.value?.querySelector('.on')?.scrollIntoView({ block: 'nearest' })),
);
/** Follows a section that was moved from here, so that the same key moves it on. */
async function follow(i: number) {
  if (!list.value?.contains(document.activeElement)) return;
  await nextTick();
  list.value.querySelectorAll<HTMLElement>('.name')[i - from.value]?.focus();
}
defineExpose({ follow });
function key(e: KeyboardEvent) {
  const all = [...list.value!.querySelectorAll<HTMLElement>('.name')],
    i = all.indexOf(e.target as HTMLElement),
    to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: all.length - 1 }[e.key];
  if (i < 0 || to === undefined || e.altKey) return;
  e.preventDefault();
  all[Math.max(0, Math.min(all.length - 1, to))]?.focus();
}
</script>
<template>
  <p v-if="!headings.length" class="hint">Headings appear here. Start one with a # and a space.</p>
  <ul v-else ref="list" class="outline" aria-label="Outline" @keydown="key">
    <li v-if="from" class="hint">{{ from }} headings before</li>
    <li
      v-for="(h, k) in shown"
      :key="k"
      :class="{ on: from + k === active }"
      :style="{ paddingLeft: `${(h.level - least) * 13}px` }"
    >
      <button
        type="button"
        class="name clip"
        :aria-current="from + k === active ? 'location' : undefined"
        :title="h.words"
        @click="emit('go', h)"
        @keydown.alt.up.prevent="emit('move', from + k, -1)"
        @keydown.alt.down.prevent="emit('move', from + k, 1)"
      >
        {{ h.words || 'Untitled' }}</button><span v-if="!locked" class="moves"
        ><button
          type="button"
          tabindex="-1"
          :aria-label="`Move the section ${h.words} up`"
          title="Move the section up (Alt+↑)"
          :disabled="neighbour(headings, from + k, -1) === null"
          @click="emit('move', from + k, -1)"
        >
          <AppIcon name="up" :size="13" /></button
        ><button
          type="button"
          tabindex="-1"
          :aria-label="`Move the section ${h.words} down`"
          title="Move the section down (Alt+↓)"
          :disabled="neighbour(headings, from + k, 1) === null"
          @click="emit('move', from + k, 1)"
        >
          <AppIcon name="down" :size="13" /></button
      ></span>
    </li>
  </ul>
</template>
<style scoped>
.outline {
  display: grid;
  gap: 1px;
}
li {
  position: relative;
  display: flex;
}
.name {
  flex: 1;
  min-height: 28px;
  padding: 0 8px;
  text-align: left;
  border-radius: 7px;
  color: var(--muted);
  font-size: 13px;
}
.name:hover {
  background: var(--sunken);
  color: var(--ink);
}
.on .name {
  background: var(--tint);
  color: var(--tint-ink);
  font-weight: 550;
}
.moves {
  position: absolute;
  right: 2px;
  top: 2px;
  display: none;
  border-radius: 6px;
  background: var(--raised);
  box-shadow: var(--shadow-1);
}
li:hover .moves {
  display: flex;
}
.moves button {
  display: grid;
  place-items: center;
  width: 22px;
  height: 24px;
  color: var(--muted);
}
.moves button:disabled {
  opacity: 0.3;
}
</style>
