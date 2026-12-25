<script setup lang="ts">
/** Any form tool: files on the left, settings and the result on the right. */
import { computed, nextTick, useTemplateRef, onUnmounted, ref, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import BesideFiles from '@/components/BesideFiles.vue';
import ClipPreview from '@/components/ClipPreview.vue';
import FileList from '@/components/FileList.vue';
import ResultPreview from '@/components/ResultPreview.vue';
import SavedSettings from '@/components/SavedSettings.vue';
import SizeReport from '@/components/SizeReport.vue';
import TrackPlan from '@/components/TrackPlan.vue';
import SplitPreview from '@/components/SplitPreview.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import ToolField from '@/components/ToolField.vue';
import { call } from '@/lib/bridge';
import { settingsAt } from '@/lib/components';
import { describe } from '@/lib/describe';
import { plural } from '@/lib/format';
import {
  capabilities,
  activeId,
  compressResult,
  sourceProblem,
  editedImage,
  notify,
  dropJob,
  ended,
  finished,
  firstValues,
  jobs,
  openTool,
  rememberClips,
  rememberLanguages,
  report,
  running,
  settings,
  show,
  tabs,
  track,
  underWay,
  unsaved,
} from '@/lib/store';
import { signAllowed } from '@/lib/navigate';
import { asked as sizeAsk, ways, type Way } from '@/lib/size';
import { problems, type Tool, type Values } from '@/lib/tools';
const props = defineProps<{ id: string; tool: Extract<Tool, { view: 'form' }>; files: OpenedFile[]; values: Values }>();
const files = ref<OpenedFile[]>([...props.files]),
  values = ref({ ...firstValues(props.tool.fields), ...props.values }),
  job = ref(''),
  tried = ref(false),
  starting = ref(false),
  extra = ref<OpenedFile | null>(null),
  beside = ref<OpenedFile[]>([]),
  advanced = ref(false);
const usable = computed(() => files.value.filter((f) => f.handle && !f.error));
const omitted = computed(() => files.value.filter((f) => !f.handle || f.error));
const leftOut = ref<OpenedFile[]>([]);
const excluded = computed(() => (job.value ? leftOut.value : omitted.value));
const root = useTemplateRef<HTMLElement>('root');
function afterPick(trigger: HTMLElement) {
  if (!usable.value.length) return;
  void nextTick(() => {
    if (activeId.value !== props.id || (document.activeElement !== document.body && document.activeElement !== trigger)) return;
    root.value
      ?.querySelector<HTMLElement>(
        'form [aria-invalid=true],form select:enabled,form button[type=submit]:enabled,form input:enabled',
      )
      ?.focus();
  });
}
const nextPdf = computed(() => {
  const s = jobs.get(job.value);
  if (
    props.tool.id !== 'images-to-pdf' ||
    stale.value ||
    excluded.value.length ||
    outputs.value.length !== 1 ||
    s?.state !== 'completed' ||
    !s.items.every((i) => i.state === 'completed')
  )
    return;
  const o = outputs.value[0];
  return o?.facts.pages && /\.pdf$/i.test(o.name) ? o : undefined;
});
function compress(handle: string) {
  void compressResult(handle, () => activeId.value === props.id && nextPdf.value?.handle === handle);
}
const media = computed(() => props.tool.group === 'Video Tools' || props.tool.group === 'Audio Tools');
const has = (key: string) => props.tool.fields.some((f) => f.key === key);
const index = ref(0);
const current = computed(() => usable.value[index.value]);
const clipResult = computed(() => (job.value && !stale.value ? jobs.get(job.value)?.items[index.value]?.outputs[0] : undefined));
/** Pictures and subtitles taken from a video are looked at like pages, not played. */
const taken = computed(() => /\.(jpg|png|srt|vtt)$/i.test(clipResult.value?.name ?? ''));
watch(files, () => {
  index.value = 0;
});
/** Compressing shows what is large, and what rebuilding pages would lose before somebody can agree to it. */
const weighing = computed(() => props.tool.id === 'compress-pdf' && usable.value.length > 0);
const rebuilding = computed(() => weighing.value && values.value.preset === 'reconstruct');
const seen = ref(true);
const missed = computed(() => {
  const s = weighing.value && usable.value.length === 1 && job.value ? jobs.get(job.value) : undefined;
  const error = s && ended(s.state) ? s.items[0]?.error : undefined;
  const info = usable.value[0]?.info;
  return error ? ways(error, values.value, info?.type === 'pdf' ? info.pages.length : 1) : [];
});
function take(w: Way) {
  if (w.id === 'split') return openTool('split', usable.value);
  values.value = { ...values.value, ...w.values };
  if (w.values?.dpi) advanced.value = true;
  again();
  if (w.run) void run();
}
const wrong = computed(() => problems(props.tool.fields, values.value));
/** The request as it stands, for showing what it would do. */
const asked = computed(() => {
  if (!media.value || Object.keys(wrong.value).length) return null;
  const step = props.tool.build(values.value, usable.value).steps[0];
  return step?.op === 'media' ? { step, extras: second.value && extra.value ? [extra.value] : [] } : null;
});
const task = computed(() => (asked.value?.step.op === 'media' ? asked.value.step.settings.task : undefined));
/** A sample shows a change of the picture or sound; a copy looks like the original. */
const sampled = computed(() =>
  asked.value && !task.value && !need.value && values.value.preset !== 'original' ? asked.value : null,
);
/** The further file, while the settings ask for one. */
const second = computed(() => {
  const x = props.tool.extra;
  return x && (!x.when || x.when(values.value)) ? x : undefined;
});
const need = computed(() =>
  props.tool.blank
    ? ''
    : usable.value.length < (props.tool.min ?? 1)
      ? props.tool.min
        ? `Add at least ${props.tool.min} files`
        : 'Add a file to begin'
      : second.value && !extra.value
        ? `Choose the ${second.value.label.toLowerCase()}`
        : rebuilding.value && !seen.value
          ? 'Looking at what would be lost…'
          : '',
);
/** Requests typed in words show what they were taken to mean. */
const steps = computed(() =>
  props.tool.id === 'command' ? props.tool.build(values.value, usable.value).steps.map(describe) : [],
);
/** What splitting the first file would do, while the settings make sense. */
const splitting = computed(() => {
  if (props.tool.id !== 'split' || !usable.value.length || Object.keys(wrong.value).length) return null;
  const step = props.tool.build(values.value, usable.value).steps[0];
  return step?.op === 'split' ? step.rule : null;
});
/** Empty pages the person looked at and wants to keep; they belong to one file only. */
const kept = computed({
  get: () =>
    String(values.value.keep ?? '')
      .split(',')
      .filter(Boolean)
      .map(Number),
  set: (v: number[]) => {
    values.value.keep = v.join(',');
  },
});
async function pickExtra() {
  try {
    const f = (await call('pickFiles', { many: false, kinds: second.value!.kinds }))[0];
    if (f) extra.value = f;
  } catch (e) {
    report(e);
  }
}
/** What was found inside spreadsheets and presentations, so that choices can be made by name. */
const inside = computed(() =>
  usable.value.flatMap((f) => {
    const p = f.info?.type === 'document' ? f.info.parts : undefined;
    if (!p) return [];
    const t = [
      p.sheets.length ? `Sheets: ${p.sheets.map(([n, hidden]) => (hidden ? `${n} (hidden)` : n)).join(', ')}.` : '',
      p.hiddenSlides ? `${plural(p.hiddenSlides, 'slide is', 'slides are')} hidden.` : '',
      p.notes ? `${plural(p.notes, 'slide has', 'slides have')} notes.` : '',
      p.missingFonts.length ? `Fonts that aren’t on this computer: ${p.missingFonts.join(', ')}.` : '',
    ]
      .filter(Boolean)
      .join(' ');
    return t ? [{ name: f.name, text: t }] : [];
  }),
);
const outputs = computed(() => {
  const s = job.value ? jobs.get(job.value) : undefined;
  return s && ended(s.state) ? s.items.flatMap((i) => i.outputs) : [];
});
const caution = computed(() => {
  const c = props.tool.caution;
  return typeof c === 'function' ? c(values.value) : c;
});
async function follow(key: string) {
  const more = await props.tool.follow?.(key, values.value);
  if (more) values.value = { ...values.value, ...more };
}
const visible = computed(() => props.tool.fields.filter((f) => !f.when || f.when(values.value)));
const missing = computed(() =>
  props.tool.id === 'remove-background' && values.value.by !== 'wall' && capabilities.value && !capabilities.value.background
    ? 'The background model isn’t installed.'
    : props.tool.id === 'restore' &&
        capabilities.value &&
        !capabilities.value.components.includes(values.value.gentle ? 'restore-gentle' : 'restore')
      ? 'This needs a picture model that isn’t installed.'
      : '',
);
function addModels() {
  settingsAt.value = 'Extras';
  show('settings');
}
const signHandle = ref('');
const signConfirmed = ref(false);
const signAccepted = ref<number | null>(null);
const signNote = ref('');
const signVersion = computed(() => {
  if (!signHandle.value) return null;
  const open = tabs.find((t) => t.kind === 'document' && t.session.session === signHandle.value);
  return open?.kind === 'document' ? open.session.version : null;
});
const signClosed = computed(
  () => !!signHandle.value && !tabs.some((t) => t.kind === 'document' && t.session.session === signHandle.value),
);
watch(
  usable,
  (list) => {
    const handle = list[0]?.handle ?? '';
    const live = tabs.some((t) => t.kind === 'document' && t.session.session === handle);
    signHandle.value = live ? handle : '';
    signConfirmed.value = false;
    signAccepted.value = null;
    signNote.value = '';
  },
  { immediate: true },
);
watch(signVersion, (now, was) => {
  if (was === undefined || now === was || signClosed.value || signAccepted.value === null || now === signAccepted.value) return;
  signConfirmed.value = false;
  signAccepted.value = null;
  signNote.value = 'The document changed. Check it again, then confirm the signature.';
});
watch(signClosed, (gone) => {
  if (!gone) return;
  signConfirmed.value = false;
  signAccepted.value = null;
  signNote.value = 'The document was closed. Open it again before signing. Nothing was signed.';
});
function setSignConfirmed(on: boolean) {
  if (signClosed.value) return;
  signConfirmed.value = on;
  signAccepted.value = on ? signVersion.value : null;
  if (on) signNote.value = '';
}
let followRun = false;
function userMoved(e: Event) {
  if (!(e.target instanceof Element && e.target.closest('.result'))) followRun = false;
}
watch(
  () => job.value && jobs.get(job.value)?.state,
  async (state) => {
    if (!state || !ended(state)) return;
    document.removeEventListener('focusin', userMoved);
    if (!followRun) return;
    await nextTick();
    if (followRun && activeId.value === props.id && !document.querySelector('[aria-modal=true]'))
      root.value?.querySelector<HTMLElement>('.result')?.focus();
    followRun = false;
  },
);
async function run() {
  if (starting.value || job.value || editedImage(usable.value)) return;
  for (const f of usable.value) {
    const issue = sourceProblem(f);
    if (!issue) continue;
    if (props.tool.id === 'sign') {
      setSignConfirmed(false);
      signNote.value = issue;
    }
    notify('Review the document again', issue, 'error');
    return;
  }
  tried.value = true;
  if (props.tool.id === 'sign') {
    const reason = signAllowed({
      confirmed: signConfirmed.value,
      accepted: signAccepted.value,
      current: signVersion.value,
      closed: signClosed.value,
    });
    if (reason) {
      signNote.value = reason;
      return;
    }
  }
  if (need.value || Object.keys(wrong.value).length) return;
  starting.value = true;
  leftOut.value = [...omitted.value];
  followRun = !!root.value?.contains(document.activeElement);
  document.addEventListener('focusin', userMoved);
  try {
    const p = props.tool.build(
        values.value,
        second.value && extra.value ? [...usable.value, extra.value] : usable.value,
        beside.value,
      ),
      // Files that are worked on one by one all get the extra file as their second.
      own = second.value ? extra.value : null,
      shared = own && !p.combine ? [own] : [],
      inputs = own && p.combine ? [...usable.value, own] : usable.value;
    const id = await call('start', {
      request: {
        schema: 1,
        inputs: inputs.map((f) => ({ handle: f.handle, revision: f.revision })),
        extras: [...shared, ...beside.value].map((f) => ({ handle: f.handle, revision: f.revision })),
        steps: p.steps,
        pattern: p.pattern,
        combine: p.combine,
        resource: settings.resource,
      },
    });
    await track(id);
    void rememberLanguages(values.value);
    if (media.value) void rememberClips(values.value).catch(report);
    job.value = id;
    // Secrets stay only as long as they are needed.
    for (const f of props.tool.fields) if (f.type === 'password' && props.tool.extra) values.value[f.key] = '';
    void finished(id).catch(report);
  } catch (e) {
    document.removeEventListener('focusin', userMoved);
    report(e);
  } finally {
    starting.value = false;
  }
}
function again() {
  document.removeEventListener('focusin', userMoved);
  if (job.value) void dropJob(job.value);
  job.value = '';
  stale.value = false;
  left.value = false;
}
/** A closer look at finished files, once somebody asks for it. */
const left = ref(false);
const results = ref<{ handle: string; name: string }[]>([]);
watch([left, outputs], async ([show, list], [, old]) => {
  if (list !== old) results.value = [];
  if (!show || !list.length || results.value.length) return;
  try {
    results.value = await Promise.all(
      list.slice(0, 50).map(async (o) => ({ handle: (await call('useOutput', { handle: o.handle })).handle, name: o.name })),
    );
  } catch (e) {
    report(e);
  }
});
/** The list changed after this result was made. */
const stale = ref(false);
const drafts = computed(() => outputs.value.some((o) => !o.saved));
unsaved.set(props.id, () => drafts.value);
running.set(props.id, () => starting.value || underWay(job.value));
watch(files, () => {
  // A finished result that nobody saved is worth more than an up-to-date form.
  if (drafts.value) stale.value = true;
  else if (job.value) again();
});
onUnmounted(() => {
  document.removeEventListener('focusin', userMoved);
  if (job.value) void dropJob(job.value);
});
</script>
<template>
  <div ref="root" class="tool split">
    <div class="work" :class="{ 'scroll with-media': (media && current) || weighing, tall: weighing }">
      <header>
        <h1>{{ tool.name }}</h1>
        <p class="muted">{{ tool.summary }}</p>
      </header>
      <FileList
        v-if="!tool.blank"
        v-model="files"
        @picked="afterPick"
        :kinds="tool.kinds"
        :many="tool.many"
        :ordered="tool.ordered"
      />
      <div v-else-if="!outputs.length" class="sheetart" aria-hidden="true">
        <i :class="{ grid: values.grid === true, wide: values.landscape === 'landscape' }" />
      </div>
      <SplitPreview v-if="splitting && !job" v-model="kept" :file="usable[0]!" :rule="splitting" :single="usable.length === 1" />
      <SizeReport
        v-if="weighing && !outputs.length"
        v-model:ready="seen"
        :files="usable"
        :ask="sizeAsk(values)"
        :rebuild="rebuilding"
        title="What makes it large"
      />
      <ResultPreview v-if="media && taken && !/\.(srt|vtt)$/.test(outputs[0]?.name ?? '')" :key="job" :outputs="outputs" />
      <template v-else-if="media && current">
        <label v-if="usable.length > 1" class="row"
          >Preview
          <select class="select grow" v-model="index">
            <option v-for="(item, i) in usable" :key="item.handle" :value="i">{{ item.name }}</option>
          </select>
        </label>
        <ClipPreview
          v-model="values"
          :key="current.handle"
          :file="current"
          :output="taken ? undefined : clipResult"
          :video="tool.group === 'Video Tools'"
          :locked="!!job || starting"
          :batch="usable.length > 1"
          :range="has('start')"
          :cuts="has('cuts')"
          :request="sampled"
        />
      </template>
      <ResultPreview v-else-if="outputs.length" :key="job" :outputs="outputs" />
      <SizeReport v-if="weighing && left && results.length" :files="results" :ask="sizeAsk(values)" title="What is still large" />
    </div>
    <aside class="inspector scroll" aria-label="Settings">
      <p v-if="stale" class="hint" role="status">
        The file list has changed since this result was made. Save it, or choose Change settings to run again.
      </p>
      <details v-if="excluded.length" class="note warn">
        <summary>{{ excluded.length }} left out</summary>
        <ul>
          <li v-for="(file, i) in excluded" :key="i">
            {{ file.name }} ·
            {{
              file.error?.code === 'passwordRequired' || file.error?.code === 'wrongPassword'
                ? 'Enter the password in the file list'
                : 'Could not open this file'
            }}
            <button
              type="button"
              class="link"
              v-if="file.handle && file.error?.code === 'damaged' && /\.pdf$/i.test(file.name)"
              @click="openTool('repair-pdf', [{ ...file, error: null }])"
            >
              Repair PDF
            </button>
          </li>
        </ul>
      </details>
      <ResultPanel v-if="job" :key="job" :excluded="excluded.length" :job="job" @again="again">
        <template v-if="nextPdf" #review
          ><button type="button" class="btn" @click="compress(nextPdf.handle)">Compress PDF</button></template
        ><template v-else-if="weighing" #review
          ><button type="button" class="link start" :aria-expanded="left" @click="left = !left">
            {{ left ? 'Hide what is still large' : 'See what is still large' }}
          </button></template
        >
      </ResultPanel>
      <div v-if="missed.length" class="stack ways">
        <h2>What you can do</h2>
        <div v-for="w in missed" :key="w.id" class="field">
          <button type="button" class="btn wide" @click="take(w)">{{ w.label }}</button><span class="hint">{{ w.hint }}</span>
        </div>
      </div>
      <form v-if="!job" class="stack form" @submit.prevent="run">
        <div v-if="second" class="field">
          <span class="label">{{ second.label }}</span><button type="button" class="btn wide" @click="pickExtra">
            <AppIcon name="open" :size="18" /><span class="clip">{{ extra?.name ?? 'Choose…' }}</span></button
          ><span class="hint">{{ second.hint }}</span>
        </div>
        <BesideFiles v-if="tool.beside" v-model="beside" :about="tool.beside" />
        <p v-for="x in inside" :key="x.name" class="hint">
          <template v-if="usable.length > 1">{{ x.name }}. </template>{{ x.text }}
        </p>
        <template v-for="f in visible" :key="f.key"
          ><ToolField
            v-if="!f.advanced || advanced"
            v-model="values[f.key]!"
            :field="f"
            :problem="tried ? wrong[f.key] : undefined"
            @update:model-value="follow(f.key)"
        /></template>
        <SavedSettings v-if="tool.kept" v-model="values" :tool="tool" :blocked="Object.keys(wrong).length > 0" />
        <button
          v-if="tool.fields.some((f) => f.advanced)"
          type="button"
          class="link start"
          :aria-expanded="advanced"
          @click="advanced = !advanced"
        >
          {{ advanced ? 'Fewer options' : 'More options' }}
        </button>
        <template v-if="steps.length"
          ><h2>Steps</h2>
          <ol class="steps">
            <li v-for="(s, i) in steps" :key="i">{{ s }}</li>
          </ol></template
        >
        <p v-else-if="!tool.fields.length" class="muted">No settings are needed. You can check the result before saving it.</p>
        <TrackPlan
          v-if="media && current && !['stills', 'sheet', 'captions'].includes(String(task))"
          :file="current"
          :step="asked?.step ?? null"
        />
        <label v-if="tool.id === 'sign'" class="field">
          <span class="label">Confirmation</span>
          <span class="row"
            ><input
              type="checkbox"
              :checked="signConfirmed"
              :disabled="signClosed"
              @change="setSignConfirmed(($event.target as HTMLInputElement).checked)"
            />
            I have checked this version and want to sign it</span
          >
        </label>
        <p v-if="tool.id === 'sign' && signNote" class="note warn" role="status">{{ signNote }}</p>
        <div v-if="caution" class="note"><AppIcon name="info" :size="18" />{{ caution }}</div>
        <div v-if="missing" class="note warn"><AppIcon name="warning" :size="18" />{{ missing }}</div>
        <button v-if="missing" type="button" class="link start" @click="addModels">Add models from this computer</button>
        <button
          type="submit"
          class="btn primary big wide"
          :disabled="starting || !!need || (tool.id === 'sign' && (!signConfirmed || signClosed))"
        >
          {{ typeof tool.button === 'string' ? tool.button : tool.button(values) }}
        </button>
        <button
          v-if="tool.id === 'ocr' && usable.length === 1"
          type="button"
          class="link"
          @click="openTool('review-ocr', usable)"
        >
          Check the words first
        </button>
        <button
          v-if="['pdf-to-excel', 'pdf-to-csv'].includes(tool.id) && usable.length === 1"
          type="button"
          class="link"
          @click="openTool('tables', usable)"
        >
          Choose tables and columns first · Review in Data Studio
        </button>
        <p class="hint centre">{{ need || 'Runs on this computer. Your originals stay unchanged.' }}</p>
      </form>
    </aside>
  </div>
</template>
<style scoped>
.tool {
  height: 100%;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 320px;
}
.work {
  display: flex;
  flex-direction: column;
  gap: 20px;
  min-height: 0;
  padding: 28px 32px 32px;
}
.with-media :deep(.files) {
  min-height: 154px;
  max-height: 240px;
  flex-shrink: 0;
}
.tall > :deep(*) {
  flex-shrink: 0;
}
.tall :deep(.files) {
  min-height: 0;
}
header {
  display: grid;
  gap: 4px;
}
.steps {
  display: grid;
  gap: 6px;
  padding-left: 20px;
  list-style: decimal;
}
.inspector {
  padding: 28px 20px;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.form {
  gap: 18px;
}
.start {
  justify-self: start;
}
.centre {
  text-align: center;
}
.sheetart {
  flex: 1;
  display: grid;
  place-items: center;
  min-height: 0;
  border-radius: var(--r-l);
  background: var(--stage);
}
.sheetart i {
  height: 72%;
  aspect-ratio: 1 / 1.414;
  background: #fff;
  box-shadow: var(--shadow-2);
  transition: aspect-ratio var(--slow);
}
.sheetart i.wide {
  height: 52%;
  aspect-ratio: 1.414;
}
.sheetart i.grid {
  background-image: linear-gradient(#d5ddd9 1px, transparent 1px), linear-gradient(90deg, #d5ddd9 1px, transparent 1px);
  background-size: 14px 14px;
}
@media (max-width: 1100px) {
  .tool {
    grid-template-columns: minmax(0, 1fr) 288px;
  }
  .work {
    padding: 20px;
    gap: 16px;
  }
  .inspector {
    padding: 20px 16px;
  }
}
</style>
