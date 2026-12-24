<script setup lang="ts">
/** Lays pages out on paper, shows the sheets, and prints them or saves them as a PDF. */
import { computed, inject, nextTick, onUnmounted, reactive, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Printer } from '@/bindings/Printer';
import type { PrinterDetails } from '@/bindings/PrinterDetails';
import type { PrinterPaper } from '@/bindings/PrinterPaper';
import type { PrintLayout } from '@/bindings/PrintLayout';
import type { PrintQuality } from '@/bindings/PrintQuality';
import type { PrintScale } from '@/bindings/PrintScale';
import type { PrintSetup } from '@/bindings/PrintSetup';
import type { PrintSide } from '@/bindings/PrintSide';
import type { SavedPrint } from '@/bindings/SavedPrint';
import type { Session } from '@/bindings/Session';
import type { Sides } from '@/bindings/Sides';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import NumberInput from '@/components/NumberInput.vue';
import TileSurface from '@/components/TileSurface.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { asError, call } from '@/lib/bridge';
import { useCandidate } from '@/lib/candidate';
import { editorKey, type Printable } from '@/lib/editor';
import { explain, fromPt, toPt } from '@/lib/format';
import {
  anchorOperations,
  areaCrop,
  borderOperations,
  boundingArea,
  byHand,
  calibrationPages,
  clippingNote,
  collateOption,
  loadProfile,
  loadQueueDraft,
  mediaMatch,
  orientedPaper,
  pageAnchors,
  pageList,
  pagesText,
  paperFor,
  photoPrints,
  printOptions,
  printPages,
  printPlan,
  printerIdentity,
  proofJob,
  queueDone,
  queueMove,
  queuePatch,
  queueRemove,
  queueRetry,
  queueTotals,
  recoveryFor,
  saveProfile,
  saveQueueDraft,
  sheetNames,
  sheetSizes,
  sizeKey,
  standing,
  submissionNote,
  usualPrints,
  whiteEdge,
  type HandPasses,
  type HandStage,
  type Orientation,
  type PageAnchor,
  type PrintJob,
  type QueueDraftJob,
  type Size,
  type SubmissionInfo,
} from '@/lib/print';
import { documents, finished, notify, report, saveSettings, settings, track } from '@/lib/store';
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
  forms: true,
  grey: false,
  side: 'both' as PrintSide,
  reverse: false,
  cutMarks: true,
  orientation: 'auto' as Orientation,
  anchor: 'centre' as PageAnchor,
  border: false,
  area: false,
});
/** How the sheets leave a one-sided printer and which side it prints, for printing the backs by hand. */
const hand = reactive({ out: 'down' as 'down' | 'up', prints: 'top' as 'top' | 'under', stage: 'front' as HandStage });
const handPass = reactive<HandPasses>({ front: 'idle', back: 'idle' });
const retryChecked = ref(false),
  calibrated = ref(false),
  calibration = ref(false),
  collate = ref(true),
  batchMode = ref(false);
const sides = ref<Sides | 'hand'>('one'),
  turning = computed(() => byHand(hand.out, hand.prints));
/** What to do with the pile appears above the preview, so it is brought into view. */
const pile = useTemplateRef<HTMLElement>('pile');
watch(
  () => hand.stage,
  () => void nextTick(() => pile.value?.scrollIntoView({ block: 'nearest' })),
);

const count = computed(() => ed.info.value.pages.length),
  currentPage = computed(() => editor?.current.value ?? 0),
  selectedPages = computed(() => editor?.chosen.value ?? new Set<number>()),
  pageWhere = computed(() => ({ current: currentPage.value, selected: selectedPages.value })),
  range = computed(() => pageList(set.pages, count.value, pageWhere.value));
/** The area selected on the page, for printing just that part. */
const area = computed(() => {
  if (!editor) return null;
  const sel = editor.selected.value,
    things = editor.things.value,
    draft = editor.draft.value;
  let page: number | undefined,
    box: ReturnType<typeof boundingArea> = null;
  if (sel?.areas.length) {
    page = sel.page;
    box = boundingArea(sel.areas);
  } else if (things?.items.length) {
    page = things.page;
    box = boundingArea(things.items.map((i) => i.area));
  } else if (draft) {
    page = draft.page;
    box = draft.area;
  }
  const info = page !== undefined ? ed.info.value.pages[page] : undefined;
  return page !== undefined && box && info ? { page, box, width: info.width, height: info.height } : null;
});
const crop = computed(() => (set.area && area.value ? areaCrop(area.value.box, area.value.width, area.value.height) : null));
const each = computed(() =>
  set.layout === 'poster' ? 1 : set.layout === 'booklet' ? 2 : Math.max(1, (set.columns ?? 1) * (set.rows ?? 1)),
);
const chosenPages = computed<number[]>(() => {
  if (crop.value && area.value) return [area.value.page];
  const list = range.value ?? [];
  return sides.value === 'hand' && calibration.value ? calibrationPages(list, each.value) : list;
});
const jobPages = computed(() => pagesText(chosenPages.value)),
  validPages = computed(() => !!(range.value || (set.area && crop.value && area.value)));
const sizes = computed(() =>
  ed.info.value.pages.map((p, i) =>
    crop.value && area.value?.page === i
      ? {
          width: Math.max(1, p.width - crop.value.left - crop.value.right),
          height: Math.max(1, p.height - crop.value.top - crop.value.bottom),
        }
      : { width: p.width, height: p.height },
  ),
);
const firstSize = computed(() => {
  const i = chosenPages.value[0];
  return i !== undefined ? sizes.value[i] : undefined;
});
const basePaper = computed<Size | undefined>(() =>
  set.paper !== 'page' ? sheetSizes[set.paper] : firstSize.value ? [firstSize.value.width, firstSize.value.height] : undefined,
);
const oriented = computed(() =>
  orientedPaper(set.paper === 'page' && set.orientation === 'auto' ? undefined : basePaper.value, set.orientation),
);
const resolvedPaper = computed<[number, number] | undefined>(() => {
  const p = oriented.value.paper;
  return p ? [p[0], p[1]] : undefined;
});
const activeSide = computed<PrintSide>(() => (sides.value === 'hand' ? hand.stage : set.side)),
  activeReverse = computed(() => (sides.value === 'hand' ? hand.stage === 'back' && turning.value.reverse : set.reverse));
const plan = computed(() =>
  printPlan({
    pages: chosenPages.value,
    sizes: sizes.value,
    layout: set.layout,
    paper: resolvedPaper.value,
    scale: set.scale,
    percent: set.percent ?? 100,
    margin: toPt(set.margin ?? 0, settings.units),
    columns: set.columns ?? 1,
    rows: set.rows ?? 1,
    gap: toPt(set.gap ?? 0, settings.units),
    turn: oriented.value.turn,
    side: activeSide.value,
    reverse: activeReverse.value,
    duplex: sides.value !== 'one',
  }),
);
const anchorAllowed = computed(
  () =>
    set.layout === 'sheets' &&
    set.paper !== 'page' &&
    (set.scale === 'actual' || set.scale === 'custom') &&
    set.anchor !== 'centre' &&
    !!plan.value.cell,
);
const anchorOps = computed(() =>
  anchorAllowed.value && plan.value.cell
    ? anchorOperations(
        chosenPages.value,
        sizes.value,
        plan.value.cell,
        set.anchor,
        set.scale === 'custom' ? (set.percent ?? 100) / 100 : 1,
      )
    : [],
);
const anchorHint = computed(() => {
  if (set.anchor === 'centre') return '';
  if (set.layout !== 'sheets') return 'Placement applies to pages on sheets.';
  if (set.paper === 'page') return 'Choose a paper size to move pages off centre.';
  if (set.scale !== 'actual' && set.scale !== 'custom') return 'Placement applies to Actual size and Percent.';
  return '';
});
const summary = computed(() => {
  const p = plan.value;
  return [
    `${p.pages} ${p.pages === 1 ? 'page' : 'pages'}`,
    `${p.outputSides} ${p.outputSides === 1 ? 'side' : 'sides'}`,
    `${p.sheets} ${p.sheets === 1 ? 'sheet' : 'sheets'}`,
  ].join(' · ');
});
const borderInset = computed(() => Math.max(8, toPt(set.margin ?? 0, settings.units) / 2 || 12));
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
watch(sides, (s) => {
  if (s === 'hand') batchMode.value = false;
});
function setupFor(
  pages: string,
  paper: [number, number] | undefined,
  turn: boolean,
  side: PrintSide = activeSide.value,
  reverse: boolean = activeReverse.value,
): PrintSetup {
  return {
    pages,
    layout: set.layout,
    paper,
    margin: toPt(set.margin ?? 0, settings.units),
    scale: set.scale,
    percent: set.percent ?? 100,
    columns: set.columns ?? 1,
    rows: set.rows ?? 1,
    gap: toPt(set.gap ?? 0, settings.units),
    rightToLeft: set.rightToLeft,
    turn,
    comments: set.comments,
    forms: set.forms,
    grey: set.grey,
    side,
    reverse,
    cutMarks: set.cutMarks,
  };
}
const ready = ref(false);
void ed.ready().then((ok) => {
  if (ok) {
    ready.value = true;
    made.touch();
  } else emit('close');
});
const made = useCandidate(() => {
  if (!ready.value || !validPages.value) return null;
  const steps: Operation[] = [];
  if (crop.value && area.value) steps.push({ op: 'crop-pages', pages: pagesText([area.value.page]), ...crop.value });
  if (anchorOps.value.length) steps.push(...anchorOps.value);
  steps.push({ op: 'print-sheets', setup: setupFor(jobPages.value || 'all', resolvedPaper.value, oriented.value.turn) });
  if (set.border && plan.value.outputSizes.length)
    steps.push(...borderOperations(plan.value.outputSizes, { inset: borderInset.value, width: 0.5 }));
  return { file: file(), steps, pattern: '{stem}-print.pdf' };
});
watch([set, sides, hand, calibration, area], () => made.touch());
watch([currentPage, selectedPages], () => made.touch());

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
const storage = typeof localStorage !== 'undefined' ? localStorage : null;
const identity = ref('');
const last = computed<SubmissionInfo | null>(
  () => (details.value as (PrinterDetails & { last?: SubmissionInfo }) | null)?.last ?? null,
);
const recovery = computed(() => recoveryFor(last.value, details.value)),
  recoveryChecked = ref(false),
  cancelBusy = ref(false);
const canCancel = computed(
  () =>
    !!direct.value &&
    !!shown.value &&
    !!last.value?.job &&
    !['completed', 'cancelled', 'aborted', 'failed'].includes(last.value.state ?? ''),
);
watch(
  () => [
    last.value?.job,
    last.value?.state,
    printer.value,
    details.value?.state,
    details.value?.accepts,
    details.value?.notes.join('|'),
  ],
  () => {
    recoveryChecked.value = false;
  },
);
void call('printers')
  .then((p) => {
    printers.value = p;
    printer.value = (p.find((x) => x.usual) ?? p[0])?.name ?? '';
  })
  .catch(report);
const direct = computed(() => printers.value.length > 0 && !pictures.value);
async function readDetails(p: string, applyProfile: boolean) {
  details.value = null;
  if (applyProfile) identity.value = '';
  if (!p) return;
  try {
    const d = await call('printerDetails', { printer: p });
    if (printer.value !== p) return;
    details.value = d;
    if (applyProfile) {
      identity.value = printerIdentity(p, d);
      const prof = loadProfile(storage, identity.value);
      if (prof) {
        if (prof.out) hand.out = prof.out;
        if (prof.prints) hand.prints = prof.prints;
        if (typeof prof.calibrated === 'boolean') calibrated.value = prof.calibrated;
        if (typeof prof.borderless === 'boolean') borderless.value = prof.borderless;
        if (prof.tray && d.trays.some((t) => t.id === prof.tray)) tray.value = prof.tray;
        if (prof.quality) quality.value = prof.quality;
        if (typeof prof.collate === 'boolean') collate.value = prof.collate;
        if (prof.orientation) set.orientation = prof.orientation;
      }
    }
    if (!d.trays.some((t) => t.id === tray.value)) tray.value = '';
    if (d.twoSided === false && sides.value !== 'one') sides.value = 'hand';
  } catch (e) {
    report(e);
  }
}
watch(printer, (p) => void readDetails(p, true));
watch([() => hand.out, () => hand.prints, borderless, tray, quality, collate, () => set.orientation, calibrated], () => {
  if (!identity.value) return;
  saveProfile(storage, identity.value, {
    out: hand.out,
    prints: hand.prints,
    calibrated: calibrated.value,
    borderless: borderless.value,
    tray: tray.value,
    quality: quality.value,
    collate: collate.value,
    orientation: set.orientation,
  });
});
/** The size of the sheets, in points. */
const size = computed<[number, number] | undefined>(
  () =>
    resolvedPaper.value ??
    (sheet.value && [sheet.value.width, sheet.value.height]) ??
    (basePaper.value ? [basePaper.value[0], basePaper.value[1]] : undefined),
);
const media = computed(() => mediaMatch(details.value?.papers ?? [], size.value, borderless.value)),
  own = computed(() => media.value.exact),
  substitutes = computed(() => media.value.substitutes),
  substituteId = ref(''),
  substitute = computed(() => details.value?.papers.find((p) => p.id === substituteId.value)),
  effectivePaper = computed(() => own.value?.id ?? substitute.value?.id),
  edgeless = computed(() => !!paperFor(details.value?.papers ?? [], size.value, true)),
  /** Nothing is printed there, although the sheet has something. */
  lost = computed(() => {
    const w = whiteEdge(own.value);
    return w > toPt(set.margin ?? 0, settings.units) + 0.5 ? w : 0;
  }),
  shownEdge = computed(() => `${Math.ceil(fromPt(lost.value, settings.units) * 10) / 10} ${settings.units}`);
watch([printer, () => set.paper, borderless], () => {
  substituteId.value = '';
});

// Presets
const chosen = ref(''),
  naming = ref<string | null>(null),
  ready_made = [
    ...usualPrints(
      /^(en-(US|CA)|es-(MX|CO|CL|VE)|fr-CA)$/i.test(navigator.language) ? 'letter' : 'a4',
      settings.units === 'in' ? 28.8 : toPt(10, 'mm'),
    ),
    ...photoPrints(settings.units === 'in' ? 0.25 : toPt(5, 'mm')),
  ];
async function use(p: SavedPrint | undefined) {
  if (!p) return;
  const s = p.setup,
    key = sizeKey(s.paper) ?? 'page',
    base = key !== 'page' ? sheetSizes[key] : undefined,
    baseLandscape = base ? base[0] > base[1] : false,
    savedLandscape = !!s.paper && s.paper[0] > s.paper[1] !== baseLandscape,
    orientation: Orientation = s.turn === false ? (savedLandscape ? 'landscape' : 'portrait') : 'auto';
  // The layout brings its own start, which must not replace what the preset says.
  applying = true;
  Object.assign(set, {
    layout: s.layout ?? 'sheets',
    paper: key,
    margin: Math.round(fromPt(s.margin ?? 0, settings.units) * 100) / 100,
    scale: s.scale ?? 'shrink',
    percent: s.percent ?? 100,
    columns: s.columns ?? 1,
    rows: s.rows ?? 1,
    gap: Math.round(fromPt(s.gap ?? 0, settings.units) * 100) / 100,
    rightToLeft: s.rightToLeft ?? false,
    comments: s.comments ?? true,
    forms: s.forms ?? true,
    grey: s.grey ?? false,
    side: s.side ?? 'both',
    reverse: s.reverse ?? false,
    cutMarks: s.cutMarks ?? true,
    orientation,
    anchor: 'centre',
  });
  sides.value = p.sides !== 'one' && details.value?.twoSided === false ? 'hand' : p.sides;
  hand.stage = 'front';
  handPass.front = handPass.back = 'idle';
  retryChecked.value = false;
  quality.value = p.options.quality ?? 'normal';
  tray.value = details.value?.trays.some((t) => t.id === p.options.tray) ? (p.options.tray ?? '') : '';
  const stored = p.options as typeof p.options & { collate?: boolean };
  if (typeof stored.collate === 'boolean') collate.value = stored.collate;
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
    paper: resolvedPaper.value,
    turn: set.orientation === 'auto',
    margin: toPt(set.margin ?? 0, settings.units),
    scale: set.scale,
    percent: set.percent ?? 100,
    columns: set.columns ?? 1,
    rows: set.rows ?? 1,
    gap: toPt(set.gap ?? 0, settings.units),
    rightToLeft: set.rightToLeft,
    comments: set.comments,
    forms: set.forms,
    grey: set.grey,
    side: set.side,
    reverse: set.reverse,
    cutMarks: set.cutMarks,
  };
  const p: SavedPrint = {
    name,
    setup,
    sides: sides.value === 'hand' ? 'long-edge' : sides.value,
    options: printOptions({
      tray: tray.value || undefined,
      grey: set.grey,
      quality: quality.value,
      collate: collate.value,
      copies: 2,
    }),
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

async function cancelLast() {
  const s = shown.value;
  if (!s || !canCancel.value || cancelBusy.value || queueRunning.value) return;
  cancelBusy.value = true;
  try {
    await call('printFile', {
      handle: s.file,
      printer: printer.value,
      copies: 1,
      sides: 'one',
      options: printOptions({ cancel: true }),
    });
    await readDetails(printer.value, false);
    notify('Cancelled', last.value?.job ?? 'The last document');
  } catch (e) {
    report(e);
  } finally {
    cancelBusy.value = false;
  }
}

// Manual duplex
const uncertain = computed(() => (sides.value === 'hand' && handPass[hand.stage] === 'uncertain' ? hand.stage : null));
async function print() {
  const s = shown.value;
  if (!s || !made.ready.value || progress.value >= 0 || queueRunning.value) return;
  if (recovery.value && !recoveryChecked.value) return notify('Check the printer first', recovery.value.next, 'error');
  progress.value = 0;
  const handMode = direct.value && sides.value === 'hand',
    stage = hand.stage;
  if (handMode) handPass[stage] = 'sending';
  try {
    if (direct.value) {
      await call('printFile', {
        handle: s.file,
        printer: printer.value,
        copies: copies.value ?? 1,
        sides: sides.value === 'hand' ? 'one' : sides.value,
        options: printOptions({
          paper: effectivePaper.value,
          tray: tray.value || undefined,
          grey: set.grey,
          quality: quality.value,
          collate: collate.value,
          copies: copies.value ?? 1,
        }),
      });
      await readDetails(printer.value, false);
      if (handMode) {
        handPass[stage] = 'sent';
        retryChecked.value = false;
        if (stage === 'front') {
          // The dialog stays open, because the backs belong to the same print.
          hand.stage = 'back';
          handPass.back = 'idle';
          calibrated.value = false;
          notify('Fronts sent', printer.value);
          return;
        }
        calibrated.value = true;
        notify('Backs sent', printer.value);
      } else notify('Submitted to the print queue', printer.value);
    } else {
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
      notify('Passed to the print dialog', 'Check the printer to confirm the result.', 'info');
    }
    emit('close');
  } catch (e) {
    if (handMode) {
      handPass[stage] = 'uncertain';
      retryChecked.value = false;
    }
    report(e);
  } finally {
    progress.value = -1;
  }
}

// Batch queue
interface SourceItem {
  id: string;
  title: string;
  handle: string;
  file: OpenedFile;
  revision: string;
  sizes: { width: number; height: number }[];
  count: number;
  current: boolean;
}
interface QueueItem extends PrintJob {
  handle: string;
  file: OpenedFile;
  revision: string;
  sizes: { width: number; height: number }[];
}
const confirming = ref(false),
  queueRunning = ref(false),
  stopQueue = ref(false),
  addId = ref(''),
  queue = ref<QueueItem[]>([]);
let qid = 0;
const sources = computed<SourceItem[]>(() => {
  const out: SourceItem[] = [];
  if (editor) {
    for (const t of documents.value) {
      const pages = (t.session.info as PdfInfo).pages;
      out.push({
        id: t.id,
        title: t.title,
        handle: t.id,
        file: t.file,
        revision: '',
        sizes: pages.map((p) => ({ width: p.width, height: p.height })),
        count: pages.length,
        current: t.id === editor.tab.id,
      });
    }
  } else {
    const pages = ed.info.value.pages;
    out.push({
      id: 'source',
      title: ed.tab.title,
      handle: ed.tab.file.handle,
      file: ed.tab.file,
      revision: ed.tab.file.revision,
      sizes: pages.map((p) => ({ width: p.width, height: p.height })),
      count: pages.length,
      current: true,
    });
  }
  return out;
});
watch(
  sources,
  (list) => {
    if (!list.some((s) => s.id === addId.value)) addId.value = list[0]?.id ?? '';
  },
  { immediate: true },
);
watch(batchMode, (on) => {
  if (on && !queue.value.length) addQueue();
  if (!on) confirming.value = false;
});
const totals = computed(() =>
    queueTotals(
      queue.value.filter((j) => j.status === 'pending'),
      each.value,
    ),
  ),
  pendingCount = computed(() => queue.value.filter((j) => j.status === 'pending').length),
  failedCount = computed(() => queue.value.filter((j) => j.status === 'failed' || j.status === 'uncertain').length),
  queueInvalid = computed(() => queue.value.some((j) => !pageList(j.pages, j.count, { current: 0, selected: [] })));
function statusText(j: PrintJob): string {
  if (j.status === 'sending') return 'Submitting…';
  if (j.status === 'sent') return 'Submitted to print queue';
  if (j.status === 'dialog') return 'Passed to dialog · printing unconfirmed';
  if (j.status === 'failed') return 'Not sent';
  if (j.status === 'uncertain') return 'Check printer';
  if (j.status === 'skipped') return 'Skipped';
  return j.proofSent ? 'Proof sent, full copy not sent' : 'Not sent';
}
function jobPaper(j: PrintJob) {
  const key = j.paper && sheetSizes[j.paper] ? j.paper : 'page';
  if (key === 'page' || !details.value?.papers.length) return { key, match: null, exact: undefined, subs: [] as PrinterPaper[] };
  const match = mediaMatch(details.value.papers, sheetSizes[key], borderless.value);
  return { key, match, exact: match.exact, subs: match.substitutes };
}
let queueLoaded = false,
  orphanDrafts: QueueDraftJob[] = [];
function persistQueue() {
  if (!queueLoaded) return;
  saveQueueDraft(storage, [...queue.value, ...orphanDrafts] as PrintJob[]);
}
function addQueue() {
  const source = sources.value.find((s) => s.id === addId.value) ?? sources.value[0];
  if (!source) return;
  const pages = source.current && validPages.value ? jobPages.value || 'all' : 'all';
  const item: QueueItem = {
    id: `print-job-${++qid}`,
    name: source.title,
    handle: source.handle,
    file: source.file,
    revision: source.revision,
    sizes: source.sizes,
    pages,
    count: source.count,
    copies: Math.max(1, Math.min(999, copies.value ?? 1)),
    paper: set.paper,
    tray: tray.value,
    status: 'pending',
  };
  queue.value = [...queue.value, item];
  confirming.value = false;
}
watch(
  sources,
  (list) => {
    if (queueLoaded || !list.length) return;
    queueLoaded = true;
    const saved = loadQueueDraft(storage);
    if (!saved?.length) return;
    const restored: QueueItem[] = [],
      orphans: QueueDraftJob[] = [];
    for (const d of saved) {
      const source = list.find((s) => s.title === d.name),
        pages = source ? pageList(d.pages, source.count, { current: 0, selected: [] }) : null;
      if (!source || !pages) {
        orphans.push(d);
        continue;
      }
      restored.push({
        ...d,
        id: `print-job-${++qid}`,
        name: source.title,
        handle: source.handle,
        file: source.file,
        revision: source.revision,
        sizes: source.sizes,
        count: source.count,
        copies: Math.max(1, Math.min(999, d.copies)),
        tray: d.tray ?? tray.value,
        status: d.status,
      });
    }
    orphanDrafts = orphans;
    if (restored.length) {
      queue.value = restored;
      batchMode.value = true;
    }
  },
  { immediate: true },
);
watch(queue, persistQueue, { deep: true });
function moveQueue(id: string, by: number) {
  if (queueRunning.value) return;
  queue.value = queueMove(queue.value, id, by) as QueueItem[];
}
function removeQueue(id: string) {
  if (queueRunning.value) return;
  queue.value = queueRemove(queue.value, id) as QueueItem[];
  confirming.value = false;
}
function patchQueue(id: string, patch: Partial<PrintJob>) {
  queue.value = queuePatch(queue.value, id, patch) as QueueItem[];
  confirming.value = false;
}
function askQueue() {
  if (!queue.value.length) return notify('Nothing to print', 'Add a file to the queue', 'error');
  if (queueInvalid.value)
    return notify('Check the page numbers', 'Use numbers within the pages of each file, such as 1-3, 7 or all', 'error');
  if (recovery.value && !recoveryChecked.value) return notify('Check the printer first', recovery.value.next, 'error');
  if (!pendingCount.value) return notify('No pending files', 'Check the status of each file.', 'info');
  confirming.value = true;
}
class SendUncertain extends Error {
  constructor(readonly cause: unknown) {
    super('The printer did not confirm the document. Check the printer before sending it again.');
  }
}
function failure(e: unknown): string {
  if (e instanceof Error && !('info' in e)) return e.message || 'The document was not sent';
  const x = explain(asError(e));
  return x.next || x.title;
}
async function printOne(item: QueueItem, proof: boolean): Promise<'sent' | 'dialog'> {
  const spec = proof ? (proofJob(item)?.pages ?? item.pages) : item.pages,
    list = pageList(spec, item.count, { current: 0, selected: [] });
  if (!list?.length) throw new Error('Check the page numbers');
  const paperKey = item.paper && sheetSizes[item.paper] ? item.paper : 'page',
    pageSize = item.sizes[list[0]!] ?? item.sizes[0],
    baseSize: Size | undefined =
      paperKey !== 'page' ? sheetSizes[paperKey] : pageSize ? [pageSize.width, pageSize.height] : undefined;
  const orient = orientedPaper(paperKey === 'page' && set.orientation === 'auto' ? undefined : baseSize, set.orientation),
    paper = orient.paper ? ([orient.paper[0], orient.paper[1]] as [number, number]) : undefined;
  const itemPlan = printPlan({
    pages: list,
    sizes: item.sizes,
    layout: set.layout,
    paper,
    scale: set.scale,
    percent: set.percent ?? 100,
    margin: toPt(set.margin ?? 0, settings.units),
    columns: set.columns ?? 1,
    rows: set.rows ?? 1,
    gap: toPt(set.gap ?? 0, settings.units),
    turn: orient.turn,
    side: set.side,
    reverse: set.reverse,
    duplex: sides.value !== 'one',
  });
  const steps: Operation[] = [];
  if (
    set.layout === 'sheets' &&
    paperKey !== 'page' &&
    (set.scale === 'actual' || set.scale === 'custom') &&
    set.anchor !== 'centre' &&
    itemPlan.cell
  )
    steps.push(
      ...anchorOperations(list, item.sizes, itemPlan.cell, set.anchor, set.scale === 'custom' ? (set.percent ?? 100) / 100 : 1),
    );
  steps.push({ op: 'print-sheets', setup: setupFor(pagesText(list), paper, orient.turn, set.side, set.reverse) });
  if (set.border && itemPlan.outputSizes.length)
    steps.push(...borderOperations(itemPlan.outputSizes, { inset: borderInset.value, width: 0.5 }));
  const jobId = await call('start', {
    request: {
      schema: 1,
      inputs: [{ handle: item.handle, revision: item.revision }],
      steps,
      pattern: '{stem}-print.pdf',
      resource: settings.resource,
    },
  });
  let handle = '';
  try {
    await track(jobId);
    const snap = await finished(jobId),
      out = snap.items[0]?.outputs[0];
    if (!out) {
      const err = snap.items[0]?.error;
      throw new Error(err ? explain(err).next || explain(err).title : 'The print pages could not be made');
    }
    handle = (await call('useOutput', { handle: out.handle })).handle;
    if (gone) throw new Error('Print preparation cancelled.');
    if (direct.value) {
      const matched = mediaMatch(details.value?.papers ?? [], paper, borderless.value),
        explicitSub =
          item.substitute && details.value?.papers.some((p) => p.id === item.substitute) ? item.substitute : undefined,
        paperId = matched.exact?.id ?? explicitSub ?? (paperKey === set.paper ? substitute.value?.id : undefined),
        n = proof ? 1 : Math.max(1, Math.min(999, item.copies || 1)),
        jobTray = item.tray ?? tray.value;
      try {
        await call('printFile', {
          handle,
          printer: printer.value,
          copies: n,
          sides: sides.value === 'hand' ? 'one' : sides.value,
          options: printOptions({
            paper: paperId,
            tray: jobTray || undefined,
            grey: set.grey,
            quality: quality.value,
            collate: collateOption(n, collate.value),
            copies: n,
          }),
        });
      } catch (e) {
        throw new SendUncertain(e);
      }
      return 'sent';
    } else {
      const s = await call('open', { handle });
      try {
        const info = s.info as PdfInfo;
        await printPages(
          s.session,
          info.pages,
          info.pages.map((_, i) => i),
          item.name,
          (n) => {
            progress.value = n;
            return !gone;
          },
        );
        return 'dialog';
      } finally {
        progress.value = -1;
        forget(s.session);
        void call('close', { session: s.session }).catch(() => undefined);
      }
    }
  } finally {
    if (handle) void call('forget', { handles: [handle] }).catch(() => undefined);
    void call('forgetJob', { job: jobId }).catch(() => undefined);
  }
}
async function runQueue(only?: ReadonlySet<string>) {
  if (queueRunning.value || progress.value >= 0) return;
  queueRunning.value = true;
  stopQueue.value = false;
  confirming.value = false;
  try {
    for (const snapshot of [...queue.value]) {
      if (stopQueue.value) break;
      const item = queue.value.find((j) => j.id === snapshot.id);
      if (!item || item.status === 'sent' || item.status === 'skipped') continue;
      if (only) {
        if (!only.has(item.id)) continue;
      } else if (item.status !== 'pending') continue;
      queue.value = queuePatch(queue.value, item.id, { status: 'sending', error: undefined }) as QueueItem[];
      try {
        const status = await printOne(item, false);
        queue.value = queuePatch(queue.value, item.id, { status }) as QueueItem[];
        await readDetails(printer.value, false);
      } catch (e) {
        const uncertain = e instanceof SendUncertain,
          cause = uncertain ? e.cause : e,
          message = failure(cause);
        queue.value = queueDone(queue.value, item.id, false, message, uncertain) as QueueItem[];
        stopQueue.value = true;
        report(cause);
      }
    }
  } finally {
    queueRunning.value = false;
    stopQueue.value = false;
  }
}
async function proofCopy() {
  if (queueRunning.value || queueInvalid.value || progress.value >= 0) return;
  if (recovery.value && !recoveryChecked.value) return notify('Check the printer first', recovery.value.next, 'error');
  const target = queue.value.find((j) => j.status === 'pending' && !j.proofSent);
  if (!target) return notify('No proof needed', 'Every queued file already has a proof copy', 'info');
  const proof = proofJob(target);
  if (!proof) return notify('Check the page numbers', 'Use numbers within the pages of each file', 'error');
  queueRunning.value = true;
  stopQueue.value = false;
  try {
    if ((await printOne({ ...target, ...proof }, true)) === 'dialog')
      return notify('Proof passed to the print dialog', 'Check the printer to confirm the result.', 'info');
    queue.value = queuePatch(queue.value, target.id, { proofSent: true }) as QueueItem[];
    await readDetails(printer.value, false);
    notify('Proof copy sent', `${target.name} · first page, one copy`);
  } catch (e) {
    if (e instanceof SendUncertain) notify('Check the printer', e.message, 'error');
    report(e instanceof SendUncertain ? e.cause : e);
  } finally {
    queueRunning.value = false;
  }
}
function retryOne(id: string) {
  if (queueRunning.value) return;
  if (recovery.value && !recoveryChecked.value) return notify('Check the printer first', recovery.value.next, 'error');
  const target = queue.value.find((j) => j.id === id);
  if (!target || (target.status !== 'failed' && target.status !== 'uncertain')) return;
  queue.value = queueRetry(queue.value, id) as QueueItem[];
  confirming.value = false;
  void runQueue(new Set([id]));
}
function retryQueue() {
  if (queueRunning.value) return;
  if (recovery.value && !recoveryChecked.value) return notify('Check the printer first', recovery.value.next, 'error');
  const ids = new Set(queue.value.filter((j) => j.status === 'failed' || j.status === 'uncertain').map((j) => j.id));
  if (!ids.size) return;
  queue.value = queueRetry(queue.value) as QueueItem[];
  confirming.value = false;
  void runQueue(ids);
}
function requestClose() {
  if (queueRunning.value) {
    stopQueue.value = true;
    notify('Stopping after this file', 'The rest of the queue stays ready', 'info');
    return;
  }
  emit('close');
}
function submit() {
  if (batchMode.value) askQueue();
  else void print();
}
onUnmounted(() => {
  gone = true;
  stopQueue.value = true;
  persistQueue();
  removeEventListener('resize', fit);
  close(shown.value);
});
const names: Record<string, string> = { page: 'As the pages', ...sheetNames };
</script>
<template>
  <ModalDialog title="Print" class="wide" @close="requestClose">
    <form class="print" @submit.prevent="submit">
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
        <div class="field">
          <label class="label" for="print-pages">Pages</label>
          <input id="print-pages" v-model="set.pages" class="input" :aria-invalid="!validPages || undefined" />
          <div class="shortcuts" role="group" aria-label="Page shortcuts">
            <button type="button" class="link" @click="set.pages = 'all'">All</button>
            <button type="button" class="link" :disabled="count < 1" @click="set.pages = 'current'">
              Current{{ count ? ` (${currentPage + 1})` : '' }}
            </button>
            <button type="button" class="link" :disabled="!selectedPages.size" @click="set.pages = 'selected'">
              Selected{{ selectedPages.size ? ` (${selectedPages.size})` : '' }}
            </button>
            <button type="button" class="link" :disabled="count < 1" @click="set.pages = 'odd'">Odd</button>
            <button type="button" class="link" :disabled="count < 1" @click="set.pages = 'even'">Even</button>
          </div>
          <span :class="validPages ? 'hint' : 'bad'">{{
            validPages
              ? 'For example 1-3, 7, odd, even, current or all'
              : set.pages.trim().toLowerCase() === 'selected' && !selectedPages.size
                ? 'Select pages in the page grid first.'
                : `Use numbers from 1 to ${count}, such as 1-3, 7.`
          }}</span>
        </div>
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
            ><span class="label">Orientation</span
            ><select v-model="set.orientation" class="select">
              <option value="auto">As each page</option>
              <option value="portrait">Portrait</option>
              <option value="landscape">Landscape</option>
            </select></label
          ><label class="field"
            ><span class="label">Placement</span
            ><select v-model="set.anchor" class="select">
              <option v-for="a in pageAnchors" :key="a.id" :value="a.id">{{ a.name }}</option>
            </select></label
          >
        </div>
        <p v-if="anchorHint" class="hint">{{ anchorHint }}</p>
        <ToggleSwitch v-model="set.border" label="Page border" />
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
        <ToggleSwitch v-if="area" v-model="set.area" :label="`Print selected area on page ${area.page + 1}`" />
        <label v-if="sides !== 'hand'" class="field"
          ><span class="label">Sides</span
          ><select v-model="set.side" class="select">
            <option value="both">All sheets</option>
            <option value="front">Fronts only</option>
            <option value="back">Backs only</option>
          </select></label
        >
        <ToggleSwitch v-if="sides !== 'hand'" v-model="set.reverse" label="Last sheet first" />
        <ToggleSwitch v-if="(copies ?? 1) > 1" v-model="collate" label="Collate copies" />
        <ToggleSwitch v-model="set.comments" label="Comments" />
        <ToggleSwitch v-model="set.forms" label="Form values" hint="Off hides filled answers from the printout" />
        <ToggleSwitch v-model="set.grey" label="Greyscale" />
        <ToggleSwitch v-if="set.layout === 'poster'" v-model="set.cutMarks" label="Cut marks" />
        <ToggleSwitch v-else v-model="set.rightToLeft" label="Right to left" />
        <ToggleSwitch
          v-model="batchMode"
          label="Print several files"
          :hint="sides === 'hand' ? 'Choose another two-sided setting first' : 'In the order shown, with a total before printing'"
          :disabled="sides === 'hand'"
        />
        <p v-if="!batchMode" class="hint">Pages are centred on the paper.</p>
      </div>
      <div class="look scroll">
        <div v-if="batchMode" class="queue-panel">
          <div class="row">
            <select v-model="addId" class="select" aria-label="File to add to the print queue">
              <option v-for="s in sources" :key="s.id" :value="s.id">{{ s.title }} ({{ s.count }})</option>
            </select>
            <button type="button" class="btn" :disabled="!sources.length || queueRunning" @click="addQueue">Add</button>
          </div>
          <p v-if="!sources.length" class="hint">Open a document to add it to the queue.</p>
          <ol v-if="queue.length" class="queue-list">
            <li v-for="(j, i) in queue" :key="j.id" class="queue-item">
              <div class="row">
                <strong class="clip grow">{{ j.name }}</strong>
                <span class="hint">{{ statusText(j) }}</span>
                <button
                  v-if="j.status === 'failed' || j.status === 'uncertain'"
                  type="button"
                  class="link"
                  :disabled="queueRunning"
                  @click="retryOne(j.id)"
                >
                  Retry
                </button>
                <button
                  type="button"
                  class="icon-btn"
                  :aria-label="`Move ${j.name} up`"
                  :disabled="i === 0 || queueRunning"
                  @click="moveQueue(j.id, -1)"
                >
                  <AppIcon name="up" :size="14" /></button
                ><button
                  type="button"
                  class="icon-btn"
                  :aria-label="`Move ${j.name} down`"
                  :disabled="i === queue.length - 1 || queueRunning"
                  @click="moveQueue(j.id, 1)"
                >
                  <AppIcon name="down" :size="14" /></button
                ><button
                  type="button"
                  class="icon-btn"
                  :aria-label="`Remove ${j.name} from the queue`"
                  :disabled="queueRunning"
                  @click="removeQueue(j.id)"
                >
                  <AppIcon name="trash" :size="14" />
                </button>
              </div>
              <div class="three">
                <label class="field"
                  ><span class="label">Pages</span
                  ><input
                    class="input"
                    :value="j.pages"
                    :aria-invalid="!pageList(j.pages, j.count, { current: 0, selected: [] }) || undefined"
                    :disabled="queueRunning"
                    :aria-label="`Pages of ${j.name}`"
                    @change="patchQueue(j.id, { pages: ($event.target as HTMLInputElement).value })"
                /></label>
                <label class="field"
                  ><span class="label">Copies</span
                  ><NumberInput
                    :model-value="j.copies"
                    :min="1"
                    :max="999"
                    :disabled="queueRunning"
                    :label="`Copies of ${j.name}`"
                    @update:model-value="patchQueue(j.id, { copies: $event ?? 1 })"
                /></label>
                <label class="field"
                  ><span class="label">Paper</span
                  ><select
                    class="select"
                    :value="j.paper ?? 'page'"
                    :disabled="queueRunning"
                    :aria-label="`Paper for ${j.name}`"
                    @change="patchQueue(j.id, { paper: ($event.target as HTMLSelectElement).value })"
                  >
                    <option v-for="(label, p) in names" :key="p" :value="p">{{ label }}</option>
                  </select></label
                >
              </div>
              <div v-if="details?.trays.length || jobPaper(j).match" class="two">
                <label v-if="details?.trays.length" class="field"
                  ><span class="label">Tray</span
                  ><select
                    class="select"
                    :value="j.tray ?? ''"
                    :disabled="queueRunning"
                    :aria-label="`Tray for ${j.name}`"
                    @change="patchQueue(j.id, { tray: ($event.target as HTMLSelectElement).value })"
                  >
                    <option value="">Printer’s choice</option>
                    <option v-for="t in details.trays" :key="t.id" :value="t.id">{{ t.name || t.id }}</option>
                  </select></label
                >
                <label v-if="jobPaper(j).subs.length" class="field"
                  ><span class="label">Substitute paper</span
                  ><select
                    class="select"
                    :value="j.substitute ?? ''"
                    :disabled="queueRunning"
                    :aria-label="`Substitute paper for ${j.name}`"
                    @change="patchQueue(j.id, { substitute: ($event.target as HTMLSelectElement).value || undefined })"
                  >
                    <option value="">Printer’s choice</option>
                    <option v-for="p in jobPaper(j).subs" :key="p.id" :value="p.id">
                      {{ p.name || p.id }} ({{ Math.round((p.width / 72) * 25.4) }} × {{ Math.round((p.height / 72) * 25.4) }} mm)
                    </option>
                  </select></label
                >
              </div>
              <p v-if="jobPaper(j).match && !jobPaper(j).exact" class="hint">
                {{
                  jobPaper(j).subs.length
                    ? 'This printer doesn’t list this paper size exactly. Choose a substitute or let the printer choose.'
                    : 'This printer doesn’t list this paper size. It will ask for other paper.'
                }}
              </p>
              <p v-if="j.error" class="bad">{{ j.error }}</p>
            </li>
          </ol>
          <p v-if="queue.length" class="hint" role="status">
            {{ totals.files }} {{ totals.files === 1 ? 'file' : 'files' }} · {{ totals.pages }}
            {{ totals.pages === 1 ? 'page' : 'pages' }} · {{ totals.copies }} {{ totals.copies === 1 ? 'copy' : 'copies' }} ·
            about {{ totals.sides }} {{ totals.sides === 1 ? 'side' : 'sides' }}
          </p>
          <div v-if="confirming" class="note confirm" role="status">
            <AppIcon name="info" :size="18" />
            <div class="stack">
              <p>
                Print {{ totals.files }} {{ totals.files === 1 ? 'file' : 'files' }} in this order, {{ totals.copies }}
                {{ totals.copies === 1 ? 'copy' : 'copies' }} in all?
              </p>
              <p v-if="queue.some((j) => j.proofSent)" class="hint">A proof copy of the first queued file was already sent.</p>
              <div class="row">
                <button type="button" class="btn primary" :disabled="queueRunning" @click="void runQueue()">
                  Confirm and print
                </button>
                <button type="button" class="btn" @click="confirming = false">Back</button>
              </div>
            </div>
          </div>
          <div class="row">
            <button type="button" class="btn" :disabled="!pendingCount || queueRunning || queueInvalid" @click="askQueue">
              Review and print…
            </button>
            <button type="button" class="btn" :disabled="!pendingCount || queueRunning || queueInvalid" @click="proofCopy">
              Proof copy
            </button>
            <button v-if="failedCount" type="button" class="btn" :disabled="queueRunning" @click="retryQueue">
              Retry needing check
            </button>
            <button v-if="queueRunning" type="button" class="btn" @click="stopQueue = true">Stop after this file</button>
          </div>
          <p v-if="queueInvalid" class="bad">Check the page numbers in the queue before printing.</p>
        </div>
        <template v-else>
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
          <p class="hint" role="status">
            {{ summary }}<template v-if="(copies ?? 1) > 1"> · {{ copies }} copies</template>
          </p>
          <p v-if="set.scale === 'actual' && plan.clipped.length" class="hint">
            {{ clippingNote(plan) }} <button type="button" class="link" @click="set.scale = 'shrink'">Shrink if too large</button>
          </p>
          <p v-else-if="clippingNote(plan)" class="hint">
            {{ clippingNote(plan) }} <button type="button" class="link" @click="set.scale = 'fit'">Fit on the paper</button>
          </p>
          <p v-if="plan.blankBack" class="hint">The last back is left blank so both sides match.</p>
          <p v-if="set.area && crop && area" class="hint">Prints only the selected area on page {{ area.page + 1 }}.</p>
          <p v-if="set.border" class="hint">A thin border is drawn on every sheet.</p>
          <p v-if="anchorOps.length" class="hint">
            Pages are placed at {{ pageAnchors.find((a) => a.id === set.anchor)?.name.toLowerCase() }} using asymmetric margins,
            then centred within that space.
          </p>
        </template>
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
            <div v-if="last" class="row">
              <p class="hint grow" role="status">{{ submissionNote(last) }}</p>
              <button v-if="canCancel" type="button" class="link" :disabled="cancelBusy || queueRunning" @click="cancelLast">
                {{ cancelBusy ? 'Cancelling…' : 'Cancel last job' }}
              </button>
            </div>
            <div v-if="recovery" class="note" role="status">
              <AppIcon name="warning" :size="18" />
              <div class="stack">
                <p>
                  <strong>{{ recovery.title }}</strong> {{ recovery.next }}
                </p>
                <ToggleSwitch v-model="recoveryChecked" label="I checked the printer and want to send again" />
              </div>
            </div>
            <div v-if="details.papers.length && size && !own" class="field">
              <p class="hint">This printer doesn’t list this paper size. It may ask for other paper.</p>
              <label v-if="substitutes.length" class="field" for="print-substitute"
                ><span class="label">Substitute paper</span
                ><select id="print-substitute" v-model="substituteId" class="select">
                  <option value="">Printer’s choice</option>
                  <option v-for="p in substitutes" :key="p.id" :value="p.id">
                    {{ p.name || p.id }} ({{ Math.round((p.width / 72) * 25.4) }} × {{ Math.round((p.height / 72) * 25.4) }} mm)
                  </option>
                </select></label
              >
              <span v-if="substitute" class="hint"
                >Using {{ substitute.name || substitute.id }} instead of the chosen paper.</span
              >
            </div>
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
            <div
              class="reload"
              role="img"
              :aria-label="
                turning.flip
                  ? 'Turn the whole pile over before putting it back into the tray'
                  : 'Put the pile back without turning it'
              "
            >
              <svg viewBox="0 0 210 70" aria-hidden="true">
                <rect x="20" y="34" width="54" height="24" rx="3" class="sheet-back" />
                <rect x="14" y="26" width="54" height="24" rx="3" class="sheet-front" />
                <path v-if="turning.flip" d="M84 28c12-14 26-14 38 0M122 28l-8-2 3 8" fill="none" class="arrow" />
                <path v-else d="M82 38h38M120 38l-8-5 0 10" fill="none" class="arrow" />
                <text x="140" y="34">{{ turning.flip ? 'Turn over' : 'Keep as lies' }}</text>
                <text x="140" y="50">{{ sheet && sheet.width > sheet.height ? 'Opposite edge first' : 'Same edge first' }}</text>
              </svg>
            </div>
            <ToggleSwitch
              v-model="calibration"
              label="Print only two sheets first"
              hint="Check the turning before a long document."
            />
            <p v-if="hand.stage === 'front'" class="hint">
              The fronts are printed first. Try two sheets before a long document, because printers differ.
            </p>
            <p v-if="plan.blankBack" class="hint">An odd last sheet leaves its back blank.</p>
            <p v-if="calibrated" class="hint" role="status">The turning was calibrated for this printer.</p>
            <p v-if="uncertain" class="bad" role="status">
              {{
                uncertain === 'back'
                  ? 'The printer did not answer clearly. The backs may already be printing, so check the printer before sending them again.'
                  : 'The printer did not answer clearly. Check the printer before sending the fronts again.'
              }}
            </p>
            <ToggleSwitch
              v-if="uncertain"
              v-model="retryChecked"
              label="I checked the printer and want to send this side again"
            />
          </template>
          <ToggleSwitch v-model="pictures" label="Use the system dialog" />
        </template>
        <p v-if="!direct" class="hint">
          The system dialog gets a picture of every sheet, made in tiles at 200 DPI. To keep letters sharp at any size, save as
          PDF and print that file.
        </p>
      </div>
      <div class="actions">
        <span v-if="progress >= 0 && !direct" class="muted grow" role="status">Preparing sheet {{ progress + 1 }}</span>
        <span v-else-if="queueRunning" class="muted grow" role="status">Printing the queue…</span>
        <button type="button" class="btn" @click="requestClose">
          {{ queueRunning ? 'Stop after this file' : 'Cancel' }}</button><button
          v-if="!batchMode"
          type="button"
          class="btn"
          :disabled="!made.ready.value || queueRunning"
          @click="made.save()"
        >
          Save as PDF…
        </button>
        <button
          v-if="!batchMode"
          type="submit"
          class="btn primary"
          :disabled="
            !made.ready.value ||
            !shown ||
            progress >= 0 ||
            (direct && details?.accepts === false) ||
            (!!recovery && !recoveryChecked) ||
            (!!uncertain && !retryChecked) ||
            (sides === 'hand' && direct && handPass[hand.stage] === 'sending')
          "
        >
          {{
            !direct
              ? 'Continue'
              : sides !== 'hand'
                ? 'Print'
                : hand.stage === 'front'
                  ? handPass.front === 'uncertain'
                    ? 'Send the fronts again'
                    : 'Print the fronts'
                  : handPass.back === 'uncertain'
                    ? 'Send the backs again'
                    : 'Print the backs'
          }}
        </button>
        <button
          v-else
          type="button"
          class="btn primary"
          :disabled="!pendingCount || queueRunning || queueInvalid || confirming || (!!recovery && !recoveryChecked)"
          @click="askQueue"
        >
          Review {{ pendingCount }} {{ pendingCount === 1 ? 'file' : 'files' }}…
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
.shortcuts {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 10px;
}
.shortcuts .link {
  font-size: 12px;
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
.queue-panel {
  display: grid;
  gap: 10px;
}
.queue-list {
  display: grid;
  gap: 8px;
  margin: 0;
  padding: 0;
  list-style: none;
}
.queue-item {
  display: grid;
  gap: 6px;
  padding: 8px;
  border: 1px solid var(--line);
  border-radius: var(--r);
}
.reload {
  padding: 6px 8px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
}
.reload svg {
  display: block;
  width: 100%;
  max-height: 72px;
  font-size: 10px;
  fill: var(--text);
}
.reload .sheet-front {
  fill: var(--tint);
  stroke: var(--action);
}
.reload .sheet-back {
  fill: var(--panel);
  stroke: var(--line-strong);
}
.reload .arrow {
  stroke: var(--action);
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.actions {
  grid-column: 1 / -1;
}
</style>
