<script setup lang="ts">
/** A file-size limit in familiar units, held as whole bytes. */
import { ref, watch } from 'vue';
import { byteLimit, byteUnits, exact, type ByteUnit } from '@/lib/format';
import NumberInput from './NumberInput.vue';
withDefaults(defineProps<{ label: string; invalid?: boolean }>(), { invalid: false });
const model = defineModel<number | null>({ required: true });
const unit = ref<ByteUnit>((model.value ?? 0) >= 1e6 ? 'MB' : 'KB'),
  value = ref<number | null>(model.value ? model.value / byteUnits[unit.value] : null),
  rule = ref<'most' | 'under'>('most');
const own = () => (value.value === null ? null : byteLimit(value.value, unit.value, rule.value === 'under'));
watch([value, unit, rule], () => {
  model.value = own();
});
// Undo and presets change the limit from outside.
watch(model, (n) => {
  if ((n ?? null) === own()) return;
  rule.value = 'most';
  value.value = n ? n / byteUnits[unit.value] : null;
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
        <option v-for="(_, u) in byteUnits" :key="u">{{ u }}</option>
      </select>
    </div>
    <span v-if="model" class="hint num exact"
      ><select v-model="rule" class="select" :aria-label="`${label}, at most or under`">
        <option value="most">At most</option>
        <option value="under">Under</option></select
      >{{ exact(model) }} or fewer</span
    >
  </div>
</template>
<style scoped>
.select {
  width: 84px;
}
.exact {
  display: flex;
  align-items: center;
  gap: 8px;
}
.exact .select {
  width: 88px;
  min-height: 28px;
  height: 28px;
  padding-block: 0;
  font-size: 12.5px;
}
.tight {
  gap: 5px;
}
</style>
