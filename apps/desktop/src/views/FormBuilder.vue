<script lang="ts">
import type { Area } from '@/bindings/Area';
import type { FieldKind } from '@/bindings/FieldKind';
import type { FieldRule } from '@/bindings/FieldRule';

export interface TemplateField {
  page: number;
  area: Area;
  kind: FieldKind;
  name: string;
  options: string[];
  required: boolean;
  tooltip: string;
  rule?: FieldRule;
}
export interface FormTemplate {
  name: string;
  width: number;
  height: number;
  fields: TemplateField[];
}
export interface TemplateSource {
  page: number;
  area: Area;
  kind: FieldKind;
  name: string;
  options: string[];
  required: boolean;
  tooltip: string;
  rule?: FieldRule;
  initial?: string;
}
export interface QuickMark {
  id: string;
  label: string;
  kind: FieldKind;
  options: string[];
  w: number;
  h: number;
  name: string;
  rule?: FieldRule;
}
export const quickMarks: QuickMark[] = [
  { id: 'check', label: 'Check', kind: 'checkbox', options: [], w: 14, h: 14, name: 'check' },
  { id: 'cross', label: 'Cross', kind: 'checkbox', options: ['Cross'], w: 14, h: 14, name: 'cross' },
  { id: 'circle', label: 'Circle', kind: 'checkbox', options: ['Circle'], w: 16, h: 16, name: 'circle' },
  { id: 'dot', label: 'Dot', kind: 'checkbox', options: ['Dot'], w: 14, h: 14, name: 'dot' },
  { id: 'date', label: 'Date', kind: 'date', options: [], w: 110, h: 20, name: 'date', rule: { date: 'd mmmm yyyy' } },
  { id: 'initials', label: 'Initials', kind: 'text', options: [], w: 60, h: 20, name: 'initials' },
];
const TEMPLATE_KEY = 'quirehut.form.templates.v1',
  templateKinds = new Set(['text', 'multiline', 'date', 'checkbox', 'radio', 'dropdown', 'list']),
  reckonings = new Set(['sum', 'product', 'average', 'least', 'greatest']);

const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
const object = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
function storage(): Storage | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage;
  } catch {
    return null;
  }
}

/** Places where text lines end, for snapping a field's bottom edge to a baseline. */
export function baselinesOf(content: { blocks?: { area: Area }[]; runs?: { area: Area }[] } | null | undefined): number[] {
  const seen = new Set<number>();
  for (const b of content?.blocks ?? []) seen.add(Math.round((b.area.y + b.area.h) * 10) / 10);
  for (const r of content?.runs ?? []) seen.add(Math.round((r.area.y + r.area.h) * 10) / 10);
  return [...seen].sort((a, b) => a - b);
}
export function snapArea(a: Area, width: number, height: number, lines: number[], threshold = 6): Area {
  let y = a.y;
  if (lines.length) {
    const bottom = a.y + a.h;
    let near: number | null = null,
      best = threshold + 0.001;
    for (const line of lines) {
      const d = Math.abs(line - bottom);
      if (d < best) {
        best = d;
        near = line;
      }
    }
    if (near !== null) {
      const ny = near - a.h;
      if (ny >= 0 && ny + a.h <= height) y = ny;
    }
  }
  const keep = (v: number, max: number) => Math.min(Math.max(0, v), Math.max(0, max));
  return {
    x: keep(Math.round(a.x * 2) / 2, width - a.w),
    y: keep(Math.round(y * 2) / 2, height - a.h),
    w: a.w,
    h: a.h,
  };
}
export function nudgeArea(a: Area, dx: number, dy: number, width: number, height: number): Area {
  const keep = (v: number, max: number) => Math.min(Math.max(0, v), Math.max(0, max));
  return { ...a, x: keep(a.x + dx, width - a.w), y: keep(a.y + dy, height - a.h) };
}

function cleanRule(raw: unknown): FieldRule | undefined {
  if (!object(raw)) return undefined;
  const rule: FieldRule = {};
  if (typeof raw.reckon === 'string' && reckonings.has(raw.reckon)) rule.reckon = raw.reckon as FieldRule['reckon'];
  if (Array.isArray(raw.from)) {
    const from = raw.from.filter((x): x is string => typeof x === 'string' && x.length <= 100).slice(0, 100);
    if (from.length) rule.from = from;
  }
  if (finite(raw.decimals) && Number.isInteger(raw.decimals) && raw.decimals >= 0 && raw.decimals <= 10)
    rule.decimals = raw.decimals;
  if (finite(raw.least)) rule.least = raw.least;
  if (finite(raw.most)) rule.most = raw.most;
  if (typeof raw.date === 'string' && raw.date.length <= 60) rule.date = raw.date;
  if (finite(raw.longest) && Number.isInteger(raw.longest) && raw.longest >= 1 && raw.longest <= 100000)
    rule.longest = raw.longest;
  return Object.keys(rule).length ? rule : undefined;
}
function cleanField(raw: unknown): TemplateField | null {
  if (!object(raw) || typeof raw.kind !== 'string' || !templateKinds.has(raw.kind) || typeof raw.name !== 'string') return null;
  if (!object(raw.area) || !finite(raw.area.x) || !finite(raw.area.y) || !finite(raw.area.w) || !finite(raw.area.h)) return null;
  if (raw.area.x < 0 || raw.area.y < 0 || raw.area.w < 1 || raw.area.h < 1) return null;
  if (!finite(raw.page) || !Number.isInteger(raw.page) || raw.page < 0 || raw.page > 1000) return null;
  const options = Array.isArray(raw.options)
    ? raw.options.filter((x): x is string => typeof x === 'string' && x.length <= 200).slice(0, 500)
    : [];
  return {
    page: raw.page,
    area: { x: raw.area.x, y: raw.area.y, w: raw.area.w, h: raw.area.h },
    kind: raw.kind as FieldKind,
    name: raw.name.trim().slice(0, 120) || 'field',
    options,
    required: raw.required === true,
    tooltip: typeof raw.tooltip === 'string' ? raw.tooltip.slice(0, 300) : '',
    rule: cleanRule(raw.rule),
  };
}
function cleanTemplate(raw: unknown): FormTemplate | null {
  if (!object(raw) || typeof raw.name !== 'string' || !raw.name.trim() || !finite(raw.width) || !finite(raw.height)) return null;
  if (raw.width < 1 || raw.height < 1 || raw.width > 50000 || raw.height > 50000) return null;
  const fields = Array.isArray(raw.fields)
    ? raw.fields
        .slice(0, 500)
        .map(cleanField)
        .filter((f): f is TemplateField => f !== null)
    : [];
  return { name: raw.name.trim().slice(0, 60), width: raw.width, height: raw.height, fields };
}
export function loadTemplates(): FormTemplate[] {
  const store = storage();
  if (!store) return [];
  try {
    const raw = store.getItem(TEMPLATE_KEY);
    if (!raw) return [];
    const list = JSON.parse(raw) as unknown;
    if (!Array.isArray(list)) return [];
    return list
      .slice(0, 50)
      .map(cleanTemplate)
      .filter((t): t is FormTemplate => t !== null);
  } catch {
    return [];
  }
}
/** Keeps only the layout: no answers, default values or signatures. */
export function templateFields(items: TemplateSource[]): TemplateField[] {
  return items
    .filter((i) => i.kind !== 'signature')
    .map((i) => ({
      page: i.page,
      area: { ...i.area },
      kind: i.kind,
      name: i.name.trim() || 'field',
      options: [...i.options],
      required: i.required,
      tooltip: i.tooltip,
      rule: i.rule ? { ...i.rule, ...(i.rule.from ? { from: [...i.rule.from] } : {}) } : undefined,
    }));
}
export function saveTemplate(name: string, width: number, height: number, items: TemplateSource[]): FormTemplate {
  const clean = name.trim().slice(0, 60);
  if (!clean) throw new Error('Give the template a name');
  if (!finite(width) || !finite(height) || width < 1 || height < 1) throw new Error('The page size is not known');
  const fields = templateFields(items);
  if (!fields.length) throw new Error('There are no fields to save');
  const list = loadTemplates().filter((t) => t.name !== clean);
  if (list.length >= 40) list.shift();
  const made: FormTemplate = { name: clean, width, height, fields };
  list.push(made);
  const store = storage();
  if (!store) throw new Error('Templates can’t be saved on this computer');
  try {
    store.setItem(TEMPLATE_KEY, JSON.stringify(list));
  } catch {
    throw new Error('Templates can’t be saved on this computer');
  }
  return made;
}
export function deleteTemplate(name: string): boolean {
  const store = storage();
  if (!store) return false;
  const left = loadTemplates().filter((t) => t.name !== name);
  try {
    if (left.length) store.setItem(TEMPLATE_KEY, JSON.stringify(left));
    else store.removeItem(TEMPLATE_KEY);
    return true;
  } catch {
    return false;
  }
}
/** Fits saved placements to the pages at hand and reports how they line up. */
export function mapTemplate(
  t: FormTemplate,
  sheets: { width: number; height: number }[],
  current: number,
): { fields: TemplateField[]; exact: boolean; scaled: boolean; outside: number } {
  let exact = true,
    scaled = false,
    outside = 0;
  const fields: TemplateField[] = [];
  for (const f of t.fields) {
    const targetPage = f.page < sheets.length ? f.page : Math.min(Math.max(0, current), Math.max(0, sheets.length - 1)),
      s = sheets[targetPage];
    if (!s) continue;
    const sx = s.width / t.width,
      sy = s.height / t.height,
      same = Math.abs(sx - 1) < 0.01 && Math.abs(sy - 1) < 0.01;
    if (!same) {
      exact = false;
      if (sx > 0 && sy > 0 && Number.isFinite(sx) && Number.isFinite(sy)) scaled = true;
    }
    const area = same ? { ...f.area } : { x: f.area.x * sx, y: f.area.y * sy, w: f.area.w * sx, h: f.area.h * sy };
    if (area.x < 0 || area.y < 0 || area.x + area.w > s.width + 0.5 || area.y + area.h > s.height + 0.5) outside++;
    fields.push({
      ...f,
      page: targetPage,
      area,
      options: [...f.options],
      rule: f.rule ? { ...f.rule, ...(f.rule.from ? { from: [...f.rule.from] } : {}) } : undefined,
    });
  }
  return { fields, exact, scaled, outside };
}
</script>

<script setup lang="ts">
/** Builds a form: suggested and drawn fields, their order, their help text, and what they calculate or accept. */
import { computed, onMounted, onUnmounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { PageKind } from '@/bindings/PageKind';
import type { FormField } from '@/bindings/FormField';
import type { NewField } from '@/bindings/NewField';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { Reckon } from '@/bindings/Reckon';
import type { Session } from '@/bindings/Session';
import AppIcon from '@/components/AppIcon.vue';
import AreaBox from '@/components/AreaBox.vue';
import FileList from '@/components/FileList.vue';
import NumberInput from '@/components/NumberInput.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import TileSurface from '@/components/TileSurface.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ToolShell from '@/components/ToolShell.vue';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { useJob } from '@/lib/job';
import { notify, report, settings, unsaved } from '@/lib/store';
import { forget } from '@/lib/tiles';
const props = defineProps<{ id: string; files: OpenedFile[] }>();
interface Item extends Required<Omit<NewField, 'rule'>> {
  key: number;
  /** The field of the document this stands for. */
  was: FormField | null;
  rule: FieldRule;
  /** Every place an existing radio button stands. */
  spots: Area[];
  /** New choices added to an existing radio group, leaving its export values alone. */
  extra: string[];
  /** The answer a new field starts with. */
  initial: string;
}
const kinds: [FieldKind, string, number, number][] = [
  ['text', 'Text', 180, 20],
  ['multiline', 'Several lines', 240, 70],
  ['date', 'Date', 110, 20],
  ['checkbox', 'Checkbox', 14, 14],
  ['radio', 'One of several', 120, 60],
  ['dropdown', 'Drop-down', 160, 20],
  ['list', 'List', 160, 60],
  ['signature', 'Signature', 200, 48],
];
const kindName = Object.fromEntries(kinds.map((k) => [k[0], k[1]])) as Record<FieldKind, string>;
const reckons: [Reckon, string][] = [
  ['sum', 'Sum'],
  ['product', 'Product'],
  ['average', 'Average'],
  ['least', 'Smallest'],
  ['greatest', 'Largest'],
];
const files = ref<OpenedFile[]>(props.files.slice(0, 1)),
  session = shallowRef<Session | null>(null),
  items = ref<Item[]>([]),
  gone = ref<string[]>([]),
  page = ref(0),
  at = ref(-1),
  kind = ref<FieldKind>('text'),
  busy = ref(false),
  desk = useTemplateRef<HTMLElement>('desk'),
  room = ref(600),
  baselines = ref<Record<number, number[]>>({}),
  pageKinds = ref<Record<number, PageKind>>({}),
  snap = ref(true),
  picked = ref<number[]>([]),
  newChoice = ref(''),
  templates = ref<ReturnType<typeof loadTemplates>>([]),
  templateName = ref(''),
  chosenTemplate = ref(''),
  confirmDeleteTemplate = ref(false),
  undoStack = ref<{ items: Item[]; gone: string[] }[]>([]);
let keys = 0,
  restoring = false;
const { job, starting, outputs, run, again } = useJob(props.id);
/** The fields as they were read from the file, to tell whether anything was laid out since. */
const asRead = ref('');
const layout = () => JSON.stringify([items.value, gone.value]);
unsaved.set(props.id, () => (job.value ? outputs.value.some((o) => !o.saved) : !!asRead.value && layout() !== asRead.value));
const file = computed(() => files.value.find((f) => f.handle && !f.error));
const sheets = computed(() => (session.value?.info.type === 'pdf' ? session.value.info.pages : [])),
  sheet = computed(() => sheets.value[page.value]),
  zoom = computed(() => (sheet.value ? Math.min(1.4, Math.max(0.4, (room.value - 12) / sheet.value.width)) : 1)),
  here = computed(() => items.value.filter((i) => i.page === page.value)),
  now = computed(() => items.value.find((i) => i.key === at.value));
const sizes = new ResizeObserver((e) => (room.value = e[0]?.contentRect.width || room.value));
watch(desk, (d) => {
  sizes.disconnect();
  if (d) sizes.observe(d);
});
function close() {
  if (session.value) {
    forget(session.value.session);
    void call('close', { session: session.value.session }).catch(() => undefined);
  }
  session.value = null;
  items.value = [];
  gone.value = [];
  asRead.value = '';
  at.value = -1;
  page.value = 0;
  baselines.value = {};
  pageKinds.value = {};
  undoStack.value = [];
  picked.value = [];
}
function cloneItem(i: Item): Item {
  return {
    ...i,
    area: { ...i.area },
    options: [...i.options],
    spots: i.spots.map((a) => ({ ...a })),
    extra: [...i.extra],
    rule: { ...i.rule, ...(i.rule.from ? { from: [...i.rule.from] } : {}) },
  };
}
function remember() {
  if (restoring) return;
  undoStack.value.push({ items: items.value.map(cloneItem), gone: [...gone.value] });
  if (undoStack.value.length > 50) undoStack.value.shift();
}
function undo() {
  const prev = undoStack.value.pop();
  if (!prev) return;
  restoring = true;
  items.value = prev.items;
  gone.value = prev.gone;
  picked.value = picked.value.filter((k) => items.value.some((i) => i.key === k));
  if (!items.value.some((i) => i.key === at.value)) at.value = -1;
  restoring = false;
}
function keyboard(e: KeyboardEvent) {
  const t = e.target;
  if (t instanceof HTMLElement && (t.closest('input, textarea, select') || t.isContentEditable)) return;
  const i = now.value;
  if (!i) return;
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'd') {
    e.preventDefault();
    duplicate(i);
    return;
  }
  if (i.was || !e.key.startsWith('Arrow')) return;
  const s = sheets.value[i.page];
  if (!s) return;
  const step = e.shiftKey ? 10 : 1,
    dx = e.key === 'ArrowLeft' ? -step : e.key === 'ArrowRight' ? step : 0,
    dy = e.key === 'ArrowUp' ? -step : e.key === 'ArrowDown' ? step : 0;
  e.preventDefault();
  remember();
  i.area = nudgeArea(i.area, dx, dy, s.width, s.height);
}
onMounted(() => {
  window.addEventListener('keydown', keyboard);
  refreshTemplates();
});
onUnmounted(() => {
  window.removeEventListener('keydown', keyboard);
  sizes.disconnect();
  turn++;
  close();
});
let turn = 0;
watch(
  file,
  async (f) => {
    const mine = ++turn;
    again();
    close();
    if (!f) return;
    busy.value = true;
    try {
      const s = await call('open', { handle: f.handle });
      if (mine !== turn) return void call('close', { session: s.session });
      session.value = s;
      const seen = new Map<string, Item>();
      for (let p = 0; p < sheets.value.length; p++) {
        const c = await call('page', { session: s.session, page: p });
        if (mine !== turn) return;
        pageKinds.value[p] = c.kind ?? 'text';
        baselines.value[p] = baselinesOf(c);
        for (const w of c.fields) {
          // A group of buttons is one field, shown at its first place.
          const old = seen.get(w.name);
          if (old) {
            if (w.typeName === 'radio') {
              old.spots.push(w.area);
              for (const o of w.options) if (!old.options.includes(o)) old.options.push(o);
            }
            continue;
          }
          const item: Item = {
            key: keys++,
            was: w,
            page: p,
            area: w.area,
            kind: w.typeName === 'date' ? 'date' : (w.kind ?? (w.typeName as FieldKind)),
            name: w.name,
            options: [...w.options],
            required: w.required,
            tooltip: w.label === w.name ? '' : w.label,
            rule: { ...w.rule },
            spots: w.typeName === 'radio' ? [w.area] : [],
            extra: [],
            initial: '',
          };
          seen.set(w.name, item);
          items.value.push(item);
        }
      }
      asRead.value = layout();
    } catch (e) {
      if (mine === turn) report(e);
    } finally {
      if (mine === turn) busy.value = false;
    }
  },
  { immediate: true },
);
const free = (base: string) => {
  let n = base;
  for (let i = 2; items.value.some((x) => x.name === n); i++) n = `${base}-${i}`;
  return n;
};
function put(f: NewField): Item {
  const i: Item = {
    key: keys++,
    was: null,
    page: f.page,
    area: f.area,
    kind: f.kind,
    name: free(f.name),
    options: f.options?.length ? f.options : ['radio', 'dropdown', 'list'].includes(f.kind) ? ['First', 'Second'] : [],
    required: f.required ?? false,
    tooltip: f.tooltip ?? '',
    rule: { ...(f.kind === 'date' ? { date: 'yyyy-mm-dd' } : {}), ...f.rule },
    spots: [],
    extra: [],
    initial: '',
  };
  items.value.push(i);
  return i;
}
function duplicate(i: Item) {
  remember();
  const s = sheets.value[i.page] ?? { width: 400, height: 600 },
    x = Math.max(0, Math.min(s.width - i.area.w, i.area.x + 12)),
    y = Math.max(0, Math.min(s.height - i.area.h, i.area.y + 12));
  const copy: Item = {
    key: keys++,
    was: null,
    page: i.page,
    area: { ...i.area, x, y },
    kind: i.kind,
    name: free(i.name),
    options: [...i.options],
    required: i.required,
    tooltip: i.tooltip,
    rule: { ...i.rule, ...(i.rule.from ? { from: [...i.rule.from] } : {}) },
    spots: [],
    extra: [],
    initial: i.initial,
  };
  items.value.push(copy);
  at.value = copy.key;
}
function add() {
  const s = sheet.value,
    [, , w, h] = kinds.find((k) => k[0] === kind.value)!;
  if (!s) return;
  remember();
  // Each new one lands a little lower, so none hides the last.
  const n = here.value.filter((i) => !i.was).length,
    y = Math.min(s.height - h, 40 + ((n * 34) % Math.max(1, s.height - 120)));
  at.value = put({ page: page.value, area: { x: 48, y, w, h }, kind: kind.value, name: kind.value }).key;
}
function movedField(i: Item, a: Area) {
  if (i.was) return;
  const s = sheet.value;
  if (!s) return;
  i.area = snap.value ? snapArea(a, s.width, s.height, baselines.value[i.page] ?? []) : a;
}
function placeMark(m: QuickMark) {
  const s = sheet.value;
  if (!s) return;
  remember();
  const base = now.value?.page === page.value ? now.value.area : null,
    n = here.value.filter((i) => !i.was).length;
  let area = base
    ? { x: base.x + base.w + 8, y: base.y, w: m.w, h: m.h }
    : { x: 48, y: 40 + ((n * 30) % Math.max(1, s.height - 100)), w: m.w, h: m.h };
  if (area.x + area.w > s.width) area = { ...area, x: 48, y: Math.min(s.height - m.h, area.y + 30) };
  area = snap.value ? snapArea(area, s.width, s.height, baselines.value[page.value] ?? []) : area;
  const item: Item = {
    key: keys++,
    was: null,
    page: page.value,
    area,
    kind: m.kind,
    name: free(m.name),
    options: [...m.options],
    required: false,
    tooltip: m.label,
    rule: m.rule ? { ...m.rule } : {},
    spots: [],
    extra: [],
    initial: '',
  };
  items.value.push(item);
  at.value = item.key;
  if (m.id === 'initials') kind.value = 'text';
}
async function readPage(p: number) {
  if (!session.value) return;
  const c = await call('page', { session: session.value.session, page: p });
  if (c) {
    pageKinds.value[p] = c.kind ?? 'text';
    baselines.value[p] = baselinesOf(c);
  }
}
async function recognise() {
  if (!session.value || busy.value) return;
  busy.value = true;
  let done = false;
  try {
    const s = await call('edit', {
      session: session.value.session,
      op: {
        op: 'ocr',
        languages: settings.ocrLanguages.length ? settings.ocrLanguages : ['eng'],
        mode: 'missing',
        profile: settings.ocrProfile,
      },
      extras: [],
    });
    if (s) session.value = s;
    await readPage(page.value);
    done = true;
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
  if (done) await suggest();
}
async function suggest() {
  if (!session.value) return;
  busy.value = true;
  try {
    const found = await call('suggestFields', { session: session.value.session, page: page.value });
    const over = (a: Area, b: Area) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
    const fresh = found.filter((f) => !here.value.some((i) => over(i.area, f.area)));
    if (fresh.length) remember();
    fresh.forEach(put);
    notify(
      fresh.length ? `${plural(fresh.length, 'field')} suggested` : 'No places to fill in were found on this page',
      fresh.length ? 'Check their names and places, and remove what you don’t need.' : 'You can add fields yourself.',
    );
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}
function remove(i: Item) {
  remember();
  if (i.was) gone.value.push(i.was.name);
  items.value = items.value.filter((x) => x !== i);
  picked.value = picked.value.filter((k) => k !== i.key);
  if (at.value === i.key) at.value = -1;
}
function togglePick(i: Item) {
  if (i.was) return;
  picked.value = picked.value.includes(i.key) ? picked.value.filter((k) => k !== i.key) : [...picked.value, i.key];
}
const alignable = computed(() => {
  const chosen = items.value.filter((i) => picked.value.includes(i.key) && !i.was && i.page === page.value);
  if (chosen.length >= 2) return chosen;
  const fresh = items.value.filter((i) => i.page === page.value && !i.was);
  return fresh.length >= 2 ? fresh : [];
});
function align(how: 'left' | 'right' | 'top' | 'bottom' | 'middle' | 'centre') {
  const list = alignable.value;
  if (list.length < 2) return;
  remember();
  const minX = Math.min(...list.map((i) => i.area.x)),
    maxRight = Math.max(...list.map((i) => i.area.x + i.area.w)),
    minY = Math.min(...list.map((i) => i.area.y)),
    maxBottom = Math.max(...list.map((i) => i.area.y + i.area.h));
  for (const i of list) {
    const a = i.area;
    if (how === 'left') i.area = { ...a, x: minX };
    else if (how === 'right') i.area = { ...a, x: maxRight - a.w };
    else if (how === 'top') i.area = { ...a, y: minY };
    else if (how === 'bottom') i.area = { ...a, y: maxBottom - a.h };
    else if (how === 'middle') i.area = { ...a, y: (minY + maxBottom) / 2 - a.h / 2 };
    else i.area = { ...a, x: (minX + maxRight) / 2 - a.w / 2 };
  }
}
function distribute(axis: 'x' | 'y') {
  const list = alignable.value;
  if (list.length < 3) return;
  remember();
  const sorted = [...list].sort((a, b) => (axis === 'x' ? a.area.x - b.area.x : a.area.y - b.area.y)),
    first = sorted[0]!,
    last = sorted.at(-1)!,
    start = axis === 'x' ? first.area.x : first.area.y,
    end = axis === 'x' ? last.area.x + last.area.w : last.area.y + last.area.h,
    total = sorted.reduce((n, i) => n + (axis === 'x' ? i.area.w : i.area.h), 0),
    gap = Math.max(0, (end - start - total) / (sorted.length - 1));
  let pos = start;
  for (const i of sorted) {
    if (axis === 'x') {
      i.area = { ...i.area, x: pos };
      pos += i.area.w + gap;
    } else {
      i.area = { ...i.area, y: pos };
      pos += i.area.h + gap;
    }
  }
}
function addChoice() {
  const i = now.value,
    o = newChoice.value.trim();
  if (!i || i.kind !== 'radio' || !o || o.toLowerCase() === 'off' || i.options.includes(o) || i.extra.includes(o)) return;
  i.extra.push(o);
  newChoice.value = '';
}
function dropChoice(o: string) {
  if (now.value) now.value.extra = now.value.extra.filter((x) => x !== o);
}
function move(i: Item, by: number) {
  const list = items.value,
    a = list.indexOf(i),
    b = a + by;
  if (b < 0 || b >= list.length) return;
  remember();
  [list[a], list[b]] = [list[b]!, list[a]!];
}
function choose(i: Item) {
  at.value = i.key;
  page.value = i.page;
}
const isText = computed(() => now.value && ['text', 'multiline'].includes(now.value.kind));
const isChoice = computed(() => now.value && ['radio', 'dropdown', 'list'].includes(now.value.kind));
const numeric = computed({
  get: () => now.value?.rule.decimals !== undefined && now.value.rule.decimals !== null,
  set: (on) => {
    if (!now.value) return;
    const { longest } = now.value.rule;
    now.value.rule = on ? { longest, decimals: 2 } : { longest };
  },
});
const startsTicked = computed({
  get: () => now.value?.initial === 'Yes',
  set: (on) => {
    if (now.value) now.value.initial = on ? 'Yes' : '';
  },
});
const others = computed(() => items.value.filter((i) => i.key !== at.value && i.kind === 'text'));
function setReckon(v: string) {
  const r = now.value?.rule;
  if (!r) return;
  r.reckon = (v || undefined) as Reckon | undefined;
  r.from = v ? (r.from ?? []) : [];
}
const lines = computed({
  get: () => now.value?.options.join('\n') ?? '',
  set: (v) => {
    if (now.value) now.value.options = v.split('\n');
  },
});
const tidy = (r: FieldRule): FieldRule =>
  Object.fromEntries(
    Object.entries(r).filter(([, v]) => v !== null && v !== undefined && v !== '' && !(Array.isArray(v) && !v.length)),
  );
const same = (a: FieldRule, b: FieldRule) => {
  const flat = (r: FieldRule) => JSON.stringify(Object.entries(tidy(r)).sort());
  return flat(a) === flat(b);
};
function steps(): Operation[] {
  const out: Operation[] = gone.value.map((name) => ({ op: 'delete-field', name }));
  const later: Operation[] = [];
  const names = new Map(items.value.flatMap((i) => (i.was && i.was.name !== i.name ? [[i.was.name, i.name] as const] : [])));
  const added: NewField[] = [];
  for (const i of items.value) {
    if (!i.was) {
      const { page: p, area, kind: k, required } = i;
      added.push({
        page: p,
        area,
        kind: k,
        name: i.name.trim(),
        options: i.options.map((o) => o.trim()).filter(Boolean),
        required,
        tooltip: i.tooltip.trim(),
        rule: tidy(i.rule),
      });
      continue;
    }
    const w = i.was,
      tip = w.label === w.name ? '' : w.label;
    if (i.name !== w.name || i.tooltip !== tip || i.required !== w.required)
      out.push({
        op: 'change-field',
        name: w.name,
        rename: i.name !== w.name ? i.name.trim() : undefined,
        tooltip: i.tooltip !== tip ? i.tooltip : undefined,
        required: i.required !== w.required ? i.required : undefined,
      });
    // Calculations follow a new name by themselves, so only a real change is written.
    const old = { ...w.rule, from: w.rule?.from?.map((f) => names.get(f) ?? f) };
    if (!same(i.rule, old)) later.push({ op: 'change-field', name: i.name.trim(), rule: tidy(i.rule) });
    if (i.kind === 'radio' && i.extra.length) {
      const places = i.spots.length ? i.spots : [i.area],
        last = places.at(-1)!,
        prev = places.length > 1 ? places.at(-2)! : null,
        step = prev ? Math.max(12, Math.abs(last.y - prev.y)) : Math.max(last.h + 4, 14),
        size = sheets.value[i.page] ?? { width: 400, height: 600 };
      i.extra.forEach((option, n) => {
        let x = last.x,
          y = last.y + step * (n + 1);
        if (y + last.h > size.height) {
          y = last.y;
          x = Math.min(size.width - last.w, last.x + (last.w + 4) * (n + 1));
        }
        added.push({
          page: i.page,
          area: { ...last, x: Math.max(0, x), y: Math.max(0, y) },
          kind: 'radio',
          name: i.name.trim(),
          options: [option],
          required: i.required,
          tooltip: i.tooltip.trim(),
        });
      });
    }
  }
  const defaults = items.value
    .filter((i) => !i.was && i.initial.trim())
    .map((i) => ({ name: i.name.trim(), value: i.initial.trim() }));
  if (added.length) out.push({ op: 'add-fields', fields: added });
  out.push(...later);
  if (defaults.length) out.push({ op: 'fill-form', values: defaults });
  if (items.value.length > 1) out.push({ op: 'order-fields', names: items.value.map((i) => i.name.trim()) });
  return out;
}
function rename(to: string) {
  const i = now.value;
  if (!i) return;
  for (const x of items.value) if (x.rule.from) x.rule.from = x.rule.from.map((f) => (f === i.name ? to : f));
  i.name = to;
}
const problem = computed(() => {
  const names = items.value.map((i) => i.name.trim());
  if (names.some((n) => !n)) return 'Every field needs a name';
  const twice = names.find((n, i) => names.indexOf(n) !== i);
  if (twice) return `Two fields are called ${twice}`;
  const calc = new Map(items.value.filter((i) => i.rule?.reckon).map((i) => [i.name.trim(), i.rule.from ?? []]));
  for (const [name, from] of calc) {
    if (from.includes(name)) return `${name} can’t calculate from itself`;
    const missing = from.find((f) => !names.includes(f));
    if (missing) return `${name} calculates from ${missing}, which is not a field`;
  }
  const state = new Map<string, number>(),
    stack: string[] = [];
  const visit = (n: string): string => {
    const s = state.get(n) ?? 0;
    if (s === 2) return '';
    if (s === 1) return [...stack.slice(stack.indexOf(n)), n].join(' → ');
    const from = calc.get(n);
    if (!from) return '';
    state.set(n, 1);
    stack.push(n);
    for (const d of from) {
      const cycle = visit(d);
      if (cycle) return cycle;
    }
    stack.pop();
    state.set(n, 2);
    return '';
  };
  for (const n of calc.keys()) {
    const cycle = visit(n);
    if (cycle) return `Calculations depend on each other: ${cycle}`;
  }
  for (const i of items.value) {
    if (
      !i.was &&
      i.initial.trim() &&
      ['dropdown', 'list', 'radio'].includes(i.kind) &&
      i.options.length &&
      !i.options.map((o) => o.trim()).includes(i.initial.trim())
    )
      return `${i.name} starts with a choice that is not in its list`;
  }
  return '';
});
function refreshTemplates() {
  templates.value = loadTemplates();
  if (!templates.value.some((t) => t.name === chosenTemplate.value)) chosenTemplate.value = templates.value[0]?.name ?? '';
}
function saveAsTemplate() {
  const s = sheet.value;
  if (!s) return;
  try {
    const made = saveTemplate(templateName.value, s.width, s.height, items.value);
    templateName.value = '';
    refreshTemplates();
    chosenTemplate.value = made.name;
    notify('Template saved', 'Only the field layout stays on this computer. Answers and signatures are not saved.');
  } catch (e) {
    notify('Template not saved', e instanceof Error ? e.message : 'The layout could not be stored.', 'error');
  }
}
function applyTemplate() {
  const t = templates.value.find((x) => x.name === chosenTemplate.value);
  if (!t || !sheet.value) return;
  remember();
  const fit = mapTemplate(t, sheets.value, page.value);
  for (const f of fit.fields) {
    const s = sheets.value[f.page] ?? sheet.value;
    const area = {
      ...f.area,
      x: Math.max(0, Math.min(s.width - f.area.w, f.area.x)),
      y: Math.max(0, Math.min(s.height - f.area.h, f.area.y)),
    };
    items.value.push({
      key: keys++,
      was: null,
      page: f.page,
      area,
      kind: f.kind,
      name: free(f.name),
      options: [...f.options],
      required: f.required,
      tooltip: f.tooltip,
      rule: { ...(f.kind === 'date' ? { date: 'yyyy-mm-dd' } : {}), ...(f.rule ?? {}) },
      spots: [],
      extra: [],
      initial: '',
    });
  }
  notify(
    `${plural(fit.fields.length, 'field')} added from the template`,
    fit.exact
      ? 'The page size and places match.'
      : fit.scaled
        ? 'The layout was scaled to fit this page.'
        : 'Check their places before saving.',
  );
  if (fit.outside) notify('Some template fields were outside the page', 'They were moved inside the page.');
}
function removeTemplate() {
  if (!chosenTemplate.value) return;
  if (!confirmDeleteTemplate.value) {
    confirmDeleteTemplate.value = true;
    return;
  }
  if (deleteTemplate(chosenTemplate.value)) notify('Template deleted', 'Fields already on the page stay.');
  else notify('Template not deleted', 'Templates can’t be changed on this computer', 'error');
  confirmDeleteTemplate.value = false;
  refreshTemplates();
}
function resetPage() {
  if (!here.value.some((i) => !i.was)) return;
  remember();
  items.value = items.value.filter((i) => i.was || i.page !== page.value);
  picked.value = picked.value.filter((k) => items.value.some((i) => i.key === k));
  if (at.value >= 0 && !items.value.some((i) => i.key === at.value)) at.value = -1;
}
function resetForm() {
  if (!items.value.some((i) => !i.was)) return;
  remember();
  items.value = items.value.filter((i) => i.was);
  picked.value = [];
  if (at.value >= 0 && !items.value.some((i) => i.key === at.value)) at.value = -1;
}
function save() {
  if (file.value && !problem.value) void run([file.value], steps(), '{stem}-form.pdf');
}
</script>
<template>
  <ToolShell title="Build a form" summary="Suggest, place and order fields, and add sums and checks">
    <FileList v-if="!session" v-model="files" :kinds="['pdf']" />
    <p v-if="busy && !session" class="muted" role="status">Reading the document…</p>
    <template v-if="session && sheet">
      <div class="row bar">
        <button
          type="button"
          class="icon-btn"
          aria-label="Previous page"
          title="Previous page"
          :disabled="page === 0"
          @click="page--"
        >
          <AppIcon name="left" :size="18" /></button
        ><span class="num">Page {{ page + 1 }} of {{ sheets.length }}</span
        ><button
          type="button"
          class="icon-btn"
          aria-label="Next page"
          title="Next page"
          :disabled="page + 1 >= sheets.length"
          @click="page++"
        >
          <AppIcon name="chevron" :size="18" /></button
        ><span class="grow" /><button type="button" class="link" @click="files = []">Use another file</button>
      </div>
      <div ref="desk" class="desk scroll">
        <TileSurface
          :key="page"
          :session="session.session"
          :version="session.version"
          :page="page"
          :width="sheet.width"
          :height="sheet.height"
          :zoom="zoom"
          :root="desk"
          :label="`Page ${page + 1}`"
          ><AreaBox
            v-for="i in here"
            :key="i.key"
            class="field-box"
            :area="i.area"
            :zoom="zoom"
            :max-w="sheet.width"
            :max-h="sheet.height"
            :min="8"
            :selected="i.key === at"
            :fixed="!!i.was || i.key !== at"
            :label="`Field ${i.name}`"
            @pick="at = i.key"
            @change="(a) => movedField(i, a)"
            ><span class="tag">{{ i.name }}</span></AreaBox
          ></TileSurface
        >
      </div>
    </template>
    <template #side>
      <ResultPanel v-if="job" :job="job" @again="again" />
      <form v-else class="stack form" @submit.prevent="save">
        <button type="button" class="btn wide" :disabled="!session || busy" @click="suggest">
          <AppIcon name="search" :size="18" />{{ busy ? 'Working…' : 'Suggest fields on this page' }}
        </button>
        <button
          v-if="['scan', 'graphics'].includes(pageKinds[page] ?? '')"
          type="button"
          class="btn wide"
          :disabled="!session || busy"
          @click="recognise"
        >
          <AppIcon name="scan-text" :size="18" />Recognise text, then find places
        </button>
        <div class="row">
          <select v-model="kind" class="select grow" aria-label="Kind of field">
            <option v-for="k in kinds" :key="k[0]" :value="k[0]">{{ k[1] }}</option></select
          ><button type="button" class="btn" :disabled="!session" @click="add">Add field</button>
        </div>
        <fieldset class="stack one">
          <legend class="label">Quick marks</legend>
          <div class="lineup">
            <button v-for="m in quickMarks" :key="m.id" type="button" class="btn" @click="placeMark(m)">
              {{ m.label }}
            </button>
          </div>
          <ToggleSwitch v-model="snap" label="Snap to baselines" />
          <p class="hint">
            Click a mark to place it, or drag a box on the page. Arrow keys nudge a chosen new field; Shift moves 10 points.
          </p>
        </fieldset>
        <details class="more">
          <summary>Templates on this computer</summary>
          <div class="stack">
            <label class="field"
              ><span class="label">Template name</span
              ><input v-model="templateName" class="input" placeholder="For example Tax form" /></label
            ><button type="button" class="btn" :disabled="!templateName.trim() || !session" @click="saveAsTemplate">
              Save layout as template
            </button>
            <template v-if="templates.length">
              <label class="field"
                ><span class="label">Saved template</span
                ><select v-model="chosenTemplate" class="select" aria-label="Saved template">
                  <option v-for="t in templates" :key="t.name" :value="t.name">{{ t.name }}</option>
                </select></label
              ><button type="button" class="btn" :disabled="!session || !chosenTemplate" @click="applyTemplate">
                Add template fields
              </button>
              <button type="button" class="btn" @click="removeTemplate">
                {{ confirmDeleteTemplate ? 'Confirm delete template' : 'Delete template' }}
              </button>
              <p v-if="confirmDeleteTemplate" class="hint">
                Only the saved layout is deleted. Fields already on the page stay.
                <button type="button" class="link" @click="confirmDeleteTemplate = false">Cancel</button>
              </p>
            </template>
            <p class="hint">Layouts are kept on this computer only. Answers, default values and signatures are never saved.</p>
          </div>
        </details>
        <div v-if="undoStack.length || items.some((i) => !i.was)" class="row wrap">
          <button type="button" class="btn" :disabled="!undoStack.length" @click="undo">Undo last change</button
          ><button type="button" class="btn" :disabled="!here.some((i) => !i.was)" @click="resetPage">Reset page</button
          ><button type="button" class="btn" :disabled="!items.some((i) => !i.was)" @click="resetForm">Reset form</button>
        </div>
        <template v-if="items.length">
          <h2>Order of the Tab key</h2>
          <ol class="order scroll">
            <li v-for="(i, n) in items" :key="i.key" :class="{ on: i.key === at }">
              <input
                type="checkbox"
                :checked="picked.includes(i.key)"
                :disabled="!!i.was"
                :aria-label="`Choose ${i.name} for lining up`"
                @change="togglePick(i)"
              /><button type="button" class="grow name" :aria-pressed="i.key === at" @click="choose(i)">
                <span class="clip">{{ i.name || 'No name' }}</span><span class="hint"
                  >{{ kindName[i.kind] ?? 'Button' }}, page {{ i.page + 1 }}</span
                ></button
              ><button type="button" class="icon-btn" :aria-label="`Move ${i.name} up`" :disabled="!n" @click="move(i, -1)">
                <AppIcon name="up" :size="15" /></button
              ><button
                type="button"
                class="icon-btn"
                :aria-label="`Move ${i.name} down`"
                :disabled="n === items.length - 1"
                @click="move(i, 1)"
              >
                <AppIcon name="down" :size="15" /></button
              ><button type="button" class="icon-btn" :aria-label="`Duplicate ${i.name}`" @click="duplicate(i)">
                <AppIcon name="copy" :size="15" /></button
              ><button type="button" class="icon-btn" :aria-label="`Remove ${i.name}`" @click="remove(i)">
                <AppIcon name="close" :size="15" />
              </button>
            </li>
          </ol>
          <fieldset v-if="alignable.length >= 2" class="stack one">
            <legend class="label">Line up new fields</legend>
            <div class="lineup">
              <button type="button" class="btn" aria-label="Align left" @click="align('left')">Left</button
              ><button type="button" class="btn" aria-label="Align centres" @click="align('centre')">Centres</button
              ><button type="button" class="btn" aria-label="Align right" @click="align('right')">Right</button
              ><button type="button" class="btn" aria-label="Align top" @click="align('top')">Top</button
              ><button type="button" class="btn" aria-label="Align middles" @click="align('middle')">Middles</button
              ><button type="button" class="btn" aria-label="Align bottom" @click="align('bottom')">Bottom</button
              ><button type="button" class="btn" aria-label="Space evenly across" @click="distribute('x')">Space across</button
              ><button type="button" class="btn" aria-label="Space evenly down" @click="distribute('y')">Space down</button>
            </div>
            <p class="hint">Existing fields stay where they are. Tick more than one new field to choose a group.</p>
          </fieldset>
        </template>
        <fieldset v-if="now" class="stack one">
          <legend class="label">{{ kindName[now.kind] ?? 'Field' }}</legend>
          <label class="field"
            ><span class="label">Name</span
            ><input :value="now.name" class="input" @input="rename(($event.target as HTMLInputElement).value)"
          /></label>
          <label class="field"
            ><span class="label">Help text</span
            ><input v-model="now.tooltip" class="input" placeholder="Read aloud by screen readers"
          /></label>
          <template v-if="now.kind === 'radio' && now.was">
            <div class="field">
              <span class="label">Saved choices</span>
              <p class="hint">Existing choices keep their export values.</p>
              <div class="row wrap">
                <span v-for="o in now.options" :key="o" class="chip">{{ o }}</span>
              </div>
            </div>
            <div v-if="now.extra.length" class="field">
              <span class="label">New choices</span>
              <div class="row wrap">
                <span v-for="o in now.extra" :key="o" class="chip"
                  >{{ o }}
                  <button type="button" class="link" :aria-label="`Remove new choice ${o}`" @click="dropChoice(o)">
                    Remove
                  </button></span
                >
              </div>
            </div>
            <div class="row">
              <input
                v-model="newChoice"
                class="input grow"
                aria-label="Add a choice"
                placeholder="Choice name"
                @keydown.enter.prevent="addChoice"
              /><button type="button" class="btn" :disabled="!newChoice.trim()" @click="addChoice">Add choice</button>
            </div>
          </template>
          <label v-else-if="isChoice && !now.was" class="field"
            ><span class="label">Choices, one on each line</span><textarea v-model="lines" class="input" rows="3" />
          </label>
          <ToggleSwitch v-model="now.required" label="Required" />
          <template v-if="!now.was">
            <label v-if="['text', 'multiline', 'date'].includes(now.kind)" class="field"
              ><span class="label">Start filled with</span><input v-model="now.initial" class="input"
            /></label>
            <ToggleSwitch v-else-if="now.kind === 'checkbox'" v-model="startsTicked" label="Start ticked" />
            <label v-else-if="['radio', 'dropdown', 'list'].includes(now.kind) && now.options.length" class="field"
              ><span class="label">Start filled with</span
              ><select v-model="now.initial" class="select">
                <option value="">Blank</option>
                <option v-for="o in now.options" :key="o" :value="o">{{ o }}</option>
              </select></label
            >
          </template>
          <label v-if="now.kind === 'date'" class="field"
            ><span class="label">Written as</span
            ><select v-model="now.rule.date" class="select">
              <option
                v-for="d in new Set([now.rule.date, 'yyyy-mm-dd', 'dd/mm/yyyy', 'mm/dd/yyyy', 'dd.mm.yyyy', 'd mmmm yyyy'])"
                :key="d ?? ''"
              >
                {{ d }}
              </option>
            </select></label
          >
          <div v-if="now.was?.script" class="note">
            <AppIcon name="info" :size="18" />This field has its own script. It is never run and stays as it is.
          </div>
          <template v-else-if="isText">
            <label class="field"
              ><span class="label">Most characters</span
              ><NumberInput
                :model-value="now.rule.longest ?? null"
                :min="1"
                label="Most characters"
                @update:model-value="now.rule.longest = $event ?? undefined"
            /></label>
            <ToggleSwitch v-if="now.kind === 'text'" v-model="numeric" label="Numbers only" />
            <template v-if="numeric">
              <label class="field"
                ><span class="label">Digits after the point</span
                ><NumberInput
                  :model-value="now.rule.decimals ?? null"
                  :min="0"
                  :max="10"
                  label="Digits after the point"
                  @update:model-value="now.rule.decimals = $event ?? 0"
              /></label>
              <div class="row">
                <label class="field grow"
                  ><span class="label">Smallest</span
                  ><NumberInput
                    :model-value="now.rule.least ?? null"
                    label="Smallest"
                    @update:model-value="now.rule.least = $event ?? undefined" /></label
                ><label class="field grow"
                  ><span class="label">Largest</span
                  ><NumberInput
                    :model-value="now.rule.most ?? null"
                    label="Largest"
                    @update:model-value="now.rule.most = $event ?? undefined"
                /></label>
              </div>
              <label class="field"
                ><span class="label">Calculate</span
                ><select
                  class="select"
                  aria-label="Calculate"
                  :value="now.rule.reckon ?? ''"
                  @change="setReckon(($event.target as HTMLSelectElement).value)"
                >
                  <option value="">No, it is typed</option>
                  <option v-for="r in reckons" :key="r[0]" :value="r[0]">{{ r[1] }}</option>
                </select></label
              >
              <div v-if="now.rule.reckon" class="stack from" role="group" aria-label="Calculate from">
                <label v-for="o in others" :key="o.key" class="row"
                  ><input v-model="now.rule.from" type="checkbox" :value="o.name" />{{ o.name }}</label
                >
                <p v-if="!others.length" class="hint">Add the fields with the numbers first.</p>
              </div>
            </template>
          </template>
        </fieldset>
        <p v-if="problem" class="bad" role="alert">{{ problem }}</p>
        <button
          type="submit"
          class="btn primary big wide"
          :disabled="!session || starting || !!problem || !(items.length || gone.length)"
        >
          Make the form
        </button>
        <p class="hint centre">{{ file ? 'Your original stays unchanged.' : 'Add a file to begin' }}</p>
      </form>
    </template>
  </ToolShell>
</template>
<style scoped>
.bar {
  align-items: center;
  font-size: 13.5px;
}
.desk {
  flex: 1;
  min-height: 0;
  background: var(--stage);
  border-radius: var(--r);
  padding: 6px;
}
.field-box {
  background: rgb(17 100 73 / 0.14);
}
.tag {
  position: absolute;
  left: 0;
  bottom: 100%;
  max-width: 180px;
  padding: 0 4px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11px;
  line-height: 15px;
  background: #116449;
  color: #fff;
  pointer-events: none;
}
.form {
  gap: 16px;
}
.order {
  display: grid;
  gap: 2px;
  max-height: 230px;
  margin: 0 -6px;
}
.order li {
  display: flex;
  align-items: center;
  border-radius: var(--r);
  padding: 2px 4px;
}
.order li:hover {
  background: var(--sunken);
}
.order .on {
  background: var(--tint);
  color: var(--tint-ink);
}
.order .icon-btn {
  width: 24px;
  height: 28px;
}
.name {
  display: grid;
  text-align: left;
  min-width: 0;
  font-size: 13.5px;
  padding: 3px 4px;
}
.one {
  gap: 12px;
  border: 0;
  padding: 14px 0 0;
  border-top: 1px solid var(--line);
}
.one legend {
  float: left;
}
.one legend + * {
  clear: both;
}
.from {
  gap: 6px;
  font-size: 13.5px;
}
.centre {
  text-align: center;
}
.lineup {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
}
.wrap {
  flex-wrap: wrap;
  gap: 6px;
}
.chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 8px;
  border: 1px solid var(--line);
  border-radius: 999px;
  font-size: 12.5px;
}
</style>
