<script setup lang="ts">
import { ref, watch } from 'vue';
defineProps<{ label: string }>();
const model = defineModel<string>({ required: true });
const text = ref(model.value);
watch(model, (v) => {
  text.value = v;
});
function type(v: string) {
  text.value = v;
  const t = v.startsWith('#') ? v : `#${v}`;
  if (/^#[0-9a-f]{6}$/i.test(t)) model.value = t.toLowerCase();
}
</script>
<template>
  <span class="colour"
    ><input
      type="color"
      :value="model.slice(0, 7)"
      :aria-label="`${label}, picker`"
      @input="model = ($event.target as HTMLInputElement).value" /><input
      class="input num"
      :value="text"
      :aria-label="`${label}, code`"
      maxlength="7"
      spellcheck="false"
      @input="type(($event.target as HTMLInputElement).value)"
      @blur="text = model"
  /></span>
</template>
<style scoped>
.colour {
  display: flex;
  gap: 8px;
}
input[type='color'] {
  flex: none;
  width: 40px;
  height: 34px;
  padding: 3px;
  border: 1px solid var(--line-strong);
  border-radius: var(--r);
  background: var(--panel);
}
input[type='color']::-webkit-color-swatch-wrapper {
  padding: 0;
}
input[type='color']::-webkit-color-swatch {
  border: 0;
  border-radius: 5px;
}
</style>
