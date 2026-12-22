<script setup lang="ts">
/** All recognition models: what is here, what could be added, and adding it from this computer. */
import { computed, onMounted, ref } from 'vue';
import type { AddedModel } from '@/bindings/AddedModel';
import type { InstalledModel } from '@/bindings/InstalledModel';
import type { LanguageModel } from '@/bindings/LanguageModel';
import { call } from '@/lib/bridge';
import { bytes, explain, plural } from '@/lib/format';
import { copiesOf, languageName, languages, refreshLanguages, search, shelf, tierName } from '@/lib/languages';
import { capabilities, notify, report, saveSettings, settings } from '@/lib/store';
import AppIcon from './AppIcon.vue';
import SegmentedControl from './SegmentedControl.vue';
const props = defineProps<{ find?: string }>();
const query = ref(props.find ?? ''),
  show = ref<'here' | 'all' | 'missing'>(props.find ? 'all' : 'here'),
  busy = ref(''),
  added = ref<AddedModel[]>([]),
  checked = ref<Map<string, string> | null>(null);
const key = (i: InstalledModel) => `${i.tier}/${i.ours}/${i.id}`;
const problem = (i: InstalledModel) => checked.value?.get(key(i)) || i.problem;
const problems: Record<string, string> = {
  damaged: 'Damaged',
  changed: 'Differs from the published file',
  unusable: 'The engine can’t use it',
};
const all = computed(() => languages.value?.models ?? []);
const shown = computed(() =>
  search(all.value, query.value).filter(
    (m) => query.value.trim() || show.value === 'all' || (show.value === 'missing') === (shelf(m) === 'missing'),
  ),
);
const listed = (m: LanguageModel) => m.files.length > 0;
const groups = computed(() => {
  const favourite = (m: LanguageModel) => settings.ocrFavourites.includes(m.id);
  const rest = shown.value.filter((m) => !favourite(m));
  return [
    { name: 'Favourites', list: shown.value.filter(favourite) },
    { name: 'Languages', list: rest.filter((m) => m.kind === 'language' && listed(m)) },
    { name: 'Writing systems', list: rest.filter((m) => m.kind === 'script' && listed(m)) },
    { name: 'Added by you', list: rest.filter((m) => !listed(m)) },
    { name: 'Page direction and layout', list: rest.filter((m) => m.kind === 'helper') },
  ].filter((g) => g.list.length);
});
const count = computed(() => all.value.filter((m) => m.kind !== 'helper' && shelf(m) === 'ready').length);
async function rescan() {
  await refreshLanguages();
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
    added.value = await call('addLanguages', { folder });
    const good = added.value.filter((a) => !a.error);
    if (good.length) {
      checked.value = null;
      await rescan();
      notify(
        `${plural(good.length, 'language file')} added`,
        good.length <= 4 ? good.map((a) => languageName(a.id ?? a.file)).join(', ') : '',
      );
    }
  });
const remove = (i: InstalledModel) =>
  work('Removing', async () => {
    await call('removeLanguage', { id: i.id, tier: i.tier });
    await rescan();
    notify(`${languageName(i.id)} removed`, 'It stays chosen wherever you chose it, until you change that.');
  });
const check = () =>
  work('Trying every language', async () => {
    const r = await call('checkLanguages');
    checked.value = new Map(r.map((i) => [key(i), i.problem]));
    const bad = r.filter((i) => i.problem).length;
    notify(
      bad ? `${plural(bad, 'file')} can’t be used` : 'Every language works',
      bad ? 'Add those files again to repair them.' : '',
    );
  });
const star = (id: string) => {
  const f = settings.ocrFavourites;
  void saveSettings({ ocrFavourites: f.includes(id) ? f.filter((x) => x !== id) : [...f, id] });
};
const facts = (m: LanguageModel) =>
  [m.script, m.rtl ? 'right to left' : '', m.vertical ? 'vertical' : ''].filter(Boolean).join(', ');
const sizes = (m: LanguageModel) => m.files.map((f) => `${tierName[f.tier]} ${bytes(f.bytes)}`).join(', ');
const failed = computed(() => added.value.filter((a) => a.error));
onMounted(() => {
  if (!languages.value) void work('Looking for languages', rescan);
});
</script>
<template>
  <div class="manager">
    <div class="bar">
      <input
        v-model="query"
        class="input grow"
        type="search"
        autofocus
        autocomplete="off"
        spellcheck="false"
        placeholder="Search by name, own spelling or code"
        aria-label="Search languages"
      />
      <SegmentedControl
        v-model="show"
        label="Show"
        :options="[
          { value: 'here', label: 'Installed' },
          { value: 'missing', label: 'Missing' },
          { value: 'all', label: 'All' },
        ]"
      />
    </div>
    <div class="bar actions">
      <button type="button" class="btn" :disabled="!!busy" @click="add(false)">
        <AppIcon name="plus" :size="16" />Add files…
      </button>
      <button type="button" class="btn" :disabled="!!busy" @click="add(true)">
        <AppIcon name="folder" :size="16" />Add a folder…
      </button>
      <button type="button" class="btn quiet" :disabled="!!busy" @click="check">Check all</button>
      <button type="button" class="btn quiet" :disabled="!!busy" @click="work('Looking for languages', rescan)">
        Look again
      </button>
      <span class="hint" role="status">{{ busy ? `${busy}…` : `${plural(count, 'model')} ready` }}</span>
    </div>
    <p class="hint">
      Languages are .traineddata files from the Tesseract collections. This app never downloads them. Copy them from another
      computer or from the offline language bundle. Each file is tried before it’s kept.
    </p>
    <ul v-if="failed.length" class="failed" aria-label="Files that weren’t added">
      <li v-for="a in failed" :key="a.file">
        <AppIcon name="warning" :size="16" /><span
          ><strong>{{ a.file }}</strong> wasn’t added. {{ a.error && explain(a.error).title }}.</span
        >
      </li>
    </ul>
    <div class="list scroll" tabindex="0" role="region" aria-label="Languages">
      <section v-for="g in groups" :key="g.name">
        <h3>
          {{ g.name }} <span class="muted num">{{ g.list.length }}</span>
        </h3>
        <ul>
          <li v-for="m in g.list" :key="m.id" class="model">
            <button
              v-if="m.kind !== 'helper'"
              type="button"
              class="icon-btn star"
              :aria-pressed="settings.ocrFavourites.includes(m.id)"
              :aria-label="`${m.name} is a favourite`"
              @click="star(m.id)"
            >
              <AppIcon name="star" :size="16" />
            </button>
            <span v-else class="star" />
            <div class="about">
              <strong
                >{{ m.name }}
                <span v-if="m.native && m.native !== m.name" class="native" :dir="m.rtl ? 'rtl' : 'ltr'">{{
                  m.native
                }}</span></strong
              ><span class="hint"
                ><code>{{ m.id }}</code
                ><template v-if="facts(m)"> · {{ facts(m) }}</template></span
              >
            </div>
            <div v-if="copiesOf(m.id).length" class="copies">
              <span v-for="i in copiesOf(m.id)" :key="key(i)" class="copy">
                <span class="badge" :class="problem(i) ? 'warn' : 'good'">{{
                  problem(i) ? (problems[problem(i)] ?? 'Can’t be used') : tierName[i.tier]
                }}</span><span class="hint num">{{ bytes(i.bytes) }}{{ i.neural ? '' : ', older engine' }}</span
                ><button
                  v-if="i.ours"
                  type="button"
                  class="icon-btn"
                  :disabled="!!busy"
                  :aria-label="`Remove ${m.name}, ${tierName[i.tier]}`"
                  @click="remove(i)"
                >
                  <AppIcon name="trash" :size="16" /></button
                ><span v-else class="hint" title="Installed with the recognition engine. This app leaves it alone.">System</span>
              </span>
            </div>
            <span v-else class="hint sizes">Not installed<br />{{ sizes(m) }}</span>
          </li>
        </ul>
      </section>
      <p v-if="!groups.length && languages" class="muted none" role="status">
        {{ query.trim() ? 'No language has this name.' : 'Nothing here yet.' }}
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
  max-height: min(52vh, 560px);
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
  grid-template-columns: 32px minmax(0, 1fr) auto;
  align-items: center;
  gap: 10px;
  min-height: 46px;
  border-top: 1px solid var(--line);
}
.star {
  color: var(--faint);
}
.star[aria-pressed='true'] :deep(svg) {
  fill: currentColor;
}
.about {
  display: grid;
  padding: 5px 0;
}
.native {
  margin-left: 6px;
  font-weight: 400;
  color: var(--muted);
}
.copies {
  display: grid;
  gap: 2px;
  justify-items: end;
}
.copy {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 30px;
}
.sizes {
  text-align: right;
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
