<script setup lang="ts">
/** Lays pages out on paper, shows the sheets, and prints them or saves them as a PDF. */
import { computed, inject, nextTick, onUnmounted, reactive, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { Printer } from '@/bindings/Printer';
import type { PrinterDetails } from '@/bindings/PrinterDetails';
import type { PrintQuality } from '@/bindings/PrintQuality';
import type { SavedPrint } from '@/bindings/SavedPrint';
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
import { editorKey, type Printable } from '@/lib/editor';
import { explain, fromPt, toPt } from '@/lib/format';
import {
  byHand,
  pageList,
  paperFor,
  printPages,
  sheetNames,
  sheetSizes,
  sizeKey,
  standing,
  usualPrints,
  whiteEdge,
} from '@/lib/print';
import { notify, report, saveSettings, settings } from '@/lib/store';
import { forget } from '@/lib/tiles';
const props = defineProps<{ source?: Printable }>();
const emit = defineEmits<{ close: [] }>();
const editor = props.source ? null : inject(editorKey)!,
  ed: Printable = props.source ?? editor!;
/** The changes of an open PDF go with it. Another file is printed as it is. */
const file = () => (editor ? { ...editor.tab.file, handle: editor.id, revision: '' } : ed.tab.file);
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
/** How the sheets leave a one-sided printer and which side it prints, for printing the backs by hand. */
const hand = reactive({ out: 'down' as 'down' | 'up', prints: 'top' as 'top' | 'under', stage: 'front' as 'front' | 'back' });
const sides = ref<Sides | 'hand'>('one'),
  turning = computed(() => byHand(hand.out, hand.prints));
/** What to do with the pile appears above the preview, so it is brought into view. */
const pile = useTemplateRef<HTMLElement>('pile');
watch(
  () => hand.stage,
  () => void nextTick(() => pile.value?.scrollIntoView({ block: 'nearest' })),
);
const count = computed(() => ed.info.value.pages.length),
  range = computed(() => pageList(set.pages, count.value));
/** A usual start for each way of laying out. */
let applying = false;
watch(
  () => set.layout,
  (l) => {
    if (applying) return;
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
        file: file(),
        steps: [
          {
            op: 'print-sheets',
            setup: {
              pages: set.pages.trim() || 'all',
              layout: set.layout,
              paper: sheetSizes[set.paper],
              margin: toPt(set.margin ?? 0, settings.units),
              scale: set.scale,
              percent: set.percent ?? 100,
              columns: set.columns ?? 1,
              rows: set.rows ?? 1,
              gap: toPt(set.gap ?? 0, settings.units),
              rightToLeft: set.rightToLeft,
              comments: set.comments,
              grey: set.grey,
              side: sides.value === 'hand' ? hand.stage : set.side,
              reverse: sides.value === 'hand' ? hand.stage === 'back' && turning.value.reverse : set.reverse,
              cutMarks: set.cutMarks,
            },
          },
        ],
        pattern: '{stem}-print.pdf',
      }
    : null,
);
watch([set, sides, hand], () => made.touch());

// Preview
/** The sheets as a file of their own, open for the preview. */
const shown = shallowRef<(Session & { file: string }) | null>(null),
  at = ref(0),
  sheets = computed(() => (shown.value?.info as PdfInfo | undefined)?.pages ?? []),
  sheet = computed(() => sheets.value[at.value]);
/** The preview gives way in a low window, so that the choices for the printer stay in sight. */
const room = ref(0),
  fit = () => (room.value = Math.min(260, Math.round(innerHeight * 0.32)));
fit();
addEventListener('resize', fit);
onUnmounted(() => removeEventListener('resize', fit));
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
  details = shallowRef<PrinterDetails | null>(null),
  tray = ref(''),
  quality = ref<PrintQuality>('normal'),
  borderless = ref(false),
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
watch(printer, async (p) => {
  details.value = null;
  if (!p) return;
  try {
    const d = await call('printerDetails', { printer: p });
    if (printer.value !== p) return;
    details.value = d;
    if (!d.trays.some((t) => t.id === tray.value)) tray.value = '';
    if (d.twoSided === false && sides.value !== 'one') sides.value = 'hand';
  } catch (e) {
    report(e);
  }
});
/** The size of the sheets, in points. */
const size = computed<[number, number] | undefined>(
  () => sheetSizes[set.paper] ?? (sheet.value && [sheet.value.width, sheet.value.height]),
);
const own = computed(() => paperFor(details.value?.papers ?? [], size.value, borderless.value)),
  edgeless = computed(() => !!paperFor(details.value?.papers ?? [], size.value, true)),
  /** Nothing is printed there, although the sheet has something. */
  lost = computed(() => {
    const w = whiteEdge(own.value);
    return w > toPt(set.margin ?? 0, settings.units) + 0.5 ? w : 0;
  }),
  shownEdge = computed(() => `${Math.ceil(fromPt(lost.value, settings.units) * 10) / 10} ${settings.units}`);

// Presets
const chosen = ref(''),
  naming = ref<string | null>(null),
  ready_made = usualPrints(
    /^(en-(US|CA)|es-(MX|CO|CL|VE)|fr-CA)$/i.test(navigator.language) ? 'letter' : 'a4',
    settings.units === 'in' ? 28.8 : toPt(10, 'mm'),
  );
async function use(p: SavedPrint | undefined) {
  if (!p) return;
  const s = p.setup;
  // The layout brings its own start, which must not replace what the preset says.
  applying = true;
  Object.assign(set, {
    layout: s.layout ?? 'sheets',
    paper: sizeKey(s.paper) ?? 'page',
    margin: Math.round(fromPt(s.margin ?? 0, settings.units) * 100) / 100,
    scale: s.scale ?? 'shrink',
    percent: s.percent ?? 100,
    columns: s.columns ?? 1,
    rows: s.rows ?? 1,
    gap: Math.round(fromPt(s.gap ?? 0, settings.units) * 100) / 100,
    rightToLeft: s.rightToLeft ?? false,
    comments: s.comments ?? true,
    grey: s.grey ?? false,
    side: s.side ?? 'both',
    reverse: s.reverse ?? false,
    cutMarks: s.cutMarks ?? true,
  });
  sides.value = p.sides !== 'one' && details.value?.twoSided === false ? 'hand' : p.sides;
  hand.stage = 'front';
  quality.value = p.options.quality ?? 'normal';
  tray.value = details.value?.trays.some((t) => t.id === p.options.tray) ? (p.options.tray ?? '') : '';
  // Only a printer that names such paper can print to the very edge.
  borderless.value = s.scale === 'fill' && !s.margin && edgeless.value;
  await nextTick();
  applying = false;
}
const choose = () => use([...ready_made, ...settings.prints].find((p) => p.name === chosen.value));
async function keep() {
  const name = naming.value?.trim();
  if (!name) return;
  const setup = {
    layout: set.layout,
    paper: sheetSizes[set.paper],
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
  };
  const p: SavedPrint = {
    name,
    setup,
    sides: sides.value === 'hand' ? 'long-edge' : sides.value,
    options: { tray: tray.value || undefined, grey: set.grey, quality: quality.value },
  };
  await saveSettings({ prints: [...settings.prints.filter((x) => x.name !== name), p] });
  naming.value = null;
  chosen.value = name;
}
const mine = computed(() => settings.prints.some((p) => p.name === chosen.value));
async function forgetPreset() {
  await saveSettings({ prints: settings.prints.filter((p) => p.name !== chosen.value) });
  chosen.value = '';
}
async function print() {
  const s = shown.value;
  if (!s || !made.ready.value) return;
  progress.value = 0;
  try {
    if (direct.value) {
      await call('printFile', {
        handle: s.file,
        printer: printer.value,
        copies: copies.value ?? 1,
        sides: sides.value === 'hand' ? 'one' : sides.value,
        options: { paper: own.value?.id, tray: tray.value || undefined, grey: set.grey, quality: quality.value },
      });
      notify('Sent to the printer', printer.value);
      if (sides.value === 'hand' && hand.stage === 'front') {
        // The dialog stays open, because the backs belong to the same print.
        hand.stage = 'back';
        return;
      }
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
const names: Record<string, string> = { page: 'As the pages', ...sheetNames };
</script>
<template>
  <ModalDialog title="Print" class="wide" @close="emit('close')">
    <form class="print" @submit.prevent="print">
      <div class="set scroll stack">
        <div class="field">
          <label class="label" for="print-preset">Preset</label>
          <div class="row">
            <select id="print-preset" v-model="chosen" class="select" autofocus @change="choose">
              <option value="">Own settings</option>
              <optgroup label="Ready-made">
                <option v-for="p in ready_made" :key="p.name">{{ p.name }}</option>
              </optgroup>
              <optgroup v-if="settings.prints.length" label="Saved">
                <option v-for="p in settings.prints" :key="p.name">{{ p.name }}</option>
              </optgroup></select
            ><button v-if="mine" type="button" class="icon-btn" :aria-label="`Delete the preset ${chosen}`" @click="forgetPreset">
              <AppIcon name="trash" :size="16" /></button
            ><button v-else type="button" class="icon-btn" aria-label="Save these settings as a preset" @click="naming = ''">
              <AppIcon name="save" :size="16" />
            </button>
          </div>
          <div v-if="naming !== null" class="row">
            <input
              v-model="naming"
              class="input"
              maxlength="60"
              aria-label="Name of the preset"
              placeholder="Name"
              @keydown.enter.prevent="keep"
            /><button type="button" class="btn" :disabled="!naming.trim()" @click="keep">Save</button>
          </div>
        </div>
        <label class="field"
          ><span class="label">Pages</span><input v-model="set.pages" class="input" :aria-invalid="!range || undefined" /><span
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
              <option value="fit">As large as fits</option>
              <option value="fill">Fill and cut off</option>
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
        <label v-if="sides !== 'hand'" class="field"
          ><span class="label">Sides</span
          ><select v-model="set.side" class="select">
            <option value="both">All sheets</option>
            <option value="front">Fronts only</option>
            <option value="back">Backs only</option>
          </select></label
        >
        <ToggleSwitch v-if="sides !== 'hand'" v-model="set.reverse" label="Last sheet first" />
        <ToggleSwitch v-model="set.comments" label="Comments" />
        <ToggleSwitch v-model="set.grey" label="Greyscale" />
        <ToggleSwitch v-if="set.layout === 'poster'" v-model="set.cutMarks" label="Cut marks" />
        <ToggleSwitch v-else v-model="set.rightToLeft" label="Right to left" />
      </div>
      <div class="look scroll">
        <div v-if="direct && sides === 'hand' && hand.stage === 'back'" ref="pile" class="note" role="status">
          <AppIcon name="info" :size="18" /><span
            >When all fronts are printed, take the pile without sorting it.
            {{ turning.flip ? 'Turn the whole pile over' : 'Leave it as it lies' }} and put it into the tray, with
            {{ sheet && sheet.width > sheet.height ? 'the opposite edge' : 'the same edge' }} going in first. Then print the
            backs. <button type="button" class="link" @click="hand.stage = 'front'">Start again with the fronts</button></span
          >
        </div>
        <div class="stage" :style="{ height: `${room}px` }">
          <TileSurface
            v-if="shown && sheet"
            :key="shown.session"
            :session="shown.session"
            :version="shown.version"
            :page="at"
            :width="sheet.width"
            :height="sheet.height"
            :zoom="Math.min((room - 20) / sheet.width, (room - 20) / sheet.height)"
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
                <option value="hand">Turn the pile by hand</option>
              </select></label
            >
          </div>
          <template v-if="!pictures && details">
            <div v-if="details.trays.length" class="two">
              <label class="field"
                ><span class="label">Tray</span
                ><select v-model="tray" class="select">
                  <option value="">Printer’s choice</option>
                  <option v-for="t in details.trays" :key="t.id" :value="t.id">{{ t.name || t.id }}</option>
                </select></label
              ><label class="field"
                ><span class="label">Quality</span
                ><select v-model="quality" class="select">
                  <option value="draft">Draft</option>
                  <option value="normal">Normal</option>
                  <option value="high">High</option>
                </select></label
              >
            </div>
            <ToggleSwitch v-if="edgeless" v-model="borderless" label="Paper without a white edge" />
            <p class="hint" role="status">
              {{ standing(details) }}{{ details.colour === false ? ' · Greyscale only' : ''
              }}{{ details.twoSided === false ? ' · Prints one side' : '' }}
            </p>
            <p v-if="details.papers.length && size && !own" class="hint">
              This printer doesn’t list this paper size. It may ask for other paper.
            </p>
            <p v-if="lost" class="hint">
              This printer leaves up to {{ shownEdge }} white along the edges and prints nothing there.
              <button type="button" class="link" @click="set.margin = Math.ceil(fromPt(lost, settings.units) * 10) / 10">
                Use it as the margin
              </button>
            </p>
          </template>
          <template v-if="!pictures && sides === 'hand'">
            <div class="two">
              <label class="field"
                ><span class="label">Printed side comes out</span
                ><select v-model="hand.out" class="select">
                  <option value="down">Facing down</option>
                  <option value="up">Facing up</option>
                </select></label
              ><label class="field"
                ><span class="label">Printer prints</span
                ><select v-model="hand.prints" class="select">
                  <option value="top">The upper side in the tray</option>
                  <option value="under">The lower side in the tray</option>
                </select></label
              >
            </div>
            <p v-if="hand.stage === 'front'" class="hint">
              The fronts are printed first. Try two sheets before a long document, because printers differ.
            </p>
          </template>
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
        ><button
          type="submit"
          class="btn primary"
          :disabled="!made.ready.value || !shown || progress >= 0 || (direct && details?.accepts === false)"
        >
          {{
            !direct ? 'Continue' : sides !== 'hand' ? 'Print' : hand.stage === 'front' ? 'Print the fronts' : 'Print the backs'
          }}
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
  padding: 2px 8px 2px 2px;
}
.stage {
  display: grid;
  place-items: center;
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
