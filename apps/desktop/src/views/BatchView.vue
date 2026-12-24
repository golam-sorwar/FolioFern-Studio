<script setup lang="ts">
/** Many files, one set of steps, and the work that is already running. */
import { computed, onMounted, reactive, ref, watch } from 'vue';
import type { Conflict } from '@/bindings/Conflict';
import type { Exception } from '@/bindings/Exception';
import type { Expected } from '@/bindings/Expected';
import type { JobRequest } from '@/bindings/JobRequest';
import type { Grant } from '@/bindings/Grant';
import type { ImageFormat } from '@/bindings/ImageFormat';
import type { Kind } from '@/bindings/Kind';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { Recipe } from '@/bindings/Recipe';
import type { SavedRecipe } from '@/bindings/SavedRecipe';
import type { WatchFileStatus } from '@/bindings/WatchFileStatus';
import type { WatchRule } from '@/bindings/WatchRule';
import AppIcon from '@/components/AppIcon.vue';
import BesideFiles from '@/components/BesideFiles.vue';
import FileList from '@/components/FileList.vue';
import FileThumb from '@/components/FileThumb.vue';
import JobsPanel from '@/components/JobsPanel.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import NumberInput from '@/components/NumberInput.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SizeLimit from '@/components/SizeLimit.vue';
import SliderField from '@/components/SliderField.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ToolField from '@/components/ToolField.vue';
import { call } from '@/lib/bridge';
import { describe } from '@/lib/describe';
import { bytes, change, explain, plural } from '@/lib/format';
import { useSome } from '@/lib/some';
import {
  batchPane,
  dropJob,
  ended,
  finished,
  firstValues,
  handoff,
  jobs,
  notify,
  openTool,
  rememberLanguages,
  report,
  settings,
  track,
  working,
} from '@/lib/store';
import { problems, start, toolById, tools, type Tool } from '@/lib/tools';

const panes = computed(() => [
  { value: 'setup' as const, label: 'Set up' },
  { value: 'running' as const, label: working.value ? `What’s running (${working.value})` : 'What’s running' },
]);
const files = ref<OpenedFile[]>([]),
  task = ref('images'),
  preset = ref<{ name: string; steps: Operation[]; pattern: string } | null>(null);
// Tools that take one file and need no private input or second file can run on many.
const excluded = new Set([
  'protect',
  'unlock',
  'find-replace',
  'pdf-details',
  'video-sound',
  'video-subtitles',
  'video-background',
]);
const forms = tools.filter(
  (t): t is Extract<Tool, { view: 'form' }> =>
    t.view === 'form' && !!t.many && !t.min && !t.blank && !t.ordered && !excluded.has(t.id),
);
const tool = computed(() => forms.find((t) => t.id === task.value)),
  values = ref(start([]));
watch(task, () => {
  values.value = firstValues(tool.value?.fields ?? []);
});
const im = reactive({
  resize: 'none' as 'none' | 'longest' | 'percent' | 'exact',
  longest: 1920 as number | null,
  percent: 50 as number | null,
  w: 600 as number | null,
  h: 600 as number | null,
  mode: 'cover' as 'cover' | 'pad' | 'fit',
  enlarge: false,
  format: 'jpeg' as ImageFormat,
  goal: 'quality' as 'quality' | 'limit',
  quality: 85,
  limit: 200_000 as number | null,
  clean: true,
});
/** Files that all documents may refer to, for the tools and recipes that use such files. */
const beside = ref<OpenedFile[]>([]),
  readsBeside = (s?: Operation[]) => s?.[0]?.op === 'markup-to-pdf' || s?.[0]?.op === 'publish-markdown',
  about = computed(() => {
    const t = task.value === 'preset' && readsBeside(preset.value?.steps) ? toolById('markdown-to-pdf') : tool.value;
    return t?.view === 'form' ? t.beside : undefined;
  });
/** The steps with all files beside the documents, or, for a recipe, without any. */
function supplied(steps: Operation[], keep = true): Operation[] {
  if (!readsBeside(steps)) return steps;
  const files = keep ? beside.value.map((_, i) => i + 1) : undefined;
  return steps.map((o, i) => (i ? o : ({ ...o, files } as Operation)));
}
const plan = computed<{ steps: Operation[]; pattern: string } | null>(() => {
  if (task.value === 'preset') return preset.value && { ...preset.value, steps: supplied(preset.value.steps) };
  if (tool.value) {
    if (Object.keys(problems(tool.value.fields, values.value)).length) return null;
    try {
      return tool.value.build(values.value, files.value, beside.value);
    } catch {
      return null;
    }
  }
  const whole = (n: number | null): n is number => n !== null && Number.isInteger(n) && n >= 1;
  const steps: Operation[] = [{ op: 'orient', mode: 'auto' }];
  if (im.resize === 'longest') {
    if (!whole(im.longest)) return null;
    steps.push({ op: 'resize', longest: im.longest, neverUpscale: !im.enlarge });
  }
  if (im.resize === 'percent') {
    if (!im.percent || im.percent <= 0) return null;
    steps.push({ op: 'resize', percent: im.percent });
  }
  if (im.resize === 'exact') {
    if (!whole(im.w) || !whole(im.h)) return null;
    steps.push({
      op: 'resize',
      width: im.w,
      height: im.h,
      mode: im.mode,
      neverUpscale: !im.enlarge,
      background: im.mode === 'pad' ? '#ffffff' : undefined,
    });
  }
  steps.push({ op: 'metadata', policy: im.clean ? 'remove-personal' : 'preserve' });
  if (im.goal === 'limit' && lossy.value) {
    if (!im.limit) return null;
    steps.push({ op: 'encode', format: im.format, maxBytes: im.limit, minQuality: 40, allowResize: false });
  } else steps.push({ op: 'encode', format: im.format, quality: lossy.value ? im.quality : undefined });
  return { steps, pattern: im.resize === 'none' ? '{stem}.{ext}' : '{stem}-{width}x{height}.{ext}' };
});
async function follow(key: string) {
  const more = await tool.value?.follow?.(key, values.value);
  if (more) values.value = { ...values.value, ...more };
}
const lossy = computed(() => ['jpeg', 'webp', 'avif'].includes(im.format));
const kinds = computed<Kind[]>(() =>
  task.value === 'images'
    ? ['image']
    : tool.value
      ? tool.value.kinds
      : preset.value
        ? [preset.value && inputOf(preset.value.steps)]
        : ['image', 'pdf', 'document'],
);
const inputOf = (s: Operation[]): Kind =>
  s[0]?.op === 'media'
    ? 'media'
    : s.some((o) => ['encode', 'resize', 'orient', 'adjust', 'crop', 'metadata', 'straighten-page', 'clean-page'].includes(o.op))
      ? 'image'
      : s.some((o) => ['office-to-pdf', 'markup-to-pdf', 'publish-markdown'].includes(o.op))
        ? 'document'
        : 'pdf';

const target = ref<Grant | null>(null),
  conflict = ref<Conflict>(settings.conflict),
  job = ref(''),
  filter = ref<'all' | 'failed'>('all'),
  starting = ref(false);
const snap = computed(() => jobs.get(job.value)),
  paused = computed(() => snap.value?.state === 'paused'),
  items = computed(() => snap.value?.items ?? []),
  over = computed(() => !!snap.value && ended(snap.value.state));
const count = (st: string) => items.value.filter((i) => i.state === st).length;
const failed = computed(() => count('failed')),
  completed = computed(() => count('completed')),
  waiting = computed(() => items.value.length - items.value.filter((i) => ended(i.state)).length);
const sizes = computed(() => {
  const d = items.value.filter((i) => i.state === 'completed' && i.outputs.length);
  return {
    before: d.reduce((n, i) => n + i.inputBytes, 0),
    after: d.reduce((n, i) => n + i.outputs.reduce((m, o) => m + o.facts.bytes, 0), 0),
  };
});
const rows = computed(() =>
  items.value.map((item, index) => ({ item, index })).filter((r) => filter.value === 'all' || r.item.state === 'failed'),
);
const seenRows = useSome(rows, 'last');
/** Results go to a folder, or together into one archive. */
const pack = ref<'folder' | 'zip'>('folder'),
  archive = ref<Grant | null>(null);
async function choose() {
  try {
    if (pack.value === 'zip') archive.value = (await call('pickSave', { name: 'Results.zip' })) ?? archive.value;
    else target.value = (await call('pickFolder')) ?? target.value;
  } catch (e) {
    report(e);
  }
}
/** Files treated differently: left out, or given the steps of a recipe. */
const differing = ref(false),
  own = reactive(new Map<string, string>());
/** Neutral names say nothing about where a file came from. */
const nameStyle = ref<'own' | 'neutral' | 'date' | 'day'>('own');
const patternFor = (p: string) =>
  ({
    own: p,
    neutral: `file-{n}${p.includes('{part}') ? '-{part}' : ''}.{ext}`,
    date: '{date} {time} {stem}.{ext}',
    day: '{date}-{n}.{ext}',
  })[nameStyle.value];
/** Further files the steps of the editor refer to. */
const extras = ref<OpenedFile[]>([]);
const place = computed(() => (pack.value === 'zip' ? archive.value : target.value));
function request(p: { steps: Operation[]; pattern: string }, leave: Set<number>): JobRequest {
  const exceptions: Exception[] = [];
  files.value.forEach((f, input) => {
    const o = own.get(f.handle);
    if (leave.has(input) || o === 'skip') exceptions.push({ input });
    else if (o) {
      const steps = recipes.value.find((r) => r.name === o)?.recipe.steps;
      if (steps) exceptions.push({ input, steps: about.value ? supplied(steps) : steps });
    }
  });
  return {
    schema: 1,
    inputs: files.value.map((f) => ({ handle: f.handle, revision: f.revision })),
    steps: JSON.parse(JSON.stringify(p.steps)) as Operation[],
    extras: [...extras.value, ...(about.value ? beside.value : [])].map((f) => ({ handle: f.handle, revision: f.revision })),
    pattern: patternFor(p.pattern),
    exceptions: JSON.parse(JSON.stringify(exceptions)) as Exception[],
    destination: pack.value === 'folder' && target.value ? { grant: target.value.grant, conflict: conflict.value } : undefined,
    resource: settings.resource,
  };
}
/** What a run would make. Files that came from a chosen folder but lie in the results folder are earlier results. */
const trial = ref<{ rows: (Expected & { from: string; skip: boolean })[]; taken: number; inside: number } | null>(null);
async function foresee(p: { steps: Operation[]; pattern: string }) {
  let list = await call('forecast', { request: request(p, new Set()) });
  // Once earlier results are left out, the numbers of the others change.
  const inside = new Set(list.flatMap((e, i) => (e.inside ? [i] : [])));
  if (inside.size) list = await call('forecast', { request: request(p, inside) });
  const shown = list.map((e, i) => ({
    ...e,
    from: files.value[i]?.name ?? '',
    skip: e.inside || own.get(files.value[i]?.handle ?? '') === 'skip',
  }));
  return {
    rows: shown,
    taken: shown.filter((e) => e.taken && !e.skip).length,
    inside: shown.filter((e) => e.inside).length,
  };
}
async function tryOut() {
  if (!plan.value) return;
  try {
    if (!place.value) await choose();
    if (place.value) trial.value = await foresee(plan.value);
  } catch (e) {
    report(e);
  }
}
const trialRows = useSome(
  computed(() => trial.value?.rows ?? []),
  'final',
);
const origins = ref<number[]>([]);
async function run() {
  const p = plan.value;
  if (!p || !files.value.length || starting.value) return;
  trial.value = null;
  starting.value = true;
  try {
    if (!place.value) await choose();
    if (!place.value) return;
    const before = await foresee(p),
      inside = new Set(before.rows.flatMap((e, i) => (e.inside ? [i] : [])));
    origins.value = before.rows.flatMap((e, i) => (e.skip ? [] : [i]));
    const id = await call('start', { request: request(p, inside) });
    if (inside.size) notify(`${plural(inside.size, 'earlier result')} left out`, 'They were already in the results folder.');
    await track(id);
    if (tool.value) void rememberLanguages(values.value);
    filter.value = 'all';

    job.value = id;
    starting.value = false;
    await finished(id);
    await conclude(id);
  } catch (e) {
    report(e);
  } finally {
    starting.value = false;
  }
}
/** Packs what was made, then says how it went. */
async function conclude(id: string) {
  if (job.value !== id) return;
  const made = items.value.flatMap((i) => i.outputs.map((o) => o.handle));
  if (pack.value === 'zip' && archive.value && made.length)
    await call('zipDrafts', { handles: made, grant: archive.value.grant });
  notify(
    failed.value ? `${plural(failed.value, 'file')} failed` : 'Batch finished',
    `${plural(completed.value, 'file')} completed${pack.value === 'zip' && made.length ? ` and saved in ${archive.value?.name}` : ''}.`,
    failed.value ? 'error' : 'info',
  );
}
const act = (p: Promise<unknown>) => void p.catch(report);
async function pause() {
  await call('pause', { job: job.value, on: !paused.value }).catch(report);
}
async function retry(c?: Conflict) {
  try {
    await call('retry', { job: job.value, conflict: c });
    filter.value = 'all';
    await finished(job.value);
    if (pack.value === 'zip') await conclude(job.value);
  } catch (e) {
    report(e);
  }
}
function again() {
  const id = job.value;
  job.value = '';
  if (id) void dropJob(id);
}
const states: Record<string, string> = {
  queued: 'Waiting',
  running: 'Working',
  paused: 'Paused',
  verifying: 'Checking',
  committing: 'Saving',
  completed: 'Done',
  failed: 'Failed',
  cancelled: 'Cancelled',
};

// Recipes and folder rules
const recipes = ref<SavedRecipe[]>([]),
  damaged = ref<string[]>([]),
  watches = ref<WatchRule[]>([]),
  watchStatuses = ref<WatchFileStatus[]>([]),
  naming = ref<string | null>(null),
  rule = ref<{ name: string; recipe: string; recursive: boolean; source: Grant | null; target: Grant | null } | null>(null);
async function reload() {
  try {
    const r = await call('recipes');
    recipes.value = r.recipes;
    damaged.value = r.damaged;
    watches.value = await call('watches');
    watchStatuses.value = (await call('watchStatuses').catch(() => [])) ?? [];
  } catch (e) {
    report(e);
  }
}
async function retryWatchedFile(ruleId: string, fileName: string) {
  try {
    await call('retryWatch', { ruleId, fileName });
    await reload();
    notify('Queued for retry', fileName);
  } catch (e) {
    report(e);
  }
}
function use(r: SavedRecipe) {
  // Requirements also need a look at the finished files, which has a place of its own.
  if (r.recipe.needs) {
    openTool('prepare-upload', files.value, { preset: r.name });
    return;
  }
  preset.value = { name: r.name, steps: r.recipe.steps, pattern: r.recipe.output.name };
  conflict.value = r.recipe.output.conflict;
  task.value = 'preset';
}
async function saveRecipe() {
  const p = plan.value,
    name = naming.value?.trim();
  if (!p || !name) return;
  const recipe: Recipe = {
    version: 1,
    input: kinds.value[0] ?? 'image',
    steps: JSON.parse(JSON.stringify(supplied(p.steps, false))) as Operation[],
    output: { name: p.pattern, conflict: conflict.value },
  };
  try {
    await call('saveRecipe', { name, recipe });
    naming.value = null;
    await reload();
    use({ name, recipe });
    notify('Recipe saved', name);
  } catch (e) {
    report(e);
  }
}
async function pick(which: 'source' | 'target') {
  try {
    const g = await call('pickFolder');
    if (g && rule.value) rule.value[which] = g;
  } catch (e) {
    report(e);
  }
}
async function saveRule() {
  const r = rule.value;
  if (!r?.source || !r.target || !r.recipe || !r.name.trim()) return;
  try {
    await call('saveWatch', {
      rule: {
        id: '',
        name: r.name.trim(),
        recipe: r.recipe,
        enabled: true,
        recursive: r.recursive,
        source: r.source.grant,
        target: r.target.grant,
      },
    });
    rule.value = null;
    await reload();
  } catch (e) {
    report(e);
  }
}
const toggleRule = (w: WatchRule) =>
  call('saveWatch', { rule: { ...w, enabled: !w.enabled, source: '', target: '' } }).then(reload, report);
onMounted(() => void reload());
watch(task, (t) => {
  if (t !== 'preset') extras.value = [];
  if (t !== 'images' && nameStyle.value !== 'neutral') nameStyle.value = 'own';
});
watch(
  handoff,
  (h) => {
    if (!h) return;
    if (snap.value && !ended(snap.value.state)) {
      notify('A batch is still running', 'Wait for it to finish or cancel it, then try again.');
      handoff.value = null;
      return;
    }
    preset.value = { name: 'From the editor', steps: h.steps, pattern: h.pattern };
    task.value = 'preset';
    files.value = [...h.files];
    extras.value = h.extras ?? [];
    if (job.value) again();
    handoff.value = null;
  },
  { immediate: true },
);
</script>
<template>
  <div class="batch" :class="{ split: batchPane === 'setup' }">
    <div class="work" :class="{ running: batchPane === 'running' }">
      <header class="row">
        <div class="grow">
          <h1>Batch</h1>
          <p class="muted">
            {{
              batchPane === 'setup'
                ? 'The same steps, on many files. One problem file never stops the rest.'
                : 'Work that is going on now. You can leave this page. It keeps going.'
            }}
          </p>
        </div>
        <SegmentedControl v-model="batchPane" label="Batch" :options="panes" />
      </header>
      <JobsPanel v-if="batchPane === 'running'" />
      <FileList v-else-if="!job" v-model="files" :kinds="kinds" many folder title="Add files or a whole folder"
        ><template v-if="differing" #row="{ file }"
          ><select
            class="select own"
            :aria-label="`Steps for ${file.name}`"
            :value="own.get(file.handle) ?? ''"
            @change="own.set(file.handle, ($event.target as HTMLSelectElement).value)"
          >
            <option value="">Same steps</option>
            <option value="skip">Leave out</option>
            <option v-for="r in recipes.filter((x) => !x.recipe.needs)" :key="r.name" :value="r.name">{{ r.name }}</option>
          </select></template
        ></FileList
      >
      <section v-else class="table" aria-label="Files">
        <div class="summary" aria-live="polite">
          <div class="grow">
            <strong>{{
              over
                ? failed
                  ? `${completed} done, ${failed} failed`
                  : snap?.state === 'cancelled'
                    ? 'Cancelled'
                    : `${plural(completed, 'file')} done`
                : `${items.length - waiting} of ${items.length} finished`
            }}</strong><span v-if="completed" class="muted num"
              >{{ bytes(sizes.before) }} to {{ bytes(sizes.after) }}, {{ change(sizes.before, sizes.after).toLowerCase() }}</span
            >
          </div>
          <SegmentedControl
            v-if="failed"
            v-model="filter"
            label="Show"
            :options="[
              { value: 'all', label: 'All' },
              { value: 'failed', label: `Failed (${failed})` },
            ]"
          />
          <template v-if="!over"
            ><button type="button" class="btn" @click="pause">
              <AppIcon :name="paused ? 'play' : 'pause'" :size="16" />{{ paused ? 'Resume' : 'Pause' }}</button
            ><button type="button" class="btn" @click="act(call('cancel', { job }))">Cancel</button></template
          >
          <template v-else
            ><button v-if="failed" type="button" class="btn" @click="retry()">
              <AppIcon name="retry" :size="16" />Try failed again</button
            ><button type="button" class="btn primary" @click="again">New batch</button></template
          >
        </div>
        <div class="progress" :class="{ hide: over }">
          <i :style="{ transform: `scaleX(${items.length ? (items.length - waiting) / items.length : 0})` }" />
        </div>
        <ul class="scroll rows">
          <li v-for="r in seenRows" :key="r.index" :class="r.item.state">
            <FileThumb :handle="files[origins[r.index] ?? r.index]?.handle ?? ''" :name="r.item.name" :size="36" />
            <div class="grow">
              <div class="clip name">{{ r.item.name }}</div>
              <div v-if="r.item.error" class="bad">
                {{ explain(r.item.error).title }}. {{ explain(r.item.error).next }}
                <button
                  v-if="r.item.error.code === 'destinationExists' && over"
                  type="button"
                  class="link"
                  @click="retry('number')"
                >
                  Keep both
                </button>
              </div>
              <div v-else-if="r.item.outputs[0]" class="muted clip small">
                {{ r.item.outputs.length > 1 ? plural(r.item.outputs.length, 'file') : r.item.outputs[0].name }}
              </div>
            </div>
            <span v-if="r.item.outputs.length" class="muted num small"
              >{{ bytes(r.item.inputBytes) }} to {{ bytes(r.item.outputs.reduce((n, o) => n + o.facts.bytes, 0)) }}</span
            ><span class="badge" :class="{ good: r.item.state === 'completed', bad: r.item.state === 'failed' }">{{
              states[r.item.state]
            }}</span>
            <button
              v-if="r.item.outputs[0]?.saved"
              type="button"
              class="icon-btn"
              :aria-label="`Show ${r.item.outputs[0].name} in its folder`"
              title="Show in folder"
              @click="act(call('revealOutput', { handle: r.item.outputs[0].handle }))"
            >
              <AppIcon name="folder" :size="17" /></button
            ><button
              v-else-if="!ended(r.item.state)"
              type="button"
              class="icon-btn"
              :aria-label="`Cancel ${r.item.name}`"
              @click="act(call('cancel', { job, item: r.index }))"
            >
              <AppIcon name="close" :size="16" />
            </button>
          </li>
          <li v-if="seenRows.length < rows.length" ref="last" class="muted" aria-hidden="true">
            {{ plural(rows.length - seenRows.length, 'more file') }}
          </li>
        </ul>
      </section>
    </div>
    <aside v-if="batchPane === 'setup'" class="panel">
      <div class="settings scroll stack">
        <fieldset :disabled="!!job && !over" class="stack">
          <label class="field"
            ><span class="label">What to do</span
            ><select v-model="task" class="select">
              <option value="images">Resize, convert and compress images</option>
              <option v-if="preset" value="preset">Recipe: {{ preset.name }}</option>
              <option v-for="t in forms" :key="t.id" :value="t.id">{{ t.name }}</option>
            </select></label
          >
          <template v-if="task === 'images'">
            <label class="field"
              ><span class="label">Size</span
              ><select v-model="im.resize" class="select">
                <option value="none">Keep dimensions</option>
                <option value="longest">Longest side</option>
                <option value="percent">Percentage</option>
                <option value="exact">Exact width and height</option>
              </select></label
            >
            <NumberInput
              v-if="im.resize === 'longest'"
              v-model="im.longest"
              label="Longest side"
              unit="px"
              :min="1"
            /><NumberInput v-if="im.resize === 'percent'" v-model="im.percent" label="Percentage" unit="%" :min="1" :max="2000" />
            <template v-if="im.resize === 'exact'"
              ><div class="two">
                <NumberInput v-model="im.w" label="Width" unit="px" :min="1" /><NumberInput
                  v-model="im.h"
                  label="Height"
                  unit="px"
                  :min="1"
                />
              </div>
              <SegmentedControl
                v-model="im.mode"
                label="Fit"
                :options="[
                  { value: 'cover', label: 'Crop' },
                  { value: 'pad', label: 'Borders' },
                  { value: 'fit', label: 'Fit inside' },
                ]"
            /></template>
            <ToggleSwitch
              v-if="im.resize === 'longest' || im.resize === 'exact'"
              v-model="im.enlarge"
              label="Enlarge smaller pictures"
            />
            <label class="field"
              ><span class="label">Format</span
              ><select v-model="im.format" class="select">
                <option value="jpeg">JPG</option>
                <option value="png">PNG</option>
                <option value="webp">WebP</option>
                <option value="avif">AVIF</option>
                <option value="tiff">TIFF</option>
              </select></label
            >
            <template v-if="lossy"
              ><SegmentedControl
                v-model="im.goal"
                label="Compression"
                :options="[
                  { value: 'quality', label: 'Quality' },
                  { value: 'limit', label: 'Size limit' },
                ]" /><SliderField
                v-if="im.goal === 'quality'"
                v-model="im.quality"
                label="Quality"
                :min="1"
                :rest="85"
                unit="%" /><SizeLimit v-else v-model="im.limit" label="Largest file"
            /></template>
            <ToggleSwitch v-model="im.clean" label="Remove personal details" />
          </template>
          <template v-else-if="tool"
            ><ToolField
              v-for="f in tool.fields.filter((x) => !x.when || x.when(values))"
              :key="f.key"
              v-model="values[f.key]!"
              :field="f"
              :problem="problems(tool.fields, values)[f.key]"
              @update:model-value="follow(f.key)"
            />
            <p v-if="typeof tool.caution === 'function' && tool.caution(values)" class="hint">
              {{ tool.caution(values) }}
            </p></template
          >
          <ol v-else-if="preset" class="steps">
            <li v-for="(o, i) in preset.steps" :key="i">{{ describe(o) }}</li>
          </ol>
          <BesideFiles v-if="about" v-model="beside" :about="about" />
          <div class="row"><button type="button" class="link" :disabled="!plan" @click="naming = ''">Save as recipe</button></div>
          <ToggleSwitch
            v-model="differing"
            label="Treat some files differently"
            hint="Leave a file out or give it the steps of a recipe."
            @update:model-value="own.clear()"
          />
          <hr class="rule" />
          <SegmentedControl
            v-model="pack"
            label="Results"
            :options="[
              { value: 'folder', label: 'Files in a folder' },
              { value: 'zip', label: 'One ZIP file' },
            ]"
          />
          <div class="field">
            <span class="label">Save to</span
            ><button type="button" class="btn dest" @click="choose">
              <AppIcon name="folder" :size="18" /><span class="clip">{{
                place?.name ?? (pack === 'zip' ? 'Choose a file name' : 'Choose a folder')
              }}</span>
            </button>
          </div>
          <label class="field"
            ><span class="label">Names</span
            ><select v-model="nameStyle" class="select">
              <option value="own">Like the original file</option>
              <option value="neutral">Neutral, such as file-12</option>
              <template v-if="task === 'images'"
                ><option value="date">Date taken, time and original name</option>
                <option value="day">Date taken and a number</option></template
              ></select
            ><span v-if="nameStyle === 'date' || nameStyle === 'day'" class="hint"
              >Photos without a date are called “undated”.</span
            ></label
          >
          <label v-if="pack === 'folder'" class="field"
            ><span class="label">If a name is taken</span
            ><select v-model="conflict" class="select">
              <option value="number">Keep both, add a number</option>
              <option value="skip">Skip the file</option>
              <option value="ask">Ask me afterwards</option>
              <option value="replace">Replace the older file</option></select
            ><span v-if="conflict === 'replace'" class="bad"
              >Files with the same name in that folder will be overwritten. Your input files are never replaced.</span
            ></label
          >
        </fieldset>
        <details>
          <summary>
            Recipes<span class="badge num">{{ recipes.length }}</span>
          </summary>
          <div class="stack tight">
            <p v-if="!recipes.length" class="hint">
              Save the steps above to use them again, or share them as a file. Recipes never contain passwords or file names.
            </p>
            <div v-for="r in recipes" :key="r.name" class="line">
              <button type="button" class="grow" @click="use(r)">
                <strong class="clip">{{ r.name }}</strong><span class="hint clip">{{
                  r.recipe.steps.map(describe).join(', ')
                }}</span></button
              ><button
                type="button"
                class="icon-btn"
                :aria-label="`Export ${r.name}`"
                title="Export"
                @click="act(call('exportRecipe', { name: r.name }))"
              >
                <AppIcon name="extract" :size="16" /></button
              ><button
                type="button"
                class="icon-btn"
                :aria-label="`Delete ${r.name}`"
                title="Delete"
                @click="call('deleteRecipe', { name: r.name }).then(reload, report)"
              >
                <AppIcon name="trash" :size="16" />
              </button>
            </div>
            <p v-if="damaged.length" class="bad">Couldn’t read: {{ damaged.join(', ') }}</p>
            <button type="button" class="btn" @click="call('importRecipe').then(reload, report)">Import recipe…</button>
          </div>
        </details>
        <details>
          <summary>
            Folder rules<span class="badge num">{{ watches.filter((w) => w.enabled).length }} on</span>
          </summary>
          <div class="stack tight">
            <p class="hint">
              Applies a recipe to new files that appear in a folder. This app has to stay open, and nothing runs in the background
              after it closes. Originals stay where they are.
            </p>
            <div v-for="w in watches" :key="w.id" class="rule-row">
              <ToggleSwitch
                :model-value="w.enabled"
                :label="w.name"
                :hint="`${w.source}${w.recursive ? ' and folders inside' : ''} to ${w.target}, ${w.recipe}`"
                @update:model-value="toggleRule(w)"
              /><button
                type="button"
                class="icon-btn"
                :aria-label="`Delete ${w.name}`"
                @click="call('deleteWatch', { id: w.id }).then(reload, report)"
              >
                <AppIcon name="trash" :size="16" />
              </button>
            </div>
            <div
              v-if="watchStatuses.some((s) => s.error || s.state === 'failed' || s.state === 'backing-off')"
              class="stack tight"
            >
              <div
                v-for="st in watchStatuses.filter((s) => s.error || s.state === 'failed' || s.state === 'backing-off')"
                :key="`${st.ruleId}:${st.fileName}`"
                class="rule-row"
                role="status"
              >
                <span class="hint">
                  <strong>{{ st.fileName || 'Folder rule' }}</strong> ({{ st.state }}): {{ st.error }}
                </span>
                <button
                  v-if="st.fileName && (st.state === 'failed' || st.state === 'backing-off')"
                  type="button"
                  class="btn quiet"
                  @click="retryWatchedFile(st.ruleId, st.fileName)"
                >
                  Retry
                </button>
              </div>
            </div>
            <button
              type="button"
              class="btn"
              :disabled="!recipes.length"
              @click="rule = { name: '', recipe: recipes[0]?.name ?? '', recursive: false, source: null, target: null }"
            >
              Add folder rule…
            </button>
          </div>
        </details>
      </div>
      <footer>
        <button type="button" class="btn primary big wide" :disabled="!files.length || !plan || !!job" @click="run">
          {{ files.length ? `Run on ${plural(files.length, 'file')}` : 'Run' }}
        </button>
        <button type="button" class="btn quiet wide" :disabled="!files.length || !plan || !!job" @click="tryOut">
          Preview without running
        </button>
      </footer>
    </aside>
    <ModalDialog v-if="trial" title="What a run would make" class="trial" @close="trial = null">
      <p>
        {{ plural(trial.rows.filter((e) => !e.skip).length, 'file') }} for “{{ place?.name }}”.
        <template v-if="trial.taken"
          >{{ plural(trial.taken, 'name') }} {{ trial.taken === 1 ? 'is' : 'are' }} already taken there and will be
          {{
            {
              number: 'saved with a number',
              skip: 'skipped',
              ask: 'reported, so you can decide afterwards',
              replace: 'replaced',
            }[conflict]
          }}.</template
        ><template v-if="trial.inside"> {{ plural(trial.inside, 'earlier result') }} in that folder will be left out.</template>
      </p>
      <ol class="steps">
        <li v-for="(o, i) in plan?.steps ?? []" :key="i">{{ describe(o) }}</li>
      </ol>
      <ul class="scroll expected" aria-label="Expected names">
        <li v-for="(e, i) in trialRows" :key="i" :class="{ skip: e.skip }">
          <span class="clip muted">{{ e.from }}</span><span class="clip"
            >{{ e.skip ? 'Left out' : e.name }}<template v-if="e.several && !e.skip"> and more</template></span
          ><span v-if="e.taken && !e.skip" class="badge warn">Exists</span
          ><span v-else-if="e.repeated && !e.skip" class="badge">Same name twice</span>
        </li>
        <li v-if="trialRows.length < trial.rows.length" ref="final" class="muted" aria-hidden="true">
          {{ plural(trial.rows.length - trialRows.length, 'more file') }}
        </li>
      </ul>
      <p v-if="trial.rows.some((e) => !e.exact && !e.skip)" class="hint">
        “…” stands for a size or page that only the work itself can tell.
      </p>
      <div class="actions">
        <button type="button" class="btn" @click="trial = null">Close</button
        ><button type="button" class="btn primary" @click="run">Run now</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="naming !== null" title="Save as recipe" @close="naming = null"
      ><form class="stack" @submit.prevent="saveRecipe">
        <label class="field"
          ><span class="label">Name</span
          ><input v-model="naming" class="input" autofocus maxlength="60" placeholder="For example Web photos"
        /></label>
        <div class="actions">
          <button type="button" class="btn" @click="naming = null">Cancel</button
          ><button type="submit" class="btn primary" :disabled="!naming.trim()">Save</button>
        </div>
      </form></ModalDialog
    >
    <ModalDialog v-if="rule" title="Add a folder rule" @close="rule = null"
      ><form class="stack" @submit.prevent="saveRule">
        <label class="field"><span class="label">Name</span><input v-model="rule.name" class="input" autofocus /></label
        ><label class="field"
          ><span class="label">Recipe</span
          ><select v-model="rule.recipe" class="select">
            <option v-for="r in recipes" :key="r.name">{{ r.name }}</option>
          </select></label
        >
        <div class="field">
          <span class="label">Look for new files in</span
          ><button type="button" class="btn dest" @click="pick('source')">
            <AppIcon name="folder" :size="18" />{{ rule.source?.name ?? 'Choose a folder' }}
          </button>
        </div>
        <ToggleSwitch v-model="rule.recursive" label="Also look in folders inside it" />
        <div class="field">
          <span class="label">Save results to</span
          ><button type="button" class="btn dest" @click="pick('target')">
            <AppIcon name="folder" :size="18" />{{ rule.target?.name ?? 'Choose a different folder' }}
          </button>
        </div>
        <div class="actions">
          <button type="button" class="btn" @click="rule = null">Cancel</button
          ><button type="submit" class="btn primary" :disabled="!rule.name.trim() || !rule.source || !rule.target">
            Turn on
          </button>
        </div>
      </form></ModalDialog
    >
  </div>
</template>
<style scoped>
.batch {
  height: 100%;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
}
.batch.split {
  grid-template-columns: minmax(0, 1fr) 320px;
}
.work {
  display: flex;
  flex-direction: column;
  gap: 18px;
  min-height: 0;
  padding: 28px clamp(16px, 3vw, 40px);
}
.work > * {
  width: 100%;
  max-width: 1200px;
  margin-inline: auto;
}
.work.running {
  overflow: hidden;
}
.work.running > :deep(.running) {
  flex: 1;
  min-height: 0;
  grid-template-rows: minmax(0, 1fr);
}
header :deep(.seg) {
  flex: none;
}
.panel {
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.settings {
  flex: 1;
  padding: 24px 20px;
  gap: 16px;
}
.own {
  width: 150px;
  flex: none;
}
.expected {
  max-height: 38vh;
}
.expected li {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr)) 120px;
  gap: 12px;
  padding: 5px 0;
  font-size: 13px;
}
.expected li.skip {
  opacity: 0.6;
}
.trial :deep(.dialog) {
  width: min(680px, 100%);
}
footer {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 6px;
  padding: 16px 20px 20px;
  border-top: 1px solid var(--line);
}
fieldset {
  border: 0;
  margin: 0;
  padding: 0;
  gap: 14px;
}
fieldset:disabled {
  opacity: 0.6;
}
.two {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.dest {
  justify-content: flex-start;
  width: 100%;
}
.steps {
  display: grid;
  gap: 6px;
  counter-reset: s;
  font-size: 13px;
}
.steps li {
  display: flex;
  gap: 10px;
  align-items: center;
}
.steps li::before {
  counter-increment: s;
  content: counter(s);
  display: grid;
  place-items: center;
  width: 20px;
  height: 20px;
  flex: none;
  border-radius: 50%;
  background: var(--tint);
  color: var(--tint-ink);
  font-size: 11.5px;
  font-weight: 600;
}
details {
  border-top: 1px solid var(--line);
  padding-top: 12px;
}
summary {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 28px;
  font-weight: 600;
  list-style: none;
  border-radius: 6px;
}
summary::-webkit-details-marker {
  display: none;
}
.tight {
  gap: 8px;
  padding-top: 8px;
}
.line {
  display: flex;
  align-items: center;
  gap: 2px;
  margin: 0 -6px;
  border-radius: var(--r);
}
.line:hover {
  background: var(--sunken);
}
.line .grow {
  display: grid;
  text-align: left;
  padding: 6px;
}
.rule-row {
  display: flex;
  align-items: center;
  gap: 6px;
}
.rule-row > :first-child {
  flex: 1;
  min-width: 0;
}
.table {
  display: flex;
  flex-direction: column;
  min-height: 0;
  flex: 1;
  border-radius: var(--r-l);
  background: var(--panel);
  border: 1px solid var(--line);
  overflow: hidden;
}
.summary {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 14px 16px;
}
.summary .grow {
  display: grid;
}
.table .progress {
  height: 3px;
  border-radius: 0;
  flex: none;
}
.hide {
  visibility: hidden;
}
.rows {
  flex: 1;
  padding: 4px 8px 8px;
}
.rows li {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7px 8px;
  border-radius: var(--r);
  content-visibility: auto;
  contain-intrinsic-size: 52px;
}
.rows li:hover {
  background: var(--sunken);
}
.name {
  font-weight: 550;
}
.small {
  font-size: 12.5px;
  white-space: nowrap;
}
@media (max-width: 1100px) {
  .batch.split {
    grid-template-columns: minmax(0, 1fr) 288px;
  }
  .work {
    padding: 20px clamp(16px, 2.5vw, 24px);
  }
}
</style>
