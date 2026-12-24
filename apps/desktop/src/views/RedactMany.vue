<script setup lang="ts">
/** Finds text to remove, lets a person review every place, and builds a new document from cleaned pictures. */
import { computed, onUnmounted, ref, shallowRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { SensitiveHit } from '@/bindings/SensitiveHit';
import type { SensitiveKind } from '@/bindings/SensitiveKind';
import type { Session } from '@/bindings/Session';
import AppIcon from '@/components/AppIcon.vue';
import AreaBox from '@/components/AreaBox.vue';
import FileList from '@/components/FileList.vue';
import LanguageField from '@/components/LanguageField.vue';
import NumberInput from '@/components/NumberInput.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import TileSurface from '@/components/TileSurface.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ToolShell from '@/components/ToolShell.vue';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { useJob } from '@/lib/job';
import { kindName, kinds } from '@/lib/sharing';
import { useSome } from '@/lib/some';
import { report, settings, unsaved } from '@/lib/store';
import { forget } from '@/lib/tiles';
const props = defineProps<{ id: string; files: OpenedFile[] }>();
const files = ref<OpenedFile[]>(props.files.slice(0, 1)),
  wanted = ref<SensitiveKind[]>(['email', 'phone', 'card', 'bank-account', 'identity']),
  words = ref(''),
  hits = shallowRef<SensitiveHit[] | null>(null),
  off = ref(new Set<number>()),
  busy = ref(false);
const repeat = ref(false),
  page = ref<number | null>(1),
  pages = ref('all'),
  area = ref<Area>({ x: 36, y: 24, w: 200, h: 40 }),
  whole = ref(''),
  search = ref(false),
  languages = ref([...settings.ocrLanguages]),
  dpi = ref(200),
  session = shallowRef<Session | null>(null);
const { job, starting, outputs, run, again } = useJob(props.id);
// The places a person went through are work, until a copy was made from them.
unsaved.set(props.id, () =>
  job.value ? outputs.value.some((o) => !o.saved) : off.value.size > 0 || !!words.value.trim() || !!whole.value.trim(),
);
const file = computed(() => files.value.find((f) => f.handle && !f.error));
const terms = computed(() =>
  words.value
    .split('\n')
    .map((w) => w.trim())
    .filter(Boolean),
);
const list = computed(() => hits.value ?? []),
  rows = useSome(list, 'end'),
  picked = computed(() => list.value.filter((_, i) => !off.value.has(i)));
const sheet = computed(() => {
  const i = file.value?.info;
  return i?.type === 'pdf' ? i.pages[Math.min(i.pages.length, Math.max(1, page.value ?? 1)) - 1] : undefined;
});
const zoom = computed(() => (sheet.value ? Math.min(1, 460 / sheet.value.width) : 1));
const ready = computed(() => picked.value.length > 0 || repeat.value || !!whole.value.trim());
function close() {
  if (!session.value) return;
  forget(session.value.session);
  void call('close', { session: session.value.session }).catch(() => undefined);
  session.value = null;
}
watch(file, () => {
  again();
  close();
  hits.value = null;
  repeat.value = false;
});
watch(repeat, async (on) => {
  if (!on || session.value || !file.value) return;
  try {
    session.value = await call('open', { handle: file.value.handle });
  } catch (e) {
    repeat.value = false;
    report(e);
  }
});
onUnmounted(close);
async function find() {
  const f = file.value;
  if (!f) return;
  busy.value = true;
  try {
    const r = await call('sensitive', { handle: f.handle, kinds: wanted.value, terms: terms.value });
    if (f !== file.value) return;
    hits.value = r;
    off.value = new Set();
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}
function flip(i: number) {
  const s = new Set(off.value);
  if (!s.delete(i)) s.add(i);
  off.value = s;
}
function flipAll() {
  off.value = off.value.size ? new Set() : new Set(list.value.keys());
}
function redact() {
  const f = file.value;
  if (!f || !ready.value) return;
  // A text that was left at one place on purpose may stay in the copy. Very short ones appear by chance.
  const kept = new Set(list.value.filter((_, i) => off.value.has(i)).map((h) => h.text));
  const gone = [...new Set(picked.value.map((h) => h.text))].filter((t) => !kept.has(t) && t.length > 5);
  void run(
    [f],
    [
      {
        op: 'redact',
        marks: picked.value.flatMap((h) => h.areas.map((a) => ({ page: h.page, area: a }))),
        dpi: dpi.value,
        colour: '#000000',
        mustNotContain: gone,
        repeat: repeat.value ? [{ area: area.value, pages: pages.value }] : [],
        wholePages: whole.value.trim(),
        searchable: search.value ? languages.value : [],
      },
    ],
    '{stem}-redacted.pdf',
  );
}
</script>
<template>
  <ToolShell title="Find and redact" summary="Review names, numbers and places, then remove them for good">
    <FileList v-model="files" :kinds="['pdf']" />
    <div v-if="hits || (repeat && session && sheet)" class="found scroll">
      <section v-if="repeat && session && sheet" aria-label="Repeated place">
        <div class="paper" :style="{ width: `${sheet.width * zoom}px`, height: `${sheet.height * zoom}px` }">
          <TileSurface
            :session="session.session"
            :version="session.version"
            :page="Math.max(1, page ?? 1) - 1"
            :width="sheet.width"
            :height="sheet.height"
            :zoom="zoom"
            :label="`Page ${page}`"
            ><AreaBox
              class="mark"
              :area="area"
              :zoom="zoom"
              :max-w="sheet.width"
              :max-h="sheet.height"
              :min="8"
              label="Place to remove"
              @change="(a) => (area = a)"
          /></TileSurface>
        </div>
      </section>
      <template v-if="hits">
        <div class="row head">
          <h2 class="grow">
            {{ hits.length ? `${picked.length} of ${plural(hits.length, 'place')} chosen` : 'No matching text found' }}
          </h2>
          <button v-if="hits.length" type="button" class="link" @click="flipAll">
            {{ off.size ? 'Choose all' : 'Choose none' }}
          </button>
        </div>
        <p v-if="!hits.length" class="muted">Pictures of text aren’t searched. Recognise the text of scans first.</p>
        <ul>
          <li v-for="(h, i) in rows" :key="i">
            <label class="item"
              ><input type="checkbox" :checked="!off.has(i)" :disabled="!!job" @change="flip(i)" /><span class="grow"
                ><strong class="selectable">{{ h.text }}</strong
                ><span class="hint">Page {{ h.page + 1 }} · {{ kindName[h.kind] }}</span
                ><span class="muted">{{ h.context }}</span></span
              ></label
            >
          </li>
          <li v-if="rows.length < hits.length" ref="end" class="muted" aria-hidden="true">
            {{ plural(hits.length - rows.length, 'more place') }}
          </li>
        </ul>
        <p v-if="hits.length" class="hint">Names and unusual numbers are easy to miss. Read the document yourself as well.</p>
      </template>
    </div>
    <template #side>
      <ResultPanel v-if="job" :job="job" @again="again" />
      <form v-else class="stack form" @submit.prevent="redact">
        <fieldset class="stack kinds">
          <legend class="label">Look for</legend>
          <label v-for="[k, name] in kinds" :key="k" class="row"
            ><input v-model="wanted" type="checkbox" :value="k" />{{ name }}</label
          >
        </fieldset>
        <label class="field"
          ><span class="label">Words and patterns</span
          ><textarea v-model="words" class="input" rows="3" placeholder="One on each line" spellcheck="false" /><span class="hint"
            ># stands for any digit, as in AB-####</span
          ></label
        >
        <button type="button" class="btn wide" :disabled="!file || busy || !(wanted.length || terms.length)" @click="find">
          <AppIcon name="search" :size="18" />{{ busy ? 'Looking…' : 'Find places' }}
        </button>
        <ToggleSwitch
          v-model="repeat"
          label="Same place on several pages"
          hint="For headers, stamps and logos"
          :disabled="!file"
        />
        <div v-if="repeat" class="row">
          <label class="field grow"
            ><span class="label">Drawn on page</span><NumberInput v-model="page" :min="1" label="Drawn on page" /></label
          ><label class="field grow"><span class="label">Pages</span><input v-model="pages" class="input" /></label>
        </div>
        <label class="field"
          ><span class="label">Whole pages to blacken</span
          ><input v-model="whole" class="input" placeholder="None. For example 2, 5-7"
        /></label>
        <label class="field"
          ><span class="label">Page picture resolution</span
          ><select v-model="dpi" class="select">
            <option :value="150">150 DPI, smaller</option>
            <option :value="200">200 DPI</option>
            <option :value="300">300 DPI, sharper</option>
          </select></label
        >
        <ToggleSwitch v-model="search" label="Make the copy searchable" hint="Reads the text again from the cleaned pictures" />
        <LanguageField v-if="search" v-model="languages" label="Languages in the document" />
        <div class="note">
          <AppIcon name="shield" :size="18" /><span
            >Every page is rebuilt as a picture, and the copy is checked. Links, fields and comments go too.</span
          >
        </div>
        <button
          type="submit"
          class="btn primary big wide"
          :disabled="!file || !ready || starting || (search && !languages.length)"
        >
          Redact
        </button>
        <p class="hint centre">{{ file ? 'Your original stays unchanged.' : 'Add a file to begin' }}</p>
      </form>
    </template>
  </ToolShell>
</template>
<style scoped>
.found {
  flex: 1 1 0;
  display: grid;
  gap: 12px;
  align-content: start;
  min-height: 0;
}
.paper {
  position: relative;
  box-shadow: var(--shadow-2);
  margin: 4px;
}
.mark {
  background: rgb(0 0 0 / 0.72);
}
ul {
  display: grid;
  gap: 6px;
}
.item {
  display: flex;
  gap: 12px;
  align-items: flex-start;
  padding: 10px 14px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
}
.item input {
  margin-top: 3px;
}
.item > .grow {
  display: grid;
  gap: 2px;
  font-size: 13.5px;
  overflow-wrap: anywhere;
}
.form {
  gap: 16px;
}
.kinds {
  gap: 6px;
  border: 0;
  padding: 0;
  font-size: 13.5px;
}
.kinds legend {
  margin-bottom: 6px;
}
.centre {
  text-align: center;
}
</style>
