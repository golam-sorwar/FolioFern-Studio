<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { openTool, palette } from '@/lib/store';
import { findTools } from '@/lib/tools';
import AppIcon from './AppIcon.vue';
import ModalDialog from './ModalDialog.vue';
const query = ref(''),
  at = ref(0);
const found = computed(() => findTools(query.value).slice(0, 9));
watch(query, () => {
  at.value = 0;
});
function go(id?: string) {
  if (!id) return;
  palette.value = false;
  openTool(id);
}
</script>
<template>
  <ModalDialog title="Find a tool" class="palette" @close="palette = false">
    <input
      v-model="query"
      class="input big"
      autofocus
      placeholder="Try “under 200 KB”, “join” or “HEIC”"
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-label="Search tools"
      :aria-activedescendant="`pal-${at}`"
      @keydown.down.prevent="at = Math.min(found.length - 1, at + 1)"
      @keydown.up.prevent="at = Math.max(0, at - 1)"
      @keydown.enter.prevent="go(found[at]?.id)"
    />
    <ul id="palette-list" role="listbox" aria-label="Tools">
      <li
        v-for="(t, i) in found"
        :id="`pal-${i}`"
        :key="t.id"
        role="option"
        :aria-selected="i === at"
        @pointermove="at = i"
        @click="go(t.id)"
      >
        <AppIcon :name="t.icon" /><span class="grow"
          ><strong>{{ t.name }}</strong
          ><span class="muted clip">{{ t.summary }}</span></span
        >
      </li>
    </ul>
    <p v-if="!found.length" class="muted">No tool matches. Try a simpler word, such as “crop” or “sign”.</p>
  </ModalDialog>
</template>
<style scoped>
.big {
  min-height: 42px;
  font-size: 16px;
}
ul {
  display: grid;
  gap: 2px;
  margin: 0 -8px;
}
li {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 8px 10px;
  border-radius: var(--r);
}
li[aria-selected='true'] {
  background: var(--tint);
}
li > svg {
  color: var(--action);
}
li .grow {
  display: grid;
  font-size: 13px;
}
li strong {
  font-size: 14px;
  font-weight: 550;
}
.palette :deep(.dialog) {
  width: min(560px, 100%);
  align-self: start;
  margin-top: 8vh;
}
</style>
