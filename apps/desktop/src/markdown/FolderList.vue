<script setup lang="ts">
/** Markdown files of a folder that a person chose. The names are all the page learns about where it is. */
import { computed, ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import { chooseFolder, folder, folderFiles, folderName, looking } from '@/lib/markdown/shelf';
const emit = defineEmits<{ open: [OpenedFile] }>();
const words = ref('');
const shown = computed(() => {
  const w = words.value.trim().toLowerCase();
  return folderFiles.value.filter((f) => f.name.toLowerCase().includes(w)).slice(0, 500);
});
</script>
<template>
  <div class="stack">
    <button type="button" class="btn" :disabled="looking" @click="chooseFolder">
      <AppIcon name="folder" :size="17" />{{ folder ? 'Another folder…' : 'Choose a folder…' }}
    </button>
    <template v-if="folder">
      <p class="hint" role="status">
        {{ folderName }}: {{ folderFiles.length === 1 ? 'one document' : `${folderFiles.length} documents` }}
      </p>
      <input
        v-if="folderFiles.length > 8"
        v-model="words"
        class="input"
        aria-label="Filter by name"
        placeholder="Filter by name"
      />
      <ul>
        <li v-for="f in shown" :key="f.handle">
          <button type="button" class="file clip" :title="f.name" @click="emit('open', f)">{{ f.name }}</button>
        </li>
      </ul>
      <p v-if="folderFiles.length > shown.length && shown.length === 500" class="hint">
        Only the first 500 are listed. Filter by name.
      </p>
    </template>
  </div>
</template>
<style scoped>
.file {
  display: block;
  width: 100%;
  min-height: 28px;
  padding: 0 8px;
  text-align: left;
  border-radius: 7px;
  font-size: 13px;
}
.file:hover {
  background: var(--sunken);
}
</style>
