<script setup lang="ts">
/** Lays pages out on paper, shows the sheets, and prints them or saves them as a PDF. */
import { computed, inject, onUnmounted, reactive, ref, shallowRef, watch } from 'vue';
import type { Printer } from '@/bindings/Printer';
import type { PrintLayout } from '@/bindings/PrintLayout';
import type { PrintScale } from '@/bindings/PrintScale';
import type { PrintSide } from '@/bindings/PrintSide';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Session } from '@/bindings/Session';
import type { Sides } from '@/bindings/Sides';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import NumberInput from '@/components/NumberInput.vue';
import TileSurface from '@/components/TileSurface.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { call } from '@/lib/bridge';
import { useCandidate } from '@/lib/candidate';
import { editorKey } from '@/lib/editor';
import { explain, toPt } from '@/lib/format';
import { pageList, printPages } from '@/lib/print';
import { notify, report, settings } from '@/lib/store';
import { forget } from '@/lib/tiles';
import { papers } from '@/lib/tools';
const emit = defineEmits<{ close: [] }>();
const ed = inject(editorKey)!;
const set = reactive({
  pages: 'all',
  layout: 'sheets' as PrintLayout,
  paper: 'page',
  margin: 0 as number | null,
  scale: 'shrink' as PrintScale,
  percent: 100 as number | null,
  columns: 1 as number | null,
  rows: 1 as number | null,
  gap: 0 as number | null,
  rightToLeft: false,
  comments: true,
  grey: false,
  side: 'both' as PrintSide,
  reverse: false,
  cutMarks: true,
});
const count = computed(() => ed.info.value.pages.length),
  range = computed(() => pageList(set.pages, count.value));
/** A usual start for each way of laying out. */
watch(
  () => set.layout,
  (l) => {
    if (l !== 'sheets' && set.paper === 'page') set.paper = 'a4';
    [set.columns, set.rows] = l === 'poster' ? [2, 2] : [1, 1];
    if (l === 'poster') set.gap = settings.units === 'in' ? 0.4 : settings.units === 'cm' ? 1 : 10;
    else set.gap = 0;
    set.scale = l === 'sheets' ? 'shrink' : 'fit';
  },
);
const ready = ref(false);
void ed.settle().then((ok) => {
  if (ok) {
    ready.value = true;
    made.touch();
  } else emit('close');
});
const made = useCandidate(() =>
  ready.value && range.value
    ? {
        file: { ...ed.tab.file, handle: ed.id, revision: '' },
        steps: [
          {
            op: 'print-sheets',
            setup: {
              pages: set.pages.trim() || 'all',
              layout: set.layout,
              paper: papers[set.paper] ?? undefined,
              margin: toPt(set.margin ?? 0, settings.units),
              scale: set.scale,
              percent: set.percent ?? 100,
              columns: set.columns ?? 1,
              rows: set.rows ?? 1,
              gap: toPt(set.gap ?? 0, settings.units),
              rightToLeft: set.rightToLeft,
              comments: set.comments,
              grey: set.grey,
              side: set.side,
              reverse: set.reverse,
              cutMarks: set.cutMarks,
            },
          },
        ],
        pattern: '{stem}-print.pdf',
      }
    : null,
);
watch(set, () => made.touch());

// Preview
/** The sheets as a file of their own, open for the preview. */
const shown = shallowRef<(Session & { file: string }) | null>(null),
  at = ref(0),
  sheets = computed(() => (shown.value?.info as PdfInfo | undefined)?.pages ?? []),
  sheet = computed(() => sheets.value[at.value]);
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
    const file = (await call('useOutput', { handle: o.handle })).handle,
      s = { ...(await call('open', { handle: file })), file };
    if (gone || made.output.value !== o) return close(s);
    close(shown.value);
    shown.value = s;
    at.value = Math.min(at.value, sheets.value.length - 1);
  } catch (e) {
    report(e);
  }
});
onUnmounted(() => {
  gone = true;
  close(shown.value);
});

// Printing
const printers = ref<Printer[]>([]),
  printer = ref(''),
  copies = ref<number | null>(1),
  sides = ref<Sides>('one'),
  progress = ref(-1),
  /** The system dialog, which receives pictures of the pages. */
  pictures = ref(false);
void call('printers')
  .then((p) => {
    printers.value = p;
    printer.value = (p.find((x) => x.usual) ?? p[0])?.name ?? '';
  })
  .catch(report);
const direct = computed(() => printers.value.length > 0 && !pictures.value);
async function print() {
  const s = shown.value;
  if (!s || !made.ready.value) return;
  progress.value = 0;
  try {
    if (direct.value) {
      await call('printFile', { handle: s.file, printer: printer.value, copies: copies.value ?? 1, sides: sides.value });
      notify('Sent to the printer', printer.value);
    } else
      await printPages(
        s.session,
        sheets.value,
        sheets.value.map((_, i) => i),
        ed.tab.title,
        (n) => {
          progress.value = n;
          return !gone;
        },
      );
    emit('close');
  } catch (e) {
    report(e);
  } finally {
    progress.value = -1;
  }
}
const names: Record<string, string> = {
  page: 'As the pages',
  a4: 'A4',
  a3: 'A3',
  a5: 'A5',
  letter: 'US Letter',
  legal: 'US Legal',
};
</script>
<template>
  <ModalDialog title="Print" class="wide" @close="emit('close')">
    <form class="print" @submit.prevent="print">
      <div class="set scroll stack">
        <label class="field"
          ><span class="label">Pages</span
          ><input v-model="set.pages" class="input" autofocus :aria-invalid="!range || undefined" /><span
            :class="range ? 'hint' : 'bad'"
            >{{ range ? 'For example 1-3, 7 or all' : `Use numbers from 1 to ${count}, such as 1-3, 7.` }}</span
          ></label
        >
        <label class="field"
          ><span class="label">Layout</span
          ><select v-model="set.layout" class="select">
            <option value="sheets">Pages on sheets</option>
            <option value="booklet">Booklet to fold</option>
            <option value="poster">Poster from several sheets</option>
          </select></label
        >
        <div v-if="set.layout !== 'booklet'" class="two">
          <label class="field"
            ><span class="label">{{ set.layout === 'poster' ? 'Sheets across' : 'Columns' }}</span
            ><NumberInput v-model="set.columns" :min="1" :max="20" /></label
          ><label class="field"
            ><span class="label">{{ set.layout === 'poster' ? 'Sheets down' : 'Rows' }}</span
            ><NumberInput v-model="set.rows" :min="1" :max="20"
          /></label>
        </div>
        <div class="two">
          <label class="field"
            ><span class="label">Paper</span
            ><select v-model="set.paper" class="select">
              <option v-for="(label, p) in names" :key="p" :value="p">{{ label }}</option>
            </select></label
          ><label class="field"
            ><span class="label">Margin</span><NumberInput v-model="set.margin" :unit="settings.units" :min="0"
          /></label>
        </div>
        <div class="two">
          <label class="field"
            ><span class="label">Size</span
            ><select v-model="set.scale" class="select">
              <option value="shrink">Shrink if too large</option>
              <option value="fit">Fill the paper</option>
              <option value="actual">Actual size</option>
              <option value="custom">Percent</option>
            </select></label
          ><label v-if="set.scale === 'custom'" class="field"
            ><span class="label">Percent</span><NumberInput v-model="set.percent" unit="%" :min="1" :max="1000" /></label
          ><label v-else-if="set.layout !== 'sheets' || (set.columns ?? 1) * (set.rows ?? 1) > 1" class="field"
            ><span class="label">{{ set.layout === 'poster' ? 'Overlap' : 'Gap' }}</span
            ><NumberInput v-model="set.gap" :unit="settings.units" :min="0"
          /></label>
        </div>
        <label class="field"
          ><span class="label">Sides</span
          ><select v-model="set.side" class="select">
            <option value="both">All sheets</option>
            <option value="front">Fronts only</option>
            <option value="back">Backs only</option>
          </select></label
        >
        <ToggleSwitch v-model="set.reverse" label="Last sheet first" />
        <ToggleSwitch v-model="set.comments" label="Comments" />
        <ToggleSwitch v-model="set.grey" label="Greyscale" />
        <ToggleSwitch v-if="set.layout === 'poster'" v-model="set.cutMarks" label="Cut marks" />
        <ToggleSwitch v-else v-model="set.rightToLeft" label="Right to left" />
      </div>
      <div class="look">
        <div class="stage">
          <TileSurface
            v-if="shown && sheet"
            :key="shown.session"
            :session="shown.session"
            :version="shown.version"
            :page="at"
            :width="sheet.width"
            :height="sheet.height"
            :zoom="Math.min(330 / sheet.width, 330 / sheet.height)"
            :label="`Sheet ${at + 1}`"
          />
          <p v-else class="muted">{{ made.error.value ? explain(made.error.value).next : 'Preparing…' }}</p>
        </div>
        <div class="turn">
          <button type="button" class="icon-btn" aria-label="Previous sheet" :disabled="at < 1" @click="at--">
            <AppIcon name="left" :size="16" /></button
          ><span class="num" role="status">{{
            made.working.value ? 'Preparing…' : sheets.length ? `Side ${at + 1} of ${sheets.length}` : 'Preparing…'
          }}</span
          ><button type="button" class="icon-btn" aria-label="Next sheet" :disabled="at >= sheets.length - 1" @click="at++">
            <AppIcon name="chevron" :size="16" />
          </button>
        </div>
        <template v-if="printers.length">
          <div v-if="!pictures" class="three">
            <label class="field"
              ><span class="label">Printer</span
              ><select v-model="printer" class="select">
                <option v-for="p in printers" :key="p.name">{{ p.name }}</option>
              </select></label
            ><label class="field"><span class="label">Copies</span><NumberInput v-model="copies" :min="1" :max="999" /></label
            ><label class="field"
              ><span class="label">Two-sided</span
              ><select v-model="sides" class="select">
                <option value="one">No</option>
                <option value="long-edge">Turn on the long edge</option>
                <option value="short-edge">Turn on the short edge</option>
              </select></label
            >
          </div>
          <ToggleSwitch v-model="pictures" label="Use the system dialog" />
        </template>
        <p v-if="!direct" class="hint">
          The system dialog gets a picture of every sheet. To keep letters sharp at any size, save as PDF and print that file.
        </p>
      </div>
      <div class="actions">
        <span v-if="progress >= 0 && !direct" class="muted grow" role="status">Preparing sheet {{ progress + 1 }}</span>
        <button type="button" class="btn" @click="emit('close')">Cancel</button
        ><button type="button" class="btn" :disabled="!made.ready.value" @click="made.save()">Save as PDF…</button
        ><button type="submit" class="btn primary" :disabled="!made.ready.value || !shown || progress >= 0">
          {{ direct ? 'Print' : 'Continue' }}
        </button>
      </div>
    </form>
  </ModalDialog>
</template>
<style scoped>
.wide :deep(.dialog) {
  width: min(780px, calc(100vw - 32px));
  max-width: none;
}
.print {
  display: grid;
  grid-template: minmax(0, 1fr) auto / 264px minmax(0, 1fr);
  gap: 16px 22px;
  max-height: min(72vh, 620px);
}
.set {
  gap: 12px;
  padding: 2px 8px 2px 2px;
}
.look {
  display: grid;
  gap: 10px;
  align-content: start;
  min-width: 0;
}
.stage {
  display: grid;
  place-items: center;
  height: 350px;
  max-height: 44vh;
  overflow: auto;
  border-radius: var(--r);
  background: var(--stage);
}
.stage p {
  padding: 20px;
  text-align: center;
}
.turn {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  font-size: 13px;
}
.two,
.three {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}
.three {
  grid-template-columns: minmax(0, 1.4fr) minmax(0, 0.7fr) minmax(0, 1.4fr);
}
.actions {
  grid-column: 1 / -1;
}
</style>
