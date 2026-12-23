<script setup lang="ts">
/** A file-size limit in familiar units, held as whole bytes. */
import { ref, watch } from 'vue';
import { byteLimit, byteUnits, exact, type ByteUnit } from '@/lib/format';
import NumberInput from './NumberInput.vue';
withDefaults(
  defineProps<{
    label: string;
    invalid?: boolean;
    /** Offers the limits that sites and mailboxes often set. */ common?: boolean;
  }>(),
  {
    invalid: false,
    common: false,
  },
);
const model = defineModel<number | null>({ required: true });
const unit = ref<ByteUnit>((model.value ?? 0) >= 1e6 ? 'MB' : 'KB'),
  value = ref<number | null>(model.value ? model.value / byteUnits[unit.value] : null),
  rule = ref<'most' | 'under'>('most');
const own = () => (value.value === null ? null : byteLimit(value.value, unit.value, rule.value === 'under'));
watch([value, unit, rule], () => {
  model.value = own();
});
const sizes: [number, ByteUnit][] = [
  [500, 'KB'],
  [1, 'MB'],
  [2, 'MB'],
  [8, 'MB'],
  [10, 'MB'],
  [25, 'MB'],
];
function choose(n: number, u: ByteUnit) {
  // “Under” stays as it was chosen.
  value.value = n;
  unit.value = u;
}
// Undo and presets change the limit from outside.
watch(model, (n) => {
  if ((n ?? null) === own()) return;
  rule.value = 'most';
  value.value = n ? n / byteUnits[unit.value] : null;
});
</script>
<template>
  <div class="stack tight">
    <div v-if="common" class="common" role="group" :aria-label="`${label}, common sizes`">
      <button
        v-for="[n, u] in sizes"
        :key="`${n}${u}`"
        type="button"
        class="btn"
        :aria-pressed="value === n && unit === u"
        @click="choose(n, u)"
      >
        {{ n }} {{ u }}
      </button>
    </div>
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
.common {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 6px;
}
.common .btn {
  min-height: 30px;
  padding: 0 4px;
  font-size: 12.5px;
}
.tight {
  gap: 5px;
}
</style>
