<script setup lang="ts">
/** Written requirements on the right, files on the left, and a check of every requirement on the finished files. */
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { NeedsPlan } from '@/bindings/NeedsPlan';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { SavedRecipe } from '@/bindings/SavedRecipe';
import type { Source } from '@/bindings/Source';
import type { Verdict } from '@/bindings/Verdict';
import AppIcon from '@/components/AppIcon.vue';
import CropDialog from '@/components/CropDialog.vue';
import FileList from '@/components/FileList.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import ResultPreview from '@/components/ResultPreview.vue';
import ToolField from '@/components/ToolField.vue';
import { call } from '@/lib/bridge';
import { describe } from '@/lib/describe';
import { plural } from '@/lib/format';
import { sourceReady } from '@/lib/job';
import { checkNames, fieldOf, fromNeeds, needFields, parseRatio, summarise, toNeeds } from '@/lib/ready';
import { dropJob, ended, finished, jobs, notify, report, running, settings, track, underWay, unsaved } from '@/lib/store';
import { problems, start } from '@/lib/tools';
const props = defineProps<{ id: string; files: OpenedFile[]; preset: string }>();
const files = ref<OpenedFile[]>([...props.files]),
  values = ref(start(needFields)),
  advanced = ref(false),
  job = ref(''),
  starting = ref(false),
  tried = ref(false);
const crops = reactive(new Map<string, Area>()),
  turns = reactive(new Map<string, number>()),
  cropping = ref<OpenedFile | null>(null);

const pdf = computed(() => values.value.kind === 'pdf');
const usable = computed(() => files.value.filter((f) => f.handle && !f.error));
const needs = computed(() => toNeeds(values.value));
const shape = computed(() => {
  const n = needs.value;
  if (pdf.value) return 0;
  if (n.width && n.height) return n.fit === 'cover' ? n.width / n.height : 0;
  const r = parseRatio(String(values.value.ratio));
  return n.ratio && r ? r[0] / r[1] : 0;
});
// A crop made for one shape is wrong for another.
watch(shape, () => crops.clear());
const picture = (f: OpenedFile) => (f.info?.type === 'image' ? f.info : null);
const sources = computed<Source[]>(() =>
  usable.value.map((f) => {
    const i = picture(f),
      c = shape.value ? crops.get(f.handle) : undefined;
    return {
      width: i?.width ?? 0,
      height: i?.height ?? 0,
      pages: f.info?.type === 'pdf' ? f.info.pages.length : /\.pdf$/i.test(f.name) ? 1 : 0,
      crop: c && [c.x, c.y, c.w, c.h],
      rotate: pdf.value ? (turns.get(f.handle) ?? 0) : 0,
    };
  }),
);

const wrong = computed(() => {
  const p = problems(needFields, values.value);
  if (values.value.kind === 'image' && values.value.size === 'ratio' && !parseRatio(String(values.value.ratio)))
    p.ratio = 'Write it like 4:3';
  return p;
});
const plan = ref<NeedsPlan | null>(null);
let asked = 0;
watch(
  [needs, sources],
  async () => {
    const mine = ++asked;
    try {
      const p = await call('planNeeds', { needs: needs.value, sources: sources.value });
      if (mine === asked) plan.value = p;
    } catch {
      // Half-typed numbers; the fields themselves say what is missing.
      if (mine === asked) plan.value = null;
    }
  },
  { immediate: true },
);
const clashes = computed(() => plan.value?.clashes ?? []);
const blocked = computed(() => clashes.value.some((c) => c.blocks));
const visible = computed(() => needFields.filter((f) => !f.when || f.when(values.value)));
const shown = computed(() => visible.value.filter((f) => !f.advanced || advanced.value));
const problem = (key: string) =>
  clashes.value.find((c) => c.blocks && fieldOf(c.field) === key)?.message ?? (tried.value ? wrong.value[key] : undefined);
const remarks = computed(() => clashes.value.filter((c) => !c.blocks));

const snap = computed(() => (job.value ? jobs.get(job.value) : undefined));
const outputs = computed(() => (snap.value && ended(snap.value.state) ? snap.value.items.flatMap((i) => i.outputs) : []));
const drafts = computed(() => outputs.value.some((o) => !o.saved));
unsaved.set(props.id, () => drafts.value);
running.set(props.id, () => starting.value || underWay(job.value));
const used = ref(needs.value);
async function run() {
  tried.value = true;
  if (Object.keys(wrong.value).length || blocked.value || !usable.value.length) return;
  starting.value = true;
  try {
    const n = needs.value,
      p = await call('planNeeds', { needs: n, sources: sources.value });
    if (!usable.value.every(sourceReady)) return;
    const id = await call('start', {
      request: {
        schema: 1,
        inputs: usable.value.map((f) => ({ handle: f.handle, revision: f.revision })),
        steps: p.steps,
        exceptions: p.exceptions,
        combine: p.combine,
        pattern: String(values.value.name),
        resource: settings.resource,
      },
    });
    used.value = n;
    checked.clear();
    ticked.clear();
    await track(id);
    job.value = id;
    void finished(id).catch(report);
  } catch (e) {
    report(e);
  } finally {
    starting.value = false;
  }
}
function again() {
  if (job.value) void dropJob(job.value);
  job.value = '';
}

/** Checks belong to the file as it is: a draft first, and once more after it was saved. */
const checked = reactive(new Map<string, { saved: boolean; verdicts: Verdict[] }>()),
  ticked = reactive(new Set<string>());
let checking = false,
  gone = false;
async function check() {
  if (checking) return;
  checking = true;
  try {
    for (;;) {
      const o = outputs.value.find((x) => checked.get(x.handle)?.saved !== x.saved);
      if (!o || gone) return;
      const verdicts = await call('verify', { handle: o.handle, needs: used.value }).catch((): Verdict[] => [
        { check: 'opens', state: 'failed', wanted: 'can be read', found: 'could not be read' },
      ]);
      checked.set(o.handle, { saved: o.saved, verdicts });
    }
  } finally {
    checking = false;
  }
}
watch(outputs, () => void check());
const pending = computed(() => outputs.value.filter((o) => checked.get(o.handle)?.saved !== o.saved).length);
const lines = computed(() =>
  summarise(outputs.value.map((o) => ({ name: o.name, verdicts: checked.get(o.handle)?.verdicts ?? [] }))),
);
const bad = computed(() => lines.value.filter((l) => l.state === 'failed')),
  open = computed(() => lines.value.filter((l) => l.state === 'review' && !ticked.has(l.key))),
  missing = computed(() => snap.value?.items.filter((i) => i.state !== 'completed').length ?? 0);
const verdict = computed(() => {
  const where = drafts.value ? 'Checked on the finished file.' : 'Checked again on the saved file.';
  if (pending.value)
    return {
      tone: 'wait' as const,
      title: 'Checking the requirements',
      text: outputs.value.length > 1 ? `${plural(pending.value, 'file')} left.` : 'This takes a moment.',
    };
  if (bad.value.length)
    return {
      tone: 'bad' as const,
      title: `${plural(bad.value.length, 'requirement')} not met`,
      text: 'Change the settings and try again.',
    };
  if (missing.value)
    return {
      tone: 'bad' as const,
      title: `${plural(missing.value, 'file')} couldn’t be prepared`,
      text: 'The others meet every requirement that could be measured.',
    };
  if (open.value.length)
    return {
      tone: 'warn' as const,
      title: `${plural(open.value.length, 'point')} for you to check`,
      text: 'Everything that can be measured is right.',
    };
  return { tone: 'good' as const, title: 'Meets everything you asked for', text: where };
});
const tooLarge = computed(() => snap.value?.items.some((i) => i.error?.code === 'sizeUnreachable') ?? false);
function allowSeveral() {
  values.value.split = true;
  again();
}

const presets = ref<SavedRecipe[]>([]),
  preset = ref(''),
  naming = ref<string | null>(null);
async function reload() {
  try {
    presets.value = (await call('recipes')).recipes.filter((r) => r.recipe.needs);
  } catch (e) {
    report(e);
  }
}
function use(name: string) {
  const r = presets.value.find((x) => x.name === name)?.recipe;
  preset.value = r ? name : '';
  values.value = r?.needs ? fromNeeds(r.needs, r.output.name) : start(needFields);
}
async function savePreset() {
  const name = naming.value?.trim();
  if (!name || !plan.value) return;
  try {
    const p = await call('planNeeds', { needs: needs.value, sources: [] });
    await call('saveRecipe', {
      name,
      recipe: {
        version: 1,
        input: 'image',
        steps: p.steps,
        output: { name: String(values.value.name), conflict: 'number' },
        needs: needs.value,
      },
    });
    naming.value = null;
    await reload();
    preset.value = name;
    notify('Preset saved', name);
  } catch (e) {
    report(e);
  }
}
async function removePreset() {
  try {
    await call('deleteRecipe', { name: preset.value });
    preset.value = '';
    await reload();
  } catch (e) {
    report(e);
  }
}
onMounted(async () => {
  await reload();
  if (props.preset) use(props.preset);
  else if (props.files.length && props.files.every((f) => f.info?.type === 'pdf')) values.value.kind = 'pdf';
});
onUnmounted(() => {
  gone = true;
  if (job.value) void dropJob(job.value);
});
function cropped(a: Area | null) {
  const f = cropping.value;
  if (f) {
    if (a) crops.set(f.handle, a);
    else crops.delete(f.handle);
  }
  cropping.value = null;
}
</script>
<template>
  <div class="prepare split">
    <div class="work">
      <header>
        <h1>Prepare for upload</h1>
        <p class="muted">
          Makes files that meet written requirements and saves them on this computer. Nothing is uploaded, and whether a file is
          accepted is up to the place you send it to.
        </p>
      </header>
      <div v-if="blocked && !job" class="note bad" role="alert">
        <AppIcon name="warning" :size="18" />
        <div>
          <strong>These requirements can’t be met together</strong>
          <p v-for="c in clashes.filter((x) => x.blocks)" :key="c.message">{{ c.message }}</p>
        </div>
      </div>
      <FileList
        v-if="!outputs.length"
        v-model="files"
        :kinds="pdf ? ['image', 'pdf'] : ['image']"
        many
        folder
        :ordered="pdf"
        :title="pdf ? 'Add scans, photos or PDFs' : 'Add pictures'"
      >
        <template #row="{ file }">
          <button
            v-if="shape && picture(file)"
            type="button"
            class="btn small"
            :aria-label="`Crop ${file.name}`"
            @click="cropping = file"
          >
            <AppIcon name="crop" :size="15" />{{ crops.has(file.handle) ? 'Cropped' : 'Crop' }}</button
          ><button
            v-if="pdf"
            type="button"
            class="icon-btn"
            :aria-label="`Turn ${file.name}${turns.get(file.handle) ? `, now ${turns.get(file.handle)}°` : ''}`"
            title="Turn a quarter to the right"
            @click="turns.set(file.handle, ((turns.get(file.handle) ?? 0) + 90) % 360)"
          >
            <AppIcon name="rotate" :size="17" /><small v-if="turns.get(file.handle)" class="num"
              >{{ turns.get(file.handle) }}°</small
            >
          </button>
        </template>
      </FileList>
      <template v-else>
        <ResultPreview :key="job" :outputs="outputs" />
      </template>
    </div>
    <aside class="inspector scroll" aria-label="Requirements">
      <ResultPanel v-if="job" :job="job" :verdict="verdict" @again="again">
        <template #review>
          <ul v-if="lines.length" class="checks" aria-label="Requirements">
            <li v-for="l in lines" :key="l.key" :class="ticked.has(l.key) ? 'passed' : l.state">
              <AppIcon
                :name="l.state === 'passed' || ticked.has(l.key) ? 'check' : l.state === 'failed' ? 'close' : 'warning'"
                :size="16"
              />
              <div class="grow">
                <strong
                  >{{ checkNames[l.check] ?? l.check
                  }}<span class="sr">{{
                    { passed: ', passed', failed: ', failed', review: ', needs review' }[l.state]
                  }}</span></strong
                >
                <span class="muted"
                  >{{ l.wanted }}<template v-if="l.state !== 'passed' && l.found">, found {{ l.found }}</template
                  ><template v-if="l.files.length && outputs.length > 1">
                    in {{ l.files.length > 2 ? plural(l.files.length, 'file') : l.files.join(' and ') }}</template
                  ></span
                >
                <label v-if="l.state === 'review'" class="tickbox"
                  ><input
                    type="checkbox"
                    :checked="ticked.has(l.key)"
                    @change="ticked.has(l.key) ? ticked.delete(l.key) : ticked.add(l.key)"
                  />I checked this</label
                >
              </div>
            </li>
          </ul>
        </template>
      </ResultPanel>
      <div v-if="job && tooLarge && pdf" class="note">
        <AppIcon name="info" :size="18" />
        <div>
          Nothing was reduced below your lowest resolution. You could allow several files, lower the resolution or raise the
          limit.
          <button type="button" class="link" @click="allowSeveral">Allow several files</button>
        </div>
      </div>
      <form v-if="!job" class="stack form" novalidate @submit.prevent="run">
        <div v-if="presets.length" class="field">
          <label class="label" :for="`${id}-preset`">Your presets</label>
          <div class="row">
            <select
              :id="`${id}-preset`"
              class="select grow"
              :value="preset"
              @change="use(($event.target as HTMLSelectElement).value)"
            >
              <option value="">New requirements</option>
              <option v-for="r in presets" :key="r.name" :value="r.name">{{ r.name }}</option></select
            ><button
              v-if="preset"
              type="button"
              class="icon-btn"
              :aria-label="`Delete the preset ${preset}`"
              title="Delete this preset"
              @click="removePreset"
            >
              <AppIcon name="trash" :size="17" />
            </button>
          </div>
        </div>
        <ToolField v-for="f in shown" :key="f.key" v-model="values[f.key]!" :field="f" :problem="problem(f.key)" />
        <button type="button" class="link start" :aria-expanded="advanced" @click="advanced = !advanced">
          {{ advanced ? 'Fewer options' : 'More options' }}
        </button>
        <div v-for="c in remarks" :key="c.message" class="note warn" role="status">
          <AppIcon name="info" :size="18" /><span>{{ c.message }}</span>
        </div>
        <details v-if="plan && !blocked">
          <summary>What will happen</summary>
          <ol>
            <li v-for="(o, i) in plan.steps" :key="i">{{ describe(o) }}</li>
          </ol>
        </details>
        <button type="submit" class="btn primary big wide" :disabled="starting || !usable.length || blocked">Prepare</button>
        <p class="hint centre">
          {{
            !usable.length
              ? 'Add a file to begin'
              : blocked
                ? 'Some requirements contradict each other'
                : 'Runs on this computer. Your originals stay unchanged.'
          }}
        </p>
        <button type="button" class="link centre" :disabled="blocked || !plan" @click="naming = preset">Save as a preset</button>
      </form>
    </aside>
    <CropDialog
      v-if="cropping && picture(cropping)"
      :file="cropping"
      :width="picture(cropping)!.width"
      :height="picture(cropping)!.height"
      :ratio="shape"
      :crop="crops.get(cropping.handle) ?? null"
      @close="cropping = null"
      @done="cropped"
    />
    <ModalDialog v-if="naming !== null" title="Save as a preset" @close="naming = null"
      ><form class="stack" @submit.prevent="savePreset">
        <label class="field"
          ><span class="label">Name</span
          ><input v-model="naming" class="input" autofocus maxlength="60" placeholder="For example Exam photo"
        /></label>
        <p class="hint">
          Presets hold the requirements only, never files. They also work in folder rules and on the command line.
        </p>
        <div class="actions">
          <button type="button" class="btn" @click="naming = null">Cancel</button
          ><button type="submit" class="btn primary" :disabled="!naming.trim()">Save</button>
        </div>
      </form></ModalDialog
    >
  </div>
</template>
<style scoped>
.prepare {
  height: 100%;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 340px;
}
.work {
  display: flex;
  flex-direction: column;
  gap: 20px;
  min-height: 0;
  padding: 28px 32px 32px;
}
header {
  display: grid;
  gap: 4px;
}
header p {
  max-width: 70ch;
}
.inspector {
  display: grid;
  align-content: start;
  gap: 14px;
  padding: 28px 20px;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.form {
  gap: 16px;
}
.start {
  justify-self: start;
}
.centre {
  text-align: center;
  justify-self: center;
}
.small {
  min-height: 30px;
  padding: 0 10px;
  font-size: 13px;
}
.checks {
  display: grid;
  gap: 10px;
}
.checks li {
  display: flex;
  gap: 10px;
  font-size: 13px;
  line-height: 1.4;
}
.checks li > svg {
  flex: none;
  margin-top: 1px;
  color: var(--action);
}
.checks li.failed > svg {
  color: var(--danger);
}
.checks li.review > svg {
  color: var(--warn);
}
.checks .grow {
  display: grid;
  overflow-wrap: anywhere;
}
.tickbox {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 28px;
}
details {
  font-size: 13px;
}
summary {
  font-weight: 550;
  min-height: 28px;
}
details ol {
  display: grid;
  gap: 4px;
  padding-left: 18px;
  list-style: decimal;
}
@media (max-width: 1100px) {
  .prepare {
    grid-template-columns: minmax(0, 1fr) 300px;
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
