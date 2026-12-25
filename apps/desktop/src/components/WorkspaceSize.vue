<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from './AppIcon.vue';
const expanded = defineModel<boolean>({ required: true });
const label = computed(() => (expanded.value ? 'Restore workspace' : 'Expand workspace'));
</script>
<template>
  <button
    type="button"
    class="btn quiet workspace-size"
    :aria-label="label"
    :title="expanded ? label + ' (Esc)' : label"
    :aria-pressed="expanded"
    @click="expanded = !expanded"
  >
    <svg
      v-if="expanded"
      aria-hidden="true"
      width="17"
      height="17"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.7"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <path d="M3 9h6V3m6 0v6h6M3 15h6v6m6 0v-6h6" />
    </svg>
    <AppIcon v-else name="scan" :size="17" />
  </button>
</template>
<style scoped>
.workspace-size {
  padding: 6px;
  min-width: 32px;
  flex: none;
}
.workspace-size[aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
}
</style>
