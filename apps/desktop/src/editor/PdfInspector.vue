<script lang="ts">
import type { FormField } from '@/bindings/FormField';

export type FormIssue = {
  name: string;
  kind: 'missing' | 'rule' | 'overflow' | 'limit' | 'script' | 'xfa' | 'signed' | 'locked';
  text: string;
};

/** Reads a number as typed, with grouping signs or a comma decimal mark. */
export function numberValue(input: string): number | null {
  let t = input.trim().replace(/[\s\u00a0\u202f]/g, '');
  if (!t) return null;
  const dot = t.lastIndexOf('.'),
    comma = t.lastIndexOf(',');
  let point = -1;
  if (dot >= 0 && comma >= 0) point = Math.max(dot, comma);
  else if (comma >= 0) {
    const grouped = t.split(',').length > 2 || (t.length - comma === 4 && /^\d{1,3}(,\d{3})+$/.test(t));
    if (!grouped) point = comma;
  } else if (dot >= 0) {
    const grouped = t.split('.').length > 2 || (t.length - dot === 4 && /^\d{1,3}(\.\d{3})+$/.test(t));
    if (!grouped) point = dot;
  }
  let plain = '';
  for (let i = 0; i < t.length; i++) {
    const c = t[i]!;
    if (c === '.' || c === ',') {
      if (i === point) plain += '.';
    } else plain += c;
  }
  if (!/^[-+]?(?:\d+\.?\d*|\.\d+)$/.test(plain)) return null;
  const n = Number(plain);
  return Number.isFinite(n) ? n : null;
}

/** Matches the date shapes the form rules know, without judging the calendar. */
export function dateMatches(value: string, pattern: string): boolean {
  if (!/yyyy|mmmm|mm|dd/i.test(pattern)) return true;
  let source = '';
  for (let i = 0; i < pattern.length;) {
    const rest = pattern.slice(i).toLowerCase();
    if (rest.startsWith('yyyy')) {
      source += '\\d{4}';
      i += 4;
    } else if (rest.startsWith('mmmm')) {
      source += '[A-Za-z]+';
      i += 4;
    } else if (rest.startsWith('mm')) {
      source += '\\d{1,2}';
      i += 2;
    } else if (rest.startsWith('dd')) {
      source += '\\d{1,2}';
      i += 2;
    } else if (rest.startsWith('m') || rest.startsWith('d')) {
      source += '\\d{1,2}';
      i += 1;
    } else {
      source += pattern[i]!.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      i++;
    }
  }
  try {
    return new RegExp(`^${source}$`).test(value.trim());
  } catch {
    return true;
  }
}

/** A cautious guess whether text will be shrunk or lost in its box. */
export function estimateOverflow(f: FormField, value: string): boolean {
  if (
    !value ||
    (!['text', 'multiline', 'date', 'comb'].includes(f.typeName) &&
      f.kind !== 'text' &&
      f.kind !== 'multiline' &&
      f.kind !== 'date')
  )
    return false;
  const w = Math.max(1, f.area.w - 4),
    h = Math.max(1, f.area.h - 4),
    size = Math.min(12, Math.max(4, Math.min(14, f.area.h * 0.65)));
  if (f.typeName === 'comb' && f.rule?.longest) return value.length > f.rule.longest;
  if (f.kind === 'multiline') {
    const lines = value.replace(/\r\n/g, '\n').split('\n'),
      perLine = Math.max(1, Math.floor(w / (size * 0.55))),
      count = lines.reduce((n, l) => n + Math.max(1, Math.ceil(l.length / perLine)), 0);
    return count * size * 1.2 > h + 1;
  }
  return value.length * size * 0.55 > w + 1;
}

/** What a person should check before applying or saving their answers. */
export function reviewForm(
  fields: FormField[],
  entries: Record<string, string>,
  opts: { signed?: boolean; xfa?: boolean } = {},
): FormIssue[] {
  const out: FormIssue[] = [],
    seen = new Set<string>();
  for (const f of fields) {
    if (seen.has(f.name)) continue;
    seen.add(f.name);
    const current = Object.prototype.hasOwnProperty.call(entries, f.name)
      ? (entries[f.name] ?? '')
      : f.typeName === 'password'
        ? ''
        : f.value;
    if (f.required && !f.readOnly && !f.rule?.reckon && !current.trim())
      out.push({ name: f.name, kind: 'missing', text: `“${f.name}” is required` });
    if (f.script)
      out.push({ name: f.name, kind: 'script', text: `“${f.name}” has a script. It is never run; check its value yourself` });
    if (!current.trim() || f.typeName === 'password') continue;
    const r = f.rule ?? {};
    if (r.longest && current.length > r.longest)
      out.push({ name: f.name, kind: 'limit', text: `“${f.name}” holds at most ${r.longest} characters` });
    const numeric = (r.decimals !== undefined && r.decimals !== null) || r.least !== undefined || r.most !== undefined;
    if (numeric) {
      const n = numberValue(current);
      if (n === null) out.push({ name: f.name, kind: 'rule', text: `“${f.name}” needs a number` });
      else if (r.least !== undefined && n < r.least)
        out.push({ name: f.name, kind: 'rule', text: `“${f.name}” needs ${r.least} or more` });
      else if (r.most !== undefined && n > r.most)
        out.push({ name: f.name, kind: 'rule', text: `“${f.name}” needs ${r.most} or less` });
    } else if (r.date && !dateMatches(current, r.date)) {
      out.push({ name: f.name, kind: 'rule', text: `“${f.name}” needs a date written as ${r.date}` });
    }
    if (
      f.options.length &&
      f.typeName !== 'editable-dropdown' &&
      (f.kind === 'dropdown' || f.kind === 'list') &&
      (f.typeName === 'multi-list' ? current.split('\n').filter(Boolean) : [current]).some((v) => !f.options.includes(v))
    )
      out.push({ name: f.name, kind: 'rule', text: `“${f.name}” has a choice that is not in its list` });
    if (estimateOverflow(f, current)) out.push({ name: f.name, kind: 'overflow', text: `“${f.name}” may not fit its box` });
  }
  if (opts.xfa) out.push({ name: '', kind: 'xfa', text: 'This form uses XFA. It can’t be filled safely here' });
  if (opts.signed)
    out.push({
      name: '',
      kind: 'signed',
      text: 'This document is signed. Applying entries or saving a new copy removes its signature',
    });
  return out;
}

/** What making field values permanent will lose. */
export function flattenLosses(fields: FormField[]): string[] {
  const out = [
    'Fields become fixed content and can no longer be filled or exported.',
    'Calculations and input rules stop. Current values stay as plain text.',
    'Field appearances are painted onto the page. Empty fields disappear.',
  ];
  if (fields.some((f) => f.script)) out.push('Scripts are never run. They are removed.');
  if (fields.some((f) => f.typeName === 'signature')) out.push('Empty signature fields are removed.');
  return out;
}

/** Fields whose reopened value differs from what was entered. */
export function mismatchedValues(fields: FormField[], wanted: Record<string, string>): string[] {
  const out: string[] = [];
  for (const [name, value] of Object.entries(wanted)) {
    const f = fields.find((x) => x.name === name);
    if (!f || f.typeName === 'password') continue;
    const got = f.value.trim(),
      want = value.trim();
    if (!got && want) {
      out.push(name);
      continue;
    }
    if (got === want || f.rule?.date || f.rule?.reckon) continue;
    const a = numberValue(got),
      b = numberValue(want);
    if (a !== null && b !== null && Math.abs(a - b) < 1e-9) continue;
    out.push(name);
  }
  return out;
}

export interface SummaryField {
  name: string;
  page: number | null;
}
export interface FormSummary {
  total: number;
  filled: number;
  requiredMissing: SummaryField[];
  unsigned: string[];
  nextMissing: SummaryField | null;
}
/** What remains before a fill-in can be called complete. */
export function summarizeForm(fields: FormField[], entries: Record<string, string>): FormSummary {
  const seen = new Set<string>(),
    unique: FormField[] = [];
  for (const f of fields) {
    if (seen.has(f.name)) continue;
    seen.add(f.name);
    unique.push(f);
  }
  const value = (f: FormField) =>
      Object.prototype.hasOwnProperty.call(entries, f.name) ? (entries[f.name] ?? '') : f.typeName === 'password' ? '' : f.value,
    empty = (f: FormField) => {
      const v = value(f).trim().toLowerCase();
      return !v || (f.kind === 'checkbox' && ['off', 'false', 'no', '0'].includes(v));
    },
    fillable = unique.filter((f) => !['signature', 'button', 'unknown'].includes(f.typeName)),
    requiredMissing = unique
      .filter((f) => f.required && !f.readOnly && f.typeName !== 'signature' && empty(f))
      .map((f) => ({ name: f.name, page: f.page })),
    blank = unique.filter((f) => fillable.includes(f) && !f.readOnly && empty(f)),
    unsigned = unique.filter((f) => f.typeName === 'signature' && empty(f)).map((f) => f.name),
    next = requiredMissing[0] ?? blank[0] ?? null;
  return {
    total: fillable.length,
    filled: fillable.filter((f) => !empty(f)).length,
    requiredMissing,
    unsigned,
    nextMissing: next ? { name: next.name, page: next.page } : null,
  };
}

export type ContactField = 'name' | 'email' | 'phone' | 'address' | 'initials';
export const contactFieldList: { key: ContactField; label: string }[] = [
  { key: 'name', label: 'Full name' },
  { key: 'email', label: 'Email' },
  { key: 'phone', label: 'Phone' },
  { key: 'address', label: 'Address' },
  { key: 'initials', label: 'Initials' },
];
const CONTACT_KEY = 'quirehut.form.contact.v1';
function safeStorage(): Storage | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage;
  } catch {
    return null;
  }
}
export function readContact(): Partial<Record<ContactField, string>> {
  const store = safeStorage();
  if (!store) return {};
  try {
    const raw = store.getItem(CONTACT_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) return {};
    const out: Partial<Record<ContactField, string>> = {};
    for (const { key } of contactFieldList) {
      const v = (parsed as Record<string, unknown>)[key];
      if (typeof v === 'string' && v.trim()) out[key] = v.trim().slice(0, 200);
    }
    return out;
  } catch {
    return {};
  }
}
/** Saves only the fields explicitly allowed for local storage. */
export function saveContact(
  values: Partial<Record<ContactField, string>>,
  consent: Partial<Record<ContactField, boolean>>,
): boolean {
  const store = safeStorage();
  if (!store) return false;
  const saved: Partial<Record<ContactField, string>> = {};
  for (const { key } of contactFieldList) {
    const v = (values[key] ?? '').trim().slice(0, 200);
    if (consent[key] && v) saved[key] = v;
  }
  try {
    if (Object.keys(saved).length) store.setItem(CONTACT_KEY, JSON.stringify(saved));
    else store.removeItem(CONTACT_KEY);
    return true;
  } catch {
    return false;
  }
}
/** Deletes the local profile only; the document and its entries stay as they are. */
export function deleteContact(): boolean {
  const store = safeStorage();
  if (!store) return false;
  try {
    store.removeItem(CONTACT_KEY);
    return store.getItem(CONTACT_KEY) === null;
  } catch {
    return false;
  }
}
export function contactFieldFor(f: FormField): ContactField | null {
  const name = `${f.name} ${f.label}`
    .toLowerCase()
    .replace(/[_./-]+/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
  if (!name) return null;
  if (/\b(initials?|short name)\b/.test(name)) return 'initials';
  if (/\b(e ?mail|email address)\b/.test(name)) return 'email';
  if (/\b(phone|telephone|tel|mobile|cell)\b/.test(name)) return 'phone';
  if (/\b(address|street|postal|mailing)\b/.test(name)) return 'address';
  if (/\b(full ?name|full name|name|your name|printed name)\b/.test(name)) return 'name';
  return null;
}
/** Matches contact values to ordinary text fields; it never fills signatures or passwords. */
export function fillContact(fields: FormField[], values: Partial<Record<ContactField, string>>): Record<string, string> {
  const out: Record<string, string> = {},
    seen = new Set<string>();
  for (const f of fields) {
    if (seen.has(f.name) || f.readOnly || f.typeName === 'password' || f.typeName === 'signature') continue;
    if (
      f.kind !== 'text' ||
      f.rule?.date ||
      f.rule?.decimals !== undefined ||
      f.rule?.least !== undefined ||
      f.rule?.most !== undefined
    )
      continue;
    seen.add(f.name);
    const key = contactFieldFor(f),
      v = key ? (values[key] ?? '').trim() : '';
    if (key && v) out[f.name] = v;
  }
  return out;
}
</script>

<script setup lang="ts">
import { computed, inject, nextTick, onMounted, onUnmounted, reactive, ref, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { FieldKind } from '@/bindings/FieldKind';
import type { Operation } from '@/bindings/Operation';
import type { Point } from '@/bindings/Point';
import AppIcon from '@/components/AppIcon.vue';
import ColourField from '@/components/ColourField.vue';
import NumberInput from '@/components/NumberInput.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SliderField from '@/components/SliderField.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { call } from '@/lib/bridge';
import { exportOnce } from '@/lib/candidate';
import { editorKey, openPdfTool, moved, ranges, type AddTool, type NoteTool } from '@/lib/editor';
import { bytes, explain, fromPt, plural, stem } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { closing, locked, modeSetters, notify, report, settings } from '@/lib/store';
import { suited, toolById } from '@/lib/tools';
import { modals, useVisible } from '@/lib/shortcuts';
import CommentPanel from './CommentPanel.vue';
import DocumentPanel from './DocumentPanel.vue';
import EditPanel from './EditPanel.vue';
import PageTools from './PageTools.vue';
import SignaturePad from './SignaturePad.vue';
const ed = inject(editorKey)!,
  { mode, style, info } = ed;
const target = computed(() => {
  const p = ed.picked.value;
  return p?.type === 'annotation'
    ? { page: p.page, note: ed.contents.get(p.page)?.annotations.find((r) => r.index === p.index) }
    : null;
});
async function picture(): Promise<string | null> {
  const f = (await call('pickFiles', { many: false, kinds: ['image'] }))[0];
  return f?.handle ?? null;
}

// Add content
const adds: { id: AddTool; label: string; icon: IconName }[] = [
  { id: 'text', label: 'Text', icon: 'text' },
  { id: 'picture', label: 'Picture', icon: 'image' },
  { id: 'signature', label: 'Visual mark', icon: 'signature' },
  { id: 'link', label: 'Link', icon: 'link' },
  { id: 'rectangle', label: 'Box', icon: 'rect' },
  { id: 'ellipse', label: 'Ellipse', icon: 'ellipse' },
  { id: 'line', label: 'Line', icon: 'line' },
  { id: 'arrow', label: 'Arrow', icon: 'arrow' },
];
const pad = ref(false),
  signature = ref<{
    points: Point[];
    breaks: number[];
    width?: number;
    colour?: string;
    rotation?: number;
    kind?: string;
    visual?: boolean;
    label?: string;
  } | null>(null),
  link = ref(''),
  help: Partial<Record<AddTool, string>> = {
    text: 'Click the page, or drag a box for the text to wrap in.',
    picture: 'Drag a box where the picture should go.',
    signature: 'Drag a box where your visual mark should go.',
    link: 'Drag over the words or picture to make clickable.',
    line: 'Drag from one end to the other.',
    arrow: 'Drag from the tail to the point.',
  };
function placed(points: Point[], a: Area): Point[] {
  const xs = points.map((p) => p.x),
    ys = points.map((p) => p.y),
    x = Math.min(...xs),
    y = Math.min(...ys),
    w = Math.max(1, Math.max(...xs) - x),
    h = Math.max(1, Math.max(...ys) - y),
    k = Math.min(a.w / w, a.h / h);
  return points.map((p) => ({ x: a.x + (a.w - w * k) / 2 + (p.x - x) * k, y: a.y + (a.h - h * k) / 2 + (p.y - y) * k }));
}
async function add() {
  const d = ed.draft.value,
    t = ed.addTool.value;
  if (!d) return true;
  const { page, area } = d,
    corners = [
      { x: area.x, y: area.y },
      { x: area.x + area.w, y: area.y + area.h },
    ];
  if (t === 'text') {
    const ok = await ed.edit({
      op: 'add-text',
      page,
      area,
      text: style.text,
      size: style.size,
      colour: style.colour,
      bold: style.bold,
    });
    if (ok) style.text = '';
    return ok;
  } else if (t === 'picture') {
    const h = await picture();
    return h ? ed.edit({ op: 'add-image', page, area, input: 1, opacity: style.opacity }, [h]) : true;
  } else if (t === 'signature') {
    const s = signature.value;
    if (!s) {
      pad.value = true;
      return true;
    }
    const xs = s.points.map((p) => p.x),
      ys = s.points.map((p) => p.y),
      w = Math.max(1, Math.max(...xs) - Math.min(...xs)),
      h = Math.max(1, Math.max(...ys) - Math.min(...ys)),
      k = Math.min(area.w / w, area.h / h);
    return ed.edit({
      op: 'add-shape',
      page,
      kind: 'polyline',
      points: placed(s.points, area),
      breaks: s.breaks,
      stroke: s.colour ?? '#16325c',
      width: Math.max(0.8, (s.width ?? 2.5) * k),
    });
  } else if (t === 'link') {
    const v = link.value.trim(),
      n = /^\d+$/.test(v) ? Number(v) : 0;
    const ok = await ed.edit({
      op: 'add-link',
      page,
      area,
      ...(n ? { toPage: n - 1 } : { url: /^[a-z]+:/i.test(v) ? v : `https://${v}` }),
    });
    if (ok) link.value = '';
    return ok;
  } else
    return ed.edit({
      op: 'add-shape',
      page,
      kind: t,
      points: d.points.length ? d.points : corners,
      stroke: style.colour,
      width: style.width,
      fill: (t === 'rectangle' || t === 'ellipse') && style.fill ? style.fill : undefined,
      opacity: style.opacity,
    });
}
const linkBad = computed(() => {
  const v = link.value.trim();
  return !v
    ? 'Enter a web address or page number'
    : /^\d+$/.test(v) && (Number(v) < 1 || Number(v) > info.value.pages.length)
      ? `This document has ${plural(info.value.pages.length, 'page')}`
      : '';
});

// Comments
const notes: { id: NoteTool; label: string; icon: IconName }[] = [
  { id: 'highlight', label: 'Highlight', icon: 'highlight' },
  { id: 'underline', label: 'Underline', icon: 'underline' },
  { id: 'strike-out', label: 'Strike out', icon: 'strike' },
  { id: 'note', label: 'Note', icon: 'note' },
  { id: 'free-text', label: 'Text box', icon: 'text' },
  { id: 'ink', label: 'Draw', icon: 'ink' },
  { id: 'select', label: 'Select', icon: 'cursor' },
];
const comment = ref(''),
  marking = computed(() => ['highlight', 'underline', 'strike-out', 'squiggly'].includes(ed.noteTool.value));
const canNote = computed(() =>
  marking.value ? !!ed.selected.value : !!ed.draft.value && (ed.noteTool.value !== 'free-text' || !!style.text.trim()),
);
async function annotate() {
  const kind = ed.noteTool.value;
  if (kind === 'select') return true;
  const s = ed.selected.value,
    d = ed.draft.value,
    page = marking.value ? s?.page : d?.page;
  if (page === undefined) return true;
  const ok = await ed.edit({
    op: 'annotate',
    page,
    kind,
    areas: marking.value ? s!.areas : [d!.area],
    points: kind === 'ink' ? d!.points : [],
    breaks: kind === 'ink' ? d!.breaks : [],
    colour: style.mark,
    contents: kind === 'free-text' ? style.text : comment.value,
    author: ed.author(),
  });
  if (ok) {
    comment.value = '';
    style.text = '';
  }
  return ok;
}
const reply = ref('');
watch(target, (t) => {
  reply.value = t?.note?.contents ?? '';
});
const editNote = () => {
  const t = target.value;
  if (t?.note) void ed.edit({ op: 'edit-annotation', page: t.page, index: t.note.index, contents: reply.value });
};
const removeNote = () => {
  const t = target.value;
  if (t?.note) void ed.edit({ op: 'delete-annotation', page: t.page, index: t.note.index });
};

// Forms
const changed = computed(() => Object.keys(ed.entries).length);
const fields = ref<FormField[]>([]),
  confirmFlatten = ref(false);
let reading = 0;
async function readFields(): Promise<FormField[]> {
  const mine = ++reading,
    list: FormField[] = [];
  for (let p = 0; p < info.value.pages.length; p++) {
    const c = await ed.load(p);
    if (mine !== reading) return list;
    if (c) list.push(...c.fields);
  }
  if (mine === reading) fields.value = list;
  return list;
}
watch(
  [mode, () => ed.formTool.value, () => ed.tab.session.version],
  () => {
    confirmFlatten.value = false;
    if (mode.value === 'form' && ed.formTool.value === 'fill') void readFields();
  },
  { immediate: true },
);
const issues = computed(() =>
  reviewForm(fields.value, ed.entries, {
    signed: info.value.signed,
    xfa: info.value.xfa,
  }),
);
const losses = computed(() => flattenLosses(fields.value));
const summary = computed(() => summarizeForm(fields.value, ed.entries));
const contact = reactive<Record<ContactField, string>>({
    name: '',
    email: '',
    phone: '',
    address: '',
    initials: '',
  }),
  consent = reactive<Record<ContactField, boolean>>({
    name: false,
    email: false,
    phone: false,
    address: false,
    initials: false,
  }),
  savedContact = ref(false),
  confirmContactDelete = ref(false);
function readSavedContact() {
  const saved = readContact();
  for (const { key } of contactFieldList) {
    contact[key] = saved[key] ?? '';
    consent[key] = !!saved[key];
  }
  savedContact.value = Object.keys(saved).length > 0;
  confirmContactDelete.value = false;
}
function keepContact() {
  if (saveContact({ ...contact }, { ...consent })) {
    savedContact.value = true;
    confirmContactDelete.value = false;
    notify('Contact saved', 'Only the ticked fields stay on this computer.');
  } else notify('Contact not saved', 'Local storage is unavailable', 'error');
}
function removeContact() {
  if (!confirmContactDelete.value) {
    confirmContactDelete.value = true;
    return;
  }
  if (deleteContact()) {
    for (const { key } of contactFieldList) {
      contact[key] = '';
      consent[key] = false;
    }
    savedContact.value = false;
    confirmContactDelete.value = false;
    notify('Saved contact deleted', 'The document and its entries were not changed.');
  } else notify('Contact not deleted', 'Local storage is unavailable', 'error');
}
function useContact() {
  const values: Partial<Record<ContactField, string>> = {};
  for (const { key } of contactFieldList) {
    const v = contact[key].trim();
    if (v) values[key] = v;
  }
  const matched = fillContact(fields.value, values),
    count = Object.keys(matched).length;
  for (const [name, value] of Object.entries(matched)) ed.entries[name] = value;
  notify(
    count ? `${plural(count, 'field')} filled from contact` : 'No field matched the contact',
    count ? 'Check them before applying.' : 'Name fields like name, email, phone, address or initials.',
  );
}
async function focusField(name: string) {
  const f = fields.value.find((x) => x.name === name);
  if (!f) return;
  if (f.page !== null) ed.goTo(f.page);
  await nextTick();
  const ping = () => window.dispatchEvent(new CustomEvent('quirehut-field', { detail: name }));
  ping();
  window.setTimeout(ping, 50);
  window.setTimeout(ping, 160);
}
function stepField(detail: { name: string; dir: number }) {
  const names = [
    ...new Set(fields.value.filter((f) => !['signature', 'button', 'unknown'].includes(f.typeName)).map((f) => f.name)),
  ];
  if (!names.length) return;
  const at = names.indexOf(detail.name),
    next = names[(Math.max(0, at) + detail.dir + names.length) % names.length];
  if (next) void focusField(next);
}
function goNext() {
  const next = summary.value.nextMissing;
  if (next) void focusField(next.name);
}
function onFieldStep(e: Event) {
  const d = (e as CustomEvent).detail as { name?: unknown; dir?: unknown } | undefined;
  if (typeof d?.name === 'string' && typeof d.dir === 'number') stepField({ name: d.name, dir: d.dir < 0 ? -1 : 1 });
}
onMounted(() => {
  window.addEventListener('quirehut-field-step', onFieldStep);
  readSavedContact();
});
onUnmounted(() => window.removeEventListener('quirehut-field-step', onFieldStep));
const applyButton = useTemplateRef<HTMLButtonElement>('applyButton'),
  nextMissing = useTemplateRef<HTMLButtonElement>('nextMissing'),
  formHeading = useTemplateRef<HTMLElement>('formHeading'),
  visible = useVisible();
async function fill() {
  const button = applyButton.value;
  const returnFocus = button && document.activeElement === button;
  if (ed.pendingText.value && !(await ed.pendingText.value())) return;
  const wanted = { ...ed.entries };
  if (!Object.keys(wanted).length) return;
  if (!(await ed.applyEntries())) return;
  const reopened = await readFields();
  await nextTick();
  if (
    returnFocus &&
    button.disabled &&
    button.isConnected &&
    visible.value &&
    !modals.open &&
    (document.activeElement === button || document.activeElement === document.body)
  ) {
    (nextMissing.value ?? formHeading.value)?.focus();
  }
  const bad = mismatchedValues(reopened, wanted);
  if (bad.length)
    notify(
      'Check the applied values',
      `${plural(bad.length, 'field')} changed when read again: ${bad.slice(0, 4).join(', ')}.`,
      'error',
    );
}
function discard() {
  for (const name of Object.keys(ed.entries)) delete ed.entries[name];
  void readFields();
}
async function makePermanent() {
  if (ed.pendingText.value && !(await ed.pendingText.value())) return;
  if (await ed.edit({ op: 'flatten', annotations: false, forms: true })) confirmFlatten.value = false;
}
const field = ref({ name: '', options: '', required: false, tooltip: '' }),
  kinds: { value: FieldKind; label: string }[] = [
    { value: 'text', label: 'Text' },
    { value: 'multiline', label: 'Long text' },
    { value: 'checkbox', label: 'Tick box' },
    { value: 'dropdown', label: 'List' },
  ];
async function addField() {
  const d = ed.draft.value,
    k = ed.formTool.value;
  if (!d || k === 'fill') return true;
  const ok = await ed.edit({
    op: 'add-field',
    page: d.page,
    area: d.area,
    kind: k,
    name: field.value.name.trim(),
    options: field.value.options
      .split('\n')
      .map((x) => x.trim())
      .filter(Boolean),
    required: field.value.required,
    tooltip: field.value.tooltip.trim() || field.value.name.trim(),
  });
  if (ok) field.value = { name: '', options: '', required: false, tooltip: '' };
  return ok;
}

// Redaction
const secret = ref(''),
  looking = ref(false),
  dpi = ed.redactDpi;
async function findSecret() {
  if (!secret.value.trim()) return;
  looking.value = true;
  try {
    const hits = await call('search', { session: ed.id, text: secret.value, matchCase: false, wholeWord: false });
    ed.marks.value = [...ed.marks.value, ...hits.flatMap((h) => h.areas.map((area) => ({ page: h.page, area })))];
    found.value = hits.length;
    if (hits.length && !ed.secrets.value.includes(secret.value.trim()))
      ed.secrets.value = [...ed.secrets.value, secret.value.trim()];
  } catch (e) {
    report(e);
  } finally {
    looking.value = false;
  }
}
const found = ref(-1);
function unmark() {
  ed.marks.value = [];
  ed.secrets.value = [];
}
watch(secret, () => {
  found.value = -1;
});
async function redact() {
  if (
    await ed.edit({
      op: 'redact',
      marks: ed.marks.value,
      dpi: dpi.value,
      colour: '#000000',
      mustNotContain: ed.secrets.value,
    })
  ) {
    unmark();
    secret.value = '';
  }
}

// Pages
const list = computed(() => ranges(ed.chosen.value)),
  some = computed(() => ed.chosen.value.size),
  all = computed(() => info.value.pages.length);
const act = (op: Operation) => void ed.edit(op);
const after = computed(() => (some.value ? Math.max(...ed.chosen.value) + 1 : all.value));
async function insertFile() {
  try {
    const f = (await call('pickFiles', { many: false, kinds: ['pdf'] }))[0];
    if (f?.handle) await ed.edit({ op: 'insert-from', input: 1, pages: 'all', after: after.value }, [f.handle]);
  } catch (e) {
    report(e);
  }
}
async function extract() {
  const pages = list.value;
  if (await ed.ready()) await exportOnce(ed.id, [{ op: 'keep-pages', pages }], `${stem(ed.tab.file.name)}-pages.pdf`);
}
const toStart = () => act({ op: 'reorder-pages', order: moved(all.value, ed.chosen.value, 0) }),
  toEnd = () => act({ op: 'reorder-pages', order: moved(all.value, ed.chosen.value, all.value) });

const readTools = [
  ['compress-pdf', 'Compress', 'compress'],
  ['protect', 'Protect', 'lock'],
  ['number-pages', 'Number', 'hash'],
  ['pdf-to-word', 'To Word', 'doc'],
  ['pdf-details', 'Details', 'info'],
  ['ocr', 'Recognise', 'scan-text'],
  ['check', 'Check', 'checklist'],
  ['sign', 'Sign', 'signature'],
  ['page-labels', 'Labels', 'page'],
] as [string, string, IconName][];
const suggestions = computed(() => {
  const pdf = info.value;
  if (mode.value !== 'view' || locked.value || closing.value || ed.source.changed) return [];
  const pageCount = plural(pdf.pages.length, 'page');
  const reasons = new Map([
    ['fill-form', ['Fill & Sign', plural(pdf.formFields, 'field')]],
    ['ocr', ['Recognise text', 'May be a scan']],
    ['compress-pdf', ['Compress PDF', bytes(ed.tab.session.bytes)]],
    ['organise', ['Organise', pageCount]],
    ['split', ['Split', pageCount]],
    ['merge', ['Merge', pageCount]],
  ]);
  if (pdf.signed)
    return [
      { id: 'check', label: 'Check signatures', reason: 'Signed PDF' },
      { id: 'pdf-details', label: 'Details', reason: 'Signed PDF' },
    ];
  return suited(ed.tab.session)
    .flatMap(({ id }) => {
      const pair = reasons.get(id);
      if (!pair || (id === 'merge' && pdf.pages.length < 2) || (id === 'fill-form' && pdf.xfa)) return [];
      return [{ id, label: pair[0]!, reason: pair[1]! }];
    })
    .slice(0, 3);
});
// Don't move a button under the keyboard while the document is changing.
const focusedOrder = ref<string[] | null>(null);
const offered = computed(() => {
  const order = focusedOrder.value;
  return order ? order.flatMap((id) => suggestions.value.find((x) => x.id === id) ?? []) : suggestions.value;
});
function leaveSuggestions(event: FocusEvent) {
  if (!(event.currentTarget as HTMLElement).contains(event.relatedTarget as Node | null)) focusedOrder.value = null;
}
watch([mode, suggestions], () => {
  if (!offered.value.length) focusedOrder.value = null;
});
const otherTools = computed(() => readTools.filter(([id]) => !offered.value.some((x) => x.id === id)));
function useSuggestion(id: string) {
  if (!suggestions.value.some((x) => x.id === id)) return;
  const tool = toolById(id);
  if (tool?.view === 'document') void modeSetters.get(ed.tab.id)?.(tool.mode);
  else void openWith(id);
}

// Details
const page = computed(() => info.value.pages[ed.current.value]);
const checks = computed(() => {
  const i = info.value;
  return [
    [!!i.title, 'Has a title', 'Add a title so readers and screen readers can name the document'],
    [!!i.language, 'Has a language', 'Set the language so text is read aloud correctly'],
    [
      i.tagged,
      'Has reading structure (tags)',
      'Not tagged, so the reading order can’t be guaranteed. Reading structure below can make one',
    ],
    [i.pages.length < 10 || i.outline.length > 0, 'Has bookmarks', 'Add bookmarks to help people move around a long document'],
  ] as [boolean, string, string][];
});
const openWith = (tool: string) => openPdfTool(ed, tool);
async function visualMark() {
  const ok = await modeSetters.get(ed.tab.id)?.('add');
  if (!ok) return;
  ed.addTool.value = 'signature';
}

/** What is prepared on the page and would be missing from a saved file. */
const waiting = computed<(() => Promise<boolean>) | null>(() => {
  const d = ed.draft.value;
  if (!d) return null;
  if (mode.value === 'add') {
    const t = ed.addTool.value;
    if (t === 'text') return style.text.trim() ? add : null;
    if (t === 'picture') return null;
    if (t === 'signature') return signature.value ? add : null;
    if (t === 'link') return linkBad.value ? null : add;
    return add;
  }
  if (mode.value === 'annotate') {
    const t = ed.noteTool.value;
    if (t === 'ink') return d.points.length > 1 ? annotate : null;
    if (t === 'free-text') return style.text.trim() ? annotate : null;
    if (t === 'note') return comment.value.trim() ? annotate : null;
    return null;
  }
  return mode.value === 'form' && ed.formTool.value !== 'fill' && field.value.name.trim() ? addField : null;
});
watch(waiting, (now) => (ed.pendingContent.value = now), { immediate: true });
// The boxes keep their words when the tool is changed, so this does not depend on which one is open.
watch(
  () => (style.text.trim() ? 'text' : comment.value.trim() ? 'comment' : ''),
  (now) => (ed.unplaced.value = now),
  { immediate: true },
);
onUnmounted(() => {
  ed.pendingContent.value = null;
  ed.unplaced.value = '';
});
</script>
<template>
  <aside class="inspector scroll stack" aria-label="Inspector">
    <div v-if="ed.failure.value" class="note bad" role="alert">
      <AppIcon name="warning" :size="18" />
      <div>
        <strong>{{ explain(ed.failure.value).title }}</strong><br />{{ explain(ed.failure.value).next }}
      </div>
    </div>

    <template v-if="mode === 'view'">
      <h2 class="clip selectable" :title="info.title ?? ed.tab.title">{{ info.title || ed.tab.title }}</h2>
      <div v-if="info.signed" class="note warn">
        <AppIcon name="info" :size="18" />This document has been signed. Changes must be saved as a new copy, which will no longer
        be signed.
      </div>
      <div v-if="info.scripts" class="note">
        <AppIcon name="shield" :size="18" />{{ plural(info.scripts, 'script') }} in this document
        {{ info.scripts === 1 ? 'is' : 'are' }} never run.
      </div>
      <div
        v-if="offered.length"
        role="group"
        aria-label="Suggested actions"
        class="suggested"
        @focusin="focusedOrder ??= offered.map((x) => x.id)"
        @focusout="leaveSuggestions"
      >
        <button
          v-for="action in offered"
          :key="action.id"
          type="button"
          class="btn"
          :disabled="ed.busy.value"
          @click="useSuggestion(action.id)"
        >
          <AppIcon :name="toolById(action.id)!.icon" :size="16" />{{ action.label }}
          <span class="hint">{{ action.reason }}</span>
        </button>
      </div>
      <dl>
        <template v-if="info.author"
          ><dt>Author</dt>
          <dd class="selectable">{{ info.author }}</dd></template
        >
        <dt>Pages</dt>
        <dd class="num">{{ info.pages.length }}</dd>
        <template v-if="page"
          ><dt>Page size</dt>
          <dd class="num">
            {{ fromPt(page.width, settings.units) }} × {{ fromPt(page.height, settings.units) }} {{ settings.units }}
          </dd></template
        >
        <dt>File size</dt>
        <dd class="num">{{ bytes(ed.tab.session.bytes) }}</dd>
        <dt>PDF version</dt>
        <dd class="num">{{ info.version }}</dd>
        <dt>Security</dt>
        <dd>{{ info.encrypted ? 'Password protected' : 'None' }}</dd>
        <template v-if="info.fonts.length"
          ><dt>Fonts</dt>
          <dd class="selectable">{{ info.fonts.join(', ') }}</dd></template
        ><template v-if="info.attachments.length"
          ><dt>Attachments</dt>
          <dd class="selectable">{{ info.attachments.join(', ') }}</dd></template
        >
      </dl>
      <hr class="rule" />
      <h3>Accessibility</h3>
      <ul class="checks">
        <li v-for="[ok, good, bad] in checks" :key="good" :class="{ ok }">
          <AppIcon :name="ok ? 'check' : 'info'" :size="16" /><span>{{ ok ? good : bad }}</span>
        </li>
      </ul>
      <p class="hint">Automatic checks only. They don’t replace testing with assistive technology.</p>
      <DocumentPanel />
      <h3>Use this document in</h3>
      <div class="tiles">
        <button v-for="[id, name, icon] in otherTools" :key="id" type="button" @click="openWith(id)">
          <AppIcon :name="icon" />{{ name }}
        </button>
      </div>
    </template>

    <EditPanel v-else-if="mode === 'edit'" @find="openWith('find-replace')" @recognise="openWith('ocr')" />

    <template v-else-if="mode === 'add'">
      <h2>Add content</h2>
      <div class="tiles">
        <button
          v-for="t in adds"
          :key="t.id"
          type="button"
          :aria-pressed="ed.addTool.value === t.id"
          @click="ed.addTool.value = t.id"
        >
          <AppIcon :name="t.icon" />{{ t.label }}
        </button>
      </div>
      <p class="muted">{{ help[ed.addTool.value] ?? 'Drag on the page to draw.' }}</p>
      <template v-if="ed.addTool.value === 'text'"
        ><label class="field"
          ><span class="label">Text</span><textarea v-model="style.text" class="input" rows="4" placeholder="Type here" /></label
        ><label class="field"
          ><span class="label">Size</span
          ><NumberInput
            :model-value="style.size"
            unit="pt"
            :min="4"
            :max="400"
            @update:model-value="style.size = $event || 12" /></label
        ><ToggleSwitch v-model="style.bold" label="Bold"
      /></template>
      <template v-if="ed.addTool.value === 'link'"
        ><label class="field"
          ><span class="label">Web address or page number</span
          ><input v-model="link" class="input" placeholder="example.org or 4" spellcheck="false" /></label
      ></template>
      <template v-if="ed.addTool.value === 'signature'"
        ><button type="button" class="btn" @click="pad = true">
          <AppIcon name="signature" :size="18" />{{ signature ? 'Change visual mark' : 'Draw or type visual mark' }}
        </button>
        <p class="hint">
          A visual mark is a picture of a signature or initials. For a verified digital identity, use Sign with a certificate.
        </p></template
      >
      <div v-if="!['picture', 'signature', 'link'].includes(ed.addTool.value)" class="field">
        <span class="label">Colour</span><ColourField v-model="style.colour" label="Colour" />
      </div>
      <template v-if="['rectangle', 'ellipse', 'line', 'arrow'].includes(ed.addTool.value)"
        ><SliderField v-model="style.width" label="Line width" :min="0.5" :max="20" :step="0.5" unit=" pt"
      /></template>
      <template v-if="['rectangle', 'ellipse'].includes(ed.addTool.value)"
        ><ToggleSwitch
          :model-value="!!style.fill"
          label="Fill"
          @update:model-value="style.fill = $event ? '#e3f0ea' : ''" /><ColourField
          v-if="style.fill"
          v-model="style.fill"
          label="Fill colour"
      /></template>
      <SliderField
        v-if="['picture', 'rectangle', 'ellipse', 'line', 'arrow'].includes(ed.addTool.value)"
        :model-value="Math.round(style.opacity * 100)"
        label="Strength"
        :min="5"
        unit="%"
        @update:model-value="style.opacity = $event / 100"
      />
      <button
        type="button"
        class="btn primary"
        :disabled="
          ed.busy.value ||
          !ed.draft.value ||
          (ed.addTool.value === 'text' && !style.text.trim()) ||
          (ed.addTool.value === 'link' && !!linkBad)
        "
        @click="add"
      >
        {{ ed.addTool.value === 'picture' ? 'Choose picture…' : 'Add to page' }}
      </button>
    </template>

    <template v-else-if="mode === 'annotate'">
      <h2>Highlight and comment</h2>
      <div class="tiles">
        <button
          v-for="t in notes"
          :key="t.id"
          type="button"
          :aria-pressed="ed.noteTool.value === t.id"
          @click="
            ed.noteTool.value = t.id;
            ed.picked.value = null;
          "
        >
          <AppIcon :name="t.icon" />{{ t.label }}
        </button>
      </div>
      <template v-if="target?.note"
        ><dl>
          <dt>Type</dt>
          <dd>{{ target.note.kind }}</dd>
          <template v-if="target.note.author"
            ><dt>From</dt>
            <dd class="selectable">{{ target.note.author }}</dd></template
          >
        </dl>
        <label class="field"><span class="label">Comment</span><textarea v-model="reply" class="input" rows="4" /></label
        ><button type="button" class="btn primary" :disabled="ed.busy.value || reply === target.note.contents" @click="editNote">
          Update comment</button
        ><button type="button" class="btn" :disabled="ed.busy.value" @click="removeNote">
          <AppIcon name="trash" :size="16" />Delete comment
        </button></template
      >
      <template v-else-if="ed.noteTool.value !== 'select'">
        <p class="muted">
          {{
            marking
              ? 'Select words on the page.'
              : ed.noteTool.value === 'note'
                ? 'Click where the note belongs.'
                : ed.noteTool.value === 'ink'
                  ? 'Draw on the page. You can lift the pen and continue.'
                  : 'Drag a box for the text.'
          }}
        </p>
        <div class="field"><span class="label">Colour</span><ColourField v-model="style.mark" label="Colour" /></div>
        <label v-if="ed.noteTool.value === 'free-text'" class="field"
          ><span class="label">Text</span><textarea v-model="style.text" class="input" rows="3" />
        </label>
        <label v-else class="field"
          ><span class="label">Comment, optional</span><textarea v-model="comment" class="input" rows="3" />
        </label>
        <button type="button" class="btn primary" :disabled="ed.busy.value || !canNote" @click="annotate">Add</button>
      </template>
      <p v-else class="muted">Click a comment to read, change or delete it.</p>
      <hr class="rule" />
      <CommentPanel />
    </template>

    <template v-else-if="mode === 'form'">
      <h2 ref="formHeading" tabindex="-1">Fill and sign</h2>
      <div class="row wrap">
        <button type="button" class="btn" @click="visualMark">Add a visual signature or initials</button>
        <button type="button" class="btn" @click="openWith('sign')">Sign with a certificate</button>
        <button type="button" class="btn" @click="openWith('check')">Verify signatures</button>
      </div>
      <p class="hint">
        A visual signature adds a mark. Use a certificate to sign the final document. Without trust information, verification can
        show unknown.
      </p>
      <button type="button" class="link start" @click="openWith('build-form')">Design form</button>
      <SegmentedControl
        :model-value="ed.formTool.value === 'fill' ? 'fill' : 'build'"
        label="Form task"
        :options="[
          { value: 'fill', label: 'Fill in' },
          { value: 'build', label: 'Add fields' },
        ]"
        @update:model-value="ed.formTool.value = $event === 'fill' ? 'fill' : 'text'"
      />
      <template v-if="ed.formTool.value === 'fill'"
        ><p class="muted">
          {{
            info.formFields
              ? `${plural(info.formFields, 'field')} in this document. Type directly on the page.`
              : 'This document has no form fields. Use Add fields to create some, or Add content to type on the page.'
          }}
        </p>
        <div v-if="info.xfa" class="note warn">
          <AppIcon name="warning" :size="18" />This form uses XFA, which can’t be filled safely here.
        </div>
        <div v-if="info.encrypted" class="note warn">
          <AppIcon name="shield" :size="18" />This file is password protected. Saving changes makes a new copy that opens without
          its password. Passwords are never saved in drafts or logs.
        </div>
        <div v-if="info.signed" class="note warn">
          <AppIcon name="info" :size="18" />This document is signed. Applying entries or saving a copy removes its signature. Your
          original stays unchanged.
        </div>
        <div class="note" role="status" aria-label="Completion summary">
          <AppIcon name="checklist" :size="18" />
          <div>
            <strong>{{ summary.filled }} of {{ summary.total }} fields filled</strong>
            <p v-if="summary.requiredMissing.length" class="hint">
              Required still missing: {{ summary.requiredMissing.map((x) => x.name).join(', ') }}
            </p>
            <p v-if="summary.unsigned.length" class="hint">Unsigned signature fields: {{ summary.unsigned.join(', ') }}</p>
            <p v-if="!summary.requiredMissing.length && !summary.unsigned.length" class="hint">
              Required answers are complete. Check them before applying.
            </p>
            <div class="row wrap">
              <button ref="nextMissing" v-if="summary.nextMissing" type="button" class="btn" @click="goNext">
                Next missing: {{ summary.nextMissing.name }}
              </button>
              <button v-if="summary.unsigned.length" type="button" class="btn" @click="openWith('sign')">
                Sign with a certificate
              </button>
            </div>
            <p class="hint">Tab moves between fields. Enter or Alt with an arrow key goes to the next or previous field.</p>
          </div>
        </div>
        <div v-if="issues.length" class="note warn" role="status">
          <AppIcon name="warning" :size="18" />
          <div>
            <strong>Check before saving</strong>
            <ul class="review">
              <li v-for="(x, i) in issues" :key="i">{{ x.text }}</li>
            </ul>
          </div>
        </div>
        <button type="button" ref="applyButton" class="btn primary" :disabled="ed.busy.value || !changed" @click="fill">
          Apply {{ changed ? plural(changed, 'entry', 'entries') : 'entries' }}</button
        ><button v-if="changed" type="button" class="btn" :disabled="ed.busy.value" @click="discard">Discard changes</button>
        <button
          v-if="info.formFields && !confirmFlatten"
          type="button"
          class="btn"
          :disabled="ed.busy.value || !!changed"
          @click="confirmFlatten = true"
        >
          Make entries permanent
        </button>
        <template v-if="confirmFlatten">
          <div class="note warn" role="group" aria-label="Making fields permanent">
            <AppIcon name="warning" :size="18" />
            <div>
              <strong>Making fields permanent will:</strong>
              <ul class="review">
                <li v-for="l in losses" :key="l">{{ l }}</li>
              </ul>
            </div>
          </div>
          <div class="two">
            <button type="button" class="btn primary" :disabled="ed.busy.value" @click="makePermanent">
              Make fields permanent</button
            ><button type="button" class="btn" :disabled="ed.busy.value" @click="confirmFlatten = false">Cancel</button>
          </div>
        </template>
        <details class="more">
          <summary>Local contact</summary>
          <div class="stack">
            <p class="hint">Kept on this computer only. Signatures, passwords and form answers are never saved here.</p>
            <div v-for="f in contactFieldList" :key="f.key" class="contact-row">
              <label class="field grow"
                ><span class="label">{{ f.label }}</span
                ><input v-model="contact[f.key]" class="input" :aria-label="f.label" autocomplete="off"
              /></label>
              <label class="tick-small"
                ><input v-model="consent[f.key]" type="checkbox" :aria-label="`Save ${f.label} on this computer`" /><span
                  >Save</span
                ></label
              >
            </div>
            <button type="button" class="btn" :disabled="!fields.length" @click="useContact">Fill matching fields</button>
            <button type="button" class="btn" @click="keepContact">Save on this computer</button>
            <button v-if="savedContact || confirmContactDelete" type="button" class="btn" @click="removeContact">
              {{ confirmContactDelete ? 'Confirm delete saved contact' : 'Delete saved contact' }}
            </button>
            <p v-if="confirmContactDelete" class="hint">
              Only the local contact is deleted. The document and its entries stay.
              <button type="button" class="link" @click="confirmContactDelete = false">Cancel</button>
            </p>
          </div>
        </details>
        <p class="hint">Your original stays unchanged. Save a copy to keep these changes.</p></template
      >
      <template v-else
        ><SegmentedControl
          :model-value="ed.formTool.value"
          label="Field type"
          :options="kinds"
          @update:model-value="ed.formTool.value = $event as FieldKind"
        />
        <p class="muted">Drag on the page where the field should go.</p>
        <label class="field"
          ><span class="label">Name</span><input v-model="field.name" class="input" placeholder="For example full-name" /></label
        ><label class="field"
          ><span class="label">Description for screen readers</span
          ><input v-model="field.tooltip" class="input" placeholder="For example Full name" /></label
        ><label v-if="ed.formTool.value === 'dropdown'" class="field"
          ><span class="label">Choices, one per line</span><textarea v-model="field.options" class="input" rows="4" /></label
        ><ToggleSwitch v-model="field.required" label="Required" /><button
          type="button"
          class="btn primary"
          :disabled="ed.busy.value || !ed.draft.value || !field.name.trim()"
          @click="addField"
        >
          Add field
        </button></template
      >
    </template>

    <template v-else-if="mode === 'redact'">
      <h2>Redact</h2>
      <p class="muted">Drag over anything that must be removed, or find it by its text.</p>
      <form class="row" @submit.prevent="findSecret">
        <input v-model="secret" class="input" aria-label="Text to remove" placeholder="Name, number or phrase" /><button
          type="submit"
          class="btn"
          :disabled="looking || !secret.trim()"
        >
          Mark
        </button>
      </form>
      <p v-if="found >= 0" class="hint" role="status">
        {{
          found
            ? `${plural(found, 'match', 'matches')} marked. The result is checked to make sure this text is gone.`
            : 'No match. Scanned pages need Recognise text first, or mark them by hand.'
        }}
      </p>
      <div class="row">
        <strong class="grow">{{ plural(ed.marks.value.length, 'area') }} marked</strong
        ><button v-if="ed.marks.value.length" type="button" class="link" @click="unmark">Clear</button>
      </div>
      <ul v-if="ed.marks.value.length" class="marks scroll">
        <li v-for="(m, i) in ed.marks.value" :key="i">
          <button type="button" class="grow" @click="ed.goTo(m.page)">Page {{ m.page + 1 }}</button
          ><button
            type="button"
            class="icon-btn"
            :aria-label="`Remove mark ${i + 1}`"
            @click="ed.marks.value = ed.marks.value.toSpliced(i, 1)"
          >
            <AppIcon name="close" :size="15" />
          </button>
        </li>
      </ul>
      <label class="field"
        ><span class="label">Page picture resolution</span
        ><select v-model="dpi" class="select">
          <option :value="150">150 DPI, smaller</option>
          <option :value="200">200 DPI</option>
          <option :value="300">300 DPI, sharper</option>
        </select></label
      >
      <div class="note warn">
        <AppIcon name="shield" :size="18" /><span
          >Every page is rebuilt as a picture, so nothing hidden can survive. Text, links, forms and comments are removed. Check
          all pages before sharing.</span
        >
      </div>
      <button type="button" class="btn primary" :disabled="ed.busy.value || !ed.marks.value.length" @click="redact">
        {{ ed.busy.value ? 'Removing…' : 'Remove marked content' }}
      </button>
    </template>

    <template v-else>
      <h2>Pages</h2>
      <p class="muted" role="status">
        {{
          some
            ? `${plural(some, 'page')} selected: ${list}`
            : 'Select pages, or drag them to a new place. Alt and arrow keys also move a page.'
        }}
      </p>
      <div class="row">
        <button type="button" class="link" @click="ed.chosen.value = new Set(info.pages.map((_, i) => i))">Select all</button
        ><button
          type="button"
          class="link"
          @click="ed.chosen.value = new Set(info.pages.map((_, i) => i).filter((i) => i % 2 === 0))"
        >
          Odd</button
        ><button type="button" class="link" @click="ed.chosen.value = new Set(info.pages.map((_, i) => i).filter((i) => i % 2))">
          Even</button
        ><button v-if="some" type="button" class="link" @click="ed.chosen.value = new Set()">None</button>
      </div>
      <div class="two">
        <button
          type="button"
          class="btn"
          :disabled="!some || ed.busy.value"
          @click="act({ op: 'rotate-pages', pages: list, degrees: 270 })"
        >
          <AppIcon name="rotate-left" :size="18" />Left</button
        ><button
          type="button"
          class="btn"
          :disabled="!some || ed.busy.value"
          @click="act({ op: 'rotate-pages', pages: list, degrees: 90 })"
        >
          <AppIcon name="rotate" :size="18" />Right</button
        ><button
          type="button"
          class="btn"
          :disabled="!some || ed.busy.value"
          @click="act({ op: 'rotate-pages', pages: list, degrees: 180 })"
        >
          Upside down</button
        ><button
          type="button"
          class="btn"
          :disabled="!some || ed.busy.value"
          @click="act({ op: 'duplicate-pages', pages: list })"
        >
          Duplicate</button
        ><button
          type="button"
          class="btn"
          :disabled="!some || some === all || ed.busy.value"
          @click="act({ op: 'delete-pages', pages: list })"
        >
          <AppIcon name="trash" :size="16" />Delete</button
        ><button type="button" class="btn" :disabled="!some || ed.busy.value" @click="toStart">To start</button
        ><button type="button" class="btn" :disabled="!some || ed.busy.value" @click="toEnd">To end</button>
      </div>
      <button type="button" class="btn" :disabled="!some || ed.busy.value" @click="extract">
        <AppIcon name="extract" :size="18" />Save selected as new PDF…
      </button>
      <button type="button" class="btn" :disabled="ed.busy.value" @click="openWith('crop-pdf')">Crop pages…</button>
      <button type="button" class="btn" :disabled="ed.busy.value" @click="openWith('split')">Split…</button>
      <button type="button" class="btn" :disabled="ed.busy.value" @click="openWith('rotate-pdf')">Save a rotated copy…</button>
      <hr class="rule" />
      <h3>Insert {{ some ? `after page ${after}` : 'at the end' }}</h3>
      <div class="two">
        <button type="button" class="btn" :disabled="ed.busy.value" @click="act({ op: 'insert-blank', after, count: 1 })">
          Empty page</button
        ><button type="button" class="btn" :disabled="ed.busy.value" @click="insertFile">From a file…</button>
      </div>
      <PageTools />
    </template>
    <SignaturePad
      v-if="pad"
      @close="pad = false"
      @done="
        signature = $event;
        pad = false;
      "
    />
  </aside>
</template>
<style scoped>
.inspector {
  padding: 20px;
  background: var(--panel);
  border-left: 1px solid var(--line);
  gap: 14px;
}
.inspector > .btn {
  width: 100%;
}
dl {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: 6px 14px;
  font-size: 13px;
}
dt {
  color: var(--muted);
}
dd {
  overflow-wrap: anywhere;
}
.checks {
  display: grid;
  gap: 7px;
  font-size: 13px;
}
.checks li {
  display: flex;
  gap: 8px;
  color: var(--muted);
  line-height: 1.4;
}
.checks svg {
  flex: none;
  margin-top: 1px;
}
.checks .ok svg {
  color: var(--action);
}
.review {
  margin: 4px 0 0;
  padding-left: 18px;
  display: grid;
  gap: 3px;
  list-style: disc;
}
.contact-row {
  display: flex;
  align-items: end;
  gap: 8px;
}
.tick-small {
  display: grid;
  justify-items: center;
  gap: 2px;
  font-size: 11px;
  color: var(--muted);
  padding-bottom: 4px;
}
.suggested {
  display: grid;
  gap: 4px;
}
.suggested .btn {
  justify-content: flex-start;
  padding: 5px 8px;
  height: auto;
  min-height: 34px;
  white-space: normal;
  text-align: left;
}
.suggested .hint {
  margin-left: auto;
  text-align: right;
}
.tiles {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(78px, 1fr));
  gap: 6px;
}
.tiles button {
  display: grid;
  justify-items: center;
  gap: 5px;
  padding: 9px 4px 7px;
  border-radius: var(--r);
  border: 1px solid var(--line);
  font-size: 12.5px;
  font-weight: 550;
}
.tiles svg {
  color: var(--action);
}
.tiles button:hover {
  border-color: var(--line-strong);
}
.tiles [aria-pressed='true'] {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
}
.two {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.start {
  justify-self: start;
}
.marks {
  max-height: 150px;
  margin: 0 -6px;
}
.marks li {
  display: flex;
  align-items: center;
  padding: 0 6px;
  border-radius: var(--r-s);
}
.marks li:hover {
  background: var(--sunken);
}
.marks .grow {
  text-align: left;
  min-height: 32px;
}
/* The narrow panel: the longest button still fits on one line. */
@media (max-width: 1100px) {
  .inspector {
    padding: 20px 12px;
  }
  .inspector .btn {
    padding: 0 8px;
  }
}
</style>
