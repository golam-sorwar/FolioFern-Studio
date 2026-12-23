<script setup lang="ts">
/** The pages as they are printed and saved. What is seen here is the finished file itself. */
import { computed, onUnmounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Session } from '@/bindings/Session';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import NumberInput from '@/components/NumberInput.vue';
import SavedSettings from '@/components/SavedSettings.vue';
import TileSurface from '@/components/TileSurface.vue';
import ToolField from '@/components/ToolField.vue';
import PrintDialog from '@/editor/PrintDialog.vue';
import { call } from '@/lib/bridge';
import { useCandidate } from '@/lib/candidate';
import type { Printable } from '@/lib/editor';
import { explain, note } from '@/lib/format';
import type { Desk } from '@/lib/markdown/desk';
import { mistakes } from '@/lib/markdown/drawings';
import { pagesOf, sourceOf, spilled, wrongIn } from '@/lib/markdown/pages';
import { fields, follow } from '@/lib/markdown/publish';
import { notify, report } from '@/lib/store';
import { forget } from '@/lib/tiles';
import { toolById, type Tool, type Values } from '@/lib/tools';
const props = defineProps<{ desk: Desk; visible: boolean }>();
const emit = defineEmits<{ fix: [line: number]; other: [] }>();
const pages = pagesOf(props.desk),
  tool = toolById('markdown-to-pdf') as Extract<Tool, { view: 'form' }>;
const values = computed({
  get: (): Values => ({ ...pages.values, to: 'pdf' }),
  set: (v) => {
    pages.values = v;
  },
});
const setting = ref(false),
  advanced = ref(false),
  wrong = computed(() => wrongIn(pages)),
  barred = ['to', 'template', 'paper', 'landscape', 'size'],
  field = (key: string) => fields.find((f) => f.key === key)!,
  listed = computed(() =>
    fields.filter((f) => !barred.includes(f.key) && (!f.when || f.when(values.value)) && (!f.advanced || advanced.value)),
  );
const options = (key: string) => {
  const f = field(key);
  return f.type === 'select' ? f.options : [];
};
async function set(key: string, value: Values[string]) {
  pages.values = { ...pages.values, [key]: value };
  if (key === 'paper' && value === 'custom') setting.value = true;
  try {
    const more = await follow(key, pages.values);
    if (Object.keys(more).length) pages.values = { ...pages.values, ...more };
  } catch (e) {
    report(e);
  }
}
/** The state of the text and of allowed places that the pages are made of. */
const from = ref('');
let timer = 0;
const present = () => `${props.desk.version.value}/${props.desk.allowed.value}`;
const made = useCandidate(
  () =>
    Object.keys(wrong.value).length
      ? null
      : sourceOf(props.desk, pages, 'pdf', () => {
          from.value = present();
        }),
  300,
);
const stale = computed(() => props.visible && present() !== from.value);
watch(
  [() => props.visible, props.desk.version, props.desk.allowed],
  () => {
    clearTimeout(timer);
    if (stale.value) timer = window.setTimeout(() => void made.make(), from.value ? 700 : 0);
  },
  { immediate: true },
);
watch(pages, () => from.value && made.touch());
/** Pictures and data can change in other programs while the document stays the same. */
async function current(): Promise<boolean> {
  if (stale.value || !made.output.value) return false;
  const job = made.job(),
    ok = await props.desk.isStaged(job);
  if (!ok && job === made.job()) void made.make();
  return ok;
}
const returned = () => {
  if (props.visible && made.ready.value) void current().catch(report);
};
addEventListener('focus', returned);
async function pickStyle() {
  try {
    const f = (await call('pickFiles', { many: false, kinds: ['file'] }))[0];
    if (!f?.handle) return;
    if (/\.css$/i.test(f.name)) pages.style = f;
    else notify('Not a style file', 'Choose a file that ends with .css', 'error');
  } catch (e) {
    report(e);
  }
}
const printing = shallowRef<Printable | null>(null);
/** Prints the file that is shown, after making sure that it is still the present one. */
async function print() {
  const s = shown.value,
    o = made.output.value;
  if (!s || !o) return;
  try {
    if (!(await current())) return notify('Pages are made again', 'Something changed. Look at them and print then', 'error');
    // A copy of its own, because the result can be saved or made again while the dialog is open.
    const file = await call('useOutput', { handle: o.handle, keep: true });
    printing.value = {
      info: { value: s.info as PdfInfo },
      tab: { file, title: props.desk.name.value },
      settle: () => Promise.resolve(true),
    };
  } catch (e) {
    report(e);
  }
}

const shown = shallowRef<(Session & { file: string }) | null>(null),
  sheets = computed(() => (shown.value?.info as PdfInfo | undefined)?.pages ?? []);
const root = useTemplateRef<HTMLElement>('root'),
  room = ref(700),
  zoom = computed(() => Math.min(1.6, (room.value - 56) / Math.max(100, ...sheets.value.map((p) => p.width))));
let gone = false;
function close(s: typeof shown.value) {
  if (!s) return;
  forget(s.session);
  void call('close', { session: s.session })
    .then(() => call('forget', { handles: [s.file] }))
    .catch(() => undefined);
}
watch(made.output, async (o) => {
  if (!o) return;
  try {
    const own = (await call('useOutput', { handle: o.handle })).handle,
      s = { ...(await call('open', { handle: own })), file: own };
    if (gone || made.output.value !== o) return close(s);
    const top = root.value?.scrollTop ?? 0;
    close(shown.value);
    shown.value = s;
    requestAnimationFrame(() => root.value?.scrollTo(0, top));
  } catch (e) {
    report(e);
  }
});
const watcher = new ResizeObserver(() => (room.value = root.value?.clientWidth || room.value));
watch(root, (r) => r && watcher.observe(r));
onUnmounted(() => {
  gone = true;
  clearTimeout(timer);
  watcher.disconnect();
  removeEventListener('focus', returned);
  close(shown.value);
});
const warnings = computed(() => made.output.value?.facts.warnings ?? []),
  places = computed(() => spilled(warnings.value)),
  said = computed(() => [...new Set(warnings.value.filter((w) => w.code !== 'md-overflow' || !places.value.length).map(note))]);
const turnTo = (page: number) =>
  root.value?.querySelectorAll('.sheet')[page - 1]?.scrollIntoView({ block: 'start', behavior: 'instant' });
const failed = computed(() => (made.error.value ? explain(made.error.value) : null));
const faults = computed(() => mistakes(warnings.value)),
  asking = ref(false);
/** A drawing with a mistake is printed as its source, which nobody should find out afterwards. */
function save() {
  if (faults.value.length) asking.value = true;
  else void made.save();
}
function mend(line: number) {
  asking.value = false;
  emit('fix', line);
}
defineExpose({ save });
</script>
<template>
  <div class="print">
    <div class="bar row">
      <label class="row"
        ><span class="sr">Template</span
        ><select
          :value="pages.values.template"
          class="select"
          @change="set('template', ($event.target as HTMLSelectElement).value)"
        >
          <option v-for="[v, name] in options('template')" :key="v" :value="v">{{ name }}</option>
        </select></label
      ><label class="row"
        ><span class="sr">Paper size</span
        ><select :value="pages.values.paper" class="select" @change="set('paper', ($event.target as HTMLSelectElement).value)">
          <option v-for="[v, name] in options('paper')" :key="v" :value="v">{{ name }}</option>
        </select></label
      >
      <button
        type="button"
        class="icon-btn"
        :aria-pressed="pages.values.landscape === 'landscape'"
        :disabled="pages.values.paper === 'custom'"
        aria-label="Landscape"
        title="Landscape"
        @click="set('landscape', pages.values.landscape === 'landscape' ? 'portrait' : 'landscape')"
      >
        <AppIcon name="rotate" :size="18" />
      </button>
      <label class="row size"
        ><span class="muted">Text</span
        ><NumberInput
          :model-value="pages.values.size as number | null"
          :min="6"
          :max="32"
          unit="pt"
          label="Text size in points"
          @update:model-value="set('size', $event ?? null)"
      /></label>
      <button type="button" class="btn" :aria-pressed="setting" :aria-expanded="setting" @click="setting = !setting">
        <AppIcon name="settings" :size="17" />Page settings
      </button>
      <span class="grow" />
      <span v-if="made.working.value || stale" class="muted" role="status">Laying out…</span
      ><span v-else-if="sheets.length" class="muted num" role="status">{{
        sheets.length === 1 ? 'One page' : `${sheets.length} pages`
      }}</span>
      <button type="button" class="btn" :disabled="!made.ready.value || stale || !shown" @click="print">
        <AppIcon name="print" :size="17" />Print…
      </button>
      <button type="button" class="btn" @click="emit('other')">Other formats…</button>
      <button type="button" class="btn primary" :disabled="!made.ready.value || stale" @click="save">
        <AppIcon name="save" :size="17" />Save as PDF…
      </button>
    </div>
    <p v-if="failed" class="note bad" role="alert">{{ failed.title }}. {{ failed.next }}</p>
    <p v-else-if="said.length" class="note">{{ said.join('. ') }}.</p>
    <div v-if="!failed && places.length" class="note over" role="group" aria-label="Over the margin">
      <span>Over the margin:</span>
      <span v-for="(p, i) in places" :key="i"
        >{{ p.what }} on <button type="button" class="link" @click="turnTo(p.page)">page {{ p.page }}</button
        ><template v-if="p.line"
          >, <button type="button" class="link" @click="mend(p.line)">line {{ p.line }}</button></template
        ></span
      >
    </div>
    <div class="middle">
      <div ref="root" class="sheets scroll" tabindex="0" aria-label="Pages">
        <template v-if="shown">
          <TileSurface
            v-for="(p, i) in sheets"
            :key="`${shown.session}/${i}`"
            class="sheet"
            :session="shown.session"
            :version="0"
            :page="i"
            :width="p.width"
            :height="p.height"
            :zoom="zoom"
            :root="root"
            :label="`Page ${i + 1}`"
          />
        </template>
      </div>
      <aside v-if="setting" class="settings scroll stack" aria-label="Page settings">
        <ToolField
          v-for="f in listed"
          :key="f.key"
          :model-value="pages.values[f.key]!"
          :field="f"
          :problem="wrong[f.key]"
          @update:model-value="set(f.key, $event)"
        />
        <div class="field">
          <span class="label">Style file</span
          ><span v-if="pages.style" class="row"
            ><span class="clip grow">{{ pages.style.name }}</span
            ><button type="button" class="icon-btn" :aria-label="`Remove ${pages.style.name}`" @click="pages.style = null">
              <AppIcon name="close" :size="16" /></button></span
          ><button v-else type="button" class="btn" @click="pickStyle">Choose a .css file…</button
          ><span class="hint">Fonts, colours, distances and borders are used. Anything else is left out and named</span>
        </div>
        <button type="button" class="link start" :aria-expanded="advanced" @click="advanced = !advanced">
          {{ advanced ? 'Fewer options' : 'More options' }}
        </button>
        <SavedSettings v-model="values" :tool="tool" :blocked="Object.keys(wrong).length > 0" />
      </aside>
    </div>
    <PrintDialog v-if="printing" :source="printing" @close="printing = null" />
    <ModalDialog
      v-if="asking"
      :title="faults.length === 1 ? 'A drawing has a mistake' : `${faults.length} drawings have mistakes`"
      @close="asking = false"
    >
      <p class="muted">In the PDF, the source would stand in place of the drawing.</p>
      <ul class="faults scroll">
        <li v-for="f in faults" :key="f.words">
          <button type="button" class="link" @click="mend(f.line)">{{ f.words }}</button>
        </li>
      </ul>
      <div class="actions">
        <button type="button" class="btn" @click="asking = false">Cancel</button
        ><button
          type="button"
          class="btn"
          @click="
            asking = false;
            made.save();
          "
        >
          Save with the source</button
        ><button type="button" class="btn primary" autofocus @click="mend(faults[0]!.line)">Fix it</button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.print {
  height: 100%;
  display: flex;
  flex-direction: column;
  background: var(--stage);
}
.bar {
  flex: none;
  flex-wrap: wrap;
  gap: 6px 12px;
  padding: 6px 12px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
.bar .select {
  width: 120px;
}
.bar > :deep(*) {
  white-space: nowrap;
}
.bar > * {
  flex-shrink: 0;
}
.bar .size {
  width: 130px;
}
.note {
  flex: none;
  border-radius: 0;
}
.over {
  display: flex;
  flex-wrap: wrap;
  gap: 2px 14px;
  max-height: 84px;
  overflow: auto;
}
.middle {
  flex: 1;
  min-height: 0;
  display: flex;
}
.settings {
  flex: none;
  width: min(290px, 45%);
  padding: 14px;
  background: var(--panel);
  border-inline-start: 1px solid var(--line);
}
.sheets {
  flex: 1;
  min-width: 0;
  padding: 20px;
}
.sheet {
  margin: 0 auto 18px;
  box-shadow: var(--shadow-2);
}
.faults {
  max-height: 200px;
  margin: 10px 0;
  padding-inline-start: 18px;
}
.faults .link {
  text-align: start;
}
.icon-btn[aria-pressed='true'],
.btn[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
</style>
