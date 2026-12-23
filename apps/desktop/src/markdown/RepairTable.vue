<script setup lang="ts">
/** What is wrong with a table and ways to mend it, side by side. Only what is chosen is written. */
import { computed, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import * as repair from '@/lib/markdown/repair';
import type { Lines } from '@/lib/markdown/text';
const props = defineProps<{ lines: Lines; from: number; to: number }>();
const emit = defineEmits<{ close: []; mend: [string[]] }>();
const list = repair.examine(props.lines, props.from, props.to),
  choice = ref<(number | null)[]>(list.map((t) => t.sure));
const count = computed(() => choice.value.filter((c) => c !== null).length);
const set = (i: number, v: string) => (choice.value = choice.value.map((c, k) => (k === i ? (v === '' ? null : Number(v)) : c)));
const done = () => emit('mend', repair.mended(props.lines, props.from, props.to, list, choice.value));
</script>
<template>
  <ModalDialog title="Repair the table" class="large" @close="emit('close')">
    <p v-if="!list.length" class="muted">Every row has the same number of cells and the line below the heading is right.</p>
    <template v-else>
      <p class="muted">
        Nothing is changed before you confirm. Where it isn’t certain which cell something belongs to, nothing is chosen for you.
      </p>
      <ul class="scroll" tabindex="0" aria-label="Mistakes in the table">
        <li v-for="(t, i) in list" :key="i">
          <p>
            <strong>Line {{ t.line + 1 }}.</strong> {{ t.what }}
          </p>
          <select
            class="select"
            :aria-label="`Repair of line ${t.line + 1}`"
            :value="choice[i] ?? ''"
            @change="set(i, ($event.target as HTMLSelectElement).value)"
          >
            <option value="">Leave it as it is</option>
            <option v-for="(w, k) in t.ways" :key="k" :value="k">{{ w.label }}</option>
          </select>
          <div class="two">
            <div class="was">
              <pre v-for="k in t.count" :key="k">{{ lines.text[t.line + k - 1] }}</pre>
              <pre v-if="!t.count" class="muted">(nothing)</pre>
            </div>
            <div class="now">
              <template v-if="choice[i] !== null">
                <pre v-for="(w, k) in t.ways[choice[i]!]?.lines" :key="k">{{ w || ' ' }}</pre>
              </template>
              <pre v-else class="muted">(unchanged)</pre>
            </div>
          </div>
        </li>
      </ul>
    </template>
    <div class="actions">
      <button type="button" class="btn" @click="emit('close')">{{ list.length ? 'Cancel' : 'Close' }}</button><button
        v-if="list.length"
        type="button"
        class="btn primary"
        autofocus
        :disabled="!count"
        @click="done"
      >
        {{ count === 1 ? 'Repair one place' : `Repair ${count} places` }}
      </button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.large :deep(.dialog) {
  width: min(900px, 100%);
}
ul {
  display: grid;
  gap: 14px;
  max-height: 52vh;
}
li {
  display: grid;
  gap: 6px;
}
.select {
  max-width: 360px;
}
.two {
  display: grid;
  grid-template-columns: 1fr 1fr;
  border: 1px solid var(--line);
  border-radius: var(--r);
  overflow: hidden;
  font-size: 12.5px;
}
.two > div {
  padding: 6px 10px;
  min-width: 0;
}
pre {
  margin: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font-family: ui-monospace, 'Cascadia Mono', 'SF Mono', Menlo, Consolas, 'Liberation Mono', monospace;
}
.was {
  background: color-mix(in srgb, var(--danger) 7%, transparent);
}
.now {
  background: color-mix(in srgb, var(--action) 9%, transparent);
}
.actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
