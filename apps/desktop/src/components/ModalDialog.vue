<script setup lang="ts">
/** Keeps focus inside, closes on Escape and returns focus where it was. */
import { onMounted, onUnmounted, useId, useTemplateRef } from 'vue';
import { modals } from '@/lib/shortcuts';
defineProps<{ title: string }>();
const emit = defineEmits<{ close: [] }>();
const box = useTemplateRef<HTMLElement>('box'),
  id = useId();
const before = document.activeElement as HTMLElement | null;
const stops = () => [
  ...(box.value?.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), select, textarea, a[href]') ?? []),
];
function tab(e: KeyboardEvent) {
  const s = stops(),
    first = s[0],
    last = s.at(-1);
  if (!first || !last) return;
  if (e.shiftKey && document.activeElement === first) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && document.activeElement === last) {
    e.preventDefault();
    first.focus();
  }
}
onMounted(() => {
  modals.open++;
  (box.value?.querySelector<HTMLElement>('[autofocus]') ?? stops()[0])?.focus();
});
onUnmounted(() => {
  modals.open--;
  before?.focus();
});
</script>
<template>
  <div class="veil" @pointerdown.self="emit('close')" @keydown.esc.stop="emit('close')">
    <div ref="box" class="dialog" tabindex="-1" role="dialog" aria-modal="true" :aria-labelledby="id" @keydown.tab="tab">
      <h2 :id="id">{{ title }}</h2>
      <slot />
    </div>
  </div>
</template>
