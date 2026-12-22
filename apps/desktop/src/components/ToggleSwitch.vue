<script setup lang="ts">
import { useId } from 'vue';
defineProps<{ label: string; hint?: string; disabled?: boolean }>();
const model = defineModel<boolean>({ required: true });
const id = useId();
</script>
<template>
  <div class="toggle">
    <label :for="id"
      ><span class="label">{{ label }}</span
      ><span v-if="hint" class="hint">{{ hint }}</span></label
    >
    <button :id="id" type="button" role="switch" :aria-checked="model" :disabled="disabled" @click="model = !model"><i /></button>
  </div>
</template>
<style scoped>
.toggle {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 30px;
}
label {
  display: grid;
  gap: 2px;
  min-width: 0;
}
button {
  flex: none;
  width: 38px;
  height: 22px;
  padding: 2px;
  border-radius: 22px;
  background: var(--line-strong);
  transition: background var(--fast);
}
button[aria-checked='true'] {
  background: var(--action);
}
i {
  display: block;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--panel);
  box-shadow: var(--shadow-1);
  transition: translate var(--slow) var(--ease);
}
button[aria-checked='true'] i {
  translate: 16px 0;
}
</style>
