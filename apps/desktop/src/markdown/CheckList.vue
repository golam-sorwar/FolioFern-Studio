<script setup lang="ts">
/** Things worth a look, each with a way to its place and a way to mend it. */
import { computed, onUnmounted, ref, shallowRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { files, levels, say, type Check } from '@/lib/markdown/checks';
import type { Desk } from '@/lib/markdown/desk';
import type { Span } from '@/lib/markdown/text';
const props = defineProps<{ desk: Desk }>();
const emit = defineEmits<{ go: [Span]; relink: [string, boolean]; repair: [Span]; allow: [] }>();
const d = props.desk,
  found = shallowRef<Check[]>([]),
  unknown = ref(0);
let timer = 0,
  round = 0;
async function look() {
  const mine = ++round,
    r = await files(d).catch(() => ({ list: [], unknown: 0 }));
  if (mine === round) [found.value, unknown.value] = [r.list, r.unknown];
}
watch(
  [d.drawn, d.allowed, d.folder],
  () => {
    clearTimeout(timer);
    timer = window.setTimeout(() => void look(), 500);
  },
  { immediate: true },
);
onUnmounted(() => {
  round++;
  clearTimeout(timer);
});
const list = computed(() =>
  [...d.diagnostics.value.map(say), ...found.value, ...levels(d.headings.value, d.lines)].sort(
    (a, b) => a.range.start - b.range.start,
  ),
);
const line = (c: Check) => {
  void d.version.value;
  return d.lines.line(Math.min(d.lines.length, c.range.start)) + 1;
};
</script>
<template>
  <div class="stack">
    <p class="hint" role="status">{{ list.length ? `${list.length} worth a look` : 'Nothing to complain about.' }}</p>
    <p v-if="unknown" class="hint">
      {{ unknown === 1 ? 'One file' : `${unknown} files` }} can’t be checked before you allow the folder.
      <button type="button" class="link" @click="emit('allow')">Allow…</button>
    </p>
    <ul>
      <li v-for="(c, i) in list.slice(0, 300)" :key="i">
        <button type="button" class="place" @click="emit('go', c.range)">
          <AppIcon :name="c.bad ? 'warning' : 'info'" :size="16" :class="{ bad: c.bad }" /><span
            ><strong class="num">Line {{ line(c) }}</strong
            ><span>{{ c.what }}</span
            ><span v-if="c.detail" class="muted">{{ c.detail }}</span></span
          >
        </button>
        <button v-if="c.relink" type="button" class="link" @click="emit('relink', c.relink, !!c.picture)">Relink…</button
        ><button v-if="c.table" type="button" class="link" @click="emit('repair', c.range)">Repair…</button>
      </li>
    </ul>
    <p v-if="list.length > 300" class="hint">Only the first 300 are listed.</p>
  </div>
</template>
<style scoped>
ul {
  display: grid;
  gap: 4px;
}
.place {
  display: flex;
  gap: 8px;
  width: 100%;
  padding: 6px;
  border-radius: 8px;
  text-align: left;
  font-size: 12.5px;
}
.place:hover {
  background: var(--sunken);
}
.place > span {
  display: grid;
  min-width: 0;
  overflow-wrap: anywhere;
}
svg {
  flex: none;
  margin-top: 2px;
  color: var(--muted);
}
svg.bad {
  color: var(--warn);
}
.link {
  margin-left: 30px;
  font-size: 12.5px;
}
</style>
