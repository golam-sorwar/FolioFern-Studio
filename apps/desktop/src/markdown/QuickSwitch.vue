<script setup lang="ts">
/** Goes to an open document, one of the chosen folder, one used before, or a heading. */
import { computed, ref, watch } from 'vue';
import type { MdHeading } from '@/bindings/MdHeading';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { IconName } from '@/lib/icons';
import { folderFiles } from '@/lib/markdown/shelf';
import { activeId, history, openTool, refreshHistory, tabs } from '@/lib/store';
const props = defineProps<{ headings: MdHeading[]; id: string }>();
const emit = defineEmits<{ close: []; go: [MdHeading] }>();
const query = ref(''),
  at = ref(0);
void refreshHistory();
interface Row {
  key: string;
  name: string;
  where: string;
  icon: IconName;
  run: () => void;
}
const all = computed<Row[]>(() => [
  ...tabs
    .filter((t) => t.kind === 'tool' && t.tool === 'markdown-studio' && t.id !== props.id)
    .map((t): Row => ({ key: t.id, name: t.title, where: 'Open', icon: 'pen', run: () => (activeId.value = t.id) })),
  ...props.headings
    .slice(0, 5000)
    .map((h, i): Row => ({ key: `h${i}`, name: h.words, where: 'Heading here', icon: 'text', run: () => emit('go', h) })),
  ...folderFiles.value.map((f): Row => ({
    key: f.handle,
    name: f.name,
    where: 'Folder',
    icon: 'folder',
    run: () => openTool('markdown-studio', [f]),
  })),
  ...history.value
    .filter((h) => h.file && /\.(md|markdown|mdown|mkd)$/i.test(h.name))
    .map((h): Row => ({
      key: h.id,
      name: h.name,
      where: 'Recent',
      icon: 'history',
      run: () => openTool('markdown-studio', [h.file!]),
    })),
]);
/** Letters may be left out, as long as their order is right. */
const fits = (name: string, w: string) => {
  let i = 0;
  for (const c of name) if (c === w[i]) i++;
  return i === w.length;
};
const shown = computed(() => {
  const w = query.value.trim().toLowerCase();
  const has = all.value.filter((r) => r.name.toLowerCase().includes(w));
  const loose = w.length > 1 ? all.value.filter((r) => !has.includes(r) && fits(r.name.toLowerCase(), w)) : [];
  return [...has, ...loose].slice(0, 12);
});
watch(query, () => (at.value = 0));
function go(r?: Row) {
  if (!r) return;
  emit('close');
  r.run();
}
</script>
<template>
  <ModalDialog title="Go to a document or heading" @close="emit('close')">
    <input
      v-model="query"
      class="input"
      autofocus
      placeholder="Name"
      role="combobox"
      aria-expanded="true"
      aria-controls="md-switch-list"
      aria-label="Name"
      :aria-activedescendant="`md-sw-${at}`"
      @keydown.down.prevent="at = Math.min(shown.length - 1, at + 1)"
      @keydown.up.prevent="at = Math.max(0, at - 1)"
      @keydown.enter.prevent="go(shown[at])"
    />
    <ul id="md-switch-list" role="listbox" aria-label="Documents and headings">
      <li
        v-for="(r, i) in shown"
        :id="`md-sw-${i}`"
        :key="r.key"
        role="option"
        :aria-selected="i === at"
        @pointermove="at = i"
        @click="go(r)"
      >
        <AppIcon :name="r.icon" :size="17" /><span class="grow clip">{{ r.name }}</span
        ><span class="muted">{{ r.where }}</span>
      </li>
    </ul>
    <p v-if="!shown.length" class="muted">Nothing has this name.</p>
  </ModalDialog>
</template>
<style scoped>
li {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 36px;
  padding: 0 10px;
  border-radius: var(--r);
}
li[aria-selected='true'] {
  background: var(--tint);
}
svg {
  flex: none;
  color: var(--action);
}
.muted {
  font-size: 12.5px;
}
</style>
