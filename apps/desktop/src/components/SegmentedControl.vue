<script setup lang="ts" generic="T extends string">
import AppIcon from './AppIcon.vue';
import type { IconName } from '@/lib/icons';
const props = defineProps<{ label: string; options: { value: T; label: string; icon?: IconName; title?: string }[] }>();
const model = defineModel<T>({ required: true });
function move(e: KeyboardEvent, by: number) {
  const i = props.options.findIndex((o) => o.value === model.value),
    n = props.options.length,
    next = props.options[(i + by + n) % n];
  if (!next) return;
  model.value = next.value;
  (e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('button')[(i + by + n) % n]?.focus();
}
</script>
<template>
  <div
    class="seg"
    role="radiogroup"
    :aria-label="label"
    @keydown.right.prevent="move($event, 1)"
    @keydown.left.prevent="move($event, -1)"
  >
    <button
      v-for="o in options"
      :key="o.value"
      type="button"
      role="radio"
      :aria-checked="o.value === model"
      :tabindex="o.value === model ? 0 : -1"
      :title="o.title"
      :aria-label="o.label"
      @click="model = o.value"
    >
      <AppIcon v-if="o.icon" :name="o.icon" :size="18" /><template v-else>{{ o.label }}</template>
    </button>
  </div>
</template>
<style scoped>
.seg svg {
  margin: 0 auto;
}
</style>
