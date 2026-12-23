<script setup lang="ts">
/** Lines before and after a change, side by side. */
import type { Hunk } from '@/lib/markdown/diff';
defineProps<{ hunks: Hunk[]; before?: string; after?: string }>();
/** Which changes are wanted, when a person can choose. */
const chosen = defineModel<boolean[]>('chosen');
const cut = (list: string[]) => (list.length > 40 ? [...list.slice(0, 40), `… ${list.length - 40} more lines`] : list);
</script>
<template>
  <div class="diff scroll" tabindex="0" role="group" aria-label="Changes">
    <table>
      <thead>
        <tr>
          <th v-if="chosen"><span class="sr">Use</span></th>
          <th>Line</th>
          <th>{{ before ?? 'Before' }}</th>
          <th>{{ after ?? 'After' }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="(h, i) in hunks" :key="i" :class="{ off: chosen && !chosen[i] }">
          <td v-if="chosen">
            <input
              type="checkbox"
              :checked="chosen[i]"
              :aria-label="`Use the change in line ${h.line}`"
              @change="chosen = chosen!.map((c, k) => (k === i ? !c : c))"
            />
          </td>
          <td class="num muted">{{ h.line }}</td>
          <td class="was">
            <pre v-for="(t, k) in cut(h.before)" :key="k">{{ t || ' ' }}</pre>
          </td>
          <td class="now">
            <pre v-for="(t, k) in cut(h.after)" :key="k">{{ t || ' ' }}</pre>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
<style scoped>
.diff {
  max-height: 46vh;
  border: 1px solid var(--line);
  border-radius: var(--r);
}
table {
  width: 100%;
  table-layout: fixed;
  border-collapse: collapse;
  font-size: 12.5px;
}
th {
  position: sticky;
  top: 0;
  background: var(--sunken);
  text-align: left;
  padding: 6px 8px;
  font-weight: 600;
}
th:first-child {
  width: 52px;
}
tr:has(input) td:nth-child(2),
th:nth-last-child(3) {
  width: 52px;
}
td {
  padding: 5px 8px;
  vertical-align: top;
  border-top: 1px solid var(--line);
}
pre {
  margin: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font-family: ui-monospace, 'Cascadia Mono', 'SF Mono', Menlo, Consolas, 'Liberation Mono', monospace;
}
.was {
  background: color-mix(in srgb, var(--danger) 7%, transparent);
}
.now {
  background: color-mix(in srgb, var(--action) 9%, transparent);
}
.off .now {
  opacity: 0.4;
  text-decoration: line-through;
}
</style>
