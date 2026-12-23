<script setup lang="ts">
/** What a pasted table will become, before it is put in. */
import { computed, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import * as paste from '@/lib/markdown/paste';
import { cells } from '@/lib/markdown/table';
const props = defineProps<{ text: string }>();
const emit = defineEmits<{ close: []; table: [string[][], boolean]; words: [] }>();
const own = paste.markdown(props.text);
type Way = paste.Divider | 'md';
const way = ref<Way>(own ? 'md' : (paste.guess(props.text) ?? '\t')),
  head = ref(true);
const read = computed(() => {
  if (way.value === 'md')
    return {
      rows:
        own ??
        props.text
          .split(/\r\n|\n|\r/)
          .filter((l) => l.trim())
          .map((l) => cells(l).map((c) => c.text)),
      open: false,
      cut: false,
    };
  return paste.values(props.text, way.value);
});
const rows = computed(() => read.value.rows),
  widest = computed(() => rows.value.slice(0, 2000).reduce((n, r) => Math.max(n, r.length), 0)),
  uneven = computed(() => rows.value.some((r) => r.length !== widest.value));
const ways: { value: Way; label: string }[] = [
  { value: '\t', label: 'Tabs' },
  { value: ',', label: 'Commas' },
  { value: ';', label: 'Semicolons' },
  { value: '|', label: 'Lines |' },
  ...(own ? [{ value: 'md' as const, label: 'Markdown' }] : []),
];
const put = () => emit('table', head.value ? rows.value : [[], ...rows.value], way.value !== 'md');
</script>
<template>
  <ModalDialog title="Paste as a table" class="large" @close="emit('close')">
    <div class="row wrap">
      <span class="label">Values are divided by</span
      ><SegmentedControl v-model="way" label="Values are divided by" :options="ways" />
    </div>
    <ToggleSwitch v-model="head" label="The first row is the heading" />
    <div class="look scroll" tabindex="0" role="group" aria-label="Preview of the table">
      <table>
        <tbody>
          <tr v-for="(r, i) in rows.slice(0, 12)" :key="i" :class="{ head: head && i === 0 }">
            <td v-for="c in Math.min(30, widest)" :key="c">{{ r[c - 1] }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <p class="hint" role="status">
      {{ rows.length.toLocaleString() }} rows, {{ widest }} columns. Every value stays as it is: zeros in front, currencies, dates
      and formulas are kept as text.
    </p>
    <p v-if="read.cut" class="note bad">
      These are too many rows for a table in a document. Paste them as text, or open them as a spreadsheet.
    </p>
    <p v-else-if="read.open" class="note bad">
      A quotation mark is never closed, so rows may be divided wrongly. Check the preview.
    </p>
    <p v-else-if="uneven" class="note">Some rows have fewer values. Empty cells are added at their end.</p>
    <div class="actions">
      <button type="button" class="btn" @click="emit('words')">Paste as text</button
      ><button type="button" class="btn primary" autofocus :disabled="!widest || read.cut" @click="put">Paste the table</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.large :deep(.dialog) {
  width: min(820px, 100%);
}
.look {
  max-height: 38vh;
  border: 1px solid var(--line);
  border-radius: var(--r);
}
table {
  border-collapse: collapse;
  font-size: 13px;
}
td {
  padding: 5px 10px;
  border: 1px solid var(--line);
  white-space: pre-line;
  max-width: 260px;
  overflow-wrap: anywhere;
}
.head td {
  background: var(--sunken);
  font-weight: 600;
}
.wrap {
  flex-wrap: wrap;
}
.actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
