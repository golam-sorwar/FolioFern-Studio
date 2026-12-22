<script setup lang="ts">
/** Local models for translation and pictures: what is here, what could be added, and adding it from this computer. */
import { computed, onMounted, ref } from 'vue';
import type { AddedModel } from '@/bindings/AddedModel';
import type { Component } from '@/bindings/Component';
import { call } from '@/lib/bridge';
import { component, components, refreshComponents, size, stateOf } from '@/lib/components';
import { bytes, explain, plural } from '@/lib/format';
import { capabilities, notify, report } from '@/lib/store';
import AppIcon from './AppIcon.vue';
import SegmentedControl from './SegmentedControl.vue';
const props = defineProps<{ find?: string }>();
const query = ref(props.find ?? ''),
  show = ref<'here' | 'all'>(props.find ? 'all' : 'here'),
  busy = ref(''),
  added = ref<AddedModel[]>([]);
const problems: Record<string, string> = {
  incomplete: 'A file is missing',
  changed: 'Differs from the published file',
  unusable: 'Doesn’t work on this computer',
};
const installed = computed(() => new Map((components.value?.installed ?? []).map((i) => [i.id, i])));
const shown = computed(() => {
  const words = query.value.toLowerCase().split(/\s+/).filter(Boolean);
  return (components.value?.known ?? []).filter((c) =>
    words.length
      ? words.every((w) => `${c.id} ${c.name}`.toLowerCase().includes(w))
      : show.value === 'all' || installed.value.has(c.id),
  );
});
const groups = computed(() =>
  [
    { name: 'Pictures', list: shown.value.filter((c) => c.kind !== 'translate') },
    { name: 'Translation', list: shown.value.filter((c) => c.kind === 'translate') },
  ].filter((g) => g.list.length),
);
const failed = computed(() => added.value.filter((a) => a.error));
async function rescan() {
  await refreshComponents();
  capabilities.value = await call('capabilities');
}
/** Runs one task at a time and shows what changed afterwards. */
async function work(what: string, f: () => Promise<void>) {
  if (busy.value) return;
  busy.value = what;
  try {
    await f();
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}
const add = (folder: boolean) =>
  work('Checking and adding the files', async () => {
    added.value = await call('addComponents', { folder });
    const good = [...new Set(added.value.filter((a) => !a.error).map((a) => a.id ?? ''))];
    if (!good.length) return;
    await rescan();
    notify(`${plural(good.length, 'model')} added`, good.length <= 4 ? good.map((i) => component(i)?.name ?? i).join(', ') : '');
  });
const remove = (c: Component) =>
  work('Removing', async () => {
    await call('removeComponent', { id: c.id });
    await rescan();
    notify(`${c.name} removed`, '');
  });
const check = () =>
  work('Trying every model', async () => {
    components.value = await call('checkComponents');
    const bad = components.value.installed.filter((i) => i.problem).length;
    notify(
      bad ? `${plural(bad, 'model')} can’t be used` : 'Every model works',
      bad ? 'Add those files again to repair them.' : '',
    );
  });
onMounted(() => {
  if (!components.value) void work('Looking for models', rescan);
});
</script>
<template>
  <div class="manager">
    <div class="bar">
      <input
        v-model="query"
        class="input grow"
        type="search"
        autocomplete="off"
        spellcheck="false"
        placeholder="Search by language or task"
        aria-label="Search models"
      />
      <SegmentedControl
        v-model="show"
        label="Show models"
        :options="[
          { value: 'here', label: 'Installed' },
          { value: 'all', label: 'All' },
        ]"
      />
    </div>
    <div class="bar">
      <button type="button" class="btn" :disabled="!!busy" @click="add(false)">
        <AppIcon name="plus" :size="16" />Add model files…
      </button>
      <button type="button" class="btn" :disabled="!!busy" @click="add(true)">
        <AppIcon name="folder" :size="16" />Add a model folder…
      </button>
      <button type="button" class="btn quiet" :disabled="!!busy" @click="check">Check models</button>
      <span class="hint" role="status">{{ busy ? `${busy}…` : '' }}</span>
    </div>
    <p class="hint">
      Removing backgrounds and enlarging pictures are included. Translation models are optional extras of 19 to 62 MB for each
      direction, too large to include them all. If you have one as a file, add it here. It’s checked and tried before it’s kept.
    </p>
    <ul v-if="failed.length" class="failed" aria-label="Files that weren’t added">
      <li v-for="a in failed" :key="a.file">
        <AppIcon name="warning" :size="16" /><span
          ><strong>{{ a.file }}</strong> wasn’t added. {{ a.error && explain(a.error).title }}.</span
        >
      </li>
    </ul>
    <div class="list scroll" tabindex="0" role="region" aria-label="Models">
      <section v-for="g in groups" :key="g.name">
        <h3>
          {{ g.name }} <span class="muted num">{{ g.list.length }}</span>
        </h3>
        <ul>
          <li v-for="c in g.list" :key="c.id" class="model">
            <div class="about">
              <strong>{{ c.name }}</strong><span class="hint"
                >{{ c.source }} · {{ c.licence }} · {{ bytes(size(c)) }} on disk, about {{ c.memory }} MB of memory</span
              >
            </div>
            <template v-if="installed.has(c.id)">
              <span class="badge" :class="stateOf(c.id) === 'ready' ? 'good' : 'warn'">{{
                stateOf(c.id) === 'ready' ? 'Ready' : (problems[installed.get(c.id)?.problem ?? ''] ?? 'Can’t be used')
              }}</span><button
                v-if="installed.get(c.id)?.ours"
                type="button"
                class="icon-btn"
                :disabled="!!busy"
                :aria-label="`Remove ${c.name}`"
                @click="remove(c)"
              >
                <AppIcon name="trash" :size="16" /></button
              ><span v-else class="hint">Included</span>
            </template>
            <span v-else class="hint gone">Not installed</span>
          </li>
        </ul>
      </section>
      <p v-if="!groups.length && components" class="muted none" role="status">
        {{ query.trim() ? 'No model has this name.' : 'Nothing here yet.' }}
      </p>
    </div>
  </div>
</template>
<style scoped>
.manager {
  display: grid;
  gap: 12px;
  min-width: 0;
}
.bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.bar .input {
  min-width: 200px;
}
.list {
  max-height: min(46vh, 480px);
  display: grid;
  gap: 18px;
  align-content: start;
  padding-right: 6px;
}
section {
  display: grid;
  gap: 6px;
}
h3 .muted {
  font-weight: 400;
}
.model {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto auto;
  align-items: center;
  gap: 10px;
  min-height: 52px;
  border-top: 1px solid var(--line);
}
.about {
  display: grid;
  padding: 5px 0;
}
.gone {
  grid-column: 2 / 4;
}
.failed {
  display: grid;
  gap: 4px;
  color: var(--warn);
}
.failed li {
  display: flex;
  gap: 8px;
  align-items: start;
}
.none {
  padding: 24px;
  text-align: center;
}
</style>
