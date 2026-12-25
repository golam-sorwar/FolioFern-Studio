<script setup lang="ts">
/** Scans sheets from a connected device, puts them in order, and turns them into documents or pictures. */
import { computed, onMounted, onUnmounted, reactive, ref, shallowRef, watch } from 'vue';
import type { Grant } from '@/bindings/Grant';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Point } from '@/bindings/Point';
import type { Scanner } from '@/bindings/Scanner';
import type { ScannerAbilities } from '@/bindings/ScannerAbilities';
import type { Scanners } from '@/bindings/Scanners';
import type { ScanLook } from '@/bindings/ScanLook';
import AppIcon from '@/components/AppIcon.vue';
import FileThumb from '@/components/FileThumb.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import NumberInput from '@/components/NumberInput.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import ScanPage from '@/components/ScanPage.vue';
import SliderField from '@/components/SliderField.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import PrintDialog from '@/editor/PrintDialog.vue';
import { asError, call } from '@/lib/bridge';
import type { Printable } from '@/lib/editor';
import { bytes, explain, plural } from '@/lib/format';
import {
  alternates,
  apart,
  arriving,
  baseProfiles,
  bothSides,
  capabilitySummary,
  clampSheet,
  convertPlan,
  createWords,
  deviceModel,
  deviceTransport,
  fromFeeder,
  grown,
  interleave,
  lines,
  maxSheet,
  modeName,
  nameSummary,
  outputById,
  outputs,
  outputPlan,
  parseProfiles,
  plain,
  profileKey,
  profileList,
  profileName,
  PROFILE_LIMIT,
  quick,
  receiptName,
  same,
  scanPaper,
  scanPapers,
  scannerTrouble,
  shown,
  size,
  sourceName,
  sourceType,
  splitAt,
  splitPercent,
  steps,
  suspects,
  today,
  untouched,
  usual,
  waiting,
  type BaseProfile,
  type OutputFormat,
  type OutputPlan,
  type Pile,
  type ScanProfile,
  type Sheet,
} from '@/lib/scan';
import { useSheets } from '@/lib/sheets';
import {
  activeId,
  compressResult,
  dropJob,
  ended,
  finished,
  identify,
  jobs,
  openFiles,
  openTool,
  report,
  running,
  scanned,
  settings,
  track,
  underWay,
  unsaved,
} from '@/lib/store';
const props = defineProps<{ id: string }>();
const profile = ref<string>('document'),
  format = ref<OutputFormat>('pdf'),
  dest = ref<Grant | null>(null),
  custom = ref<ScanProfile[]>([]),
  naming = ref<string | null>(null),
  list = shallowRef<Scanners | null>(null),
  can = shallowRef<ScannerAbilities | null>(null),
  device = ref(''),
  used = shallowRef<Scanner | undefined>(undefined),
  source = ref(''),
  mode = ref(''),
  resolution = ref(0),
  paper = ref('a4'),
  customPaper = reactive({ width: 210, height: 297 }),
  pile = ref<Pile | null>(null),
  /** How the pile is turned over for its backs. */
  backs = reactive({ order: 'last' as 'last' | 'first', flip: 'side' as 'side' | 'top', without: '' }),
  tidy = reactive({
    upright: true,
    level: true,
    edges: true,
    holes: false,
    look: 'keep' as ScanLook,
    brightness: 0,
    contrast: 0,
  }),
  book = reactive({ seconds: 8 as number | null, split: true, rightFirst: false, gutter: 50 }),
  paused = ref(false),
  reviewing = ref(false),
  canError = ref<{ title: string; next: string } | null>(null),
  /** Seconds to the next page of a book; below 0 while no series runs. */
  left = ref(-1),
  cardPaper = ref<'a4' | 'letter'>('a4'),
  /** Names of receipts by the scan they belong to, so that a name stays with its receipt. */
  names = ref<Record<number, string>>({}),
  busy = ref<'' | 'looking' | 'scanning' | 'stopping'>(''),
  /** What the scanner complains about. */
  problem = ref(''),
  /** What else needs a look. */
  doubt = ref(''),
  told = ref(''),
  again = ref(-1),
  open = ref(-1),
  look = ref<OpenedFile | null>(null),
  job = ref(''),
  jobDest = ref<Grant | null>(null),
  resultFormat = ref<OutputFormat | null>(null),
  resultAt = ref(0),
  altTarget = ref<OutputFormat | ''>(''),
  submitting = ref(false),
  selectingDestination = ref(false),
  converting = ref(false),
  printSource = shallowRef<Printable | null>(null),
  printHandle = ref('');
const jobsMade = new Set<string>();
const temporary = new Set<string>();
const currentCustom = computed(() => custom.value.find((p) => `custom:${p.name}` === profile.value));
const base = computed<BaseProfile>(() => currentCustom.value?.base ?? (profile.value as BaseProfile));
const {
  sheets,
  gone,
  working,
  sheet,
  tidy: arrange,
  cut,
  join,
  remove: take,
  bringBack,
  forget,
  files,
  empty,
  missing,
} = useSheets();
const feeder = computed(() => fromFeeder(source.value)),
  glass = computed(() => can.value?.sources.find((s) => !fromFeeder(s))),
  idle = computed(
    () => !job.value && !submitting.value && !selectingDestination.value && !busy.value && !working.value && left.value < 0,
  ),
  opened = computed(() => sheets.value[open.value]);
const selectedDevice = computed(
  () => list.value?.devices.find((d) => d.id === device.value) ?? (used.value?.id === device.value ? used.value : undefined),
);
const selectedName = computed(() => (selectedDevice.value ? deviceModel(selectedDevice.value) : device.value));
const selectedTransport = computed(() =>
  selectedDevice.value ? deviceTransport(selectedDevice.value.id, selectedDevice.value.name) : '',
);
const capabilityLine = computed(() => capabilitySummary(can.value));
const customLimit = computed(() => maxSheet(can.value));
const customArea = computed(() => clampSheet(customPaper, can.value));
const saved = computed(() => {
  const s = job.value ? jobs.get(job.value) : undefined;
  return (
    !!s &&
    s.state === 'completed' &&
    s.items.length > 0 &&
    s.items.every((i) => i.state === 'completed' && i.outputs.length > 0 && i.outputs.every((o) => o.saved))
  );
});
unsaved.set(props.id, () => sheets.value.length > 0 && !saved.value);
running.set(props.id, () => submitting.value || busy.value === 'scanning' || underWay(job.value));

/** Looks for scanners again while keeping the device and settings that were chosen. */
async function search() {
  if (busy.value) return;
  busy.value = 'looking';
  problem.value = '';
  try {
    list.value = await call('scanners');
    const next = same(list.value.devices, used.value) ?? list.value.devices[0];
    if (next) used.value = next;
    if (next?.id === device.value) {
      if (!can.value) await ask(next.id);
    } else device.value = next?.id ?? '';
  } catch (e) {
    problem.value = said(e);
  } finally {
    busy.value = '';
  }
}
const said = (e: unknown) => {
  const x = scannerTrouble(asError(e)) ?? explain(asError(e));
  return x.next ? `${x.title}. ${x.next}` : x.title;
};
async function ask(d: string) {
  canError.value = null;
  try {
    const a = await call('scannerAbilities', { device: d });
    if (device.value !== d) return;
    can.value = a;
    used.value = list.value?.devices.find((x) => x.id === d) ?? used.value;
    // What was chosen stays, as far as this scanner offers it.
    if (!a.sources.includes(source.value)) source.value = a.sources[0] ?? '';
    if (!a.modes.includes(mode.value)) mode.value = a.modes.find((m) => modeName(m) === 'Colour') ?? a.modes[0] ?? '';
    if (!a.resolutions.includes(resolution.value)) resolution.value = usual(a.resolutions);
  } catch (e) {
    canError.value = scannerTrouble(asError(e)) ?? explain(asError(e));
  }
}
/** Asks the scanner for its options without feeding a sheet. */
const tested = ref<'' | 'ok' | 'problem'>(''),
  testedNote = ref('');
async function testConnection() {
  if (!device.value || busy.value) return;
  tested.value = '';
  testedNote.value = '';
  canError.value = null;
  try {
    const d = device.value,
      a = await call('scannerAbilities', { device: d });
    if (device.value !== d) return;
    can.value = a;
    tested.value = 'ok';
    const cap = capabilitySummary(a);
    testedNote.value = cap ? `The scanner answers. ${cap}.` : 'The scanner answers.';
  } catch (e) {
    tested.value = 'problem';
    canError.value = scannerTrouble(asError(e)) ?? explain(asError(e));
  }
}
function applyProfile(p: ScanProfile) {
  if (!p.source || !can.value || can.value.sources.includes(p.source)) source.value = p.source;
  if (!p.mode || !can.value || can.value.modes.includes(p.mode)) mode.value = p.mode;
  if (!p.resolution || !can.value || can.value.resolutions.includes(p.resolution)) resolution.value = p.resolution;
  paper.value = p.paper;
  customPaper.width = p.customWidth;
  customPaper.height = p.customHeight;
  format.value = p.format;
  cardPaper.value = p.cardPaper;
  Object.assign(book, p.book);
  Object.assign(tidy, p.clean);
}
function loadCustom() {
  try {
    custom.value = parseProfiles(localStorage.getItem(profileKey));
  } catch {
    custom.value = [];
  }
}
function persistCustom() {
  try {
    localStorage.setItem(profileKey, profileList(custom.value));
  } catch {
    // Saved profiles are a convenience; the scan works without them.
  }
}
function saveCustom() {
  const name = profileName(naming.value ?? '');
  if (!name) return;
  const entry: ScanProfile = {
    name,
    base: base.value,
    source: source.value,
    mode: mode.value,
    resolution: resolution.value,
    paper: paper.value,
    format: format.value,
    cardPaper: cardPaper.value,
    customWidth: customPaper.width,
    customHeight: customPaper.height,
    book: { ...book },
    clean: { ...tidy },
  };
  const at = custom.value.findIndex((p) => p.name.toLowerCase() === name.toLowerCase());
  if (at >= 0) custom.value = custom.value.map((p, i) => (i === at ? entry : p));
  else {
    if (custom.value.length >= PROFILE_LIMIT) {
      naming.value = null;
      doubt.value = `There is room for ${PROFILE_LIMIT} saved profiles. Remove one first.`;
      return;
    }
    custom.value = [...custom.value, entry];
  }
  persistCustom();
  naming.value = null;
  profile.value = `custom:${name}`;
  told.value = `Profile “${name}” saved.`;
}
function removeCustom() {
  const own = currentCustom.value;
  if (!own) return;
  custom.value = custom.value.filter((p) => p.name.toLowerCase() !== own.name.toLowerCase());
  persistCustom();
  profile.value = own.base;
  told.value = `Profile “${own.name}” removed.`;
}
watch(device, (d) => {
  can.value = null;
  canError.value = null;
  tested.value = '';
  if (d) void ask(d);
});
watch(profile, (p) => {
  told.value = '';
  const own = custom.value.find((x) => `custom:${x.name}` === p);
  if (own) {
    applyProfile(own);
    return;
  }
  const kind = p as BaseProfile;
  if (kind === 'card' || kind === 'photos' || kind === 'book') source.value = glass.value ?? source.value;
  if (kind === 'photos') paper.value = '';
});

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** One request to the scanner. Pages arrive one by one and stay when the scan ends early. */
async function request(o: {
  feeder: boolean;
  quick?: boolean;
  source?: string;
  page?: (s: { file: OpenedFile; blank: boolean }) => void;
}) {
  busy.value = 'scanning';
  problem.value = '';
  doubt.value = '';
  told.value = '';
  const got: { file: OpenedFile; blank: boolean }[] = [];
  let whole = false;
  scanned.value = (file, blank) => {
    if (!file.handle) return;
    got.push({ file, blank });
    o.page?.({ file, blank });
  };
  try {
    const sent = await call('scan', {
      order: {
        device: device.value,
        source: (o.source ?? source.value) || undefined,
        mode: mode.value || undefined,
        resolution: (o.quick ? quick(can.value?.resolutions ?? []) : resolution.value) || undefined,
        paper: scanPaper(paper.value, customPaper, can.value),
        feeder: o.feeder,
      },
    });
    // The answer can overtake the last pages.
    for (let i = 0; i < 100 && got.length < sent; i++) await pause(50);
    whole = got.length === sent;
    if (!whole) problem.value = 'Some scanned pages did not arrive. Check the pages before scanning again.';
  } catch (e) {
    await pause(400);
    if (asError(e).code === 'cancelled') doubt.value = 'The scan was stopped. Finished pages are kept.';
    else problem.value = said(e);
  } finally {
    scanned.value = null;
    busy.value = '';
  }
  return { got, whole };
}
const work = async (f: () => Promise<unknown>) => {
  try {
    await f();
  } catch (e) {
    doubt.value = said(e);
  }
};

async function more() {
  if (!idle.value || !device.value) return;
  const from = sheets.value.length,
    oneSided = feeder.value && !bothSides(source.value);
  const { got, whole } = await request({
    feeder: feeder.value,
    page: (p) => sheets.value.push(sheet(p.file, p.blank)),
  });
  pile.value = grown(pile.value, from, got.length, !whole, oneSided);
  if (whole && bothSides(source.value) && got.length % 2)
    doubt.value = `${plural(got.length, 'side')} arrived, but every sheet has two. Check whether a side is missing.`;
  const fresh = sheets.value.slice(from);
  if (base.value === 'card' || base.value === 'photos') for (const s of fresh) await work(() => parts(s));
}
/** Takes photos or a card out of a scan of the glass. */
async function parts(s: Sheet) {
  const f = shown(s);
  if (!f) return;
  const found = await call('findThings', { handle: f.handle });
  if (base.value === 'card') {
    const card = [...found].sort((a, b) => size(b) - size(a))[0];
    if (card) await cut(s, [card]);
    else told.value = 'The edges of the card were not found. Open the page and cut it out by hand.';
  } else if (found.length) {
    await cut(s, found);
    told.value = `${plural(found.length, 'picture')} cut out. Open one to see the whole scan again.`;
  } else told.value = 'No separate pictures were found. Open the page and cut them out by hand.';
}
async function scanBacks() {
  const p = pile.value;
  if (!idle.value || !p) return;
  const at = p.from + p.count;
  const { got } = await request({
    feeder: true,
    page: (s) => sheets.value.splice(at + p.backs++, 0, sheet(s.file, s.blank)),
  });
  if (got.length && p.backs >= p.count) await sort();
}
/** Moves the backs between their fronts. */
async function sort() {
  const p = pile.value;
  if (!p?.backs) return;
  const fronts = sheets.value.slice(p.from, p.from + p.count),
    own = sheets.value.slice(p.from + p.count, p.from + p.count + p.backs),
    none = backs.without.split(/[\s,]+/).flatMap((n) => (Number(n) > 0 ? [Number(n) - 1] : []));
  sheets.value.splice(p.from, p.count + p.backs, ...interleave(fronts, own, backs.order === 'last', none, () => sheet(null)));
  pile.value = null;
  if (p.backs + new Set(none.filter((n) => n < p.count)).size !== p.count)
    doubt.value = `There are ${p.count} fronts but ${p.backs} backs. Check the order of the pages.`;
  if (backs.flip === 'top') await work(() => arrange(own, (e) => ({ turn: e.turn + 180 })));
}
const without = computed(() => {
  const p = pile.value;
  return waiting(p) ? p!.count - p!.backs : 0;
});
/** The order in which the backs of the first sheets come out, as an example. */
const example = computed(() => arriving(pile.value?.count ?? 0, backs.order === 'last').join(', '));
async function rescan() {
  const old = sheets.value[again.value];
  if (!idle.value || !old) return;
  const { got } = await request({ feeder: false }),
    g = got[0],
    at = sheets.value.findIndex((s) => s.id === old.id);
  if (!g || at < 0) return;
  // The earlier scan stays until the person has seen the new one.
  sheets.value[at] = { ...sheet(g.file, g.blank), earlier: old.file, whole: old.whole };
  again.value = -1;
}
async function preview() {
  if (!idle.value) return;
  const warning =
    feeder.value && !glass.value ? 'This scanner has no glass source; the preview takes one sheet from the feeder.' : '';
  const { got } = await request({ feeder: false, quick: true, source: glass.value ?? source.value });
  if (warning) told.value = warning;
  look.value = got[0]?.file ?? null;
}
function endLook() {
  if (look.value) forget(look.value);
  look.value = null;
}
/** Scans at full resolution and keeps only the marked parts. */
async function scanParts(p: Point[][]) {
  endLook();
  const { got } = await request({ feeder: false, source: glass.value ?? source.value }),
    g = got[0];
  if (!g) return;
  const s = sheet(g.file);
  sheets.value.push(s);
  pile.value = null;
  await work(() => cut(s, p));
}

// Timed scanning
let ring: (() => void) | null = null;
/** Scans again and again, with time in between to turn the page. */
async function series() {
  if (!idle.value) return;
  let on = true;
  const stopSeries = () => (on = false);
  halt = stopSeries;
  while (on && !closed) {
    left.value = 0;
    const { got, whole } = await request({ feeder: false }),
      g = got[0];
    if (g) {
      const s = sheet(g.file, g.blank);
      sheets.value.push(s);
      if (book.split) await work(() => cut(s, splitAt(Number(book.gutter ?? 50) / 100, book.rightFirst)));
    }
    if (!whole || !on) break;
    left.value = Math.max(1, Math.round(book.seconds ?? 8));
    while (left.value > 0 && on) {
      await new Promise<void>((r) => {
        const t = setTimeout(() => {
          ring = null;
          r();
        }, 1000);
        ring = () => {
          clearTimeout(t);
          ring = null;
          r();
        };
      });
      if (!on) break;
      if (!paused.value) left.value--;
    }
  }
  paused.value = false;
  left.value = -1;
  halt = ring = null;
}
let halt: (() => void) | null = null,
  closed = false;
function now() {
  paused.value = false;
  left.value = 1;
  ring?.();
}
function togglePause() {
  if (left.value > 0) paused.value = !paused.value;
}
async function stop() {
  halt?.();
  ring?.();
  paused.value = false;
  if (busy.value !== 'scanning') return;
  busy.value = 'stopping';
  await call('cancelScan').catch(report);
}

// Order
function changed() {
  pile.value = null;
  again.value = -1;
}
function remove(s: Sheet[]) {
  take(s);
  changed();
  if (open.value >= sheets.value.length) open.value = sheets.value.length - 1;
}
function move(i: number, by: number) {
  const [s] = sheets.value.splice(i, 1);
  if (s) sheets.value.splice(i + by, 0, s);
  changed();
}
function earlier(s: Sheet) {
  [s.file, s.earlier] = [s.earlier, s.file];
  Object.assign(s, { clean: null, edit: untouched(), notes: [], blank: false, flagged: false });
}
function toggleFlag(s: Sheet) {
  s.flagged = !s.flagged;
}
function duplicatePage(s: Sheet) {
  const at = sheets.value.findIndex((x) => x.id === s.id);
  if (at < 0) return;
  const copy = sheet(s.file, s.blank, s.whole);
  Object.assign(copy, {
    clean: s.clean,
    edit: { ...s.edit, corners: s.edit.corners?.map((p) => ({ ...p })) },
    notes: [...s.notes],
    earlier: s.earlier,
    flagged: s.flagged,
  });
  sheets.value.splice(at + 1, 0, copy);
  changed();
  told.value = `Page ${at + 1} duplicated.`;
}
async function insertPictures() {
  if (!idle.value) return;
  try {
    const got = await call('pickFiles', { many: true, kinds: ['image'] });
    if (!got.length) return;
    const added = got.map((f) => sheet(f));
    sheets.value.push(...added);
    changed();
    if (base.value === 'card' || base.value === 'photos') for (const s of added) await work(() => parts(s));
    told.value = `${plural(got.length, 'picture')} added as ${got.length === 1 ? 'a page' : 'pages'}.`;
  } catch (e) {
    report(e);
  }
}
const full = computed(() => sheets.value.filter((s) => s.file));
const order = computed(() => ({ ...tidy, turn: 0 }));
const orderly = computed(() => steps(order.value).length > 0);
/** Cleaning starts from the scan each time, so nothing is cleaned twice. Turns made by hand stay. */
const cleanUp = () => work(() => arrange(full.value, () => ({ ...tidy })));
const cleaned = computed(() => sheets.value.filter((s) => s.clean).length);
const scannedBytes = computed(() => full.value.reduce((n, s) => n + (shown(s)?.bytes ?? 0), 0));
/** Checks recognised words on the pages as they look now, before saving. */
async function reviewText() {
  if (!idle.value || !files.value.length || reviewing.value) return;
  reviewing.value = true;
  doubt.value = '';
  let id = '';
  try {
    const p = outputPlan({ format: 'pdf', pages: files.value.length, inputs: files.value.map((f) => f.name) });
    id = await call('start', {
      request: {
        schema: 1,
        inputs: files.value.map((f) => ({ handle: f.handle, revision: f.revision })),
        steps: p.steps,
        combine: true,
        pattern: 'Scan.pdf',
        resource: settings.resource,
      },
    });
    await track(id);
    const s = await finished(id),
      item = s.items[0],
      o = item?.outputs[0];
    if (!o) {
      if (item?.error) doubt.value = said(item.error);
      return;
    }
    const f = await identify(await call('useOutput', { handle: o.handle, keep: true }));
    openTool('review-ocr', [f]);
  } catch (e) {
    doubt.value = said(e);
  } finally {
    if (id) void dropJob(id);
    reviewing.value = false;
  }
}

// Results
watch(
  () => [base.value, full.value.length] as const,
  ([p]) => {
    if (p !== 'receipts') return;
    const day = today();
    for (const s of full.value) names.value[s.id] ??= `Receipt ${day} ${String(++named).padStart(3, '0')}`;
  },
);
let named = 0;
const ownNames = () => apart(full.value.map((s, i) => plain(names.value[s.id] ?? '') || `Receipt ${i + 1}`));
const plan = computed<OutputPlan | null>(() => {
  if (!full.value.length) return null;
  const kind = base.value,
    apartPages = kind === 'receipts';
  return outputPlan({
    format: format.value,
    pages: full.value.length,
    apart: apartPages,
    card: kind === 'card',
    cardPaper: cardPaper.value,
    names: apartPages ? ownNames() : undefined,
    inputs: full.value.map((s) => shown(s)?.name ?? ''),
    reading: { languages: settings.ocrLanguages, profile: settings.ocrProfile },
  });
});
const destFits = computed(() => !!dest.value && (dest.value.folder || (!plan.value?.several && (plan.value?.count ?? 0) <= 1)));
const destLabel = computed(() => (dest.value && destFits.value ? dest.value.name : 'Choose when saving'));
const chooseDestLabel = computed(() => (dest.value && destFits.value ? 'Change destination…' : 'Choose destination…'));
const createLabel = computed(() =>
  plan.value ? createWords(base.value === 'receipts', format.value, plan.value.count) : 'Create',
);
const planTitle = computed(() => {
  const p = plan.value;
  if (!p) return '';
  return `${p.several ? `At least ${plural(p.count, 'file')}` : plural(p.count, 'file')}: ${nameSummary(p.files)}`;
});
async function chooseDest() {
  const p = plan.value;
  if (!p || !idle.value) return;
  selectingDestination.value = true;
  try {
    const g = p.count === 1 && !p.several ? await call('pickSave', { name: p.files[0] ?? 'Scan.pdf' }) : await call('pickFolder');
    if (g) dest.value = g;
  } catch (e) {
    report(e);
  } finally {
    selectingDestination.value = false;
  }
}
const reading = ref(false);
async function readNames() {
  reading.value = true;
  doubt.value = '';
  let unclear = 0;
  try {
    for (const s of full.value) {
      const p = await call('recognise', {
        handle: shown(s)!.handle,
        page: 0,
        languages: settings.ocrLanguages,
        profile: settings.ocrProfile,
        detect: true,
      });
      const n = receiptName(lines(p));
      if (n) names.value[s.id] = n;
      else unclear++;
    }
    const all = ownNames();
    full.value.forEach((s, i) => (names.value[s.id] = all[i]!));
    told.value = unclear
      ? `${plural(unclear, 'receipt')} had no clear date or shop. Check every name.`
      : 'Compare every name with its receipt.';
  } catch (e) {
    doubt.value = said(e);
  } finally {
    reading.value = false;
  }
}
async function create() {
  const p = plan.value;
  if (!idle.value || !p || reading.value || (base.value === 'card' && full.value.length > 2)) return;
  submitting.value = true;
  const chosenDest = dest.value && (dest.value.folder || (!p.several && p.count <= 1)) ? dest.value : null;
  if (dest.value && !chosenDest) dest.value = null;
  try {
    const id = await call('start', {
      request: {
        schema: 1,
        inputs: files.value.map((f) => ({ handle: f.handle, revision: f.revision })),
        steps: p.steps,
        combine: p.combine,
        names: p.names,
        pattern: p.pattern,
        ...(chosenDest ? { destination: { grant: chosenDest.grant, conflict: settings.conflict } } : {}),
        resource: settings.resource,
      },
    });
    if (closed) {
      void dropJob(id);
      return;
    }
    job.value = id;
    jobsMade.add(id);
    jobDest.value = chosenDest;
    resultFormat.value = p.format;
    resultAt.value = 0;
    altTarget.value = '';
    void finished(id).catch(report);
  } catch (e) {
    report(e);
  } finally {
    submitting.value = false;
  }
}

// Results actions
const resultState = computed(() => (job.value ? jobs.get(job.value) : undefined));
const resultOutputs = computed(() => resultState.value?.items.flatMap((i) => i.outputs) ?? []);
const resultReady = computed(() => !!resultState.value && ended(resultState.value.state) && resultOutputs.value.length > 0);
const chosenOutput = computed(() => resultOutputs.value[resultAt.value] ?? resultOutputs.value[0]);
const actionKind = computed(() => {
  const name = chosenOutput.value?.name ?? '';
  return sourceType(name);
});
const resultDestination = computed(() => {
  if (!resultOutputs.value.length) return '';
  if (resultOutputs.value.every((o) => o.saved))
    return jobDest.value ? `Saved to ${jobDest.value.name}` : 'Saved to the folder you chose';
  return jobDest.value ? `Saves to ${jobDest.value.name}` : 'You choose when saving';
});
const altOptions = computed(() => {
  const kind = actionKind.value;
  return kind ? alternates(kind, resultFormat.value) : [];
});
const altLabel = computed(() => (altTarget.value ? outputById(altTarget.value).label : ''));
watch(
  () => resultOutputs.value.length,
  (n) => {
    if (resultAt.value >= n) resultAt.value = Math.max(0, n - 1);
  },
);
watch(job, () => {
  resultAt.value = 0;
  altTarget.value = '';
});
function compress(handle: string) {
  void compressResult(
    handle,
    () => activeId.value === props.id && resultState.value?.state === 'completed' && chosenOutput.value?.handle === handle,
  );
}
async function outputFile(o: OutputFile): Promise<OpenedFile> {
  return identify(await call('useOutput', { handle: o.handle, keep: true }));
}
async function openOutput(o: OutputFile) {
  try {
    const kind = sourceType(o.name);
    if (!kind) {
      await call('openOutput', { handle: o.handle });
      return;
    }
    await openFiles([await outputFile(o)]);
  } catch (e) {
    report(e);
  }
}
async function revealOutput(o: OutputFile) {
  if (!o.saved) return;
  try {
    await call('revealOutput', { handle: o.handle });
  } catch (e) {
    report(e);
  }
}
async function editOutput(o: OutputFile) {
  try {
    const f = await outputFile(o);
    openTool(sourceType(o.name) === 'pdf' ? 'edit-pdf' : 'resize-image', [f]);
  } catch (e) {
    report(e);
  }
}
async function fillSign(o: OutputFile) {
  try {
    const f = await outputFile(o);
    openTool(f.info?.type === 'pdf' && f.info.formFields ? 'fill-form' : 'add-content', [f]);
  } catch (e) {
    report(e);
  }
}
async function printOutput(o: OutputFile) {
  try {
    const f = await outputFile(o);
    if (f.info?.type !== 'pdf') return;
    const info: PdfInfo = f.info;
    printHandle.value = f.handle;
    printSource.value = { info: { value: info }, tab: { file: f, title: o.name }, ready: () => Promise.resolve(true) };
  } catch (e) {
    report(e);
  }
}
async function reviewOutput(o: OutputFile) {
  try {
    const f = await outputFile(o);
    openTool('review-ocr', [f]);
  } catch (e) {
    report(e);
  }
}
function closePrint() {
  printSource.value = null;
  const h = printHandle.value;
  printHandle.value = '';
  if (h) void call('forget', { handles: [h] }).catch(() => undefined);
}
async function convertTo(fmt: OutputFormat) {
  const sources = resultOutputs.value;
  if (!sources.length || converting.value) return;
  const kind = sourceType(sources[0]!.name);
  if (!kind) return;
  converting.value = true;
  let files: OpenedFile[] = [];
  try {
    files = await Promise.all(sources.map(outputFile));
    for (const f of files) temporary.add(f.handle);
    const p = convertPlan({
      source: kind,
      format: fmt,
      pages: files.length,
      inputs: files.map((f) => f.name),
      reading: { languages: settings.ocrLanguages, profile: settings.ocrProfile },
    });
    const old = job.value;
    const id = await call('start', {
      request: {
        schema: 1,
        inputs: files.map((f) => ({ handle: f.handle, revision: f.revision })),
        steps: p.steps,
        combine: p.combine,
        names: p.names,
        pattern: p.pattern,
        resource: settings.resource,
      },
    });
    await track(id);
    job.value = id;
    jobsMade.add(id);
    if (old && old !== id) {
      jobsMade.delete(old);
      void dropJob(old);
    }
    jobDest.value = null;
    resultFormat.value = fmt;
    resultAt.value = 0;
    altTarget.value = '';
    void finished(id)
      .then(async () => {
        for (const f of files) {
          temporary.delete(f.handle);
          await call('forget', { handles: [f.handle] }).catch(() => undefined);
        }
      })
      .catch(report);
  } catch (e) {
    for (const f of files) temporary.delete(f.handle);
    if (files.length) void call('forget', { handles: files.map((f) => f.handle) }).catch(() => undefined);
    report(e);
  } finally {
    converting.value = false;
  }
}
function back() {
  for (const id of jobsMade) void dropJob(id);
  jobsMade.clear();
  if (temporary.size) {
    void call('forget', { handles: [...temporary] }).catch(() => undefined);
    temporary.clear();
  }
  closePrint();
  job.value = '';
  jobDest.value = null;
  resultFormat.value = null;
  resultAt.value = 0;
  altTarget.value = '';
}
async function pick() {
  try {
    const f = await call('pickFiles', { many: true, kinds: ['image'] });
    if (f.length) openTool('images-to-pdf', f);
  } catch (e) {
    report(e);
  }
}
const step = computed(() => {
  if (again.value >= 0) return `Scan page ${again.value + 1} again`;
  if (base.value === 'card' && sheets.value.length < 2) return sheets.value.length ? 'Scan the other side' : 'Scan the front';
  return sheets.value.length ? 'Scan more' : 'Scan';
});
const place = computed(() => {
  if (base.value === 'card') return 'Lay the card on the glass, a little away from the edges.';
  if (base.value === 'photos') return 'Lay photos on the glass with some space between them.';
  if (base.value === 'book') return 'Lay the open book on the glass, then start the timed scan.';
  return 'Put the paper into the scanner, then choose Scan.';
});
const toCheck = computed(() => suspects(sheets.value).length);
onMounted(() => {
  loadCustom();
  void search();
});
onUnmounted(() => {
  closed = true;
  halt?.();
  ring?.();
  if (busy.value === 'scanning') void call('cancelScan').catch(() => undefined);
  scanned.value = null;
  endLook();
  back();
});
</script>
<template>
  <div class="scan">
    <div class="work">
      <header>
        <h1>Scan from a device</h1>
        <p class="muted">Pages stay on this computer until you save them</p>
      </header>
      <ol v-if="sheets.length" class="sheets scroll" aria-label="Scanned pages">
        <li v-for="(s, i) in sheets" :key="s.id" :class="{ empty: s.blank || !s.file, flagged: s.flagged, on: again === i }">
          <button v-if="shown(s)" type="button" class="view" :aria-label="`Look at page ${i + 1}`" @click="open = i">
            <FileThumb :key="shown(s)!.handle" :handle="shown(s)!.handle" :name="shown(s)!.name" :size="132" />
          </button>
          <span v-else class="hole"><AppIcon name="warning" :size="22" />This side is missing</span>
          <span class="num">Page {{ i + 1 }}</span>
          <span v-if="s.blank" class="tag"
            ><AppIcon name="warning" :size="14" />Looks empty<button
              type="button"
              class="link"
              :aria-label="`Page ${i + 1} is not empty`"
              @click="s.blank = false"
            >
              Keep
            </button></span
          >
          <span v-else-if="s.flagged" class="tag suspect-tag"
            ><AppIcon name="warning" :size="14" />Check this page<button
              type="button"
              class="link"
              :aria-label="`Page ${i + 1} is fine`"
              @click="s.flagged = false"
            >
              Fine
            </button></span
          >
          <span v-else-if="s.clean" class="tag muted"><AppIcon name="check" :size="14" />Changed</span>
          <span class="tools"
            ><button
              type="button"
              class="icon-btn"
              :aria-label="`Move page ${i + 1} back`"
              :disabled="!i || !idle"
              @click="move(i, -1)"
            >
              <AppIcon name="left" :size="16" /></button
            ><button
              type="button"
              class="icon-btn"
              :aria-label="`Move page ${i + 1} forward`"
              :disabled="i + 1 === sheets.length || !idle"
              @click="move(i, 1)"
            >
              <AppIcon name="chevron" :size="16" /></button
            ><button
              type="button"
              class="icon-btn"
              :class="{ flagged: s.flagged }"
              :aria-label="s.flagged ? `Clear check flag on page ${i + 1}` : `Flag page ${i + 1} for check`"
              :aria-pressed="!!s.flagged"
              :disabled="!idle"
              @click="toggleFlag(s)"
            >
              <AppIcon name="warning" :size="16" /></button
            ><button
              type="button"
              class="icon-btn"
              :aria-label="`Duplicate page ${i + 1}`"
              :disabled="!idle"
              @click="duplicatePage(s)"
            >
              <AppIcon name="copy" :size="16" /></button
            ><button
              type="button"
              class="icon-btn"
              :aria-label="`Scan page ${i + 1} again`"
              :aria-pressed="again === i"
              :disabled="!idle"
              @click="again = again === i ? -1 : i"
            >
              <AppIcon name="retry" :size="16" /></button
            ><button type="button" class="icon-btn" :aria-label="`Remove page ${i + 1}`" :disabled="!idle" @click="remove([s])">
              <AppIcon name="trash" :size="16" /></button
          ></span>
        </li>
      </ol>
      <div v-else class="stage">
        <AppIcon name="scan" :size="40" />
        <p>
          {{ busy === 'looking' ? 'Looking for scanners…' : busy ? 'Scanning…' : list?.devices.length ? place : 'No pages yet' }}
        </p>
      </div>
    </div>
    <aside class="inspector scroll" aria-label="Settings">
      <div v-if="job" class="stack">
        <ResultPanel :job="job" @again="back" />
        <section v-if="resultReady && chosenOutput" class="result-extra stack" aria-label="What you can do next">
          <p class="hint">
            <strong>{{ plural(resultOutputs.length, 'file') }}</strong>
          </p>
          <p class="hint">Destination: {{ resultDestination }}</p>
          <label v-if="resultOutputs.length > 1" class="field"
            ><span class="label">Actions for</span
            ><select v-model.number="resultAt" class="select" aria-label="File to act on">
              <option v-for="(o, i) in resultOutputs" :key="o.handle" :value="i">{{ o.name }}</option>
            </select></label
          >
          <div class="next">
            <button type="button" class="btn" :disabled="!actionKind && !chosenOutput.saved" @click="openOutput(chosenOutput)">
              <AppIcon name="open" :size="16" />Open
            </button>
            <button type="button" class="btn" :disabled="!chosenOutput.saved" @click="revealOutput(chosenOutput)">
              <AppIcon name="folder" :size="16" />Show in folder
            </button>
            <button v-if="actionKind" type="button" class="btn" @click="editOutput(chosenOutput)">
              <AppIcon name="pen" :size="16" />Edit
            </button>
            <button
              v-if="
                actionKind === 'pdf' &&
                resultState?.state === 'completed' &&
                resultState.items.every((i) => i.state === 'completed')
              "
              type="button"
              class="btn"
              @click="compress(chosenOutput.handle)"
            >
              Compress PDF
            </button>
            <button v-if="actionKind === 'pdf'" type="button" class="btn" @click="fillSign(chosenOutput)">
              <AppIcon name="signature" :size="16" />Fill &amp; Sign
            </button>
            <button v-if="actionKind === 'pdf'" type="button" class="btn" @click="printOutput(chosenOutput)">
              <AppIcon name="print" :size="16" />Print
            </button>
            <button v-if="actionKind === 'pdf'" type="button" class="btn" @click="reviewOutput(chosenOutput)">
              <AppIcon name="checklist" :size="16" />Check text
            </button>
          </div>
          <template v-if="altOptions.length">
            <label class="field"
              ><span class="label">Save another format</span
              ><select v-model="altTarget" class="select" aria-label="Save another format">
                <option value="">Choose…</option>
                <option v-for="c in altOptions" :key="c.id" :value="c.id">{{ c.label }}</option>
              </select></label
            >
            <button v-if="altTarget" type="button" class="btn wide" :disabled="converting" @click="convertTo(altTarget)">
              {{ converting ? 'Making…' : `Save as ${altLabel}` }}
            </button>
          </template>
        </section>
      </div>
      <div v-else class="stack form">
        <template v-if="list && !list.possible">
          <div class="note">
            <AppIcon name="info" :size="18" />Scanning from a device isn’t available on this system yet. This build has no scanner
            backend here. Scan with the program that came with your scanner or system, then add the pictures with Use picture
            files instead below.
          </div>
        </template>
        <template v-else-if="list && !list.installed">
          <div class="note">
            <AppIcon name="info" :size="18" />Scanning needs the SANE scanner software, which isn’t on this computer. On most
            Linux systems the package is called sane-utils or sane-backends. Install it, then choose Look again.
          </div>
          <button type="button" class="btn wide" :disabled="!!busy" @click="search">Look again</button>
        </template>
        <template v-else-if="list && !list.devices.length">
          <div class="note">
            <AppIcon name="info" :size="18" />No scanner was found. Connect it with a cable, switch it on and check that your
            account may use it. Scanners on a network aren’t searched, because this application never uses the network.
            <p v-if="used" class="hint">Last used: {{ deviceModel(used) }} · {{ used.id }}</p>
          </div>
          <button type="button" class="btn wide" :disabled="!!busy" @click="search">Look again</button>
        </template>
        <template v-else-if="list">
          <label class="field"
            ><span class="label">What you scan</span
            ><select v-model="profile" class="select" :disabled="!idle">
              <option v-for="(label, p) in baseProfiles" :key="p" :value="p">{{ label }}</option>
              <optgroup v-if="custom.length" label="Saved profiles">
                <option v-for="p in custom" :key="p.name" :value="`custom:${p.name}`">{{ p.name }}</option>
              </optgroup>
            </select></label
          >
          <div class="profile-links">
            <button type="button" class="link" :disabled="!idle" @click="naming = ''">Save profile…</button>
            <button v-if="currentCustom" type="button" class="link" :disabled="!idle" @click="removeCustom">
              Remove “{{ currentCustom.name }}”
            </button>
          </div>
          <label class="field"
            ><span class="label">Save as</span
            ><select v-model="format" class="select" :disabled="!idle">
              <option v-for="o in outputs" :key="o.id" :value="o.id">{{ o.label }}</option>
            </select>
            <span class="hint">{{ outputById(format).hint }}</span></label
          >
          <label class="field"
            ><span class="label">Scanner</span
            ><select v-model="device" class="select" :disabled="!idle" @change="tested = ''">
              <option v-for="d in list.devices" :key="d.id" :value="d.id">{{ d.name || d.id }}</option>
            </select></label
          >
          <div class="row">
            <button type="button" class="btn grow" :disabled="!device || !!busy" @click="testConnection">
              <AppIcon name="check" :size="16" />Test connection
            </button>
            <button type="button" class="btn" :disabled="!!busy" @click="search">
              <AppIcon name="retry" :size="16" />Refresh
            </button>
          </div>
          <p v-if="tested === 'ok'" class="note good" role="status"><AppIcon name="check" :size="16" />{{ testedNote }}</p>
          <div v-if="selectedDevice" class="note device" aria-live="polite">
            <AppIcon name="scan" :size="18" />
            <div>
              <strong class="clip">{{ selectedName }}</strong>
              <p class="hint">{{ selectedTransport }} · {{ selectedDevice.id }}</p>
              <p v-if="capabilityLine" class="hint">{{ capabilityLine }}</p>
              <p v-else-if="!busy && !canError" class="hint">Reading the scanner’s settings…</p>
            </div>
          </div>
          <div v-if="canError" class="note warn" role="alert">
            <AppIcon name="warning" :size="18" />
            <div>
              <strong>{{ canError.title }}</strong>
              <p>{{ canError.next }}</p>
              <p class="hint">Device: {{ selectedName }} · {{ selectedDevice?.id || device }}</p>
            </div>
          </div>
          <template v-if="can">
            <label v-if="can.sources.length" class="field"
              ><span class="label">Paper source</span
              ><select v-model="source" class="select" :disabled="!idle">
                <option v-for="s in can.sources" :key="s" :value="s">{{ sourceName(s) }}</option>
              </select></label
            >
            <div class="two">
              <label v-if="can.modes.length" class="field"
                ><span class="label">Colour</span
                ><select v-model="mode" class="select" :disabled="!idle">
                  <option v-for="m in can.modes" :key="m" :value="m">{{ modeName(m) }}</option>
                </select></label
              >
              <label v-if="can.resolutions.length" class="field"
                ><span class="label">Resolution</span
                ><select v-model="resolution" class="select" :disabled="!idle">
                  <option v-for="r in can.resolutions" :key="r" :value="r">{{ r }} DPI</option>
                </select></label
              >
            </div>
            <label v-if="can.width" class="field"
              ><span class="label">Paper size</span
              ><select v-model="paper" class="select" :disabled="!idle">
                <option v-for="p in scanPapers" :key="p.id" :value="p.id">{{ p.label }}</option>
              </select></label
            >
            <template v-if="paper === 'custom'">
              <div class="two">
                <label class="field"
                  ><span class="label">Width</span
                  ><NumberInput
                    v-model="customPaper.width"
                    unit="mm"
                    :min="10"
                    :max="customLimit?.width ?? 1000"
                    :disabled="!idle"
                /></label>
                <label class="field"
                  ><span class="label">Height</span
                  ><NumberInput
                    v-model="customPaper.height"
                    unit="mm"
                    :min="10"
                    :max="customLimit?.height ?? 1000"
                    :disabled="!idle"
                /></label>
              </div>
              <p class="hint">
                Scan area: {{ customArea.width }} × {{ customArea.height }} mm.<template v-if="customLimit">
                  This scanner accepts up to {{ customLimit.width }} × {{ customLimit.height }} mm.</template
                >
              </p>
            </template>
          </template>
          <button v-else-if="!busy && device" type="button" class="btn wide" @click="search">Look for scanners again</button>
          <template v-if="base === 'book'">
            <label class="field"
              ><span class="label">Time to turn the page</span
              ><NumberInput v-model="book.seconds" unit="s" :min="1" :max="120" :disabled="!idle"
            /></label>
            <ToggleSwitch v-model="book.split" label="Two pages at a time" hint="Cuts each scan at the split line" />
            <template v-if="book.split">
              <label class="field"
                ><span class="label">Split line</span
                ><NumberInput v-model="book.gutter" unit="%" :min="5" :max="95" :disabled="!idle"
              /></label>
              <div class="gutter-preview" aria-hidden="true">
                <span>Left</span><span>Right</span>
                <i :style="{ left: `${splitPercent(Number(book.gutter ?? 50) / 100)}%` }" />
              </div>
              <ToggleSwitch v-model="book.rightFirst" label="Right page first" />
            </template>
          </template>
          <button
            v-if="busy === 'scanning' || busy === 'stopping' || left >= 0"
            type="button"
            class="btn big wide"
            :disabled="busy === 'stopping'"
            @click="stop"
          >
            Stop scanning
          </button>
          <div v-if="left > 0" class="row">
            <button type="button" class="btn grow" @click="now">Scan now</button>
            <button type="button" class="btn grow" @click="togglePause">
              {{ paused ? 'Resume timed scan' : 'Pause timed scan' }}
            </button>
          </div>
          <template v-if="!busy && left < 0">
            <button
              v-if="base === 'book' && again < 0"
              type="button"
              class="btn big wide"
              :class="{ primary: !sheets.length }"
              :disabled="!idle || !can"
              @click="series"
            >
              Start timed scan
            </button>
            <button
              type="button"
              class="btn wide"
              :class="{ primary: base !== 'book' && (!sheets.length || again >= 0), big: base !== 'book' }"
              :disabled="!idle || !can"
              @click="again >= 0 ? rescan() : more()"
            >
              {{ step }}
            </button>
            <button v-if="can && again < 0" type="button" class="btn wide" :disabled="!idle" @click="preview">
              {{ feeder ? (glass ? 'Quick preview on the glass…' : 'Quick preview from the feeder…') : 'Quick preview…' }}
            </button>
            <p v-if="can && feeder && again < 0 && glass" class="hint">
              Quick preview uses the glass instead of the feeder, so no sheet is pulled through.
            </p>
            <p v-if="can && feeder && again < 0 && !glass" class="hint">
              This scanner only reports a feeder. A preview may pull one sheet through.
            </p>
          </template>
          <p v-if="canError && !tested" class="hint">
            Try Test connection, Refresh, or use picture files from your scanner’s own program below.
          </p>
          <fieldset v-if="pile && !busy" class="stack backs">
            <legend>Printed backs</legend>
            <label class="field"
              ><span class="label">Turn the pile</span
              ><select v-model="backs.flip" class="select">
                <option value="side">Like a page in a book</option>
                <option value="top">Over its top edge</option>
              </select></label
            >
            <label class="field"
              ><span class="label">Backs come</span
              ><select v-model="backs.order" class="select">
                <option value="last">Last sheet first</option>
                <option value="first">First sheet first</option>
              </select></label
            >
            <p class="hint">
              Take the {{ plural(pile.count, 'sheet') }} out as one pile without sorting them. Turn it
              {{ backs.flip === 'side' ? 'over sideways, so that the top edge stays at the top' : 'over its top edge' }}, and put
              it back so that the feeder pulls in
              {{
                backs.flip === 'side' ? 'the same edge as before' : 'the opposite edge; the backs are turned upright afterwards'
              }}. The backs should arrive as pages {{ example }}{{ pile.count > 3 ? ' and so on' : '' }}.
            </p>
            <template v-if="without">
              <p role="status">
                {{ pile.backs }} of {{ plural(pile.count, 'back') }} arrived. Scan the rest, or sort them in now.
              </p>
              <label class="field"
                ><span class="label">Sheets without a back</span
                ><input v-model="backs.without" class="input" placeholder="For example 2, 5" /><span class="hint"
                  >Counted from the first sheet. Left empty, the last sheets have none.</span
                ></label
              >
            </template>
            <button type="button" class="btn wide" :disabled="!idle" @click="scanBacks">
              {{ without ? 'Scan the other backs' : 'Scan the backs' }}
            </button>
            <button v-if="without" type="button" class="btn wide" :disabled="!idle" @click="sort">Sort the backs in now</button>
          </fieldset>
        </template>
        <p role="status" class="muted">
          {{
            working
              ? 'Working on the pages…'
              : left > 0
                ? paused
                  ? 'Paused. Next scan when you resume.'
                  : `Turn the page. Next scan in ${left} s`
                : busy === 'scanning'
                  ? `Scanning… ${sheets.length ? plural(sheets.length, 'page') : ''}`
                  : busy === 'stopping'
                    ? 'Stopping…'
                    : sheets.length
                      ? `${plural(sheets.length, 'page')}${empty.length ? `, ${empty.length} may be empty` : ''}${toCheck ? `, ${toCheck} to check` : ''}${scannedBytes ? `, ${bytes(scannedBytes)} on disk` : ''}`
                      : ''
          }}
        </p>
        <div v-if="problem" class="note warn" role="alert"><AppIcon name="warning" :size="18" />{{ problem }}</div>
        <div v-if="doubt" class="note warn" role="alert"><AppIcon name="warning" :size="18" />{{ doubt }}</div>
        <button v-if="problem && list?.installed && idle" type="button" class="btn wide" @click="search">
          Check the scanner again
        </button>
        <p v-if="told" class="hint" role="status">{{ told }}</p>
        <template v-if="sheets.length || gone.length">
          <button v-if="empty.length" type="button" class="btn wide" :disabled="!idle" @click="remove(empty)">
            Remove {{ plural(empty.length, 'empty page') }}
          </button>
          <button
            v-if="gone.length"
            type="button"
            class="btn wide"
            :disabled="!idle"
            @click="
              bringBack();
              changed();
            "
          >
            Bring back {{ plural(gone.length, 'removed page') }}
          </button>
        </template>
        <button type="button" class="btn wide" :disabled="!idle" @click="insertPictures">
          <AppIcon name="plus-page" :size="16" />Insert pictures as pages…
        </button>
        <template v-if="full.length">
          <details>
            <summary>Clean up</summary>
            <div class="stack">
              <ToggleSwitch v-model="tidy.upright" label="Turn upright" hint="By the letters on the page" />
              <ToggleSwitch v-model="tidy.level" label="Straighten" />
              <ToggleSwitch v-model="tidy.edges" label="Remove dark edges" />
              <ToggleSwitch v-model="tidy.holes" label="Remove punch holes" hint="Two or more in a row" />
              <label class="field"
                ><span class="label">Paper</span
                ><select v-model="tidy.look" class="select">
                  <option value="keep">As scanned</option>
                  <option value="colour">White, without shadows</option>
                  <option value="grey">White, greyscale</option>
                  <option value="black-white">Black and white</option>
                </select></label
              >
              <SliderField v-model="tidy.brightness" label="Brightness" :min="-100" :max="100" :rest="0" />
              <SliderField v-model="tidy.contrast" label="Contrast" :min="-100" :max="100" :rest="0" />
              <p class="hint">Higher contrast can bring out faint marks. Double-click a slider to reset it.</p>
              <button
                type="button"
                class="link"
                :disabled="!idle"
                @click="
                  tidy.brightness = 0;
                  tidy.contrast = 40;
                "
              >
                Bring out faint marks
              </button>
              <button type="button" class="btn wide" :disabled="!idle || !orderly" @click="cleanUp">
                Clean up {{ plural(full.length, 'page') }}
              </button>
              <button v-if="cleaned" type="button" class="btn wide" :disabled="!idle" @click="arrange(full, untouched())">
                Use all original scans
              </button>
              <button type="button" class="btn wide" :disabled="!idle || reviewing" @click="reviewText">
                <AppIcon name="checklist" :size="16" />{{ reviewing ? 'Preparing pages…' : 'Check recognised text…' }}
              </button>
              <p class="hint">The scans are kept, so you can compare each page and go back.</p>
            </div>
          </details>
          <template v-if="base === 'receipts'">
            <button type="button" class="btn wide" :disabled="!idle || reading" @click="readNames">
              {{ reading ? 'Reading…' : 'Suggest names from the text' }}
            </button>
            <label v-for="(s, i) in full" :key="s.id" class="field"
              ><span class="label">Name of receipt {{ i + 1 }}</span
              ><input v-model="names[s.id]" :disabled="!idle" class="input" maxlength="120"
            /></label>
          </template>
          <label v-if="base === 'card'" class="field"
            ><span class="label">Page</span
            ><select v-model="cardPaper" :disabled="!idle" class="select">
              <option value="a4">A4</option>
              <option value="letter">US Letter</option>
            </select></label
          >
          <p v-if="missing.length" class="hint">
            {{ plural(missing.length, 'missing side') }} will be left out. Scan a side again to fill its place.
          </p>
          <div v-if="plan" class="note plan" aria-live="polite">
            <AppIcon name="info" :size="18" />
            <div>
              <strong>{{ planTitle }}</strong>
              <p class="hint">{{ outputById(format).label }} · {{ outputById(format).hint }}</p>
              <p class="hint">
                Destination: {{ destLabel
                }}<template v-if="scannedBytes"> · Scanned pages use {{ bytes(scannedBytes) }} before saving</template>
              </p>
            </div>
          </div>
          <button type="button" class="btn wide" :disabled="!idle || !plan" @click="chooseDest">{{ chooseDestLabel }}</button>
          <button v-if="dest && destFits" type="button" class="link" :disabled="!idle" @click="dest = null">
            Save later instead
          </button>
          <button
            type="button"
            class="btn primary big wide"
            :disabled="!idle || reading || (base === 'card' && full.length > 2)"
            @click="create()"
          >
            {{ submitting ? 'Starting…' : createLabel }}
          </button>
          <p v-if="base === 'card' && full.length > 2" class="hint">A card has two sides. Remove the other pages.</p>
        </template>
        <button type="button" class="link" @click="pick">Use picture files instead</button>
      </div>
    </aside>
    <ScanPage v-if="look" title="Quick preview" :look="look" @close="endLook" @cut="scanParts" />
    <ScanPage
      v-if="opened?.file"
      :title="`Page ${open + 1}`"
      :sheet="opened"
      :first="open < 1"
      :last="open + 1 >= sheets.length"
      :busy="!idle"
      :can-clean="orderly"
      @close="open = -1"
      @go="open += $event"
      @turn="work(() => arrange([opened!], (e) => ({ turn: e.turn + $event })))"
      @upright="work(() => arrange([opened!], (e) => ({ upright: !e.upright })))"
      @clean="work(() => arrange([opened!], () => ({ ...tidy })))"
      @original="work(() => arrange([opened!], untouched()))"
      @corners="work(() => arrange([opened!], { corners: $event }))"
      @duplicate="duplicatePage(opened!)"
      @earlier="earlier(opened)"
      @flag="opened.flagged = !opened.flagged"
      @whole="
        join(opened);
        changed();
      "
      @cut="
        work(() => cut(opened!, $event));
        changed();
      "
    />
    <PrintDialog v-if="printSource" :source="printSource" @close="closePrint" />
    <ModalDialog v-if="naming !== null" title="Save scan profile" @close="naming = null">
      <form class="stack" @submit.prevent="saveCustom">
        <label class="field"
          ><span class="label">Profile name</span
          ><input v-model="naming" class="input" maxlength="60" autofocus placeholder="For example Invoices on A4"
        /></label>
        <p class="hint">Saved on this computer only. The scanner settings, clean-up and output format are kept.</p>
        <div class="actions">
          <button type="button" class="btn" @click="naming = null">Cancel</button>
          <button type="submit" class="btn primary" :disabled="!profileName(naming).trim()">Save profile</button>
        </div>
      </form>
    </ModalDialog>
  </div>
</template>
<style scoped>
.scan {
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
.inspector {
  padding: 28px 20px;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.form {
  gap: 18px;
}
.profile-links {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 12px;
  margin-top: -12px;
}
.gutter-preview {
  position: relative;
  display: flex;
  justify-content: space-between;
  padding: 18px 4px 2px;
  border-radius: var(--r-s);
  background: var(--sunken);
  color: var(--muted);
  font-size: 11px;
  overflow: hidden;
}
.gutter-preview i {
  position: absolute;
  top: 3px;
  bottom: 3px;
  width: 2px;
  translate: -1px 0;
  background: var(--action);
}
.result-extra {
  gap: 10px;
  padding-top: 4px;
  border-top: 1px solid var(--line);
}
.next {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.next .btn {
  width: 100%;
  justify-content: center;
}
.plan {
  align-items: start;
}
.suspect-tag {
  color: var(--warn);
}
.sheets li.flagged {
  outline: 1px solid var(--warn);
}
.icon-btn.flagged {
  color: var(--warn);
}
.stage {
  flex: 1;
  display: grid;
  place-content: center;
  justify-items: center;
  gap: 12px;
  border-radius: var(--r-l);
  background: var(--stage);
  color: var(--muted);
}
.sheets {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(168px, 1fr));
  align-content: start;
  gap: 16px;
  padding: 16px;
  border-radius: var(--r-l);
  background: var(--stage);
}
.sheets li {
  display: grid;
  justify-items: center;
  gap: 6px;
  padding: 12px 8px 8px;
  border-radius: var(--r-m, 8px);
  background: var(--panel);
}
.view {
  border-radius: var(--r-s);
}
.hole {
  display: grid;
  place-content: center;
  justify-items: center;
  gap: 8px;
  width: 132px;
  height: 132px;
  border: 1px dashed var(--line-strong);
  border-radius: var(--r-s);
  font-size: 13px;
  text-align: center;
}
.two {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}
.backs {
  gap: 12px;
  min-width: 0;
  padding: 12px;
  border: 1px solid var(--line);
  border-radius: var(--r);
}
legend {
  padding: 0 4px;
  font-weight: 600;
}
summary {
  font-weight: 600;
  cursor: pointer;
}
details > .stack {
  padding-top: 12px;
}
.sheets li.on {
  outline: 2px solid var(--focus);
}
.sheets li.empty {
  background: color-mix(in srgb, var(--panel) 80%, #ffa028);
}
.tag {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
}
.tools {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
}
.device {
  align-items: flex-start;
}
.device strong,
.device p {
  overflow-wrap: anywhere;
}
@media (max-width: 1100px) {
  .scan {
    grid-template-columns: minmax(0, 1fr) 288px;
  }
  .work {
    padding: 20px;
  }
  .inspector {
    padding: 20px 16px;
  }
}
</style>
