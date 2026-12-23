<script setup lang="ts">
/** Places a person marked while reading. They stay on this computer and are never written into the document. */
import { computed, inject, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { editorKey } from '@/lib/editor';
import { plural } from '@/lib/format';
const ed = inject(editorKey)!;
interface Place {
  page: number;
  note: string;
}
const key = computed(() => `quirehut.reader:${ed.tab.file.name}`),
  note = ref(''),
  list = ref<Place[]>([]);
function read(): Place[] {
  try {
    const raw = localStorage.getItem(key.value),
      found: unknown = raw ? JSON.parse(raw) : [];
    if (!Array.isArray(found)) return [];
    const count = ed.info.value.pages.length;
    return found
      .flatMap((x): Place[] => {
        if (!x || typeof x !== 'object') return [];
        const page = (x as { page?: unknown }).page,
          text = (x as { note?: unknown }).note;
        return typeof page === 'number' && Number.isInteger(page) && page >= 0 && page < count
          ? [{ page, note: typeof text === 'string' ? text.slice(0, 300) : '' }]
          : [];
      })
      .sort((a, b) => a.page - b.page);
  } catch {
    return [];
  }
}
function save() {
  try {
    localStorage.setItem(key.value, JSON.stringify(list.value));
  } catch {
    // A window with storage closed keeps these places until it closes.
  }
}
watch(
  key,
  () => {
    list.value = read();
  },
  { immediate: true },
);
watch(
  () => ed.info.value.pages.length,
  (count) => {
    const next = list.value.filter((p) => p.page < count);
    if (next.length !== list.value.length) {
      list.value = next;
      save();
    }
  },
);
const label = (p: number) => ed.info.value.pages[p]?.label ?? String(p + 1);
function add() {
  const page = ed.current.value,
    text = note.value.trim(),
    same = list.value.findIndex((p) => p.page === page && p.note === text);
  if (same >= 0) list.value = list.value.filter((_, i) => i !== same);
  list.value = [...list.value, { page, note: text }].sort((a, b) => a.page - b.page);
  note.value = '';
  save();
}
function remove(i: number) {
  list.value = list.value.filter((_, k) => k !== i);
  save();
}
</script>
<template>
  <section class="stack places" aria-label="My places">
    <div class="row">
      <h3 class="grow">My places</h3>
      <span class="hint">{{ plural(list.length, 'place') }}</span>
    </div>
    <form class="stack" @submit.prevent="add">
      <label class="field">
        <span class="label">Note for page {{ label(ed.current.value) }}, optional</span>
        <input v-model="note" class="input" maxlength="300" placeholder="For example the part to read again" />
      </label>
      <button type="submit" class="btn"><AppIcon name="star" :size="16" />Save page {{ label(ed.current.value) }}</button>
    </form>
    <ul v-if="list.length" class="list">
      <li v-for="(p, i) in list" :key="`${p.page}-${p.note}-${i}`">
        <button type="button" class="grow go" @click="ed.goTo(p.page)">
          <strong>Page {{ label(p.page) }}</strong>
          <span v-if="p.note" class="clip muted">{{ p.note }}</span>
        </button>
        <button type="button" class="icon-btn" :aria-label="`Remove place on page ${label(p.page)}`" @click="remove(i)">
          <AppIcon name="close" :size="15" />
        </button>
      </li>
    </ul>
    <p v-else class="hint">Marked pages stay on this computer and are not saved in the PDF.</p>
  </section>
</template>
<style scoped>
.places {
  gap: 9px;
}
.list {
  display: grid;
  gap: 3px;
  margin: 0 -5px;
}
.list li {
  display: flex;
  align-items: center;
  gap: 4px;
  border-radius: var(--r-s);
}
.list li:hover {
  background: var(--sunken);
}
.go {
  display: grid;
  gap: 1px;
  padding: 6px 7px;
  text-align: left;
  font-size: 13px;
}
.go strong {
  font-weight: 600;
}
.icon-btn {
  width: 26px;
  height: 26px;
  flex: none;
}
</style>
