/** State and actions of one open PDF, shared by the page views, rail and inspector. */
import { computed, reactive, ref, shallowReactive, watch, type InjectionKey } from 'vue';
import type { AnnotKind } from '@/bindings/AnnotKind';
import type { Area } from '@/bindings/Area';
import type { FfError } from '@/bindings/FfError';
import type { FieldKind } from '@/bindings/FieldKind';
import type { Operation } from '@/bindings/Operation';
import type { PageContent } from '@/bindings/PageContent';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Point } from '@/bindings/Point';
import type { RedactMark } from '@/bindings/RedactMark';
import type { SearchHit } from '@/bindings/SearchHit';
import type { ShapeKind } from '@/bindings/ShapeKind';
import type { Word } from '@/bindings/Word';
import { asError, call } from './bridge';
import { explain, note, stem } from './format';
import { notify, report, settings, type Tab } from './store';
import { forget } from './tiles';
import type { Mode } from './tools';

export type AddTool = 'text' | 'picture' | 'signature' | 'link' | ShapeKind;
export type NoteTool = AnnotKind | 'select';
export type Target = { page: number; type: 'run' | 'image' | 'annotation'; index: number };
export interface Selection {
  page: number;
  from: number;
  to: number;
}
/** Something drawn on a page but not yet part of the document. */
export interface Draft {
  page: number;
  area: Area;
  points: Point[];
  breaks: number[];
}

/** Words between two positions, joined with spaces and line breaks. */
export function textOf(words: Word[], from: number, to: number): string {
  const [a, b] = from < to ? [from, to] : [to, from];
  return words.slice(a, b + 1).reduce((s, w, i, l) => s + (i ? (l[i - 1]!.line === w.line ? ' ' : '\n') : '') + w.text, '');
}
/** One box per line, covering the chosen words. */
export function areasOf(words: Word[], from: number, to: number): Area[] {
  const [a, b] = from < to ? [from, to] : [to, from],
    lines = new Map<number, Area>();
  for (const w of words.slice(a, b + 1)) {
    const o = lines.get(w.line);
    if (!o) {
      lines.set(w.line, { ...w.area });
      continue;
    }
    const r = Math.max(o.x + o.w, w.area.x + w.area.w),
      t = Math.max(o.y + o.h, w.area.y + w.area.h);
    o.x = Math.min(o.x, w.area.x);
    o.y = Math.min(o.y, w.area.y);
    o.w = r - o.x;
    o.h = t - o.y;
  }
  return [...lines.values()];
}
/** The word under a point, or the closest one on the same height. */
export function wordAt(words: Word[], x: number, y: number, near = false): number {
  let best = -1,
    far = Infinity;
  words.forEach((w, i) => {
    const { x: l, y: t, w: W, h: H } = w.area,
      dx = x < l ? l - x : x > l + W ? x - l - W : 0,
      dy = y < t ? t - y : y > t + H ? y - t - H : 0,
      d = dx + dy * 4;
    if (d < far && (near || d < 3)) {
      far = d;
      best = i;
    }
  });
  return best;
}
/** Compact page expression such as 1-3, 7 from zero-based numbers. */
export function ranges(pages: Iterable<number>): string {
  const s = [...pages].sort((a, b) => a - b),
    out: string[] = [];
  for (let i = 0; i < s.length; i++) {
    const a = s[i]!;
    while (s[i + 1] === s[i]! + 1) i++;
    out.push(a === s[i] ? `${a + 1}` : `${a + 1}-${s[i]! + 1}`);
  }
  return out.join(', ');
}
/** New page order after moving some pages before a position. */
export function moved(count: number, pages: Set<number>, before: number): number[] {
  const all = Array.from({ length: count }, (_, i) => i),
    rest = all.filter((i) => !pages.has(i)),
    at = rest.filter((i) => i < before).length;
  return [...rest.slice(0, at), ...all.filter((i) => pages.has(i)), ...rest.slice(at)];
}

export function createEditor(tab: Extract<Tab, { kind: 'document' }>, first: Mode) {
  const info = computed(() => tab.session.info as PdfInfo & { type: 'pdf' }),
    id = tab.session.session;
  const mode = ref<Mode>(first),
    addTool = ref<AddTool>('text'),
    noteTool = ref<NoteTool>('highlight'),
    formTool = ref<'fill' | FieldKind>('fill');
  const style = reactive({
    colour: '#1b4f8f',
    size: 12,
    bold: false,
    width: 2,
    fill: '',
    opacity: 1,
    text: '',
    mark: '#ffd84d',
    substitute: true,
    fit: false,
    everywhere: false,
  });
  const contents = shallowReactive(new Map<number, PageContent>()),
    loading = new Set<number>();
  const current = ref(0),
    busy = ref(false),
    failure = ref<FfError | null>(null);
  const selection = ref<Selection | null>(null),
    picked = ref<Target | null>(null),
    draft = ref<Draft | null>(null),
    marks = ref<RedactMark[]>([]),
    hits = ref<SearchHit[]>([]),
    hit = ref(-1),
    entries = reactive<Record<string, string>>({}),
    chosen = ref(new Set<number>());

  async function load(page: number): Promise<PageContent | null> {
    const have = contents.get(page),
      at = tab.session.version;
    if (have) return have;
    if (loading.has(page)) return null;
    loading.add(page);
    try {
      const c = await call('page', { session: id, page });
      if (at === tab.session.version) contents.set(page, c);
      return c;
    } catch (e) {
      failure.value = asError(e);
      return null;
    } finally {
      loading.delete(page);
    }
  }
  function took(s: typeof tab.session, pagesMoved: boolean): void {
    Object.assign(tab.session, s);
    contents.clear();
    loading.clear();
    selection.value = picked.value = draft.value = null;
    hits.value = [];
    hit.value = -1;
    if (pagesMoved) {
      chosen.value = new Set();
      marks.value = [];
    }
    current.value = Math.min(current.value, info.value.pages.length - 1);
    forget(id, s.version);
  }
  /** Applies one change; the document stays as it was when the change is refused. */
  async function edit(op: Operation, extras: string[] = []): Promise<boolean> {
    if (busy.value) return false;
    busy.value = true;
    failure.value = null;
    try {
      const n = info.value.pages.length,
        s = await call('edit', { session: id, op, extras });
      const pageOp = /pages|insert|redact/.test(op.op) || (s.info as PdfInfo).pages.length !== n;
      took(s, pageOp);
      const w = s.warnings.map(note);
      if (w.length) notify(w[0]!, w.slice(1).join('. '));
      return true;
    } catch (e) {
      failure.value = asError(e);
      return false;
    } finally {
      busy.value = false;
    }
  }
  async function step(which: 'undo' | 'redo'): Promise<void> {
    if (busy.value || !tab.session[which]) return;
    busy.value = true;
    failure.value = null;
    try {
      took(await call(which, { session: id }), true);
    } catch (e) {
      report(e);
    } finally {
      busy.value = false;
    }
  }
  async function search(text: string, matchCase: boolean, wholeWord: boolean): Promise<void> {
    if (!text.trim()) {
      hits.value = [];
      hit.value = -1;
      return;
    }
    try {
      hits.value = await call('search', { session: id, text, matchCase, wholeWord });
      const i = hits.value.findIndex((h) => h.page >= current.value);
      hit.value = hits.value.length ? Math.max(0, i) : -1;
    } catch (e) {
      report(e);
    }
  }
  async function applyEntries(): Promise<boolean> {
    const values = Object.entries(entries).map(([name, value]) => ({ name, value }));
    if (!values.length) return true;
    if (!(await edit({ op: 'fill-form', values }))) return false;
    for (const v of values) delete entries[v.name];
    return true;
  }
  async function save(replace = false): Promise<boolean> {
    // Typed form entries belong in the saved file.
    if (!(await applyEntries())) return false;
    try {
      const g = await call('pickSave', {
        name: replace ? tab.file.name : tab.session.dirty ? `${stem(tab.file.name)}-edited.pdf` : tab.file.name,
      });
      if (!g) return false;
      const s = await call('saveSession', { session: id, grant: g.grant, replaceOriginal: replace });
      if (s.version !== tab.session.version) took(s, false);
      else Object.assign(tab.session, s);
      notify('Saved', g.name);
      return true;
    } catch (e) {
      const x = asError(e);
      if (x.code === 'destinationExists')
        notify(
          'That is the original file',
          'Choose another name to keep it, or use Replace original from the save menu.',
          'error',
        );
      else {
        const m = explain(x);
        notify(m.title, m.next, 'error');
      }
      return false;
    }
  }
  const selected = computed(() => {
    const s = selection.value,
      c = s && contents.get(s.page);
    return s && c ? { page: s.page, text: textOf(c.words, s.from, s.to), areas: areasOf(c.words, s.from, s.to) } : null;
  });
  watch(mode, () => {
    selection.value = picked.value = draft.value = failure.value = null;
  });
  watch([addTool, noteTool, formTool], () => {
    draft.value = null;
  });
  const author = () => settings.author || 'Reviewer';
  return {
    tab,
    id,
    info,
    mode,
    addTool,
    noteTool,
    formTool,
    style,
    contents,
    load,
    current,
    busy,
    failure,
    selection,
    selected,
    picked,
    draft,
    marks,
    hits,
    hit,
    entries,
    chosen,
    edit,
    step,
    search,
    save,
    applyEntries,
    author,
    goTo: (p: number) => {
      void p;
    },
  };
}
export type Editor = ReturnType<typeof createEditor>;
export const editorKey: InjectionKey<Editor> = Symbol('editor');
