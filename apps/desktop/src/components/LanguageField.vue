<script setup lang="ts">
/** Recognition languages in order of importance. A choice stays even when its model is missing. */
import { computed, onMounted, ref, useId } from 'vue';
import {
  copiesOf,
  isReady,
  languageName,
  languages,
  offered,
  offeredModel,
  refreshLanguages,
  search,
  shelf,
} from '@/lib/languages';
import { report, settings } from '@/lib/store';
import AppIcon from './AppIcon.vue';
import LanguageManager from './LanguageManager.vue';
import ModalDialog from './ModalDialog.vue';
defineProps<{ label: string; plain?: boolean }>();
const list = defineModel<string[]>({ required: true });
const query = ref(''),
  managing = ref(false),
  id = useId();
const choosable = computed(() => (languages.value?.models ?? []).filter((m) => offered(m) && !list.value.includes(m.id)));
const found = computed(() => {
  if (!query.value.trim()) return [];
  const hits = search(choosable.value, query.value);
  return [...hits.filter((m) => shelf(m) === 'ready'), ...hits.filter((m) => shelf(m) !== 'ready')].slice(0, 6);
});
/** Favourites, then recent ones, then what is installed. */
const near = computed(() => {
  const ready = (languages.value?.installed ?? []).map((i) => i.id);
  return [...new Set([...settings.ocrFavourites, ...settings.ocrRecent, ...ready])]
    .filter((l) => isReady(l) && !list.value.includes(l) && offeredModel(l))
    .slice(0, 5);
});
const missing = computed(() => (languages.value ? list.value.filter((l) => !isReady(l)) : []));
const mixed = computed(() => {
  const all = list.value.map((l) => copiesOf(l).filter((i) => !i.problem)).filter((c) => c.length);
  return all.some((c) => c.every((i) => !i.neural)) && all.some((c) => c.every((i) => !i.older));
});
function add(l: string) {
  list.value = [...list.value, l];
  query.value = '';
}
function first() {
  const m = found.value.find((x) => shelf(x) === 'ready');
  if (m) add(m.id);
}
const remove = (l: string) => {
  list.value = list.value.filter((x) => x !== l);
};
const raise = (i: number) => {
  const v = [...list.value];
  v.splice(i - 1, 0, ...v.splice(i, 1));
  list.value = v;
};
onMounted(() => {
  if (!languages.value) void refreshLanguages().catch(report);
});
</script>
<template>
  <div class="langs" role="group" :aria-label="label">
    <ol v-if="list.length">
      <li v-for="(l, i) in list" :key="l" :class="{ off: missing.includes(l) }">
        <span class="grow clip" :title="`${languageName(l)} (${l})`"
          >{{ languageName(l) }}<span v-if="missing.includes(l)" class="state">Not installed</span></span
        ><button v-if="i" type="button" class="icon-btn" :aria-label="`Move ${languageName(l)} up`" @click="raise(i)">
          <AppIcon name="up" :size="16" /></button
        ><button type="button" class="icon-btn" :aria-label="`Remove ${languageName(l)}`" @click="remove(l)">
          <AppIcon name="close" :size="16" />
        </button>
      </li>
    </ol>
    <input
      :id="id"
      v-model="query"
      class="input"
      type="search"
      autocomplete="off"
      spellcheck="false"
      placeholder="Add a language"
      aria-label="Add a language"
      @keydown.enter.prevent="first"
      @keydown.esc.stop="query = ''"
    />
    <ul v-if="query.trim()" class="hits" aria-label="Languages found">
      <li v-for="m in found" :key="m.id">
        <button v-if="shelf(m) === 'ready'" type="button" @click="add(m.id)">
          <span class="clip">{{ m.name }}</span><span class="muted clip" :dir="m.rtl ? 'rtl' : 'ltr'">{{ m.native }}</span>
        </button>
        <button v-else type="button" class="off" @click="managing = true">
          <span class="clip">{{ m.name }}</span><span class="state">Not installed</span>
        </button>
      </li>
      <li v-if="!found.length" class="hint" role="status">No language has this name.</li>
    </ul>
    <div v-else-if="near.length" class="near">
      <button v-for="l in near" :key="l" type="button" class="chip" @click="add(l)">
        <AppIcon name="plus" :size="14" />{{ languageName(l) }}
      </button>
    </div>
    <p v-if="mixed" class="bad">Some of these need different recognition engines. Choose them separately.</p>
    <p v-else-if="missing.length" class="hint">
      Add the missing files, or remove the language. No other language is used instead.
    </p>
    <button v-if="!plain" type="button" class="link start" @click="managing = true">Manage languages</button>
    <ModalDialog v-if="managing" title="Recognition languages" class="wide-dialog" @close="managing = false">
      <LanguageManager :find="query" />
      <div class="end"><button type="button" class="btn" @click="managing = false">Done</button></div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.langs {
  display: grid;
  gap: 8px;
}
ol,
.hits {
  display: grid;
  gap: 4px;
}
ol li {
  display: flex;
  align-items: center;
  gap: 2px;
  min-height: 34px;
  padding: 0 4px 0 12px;
  border-radius: var(--r);
  background: var(--tint);
  color: var(--tint-ink);
  font-weight: 600;
}
ol li.off {
  background: var(--warn-tint);
  color: var(--warn);
}
ol .icon-btn {
  width: 28px;
  height: 28px;
  min-width: 28px;
  min-height: 28px;
  color: inherit;
}
.state {
  margin-left: 8px;
  font-size: 12px;
  font-weight: 400;
}
.hits button {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  width: 100%;
  min-height: 32px;
  align-items: center;
  padding: 0 12px;
  border-radius: var(--r);
  text-align: left;
}
.hits button:hover {
  background: var(--sunken);
}
.hits .off {
  color: var(--muted);
}
.near {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 30px;
  padding: 0 12px 0 8px;
  border-radius: 99px;
  border: 1px solid var(--line-strong);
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
