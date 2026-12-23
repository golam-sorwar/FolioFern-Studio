<script setup lang="ts">
/** The languages to translate from and to, with what is still missing for that pair. */
import { computed, onMounted, ref, useId } from 'vue';
import { component, components, refreshComponents, route, stateOf, tongues, usable } from '@/lib/components';
import { report } from '@/lib/store';
import AppIcon from './AppIcon.vue';
import ComponentManager from './ComponentManager.vue';
import ModalDialog from './ModalDialog.vue';
const pair = defineModel<string[]>({ required: true });
const id = useId(),
  managing = ref(false);
const from = computed({ get: () => pair.value[0] ?? 'en', set: (v) => (pair.value = [v, pair.value[1] ?? '']) }),
  to = computed({ get: () => pair.value[1] ?? '', set: (v) => (pair.value = [pair.value[0] ?? '', v]) });
const way = computed(() => route(from.value, to.value));
const missing = computed(() => (way.value ?? []).filter((i) => stateOf(i) !== 'ready'));
onMounted(async () => {
  try {
    if (!components.value) await refreshComponents();
  } catch (e) {
    report(e);
  }
  const here = usable();
  if (missing.value.length && here) pair.value = here;
});
</script>
<template>
  <div class="pair" role="group" aria-label="Languages">
    <label class="hint" :for="`${id}-from`">From</label>
    <select :id="`${id}-from`" v-model="from" class="select">
      <option v-for="t in tongues" :key="t.code" :value="t.code">{{ t.name }}</option>
    </select>
    <label class="hint" :for="`${id}-to`">To</label>
    <select :id="`${id}-to`" v-model="to" class="select">
      <option v-for="t in tongues" :key="t.code" :value="t.code">{{ t.name }}</option>
    </select>
    <button type="button" class="link start" @click="pair = [to, from]">Swap languages</button>
    <template v-if="components">
      <p v-if="from === to" class="bad" role="alert">Choose two different languages.</p>
      <p v-else-if="!way" class="bad" role="alert">There is no model between these two languages.</p>
      <div v-else-if="missing.length" class="note warn">
        <AppIcon name="warning" :size="18" /><span
          >Not installed: {{ missing.map((i) => component(i)?.name).join(', then ') }}. No other model is used instead.</span
        >
      </div>
      <p v-else-if="way.length > 1" class="hint">Translated by way of English, which loses more than a direct model.</p>
    </template>
    <button type="button" class="link start" @click="managing = true">
      {{ missing.length ? 'Add models from this computer' : 'Manage models' }}
    </button>
    <ModalDialog v-if="managing" title="Translation and pictures" class="wide-dialog" @close="managing = false">
      <ComponentManager :find="missing.length === 1 ? component(missing[0]!)?.name : ''" />
      <div class="end"><button type="button" class="btn" @click="managing = false">Done</button></div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.pair {
  display: grid;
  gap: 6px;
}
.start {
  justify-self: start;
}
.end {
  display: flex;
  justify-content: flex-end;
}
.wide-dialog :deep(.dialog) {
  width: min(760px, calc(100vw - 48px));
  max-width: none;
}
</style>
