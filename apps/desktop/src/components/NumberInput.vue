<script setup lang="ts">
/** Number box that accepts free typing and reports null when empty. */
import { ref, watch } from 'vue';
const props = defineProps<{
  id?: string;
  label?: string;
  unit?: string;
  step?: number;
  min?: number;
  max?: number;
  invalid?: boolean;
  placeholder?: string;
  disabled?: boolean;
}>();
const model = defineModel<number | null>({ required: true });
const text = ref(show(model.value));
let typing = false;
function show(n: number | null) {
  return n === null || !Number.isFinite(n) ? '' : String(Math.round(n * 1000) / 1000);
}
watch(model, (n) => {
  // Rounding by the owner must not rewrite a number while it is being typed.
  if (!typing && parse(text.value) !== n) text.value = show(n);
});
function parse(s: string) {
  const t = s.trim().replace(',', '.');
  return t === '' || !Number.isFinite(Number(t)) ? null : Number(t);
}
function type(e: Event) {
  text.value = (e.target as HTMLInputElement).value;
  typing = true;
  model.value = parse(text.value);
}
function leave() {
  typing = false;
  text.value = show(model.value);
}
function nudge(by: number) {
  typing = false;
  const v = (model.value ?? 0) + by * (props.step ?? 1);
  model.value = Math.min(props.max ?? Infinity, Math.max(props.min ?? -Infinity, Math.round(v * 1000) / 1000));
}
</script>
<template>
  <span class="unit"
    ><input
      :id="id"
      class="input num"
      inputmode="decimal"
      autocomplete="off"
      :value="text"
      :aria-label="label"
      :aria-invalid="invalid || undefined"
      :placeholder="placeholder"
      :disabled="disabled"
      @input="type"
      @blur="leave"
      @keydown.up.prevent="nudge($event.shiftKey ? 10 : 1)"
      @keydown.down.prevent="nudge($event.shiftKey ? -10 : -1)"
    /><span v-if="unit">{{ unit }}</span></span
  >
</template>
