<script setup lang="ts">
import type { Anchor } from '@/bindings/Anchor';
defineProps<{ label: string }>();
const model = defineModel<Anchor>({ required: true });
const spots: [Anchor, string][] = [
  ['top-left', 'Top left'],
  ['top', 'Top'],
  ['top-right', 'Top right'],
  ['left', 'Left'],
  ['centre', 'Centre'],
  ['right', 'Right'],
  ['bottom-left', 'Bottom left'],
  ['bottom', 'Bottom'],
  ['bottom-right', 'Bottom right'],
];
</script>
<template>
  <div class="anchor" role="radiogroup" :aria-label="label">
    <button
      v-for="[a, name] in spots"
      :key="a"
      type="button"
      role="radio"
      :aria-checked="a === model"
      :aria-label="name"
      :title="name"
      @click="model = a"
    >
      <i />
    </button>
  </div>
</template>
<style scoped>
.anchor {
  display: grid;
  grid-template-columns: repeat(3, 32px);
  width: max-content;
  padding: 4px;
  border-radius: var(--r);
  border: 1px solid var(--line);
  background: var(--panel);
}
button {
  display: grid;
  place-items: center;
  height: 28px;
  border-radius: 6px;
}
button:hover {
  background: var(--sunken);
}
i {
  width: 7px;
  height: 7px;
  border-radius: 2px;
  background: var(--line-strong);
  transition: scale var(--fast);
}
[aria-checked='true'] {
  background: var(--tint);
}
[aria-checked='true'] i {
  background: var(--action);
  scale: 1.7;
}
</style>
