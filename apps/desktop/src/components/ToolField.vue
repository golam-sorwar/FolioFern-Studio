<script setup lang="ts">
import { computed, ref, useId } from 'vue';
import type { Anchor } from '@/bindings/Anchor';
import { fromPt, toPt } from '@/lib/format';
import { capabilities, settings } from '@/lib/store';
import type { Field, Value } from '@/lib/tools';
import AnchorPicker from './AnchorPicker.vue';
import ColourField from './ColourField.vue';
import NumberInput from './NumberInput.vue';
import SegmentedControl from './SegmentedControl.vue';
import SizeLimit from './SizeLimit.vue';
import ToggleSwitch from './ToggleSwitch.vue';
defineProps<{ field: Field; problem?: string }>();
const model = defineModel<Value>({ required: true });
const id = useId(),
  shown = ref(false);
const text = computed({
  get: () => String(model.value ?? ''),
  set: (v: string) => {
    model.value = v;
  },
});
const number = computed({
  get: () => (model.value === null ? null : Number(model.value)),
  set: (v: number | null) => {
    model.value = v;
  },
});
const length = computed({
  get: () => (model.value === null ? null : fromPt(Number(model.value), settings.units)),
  set: (v: number | null) => {
    model.value = v === null ? null : toPt(v, settings.units);
  },
});
const names: Record<string, string> = {
  eng: 'English',
  por: 'Portuguese',
  spa: 'Spanish',
  ben: 'Bengali',
  fra: 'French',
  deu: 'German',
  ita: 'Italian',
  gle: 'Irish',
};
const list = computed(() => (Array.isArray(model.value) ? model.value : []));
function flip(l: string) {
  model.value = list.value.includes(l) ? list.value.filter((x) => x !== l) : [...list.value, l];
}
</script>
<template>
  <ToggleSwitch
    v-if="field.type === 'toggle'"
    :model-value="model === true"
    :label="field.label"
    :hint="problem || field.hint"
    @update:model-value="model = $event"
  />
  <div v-else class="field">
    <label class="label" :for="id">{{ field.label }}</label>
    <NumberInput
      v-if="field.type === 'number'"
      :id="id"
      v-model="number"
      :unit="field.unit"
      :min="field.min"
      :max="field.max"
      :step="field.step"
      :invalid="!!problem"
    />
    <NumberInput
      v-else-if="field.type === 'length'"
      :id="id"
      v-model="length"
      :unit="settings.units"
      :min="0"
      :invalid="!!problem"
    />
    <textarea
      v-else-if="field.type === 'text' && field.lines"
      :id="id"
      v-model="text"
      class="input"
      :rows="field.lines"
      :placeholder="field.placeholder"
    />
    <input
      v-else-if="field.type === 'text' || field.type === 'pages'"
      :id="id"
      v-model="text"
      class="input"
      autocomplete="off"
      spellcheck="false"
      :placeholder="field.type === 'text' ? field.placeholder : undefined"
      :aria-invalid="!!problem || undefined"
    />
    <span v-else-if="field.type === 'password'" class="row"
      ><input
        :id="id"
        v-model="text"
        class="input"
        :type="shown ? 'text' : 'password'"
        autocomplete="new-password"
        spellcheck="false"
        :aria-invalid="!!problem || undefined"
      /><button type="button" class="btn quiet" :aria-pressed="shown" @click="shown = !shown">
        {{ shown ? 'Hide' : 'Show' }}
      </button></span
    >
    <select v-else-if="field.type === 'select'" :id="id" v-model="text" class="select">
      <option v-for="[v, l] in field.options" :key="v" :value="v">{{ l }}</option>
    </select>
    <SegmentedControl
      v-else-if="field.type === 'choice'"
      v-model="text"
      :label="field.label"
      :options="field.options.map(([value, label]) => ({ value, label }))"
    />
    <AnchorPicker
      v-else-if="field.type === 'anchor'"
      :model-value="text as Anchor"
      :label="field.label"
      @update:model-value="model = $event"
    />
    <ColourField v-else-if="field.type === 'colour'" v-model="text" :label="field.label" />
    <SizeLimit v-else-if="field.type === 'limit'" v-model="number" :label="field.label" :invalid="!!problem" />
    <div v-else-if="field.type === 'languages'" class="langs" role="group" :aria-label="field.label">
      <button
        v-for="l in capabilities?.ocrLanguages ?? []"
        :key="l"
        type="button"
        class="chip"
        :aria-pressed="list.includes(l)"
        @click="flip(l)"
      >
        {{ names[l] ?? l }}
      </button>
      <span v-if="!capabilities?.ocrLanguages.length" class="bad"
        >No recognition languages are installed. See Settings, Components.</span
      >
    </div>
    <span v-if="problem" class="bad" role="alert">{{ problem }}</span>
    <span v-else-if="field.hint" class="hint">{{ field.hint }}</span>
  </div>
</template>
<style scoped>
.langs {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.chip {
  min-height: 32px;
  padding: 0 12px;
  border-radius: 99px;
  border: 1px solid var(--line-strong);
}
.chip[aria-pressed='true'] {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
  font-weight: 600;
}
</style>
