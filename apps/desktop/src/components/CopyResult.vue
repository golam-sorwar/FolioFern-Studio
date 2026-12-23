<script setup lang="ts">
/** Puts a result on the clipboard, as a picture for a letter or as a file for a folder or message. */
import { call } from '@/lib/bridge';
import { notify, report } from '@/lib/store';
import AppIcon from './AppIcon.vue';
const ways = [
  { file: false, label: 'Copy picture', icon: 'copy' },
  { file: true, label: 'Copy file', icon: 'doc' },
] as const;
const props = defineProps<{
  handle: string;
  disabled?: boolean;
  /** Only the signs, where there is little room. */ small?: boolean;
}>();
async function copy(file: boolean) {
  try {
    await call('copyOutput', { handle: props.handle, file });
    notify(
      file ? 'File copied' : 'Picture copied',
      file ? 'Paste it into a folder or a message.' : 'Paste it where you need it.',
    );
  } catch (e) {
    report(e);
  }
}
</script>
<template>
  <div class="ways" :class="{ small }">
    <button
      v-for="w in ways"
      :key="w.label"
      type="button"
      :class="small ? 'icon-btn' : 'btn'"
      :disabled="disabled"
      :aria-label="w.label"
      :title="w.label"
      @click="copy(w.file)"
    >
      <AppIcon :name="w.icon" :size="small ? 18 : 16" /><template v-if="!small">{{ w.label }}</template>
    </button>
  </div>
</template>
<style scoped>
.ways {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.small {
  display: flex;
  gap: 4px;
}
.btn {
  min-width: 0;
  padding-inline: 8px;
}
.btn :deep(svg) {
  flex: none;
}
</style>
