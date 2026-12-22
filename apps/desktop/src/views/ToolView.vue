<script setup lang="ts">
/** Any form tool: files on the left, settings and the result on the right. */
import { computed, onUnmounted, ref, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import FileList from '@/components/FileList.vue';
import ResultPreview from '@/components/ResultPreview.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import ToolField from '@/components/ToolField.vue';
import { call } from '@/lib/bridge';
import { describe } from '@/lib/describe';
import { plural } from '@/lib/format';
import {
  capabilities,
  dropJob,
  ended,
  finished,
  firstValues,
  jobs,
  openTool,
  rememberLanguages,
  report,
  settings,
  track,
  unsaved,
} from '@/lib/store';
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
const wrong = computed(() => problems(props.tool.fields, values.value));
const need = computed(() =>
  props.tool.blank
    ? ''
    : usable.value.length < (props.tool.min ?? 1)
      ? props.tool.min
        ? `Add at least ${props.tool.min} files`
        : 'Add a file to begin'
      : props.tool.extra && !extra.value
        ? `Choose the ${props.tool.extra.label.toLowerCase()}`
        : '',
);
/** Requests typed in words show what they were taken to mean. */
const steps = computed(() =>
  props.tool.id === 'command' ? props.tool.build(values.value, usable.value).steps.map(describe) : [],
);
async function pickExtra() {
  try {
    const f = (await call('pickFiles', { many: false, kinds: props.tool.extra!.kinds }))[0];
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
async function pickBeside() {
  try {
    const more = await call('pickFiles', { many: true, kinds: props.tool.beside!.kinds });
    beside.value.push(...more.filter((f) => f.handle && !beside.value.some((o) => o.name === f.name)));
  } catch (e) {
    report(e);
  }
}
const outputs = computed(() => {
  const s = job.value ? jobs.get(job.value) : undefined;
  return s && ended(s.state) ? s.items.flatMap((i) => i.outputs) : [];
});
const visible = computed(() => props.tool.fields.filter((f) => !f.when || f.when(values.value)));
const missing = computed(() =>
  ['office-to-pdf', 'sheets-to-pdf', 'slides-to-pdf'].includes(props.tool.id) && capabilities.value && !capabilities.value.office
    ? 'Word, Excel and PowerPoint files need LibreOffice on this computer. Text and Markdown files work without it.'
    : props.tool.id === 'remove-background' && capabilities.value && !capabilities.value.background
      ? 'The background model isn’t included in this build.'
      : '',
);
async function run() {
  tried.value = true;
  if (need.value || Object.keys(wrong.value).length) return;
  starting.value = true;
  try {
    const inputs = extra.value ? [...usable.value, extra.value] : usable.value;
    const p = props.tool.build(values.value, inputs, beside.value);
    const id = await call('start', {
      request: {
        schema: 1,
        inputs: inputs.map((f) => ({ handle: f.handle, revision: f.revision })),
        extras: beside.value.length ? beside.value.map((f) => ({ handle: f.handle, revision: f.revision })) : undefined,
        steps: p.steps,
        pattern: p.pattern,
        combine: p.combine,
        resource: settings.resource,
      },
    });
    await track(id);
    void rememberLanguages(values.value);
    job.value = id;
    // Secrets stay only as long as they are needed.
    for (const f of props.tool.fields) if (f.type === 'password' && props.tool.extra) values.value[f.key] = '';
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
  stale.value = false;
}
/** The list changed after this result was made. */
const stale = ref(false);
const drafts = computed(() => outputs.value.some((o) => !o.saved));
unsaved.set(props.id, () => drafts.value);
watch(files, () => {
  // A finished result that nobody saved is worth more than an up-to-date form.
  if (drafts.value) stale.value = true;
  else if (job.value) again();
});
onUnmounted(() => {
  if (job.value) void dropJob(job.value);
});
</script>
<template>
  <div class="tool split">
    <div class="work">
      <header>
        <h1>{{ tool.name }}</h1>
        <p class="muted">{{ tool.summary }}</p>
      </header>
      <FileList v-if="!tool.blank" v-model="files" :kinds="tool.kinds" :many="tool.many" :ordered="tool.ordered" />
      <div v-else-if="!outputs.length" class="sheetart" aria-hidden="true">
        <i :class="{ grid: values.grid === true, wide: values.landscape === 'landscape' }" />
      </div>
      <ResultPreview v-if="outputs.length" :key="job" :outputs="outputs" />
    </div>
    <aside class="inspector scroll" aria-label="Settings">
      <p v-if="stale" class="hint" role="status">
        The file list has changed since this result was made. Save it, or choose Change settings to run again.
      </p>
      <ResultPanel v-if="job" :job="job" @again="again" />
      <form v-else class="stack form" @submit.prevent="run">
        <div v-if="tool.extra" class="field">
          <span class="label">{{ tool.extra.label }}</span><button type="button" class="btn wide" @click="pickExtra">
            <AppIcon name="open" :size="18" /><span class="clip">{{ extra?.name ?? 'Choose…' }}</span></button
          ><span class="hint">{{ tool.extra.hint }}</span>
        </div>
        <div v-if="tool.beside" class="field">
          <span class="label">{{ tool.beside.label }}</span><button type="button" class="btn wide" @click="pickBeside">
            <AppIcon name="plus" :size="18" />Choose files…
          </button>
          <ul v-if="beside.length" class="beside">
            <li v-for="(f, i) in beside" :key="f.handle">
              <span class="clip">{{ f.name }}</span><button
                type="button"
                class="icon-btn"
                :aria-label="`Remove ${f.name}`"
                @click="beside.splice(i, 1)"
              >
                <AppIcon name="close" :size="16" />
              </button>
            </li>
          </ul>
          <span class="hint">{{ tool.beside.hint }}</span>
        </div>
        <p v-for="x in inside" :key="x.name" class="hint">
          <template v-if="usable.length > 1">{{ x.name }}. </template>{{ x.text }}
        </p>
        <template v-for="f in visible" :key="f.key"
          ><ToolField
            v-if="!f.advanced || advanced"
            v-model="values[f.key]!"
            :field="f"
            :problem="tried ? wrong[f.key] : undefined"
        /></template>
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
        <div v-if="tool.caution" class="note"><AppIcon name="info" :size="18" />{{ tool.caution }}</div>
        <div v-if="missing" class="note warn"><AppIcon name="warning" :size="18" />{{ missing }}</div>
        <button type="submit" class="btn primary big wide" :disabled="starting || !!need">{{ tool.button }}</button>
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
          Choose tables and columns first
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
.beside li {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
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
