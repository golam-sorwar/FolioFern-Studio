<script setup lang="ts">
/** Chooses a font by typing or from a list: those of the document first, then all others. */
import { computed, inject, nextTick, onBeforeUnmount, ref, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { editorKey } from '@/lib/editor';
import { addFont, bundled, installed, loadFonts, nice } from '@/lib/fonts';
defineProps<{ value: string; label?: string }>();
const emit = defineEmits<{ pick: [string] }>();
const ed = inject(editorKey)!,
  open = ref(false),
  words = ref(''),
  on = ref(0),
  root = useTemplateRef<HTMLElement>('root'),
  box = useTemplateRef<HTMLInputElement>('box');
const groups = computed(() => {
  const w = words.value.trim().toLowerCase(),
    own = [...new Set(ed.info.value.fonts)],
    fits = (n: string) => !w || nice(n).toLowerCase().includes(w) || n.toLowerCase().includes(w);
  let i = 0;
  const of = (title: string, l: string[]) => ({ title, items: l.filter(fits).map((name) => ({ name, i: i++ })) });
  return [
    of('In this document', own),
    of(
      'Included',
      bundled.filter((x) => !own.includes(x)),
    ),
    of(
      'On this computer',
      installed.value.filter((x) => !own.includes(x)),
    ),
  ].filter((g) => g.items.length);
});
const flat = computed(() => groups.value.flatMap((g) => g.items));
async function show() {
  loadFonts();
  open.value = !open.value;
  words.value = '';
  on.value = 0;
  if (!open.value) return;
  document.addEventListener('pointerdown', outside, true);
  await nextTick();
  box.value?.focus();
}
function hide() {
  open.value = false;
  document.removeEventListener('pointerdown', outside, true);
}
function outside(e: PointerEvent) {
  if (!root.value?.contains(e.target as Node)) hide();
}
function pick(name?: string) {
  if (name) emit('pick', name);
  hide();
}
async function add() {
  hide();
  const name = await addFont();
  if (name) emit('pick', name);
}
function key(e: KeyboardEvent) {
  const n = flat.value.length;
  if (e.key === 'ArrowDown') on.value = Math.min(n - 1, on.value + 1);
  else if (e.key === 'ArrowUp') on.value = Math.max(0, on.value - 1);
  else if (e.key === 'Enter') pick(flat.value[on.value]?.name);
  else if (e.key === 'Escape') hide();
  else return;
  e.preventDefault();
  e.stopPropagation();
  void nextTick(() => root.value?.querySelector('.on')?.scrollIntoView({ block: 'nearest' }));
}
onBeforeUnmount(hide);
</script>
<template>
  <div ref="root" class="fonts">
    <button type="button" class="input now" :aria-label="label ?? 'Font'" :aria-expanded="open" :title="value" @click="show">
      <span>{{ nice(value) }}</span><AppIcon name="chevron-down" :size="14" />
    </button>
    <div v-if="open" class="drop">
      <input
        ref="box"
        v-model="words"
        class="input"
        type="search"
        placeholder="Find a font"
        aria-label="Find a font"
        @input="on = 0"
        @keydown="key"
      />
      <div class="list" role="listbox" aria-label="Fonts">
        <template v-for="g in groups" :key="g.title">
          <p>{{ g.title }}</p>
          <button
            v-for="f in g.items"
            :key="f.name"
            type="button"
            role="option"
            :class="{ on: f.i === on }"
            :aria-selected="f.name === value"
            :style="g.title === 'In this document' ? {} : { fontFamily: `'${f.name.replace(/['\\]/g, '')}'` }"
            @click="pick(f.name)"
          >
            {{ g.title === 'In this document' ? nice(f.name) : f.name }}
          </button>
        </template>
        <p v-if="!flat.length">No font with that name</p>
      </div>
      <button type="button" class="btn add" @click="add"><AppIcon name="plus" :size="16" /> Add a font file…</button>
    </div>
  </div>
</template>
<style scoped>
.fonts {
  position: relative;
  min-width: 0;
}
.now {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  width: 100%;
  text-align: left;
}
.now span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.drop {
  position: absolute;
  z-index: 20;
  left: 0;
  top: calc(100% + 4px);
  width: max(100%, 240px);
  padding: 6px;
  border-radius: var(--r);
  background: var(--panel);
  border: 1px solid var(--line);
  box-shadow: var(--shadow-2);
  display: grid;
  gap: 6px;
}
.list {
  max-height: 260px;
  overflow: auto;
  display: grid;
}
.list p {
  padding: 6px 8px 2px;
  font-size: 12px;
  color: var(--muted);
}
.list button {
  padding: 5px 8px;
  text-align: left;
  border-radius: 6px;
  font-size: 14px;
}
.list button:hover,
.list .on {
  background: var(--sunken);
}
.list [aria-selected='true'] {
  color: var(--action);
  font-weight: 600;
}
</style>
