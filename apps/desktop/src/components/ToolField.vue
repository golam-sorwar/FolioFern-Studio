<script setup lang="ts">
import { computed, ref, useId } from 'vue';
import type { Anchor } from '@/bindings/Anchor';
import { bundled, installed, loadFonts } from '@/lib/fonts';
import { fromPt, toPt } from '@/lib/format';
import { readParts, readTimes } from '@/lib/media';
import { settings } from '@/lib/store';
import type { Field, Value } from '@/lib/tools';
import AnchorPicker from './AnchorPicker.vue';
import ColourField from './ColourField.vue';
import LanguageField from './LanguageField.vue';
import NumberInput from './NumberInput.vue';
import PageLanguages from './PageLanguages.vue';
import SegmentedControl from './SegmentedControl.vue';
import SizeLimit from './SizeLimit.vue';
import ToggleSwitch from './ToggleSwitch.vue';
import TranslationField from './TranslationField.vue';
const props = defineProps<{ field: Field; problem?: string }>();
const model = defineModel<Value>({ required: true });
const id = useId(),
  shown = ref(false);
const fonts = computed(() => (props.field.type === 'text' && props.field.fonts ? [...bundled, ...installed.value] : []));
if (props.field.type === 'text' && props.field.fonts) loadFonts();
const text = computed({
  get: () => String(model.value ?? ''),
  set: (v: string) => {
    model.value = v;
  },
});
const positions = computed(() => {
  if (props.field.key === 'times')
    return readTimes(text.value)
      ?.map((t) => t + ' s')
      .join(' · ');
  if (props.field.key === 'cuts')
    return readParts(text.value)
      ?.map(([a, b]) => a + '–' + b + ' s')
      .join(' · ');
  return '';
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
const list = computed({
  get: () => (Array.isArray(model.value) ? model.value : []),
  set: (v: string[]) => {
    model.value = v;
  },
});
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
      :list="field.type === 'text' && field.fonts ? `${id}-fonts` : undefined"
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
    <SizeLimit
      v-else-if="field.type === 'limit'"
      v-model="number"
      :label="field.label"
      :invalid="!!problem"
      :common="field.common"
    />
    <LanguageField v-else-if="field.type === 'languages'" v-model="list" :label="field.label" />
    <PageLanguages v-else-if="field.type === 'page-languages'" v-model="list" :label="field.label" />
    <TranslationField v-else-if="field.type === 'translation'" v-model="list" />
    <datalist v-if="field.type === 'text' && field.fonts" :id="`${id}-fonts`">
      <option v-for="f in fonts" :key="f" :value="f" />
    </datalist>
    <span v-if="problem" class="bad" role="alert">{{ problem }}</span>
    <span v-else-if="field.hint" class="hint">{{ field.hint }}</span>
    <span v-if="!problem && positions" class="hint" role="status">Positions in the original clip · {{ positions }}</span>
  </div>
</template>
