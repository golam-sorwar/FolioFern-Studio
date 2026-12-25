<script setup lang="ts" generic="T extends string">
import AppIcon from './AppIcon.vue';
import type { IconName } from '@/lib/icons';
const props = defineProps<{
  label: string;
  options: { value: T; label: string; icon?: IconName; title?: string }[];
  /** Shows the name beside its icon while the bar has room for it. */
  named?: boolean;
}>();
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
    :class="{ named }"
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
      :title="o.title ?? (named ? o.label : undefined)"
      :aria-label="o.label"
      @click="model = o.value"
    >
      <template v-if="o.icon"
        ><AppIcon :name="o.icon" :size="18" /><span v-if="named" class="bar-word">{{ o.label }}</span></template
      ><template v-else>{{ o.label }}</template>
    </button>
  </div>
</template>
<style scoped>
.seg svg {
  margin: 0 auto;
}
.named button {
  display: flex;
  align-items: center;
  gap: 7px;
}
</style>
