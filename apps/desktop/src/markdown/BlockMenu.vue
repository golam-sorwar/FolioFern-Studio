<script setup lang="ts">
/** Things to put in, found by typing, at the cursor or below a button. */
import { computed, nextTick, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { Act } from '@/lib/markdown/acts';
const props = defineProps<{ acts: Act[]; query: string; x: number; y: number; below: number }>();
const emit = defineEmits<{ pick: [Act] }>();
const at = ref(0),
  list = useTemplateRef<HTMLElement>('list');
const shown = computed(() => {
  const w = props.query.toLowerCase();
  const hit = (a: Act) => `${a.label} ${a.words ?? ''}`.toLowerCase();
  // What starts with the letters comes before what only has them.
  return props.acts
    .filter((a) => hit(a).includes(w))
    .sort((a, b) => Number(hit(b).startsWith(w)) - Number(hit(a).startsWith(w)))
    .slice(0, 40);
});
watch(shown, () => (at.value = 0));
/** Takes the keys that belong to the list. The words stay in the document, where the cursor is. */
function key(e: KeyboardEvent): boolean {
  const n = shown.value.length;
  if (!n) return false;
  if (e.key === 'ArrowDown') at.value = (at.value + 1) % n;
  else if (e.key === 'ArrowUp') at.value = (at.value - 1 + n) % n;
  else if (e.key === 'Enter' || e.key === 'Tab') emit('pick', shown.value[at.value]!);
  else return false;
  e.preventDefault();
  void nextTick(() => list.value?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }));
  return true;
}
defineExpose({ key });
const place = computed(() => {
  const low = props.y + props.below + 300 > innerHeight;
  return {
    left: `${Math.min(props.x, innerWidth - 270)}px`,
    ...(low ? { bottom: `${innerHeight - props.y + 4}px` } : { top: `${props.y + props.below + 4}px` }),
  };
});
</script>
<template>
  <div class="blocks" :style="place">
    <ul v-if="shown.length" ref="list" class="scroll" role="listbox" aria-label="Insert">
      <li
        v-for="(a, i) in shown"
        :key="a.id"
        role="option"
        :aria-selected="i === at"
        @pointermove="at = i"
        @pointerdown.prevent
        @click="emit('pick', a)"
      >
        <AppIcon :name="a.icon" :size="17" />{{ a.label }}
      </li>
    </ul>
    <p v-else class="hint">Nothing has this name.</p>
    <span class="sr" role="status">{{ shown[at]?.label }}</span>
  </div>
</template>
<style scoped>
.blocks {
  position: fixed;
  z-index: 30;
  width: 256px;
  padding: 5px;
  border-radius: 12px;
  background: var(--raised);
  border: 1px solid var(--line);
  box-shadow: var(--shadow-3);
}
ul {
  max-height: 280px;
}
li {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 32px;
  padding: 0 9px;
  border-radius: 8px;
}
li[aria-selected='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
svg {
  flex: none;
  color: var(--action);
}
.hint {
  padding: 6px 9px;
}
</style>
