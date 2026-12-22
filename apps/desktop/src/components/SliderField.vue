<script setup lang="ts">
import { computed, useId } from 'vue';
const props = withDefaults(
  defineProps<{ label: string; min?: number; max?: number; step?: number; unit?: string; rest?: number }>(),
  { min: 0, max: 100, step: 1, unit: '', rest: undefined },
);
const model = defineModel<number>({ required: true });
const id = useId();
const fill = computed(() => `${((model.value - props.min) / (props.max - props.min)) * 100}%`);
</script>
<template>
  <div class="slider">
    <div class="row">
      <label class="label grow" :for="id">{{ label }}</label
      ><output class="num muted" :for="id">{{ model }}{{ unit }}</output>
    </div>
    <input
      :id="id"
      class="range"
      type="range"
      :min="min"
      :max="max"
      :step="step"
      :value="model"
      :style="{ '--fill': fill }"
      @input="model = Number(($event.target as HTMLInputElement).value)"
      @dblclick="rest !== undefined && (model = rest)"
    />
  </div>
</template>
