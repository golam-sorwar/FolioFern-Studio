<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { csv, type Table } from '@/lib/studio/transform';
import type { Options } from '@/lib/studio/document';
import { plural } from '@/lib/format';
import AppIcon from '../AppIcon.vue';
const props = defineProps<{ data: Table; options: Options }>();
const hidden = ref(new Set<number>()),
  query = ref(''),
  sort = ref(-1),
  descending = ref(false),
  page = ref(0);
const columns = computed(() => props.data.columns.map((_, i) => i).filter((i) => !hidden.value.has(i)));
const rows = computed(() => {
  const list = props.data.rows.filter(
    (row) => !query.value || row.some((c) => c.toLowerCase().includes(query.value.toLowerCase())),
  );
  const i = sort.value;
  if (i >= 0) list.sort((a, b) => a[i]!.localeCompare(b[i]!, undefined, { numeric: true }) * (descending.value ? -1 : 1));
  return list;
});
const size = computed(() => Math.max(1, Math.min(100, Math.floor(2000 / columns.value.length))));
watch([query, columns], () => (page.value = 0));
watch(
  () => props.data,
  () => {
    hidden.value.clear();
    sort.value = -1;
    page.value = 0;
  },
);
function exportCsv() {
  return csv(
    {
      columns: columns.value.map((i) => props.data.columns[i]!),
      rows: rows.value.map((row) => columns.value.map((i) => row[i]!)),
    },
    props.options,
  );
}
defineExpose({ exportCsv });
</script>
<template>
  <div class="bar">
    <input v-model="query" class="wide" type="search" placeholder="Filter rows" aria-label="Filter rows" />
    <select
      aria-label="Show or hide column"
      @change="
        (e) => {
          const s = e.target as HTMLSelectElement;
          const i = s.selectedIndex - 1;
          if (!hidden.delete(i) && columns.length > 1) hidden.add(i);
          s.selectedIndex = 0;
        }
      "
    >
      <option selected disabled>Columns</option>
      <option v-for="(key, i) in data.columns" :key="i">{{ hidden.has(i) ? '' : '✓ ' }}{{ key }}</option>
    </select>
    <span class="count">{{ plural(rows.length, 'row') }}</span><button :disabled="!page" @click="page--">Previous</button
    ><button :disabled="(page + 1) * size >= rows.length" @click="page++">Next</button>
  </div>
  <div class="sheet selectable">
    <table>
      <thead>
        <tr>
          <th class="n" aria-label="Row" />
          <th v-for="i in columns" :key="i" :aria-sort="sort === i ? (descending ? 'descending' : 'ascending') : undefined">
            <button
              @click="
                descending = sort === i && !descending;
                sort = i;
              "
            >
              {{ data.columns[i] }}<AppIcon v-if="sort === i" :name="descending ? 'down' : 'up'" :size="13" />
            </button>
          </th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="(row, n) in rows.slice(page * size, (page + 1) * size)" :key="n">
          <th class="n" scope="row">{{ page * size + n + 1 }}</th>
          <td v-for="i in columns" :key="i">{{ row[i] }}</td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
<style scoped>
.wide {
  flex: 1 1 130px;
}
.count {
  color: var(--muted);
  padding-inline: 6px;
  font-variant-numeric: tabular-nums;
}
.sheet {
  overflow: auto;
  flex: 1;
  min-height: 150px;
  border-top: 1px solid var(--line);
}
table {
  border-collapse: separate;
  border-spacing: 0;
  width: 100%;
  text-align: left;
  font-variant-numeric: tabular-nums;
}
thead th {
  position: sticky;
  top: 0;
  z-index: 1;
  padding: 3px 1px;
  background: color-mix(in srgb, var(--sunken) 70%, var(--panel));
}
thead button {
  font-weight: 600;
}
td,
th {
  border-bottom: 1px solid var(--line);
  padding: 7px 11px;
  white-space: pre;
  max-width: 34em;
  overflow: auto;
}
.n {
  width: 1%;
  padding-inline: 12px 8px;
  text-align: right;
  font-weight: 400;
  color: var(--faint);
  user-select: none;
}
tbody tr:hover {
  background: color-mix(in srgb, var(--tint) 55%, transparent);
}
</style>
