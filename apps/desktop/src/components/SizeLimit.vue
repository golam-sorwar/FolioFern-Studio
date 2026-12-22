<script setup lang="ts">
/** A file-size limit in familiar units, held as whole bytes. */
import { ref, watch } from 'vue';
import { byteLimit, exact } from '@/lib/format';
import NumberInput from './NumberInput.vue';
withDefaults(defineProps<{ label: string; invalid?: boolean }>(), { invalid: false });
const model = defineModel<number | null>({ required: true });
const value = ref<number | null>(model.value ? model.value / 1000 : null),
  unit = ref<'KB' | 'MB' | 'KiB' | 'MiB'>('KB');
watch([value, unit], () => {
  model.value = value.value === null ? null : byteLimit(value.value, unit.value);
});
</script>
<template>
  <div class="stack tight">
    <div class="row">
      <NumberInput
        v-model="value"
        class="grow"
        :label="label"
        :invalid="invalid"
        :min="0"
        :step="10"
        placeholder="No limit"
      /><select v-model="unit" class="select" :aria-label="`${label}, unit`">
        <option>KB</option>
        <option>MB</option>
        <option>KiB</option>
        <option>MiB</option>
      </select>
    </div>
    <span v-if="model" class="hint num">At most {{ exact(model) }}</span>
  </div>
</template>
<style scoped>
.select {
  width: 84px;
}
.tight {
  gap: 5px;
}
</style>
