<script setup lang="ts">
/** Pages in another language or turned another way than the rest of the document. */
import { computed } from 'vue';
import { isReady, languages, readChoice, writeChoice } from '@/lib/languages';
import AppIcon from './AppIcon.vue';
defineProps<{ label: string }>();
const list = defineModel<string[]>({ required: true });
const rows = computed(() => list.value.map(readChoice));
const ready = computed(() => (languages.value?.models ?? []).filter((m) => m.kind !== 'helper' && isReady(m.id)));
type Row = ReturnType<typeof readChoice>;
const change = (i: number, patch: Partial<Row>) => {
  list.value = rows.value.map((r, k) => writeChoice(k === i ? { ...r, ...patch } : r));
};
const text = (e: Event) => (e.target as HTMLInputElement | HTMLSelectElement).value;
</script>
<template>
  <div class="rows" role="group" :aria-label="label">
    <div v-for="(r, i) in rows" :key="i" class="one">
      <input
        class="input"
        :value="r.pages"
        placeholder="Pages, such as 3-5"
        :aria-label="`Pages of exception ${i + 1}`"
        @input="change(i, { pages: text($event) })"
      />
      <button
        type="button"
        class="icon-btn"
        :aria-label="`Remove exception ${i + 1}`"
        @click="list = list.filter((_, k) => k !== i)"
      >
        <AppIcon name="close" :size="16" />
      </button>
      <select
        class="select"
        :value="r.languages[0] ?? ''"
        :aria-label="`Language of exception ${i + 1}`"
        @change="change(i, { languages: text($event) ? [text($event)] : [] })"
      >
        <option value="">Same languages</option>
        <option v-for="m in ready" :key="m.id" :value="m.id">{{ m.name }}</option>
      </select>
      <select
        class="select"
        :value="r.turn"
        :aria-label="`Direction of exception ${i + 1}`"
        @change="change(i, { turn: text($event) })"
      >
        <option value="">Same direction</option>
        <option value="0">Upright</option>
        <option value="90">Turn right</option>
        <option value="180">Upside down</option>
        <option value="270">Turn left</option>
      </select>
    </div>
    <button type="button" class="link start" @click="list = [...list, '||']">Add pages that differ</button>
  </div>
</template>
<style scoped>
.rows {
  display: grid;
  gap: 12px;
}
.one {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 34px;
  gap: 6px;
}
.one .select {
  grid-column: 1;
}
.start {
  justify-self: start;
}
</style>
