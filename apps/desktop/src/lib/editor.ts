/** State and actions of one open PDF, shared by the page views, rail and inspector. */
import { partsOf, rebuild, type Scan } from './rebuild';
import { computed, reactive, ref, shallowReactive, shallowRef, watch, type ComputedRef, type InjectionKey } from 'vue';
import type { AnnotKind } from '@/bindings/AnnotKind';
import type { Area } from '@/bindings/Area';
import type { FfError } from '@/bindings/FfError';
import type { FieldKind } from '@/bindings/FieldKind';
import type { MissingFont } from '@/bindings/MissingFont';
import type { NextPage } from '@/bindings/NextPage';
import type { ObjectRef } from '@/bindings/ObjectRef';
import type { Operation } from '@/bindings/Operation';
import type { PageContent } from '@/bindings/PageContent';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Point } from '@/bindings/Point';
import type { RedactMark } from '@/bindings/RedactMark';
import type { SearchHit } from '@/bindings/SearchHit';
import type { ShapeKind } from '@/bindings/ShapeKind';
import type { TextAlign } from '@/bindings/TextAlign';
import type { TextBlock } from '@/bindings/TextBlock';
import type { TextFit } from '@/bindings/TextFit';
import type { Word } from '@/bindings/Word';
import { asError, call } from './bridge';
import { explain, note, stem } from './format';
import { follow, known, matches, things as thingsOf, union, type Known } from './objects';
import type { Look } from './richtext';
import { notify, report, settings, type Tab } from './store';
import { forget } from './tiles';
import type { Mode } from './tools';

export type AddTool = 'text' | 'picture' | 'signature' | 'link' | ShapeKind;
export type NoteTool = AnnotKind | 'select';
export type EditTool = 'text' | 'arrange' | 'lines';
export type Target = { page: number; type: 'run' | 'annotation'; index: number };
/** The paragraph being typed in, for the panel beside the page. */
export interface TextControl {
  block: TextBlock;
  state: {
    look: Required<Look>;
    align: TextAlign;
    leading: number;
    fit: TextFit;
    dirty: boolean;
    /** Fonts that lack characters of the new text, with what is shown instead. */
    missing: MissingFont[];
    problem: string;
    /** What the text runs over now, in words. */
    meets: string;
    /** Lines without room at the end of the page, also while they go to the next one. */
    over: number;
    /** Where those lines go, once somebody chose it. */
    next: NextPage | null;
    undo: boolean;
    redo: boolean;
    selected: number;
  };
  /** Missing fonts whose replacement nobody has agreed to yet. */
  waiting: ComputedRef<MissingFont[]>;
  set(change: Look): void;
  shape(change: { align?: TextAlign; leading?: number; fit?: TextFit }): void;
  apply(): Promise<boolean>;
  cancel(): void;
  undo(): void;
  redo(): void;
  /** Agrees to the font shown instead of a missing one, or names another. */
  approve(font: string, use?: string): void;
  /** Sends lines without room to the next page, or keeps them here. */
  onward(to: NextPage | null): void;
  /** The number of the page being typed on. */
  page: number;
  /** Picks up the look of the selection for the next text that is chosen. */
  paint(): void;
}
/** Text copied from a paragraph together with its looks. */
export const clip = shallowRef<{ text: string; parts: { text: string; look: Look }[] } | null>(null);
export type Arrange = Omit<Extract<Operation, { op: 'change-objects' }>, 'op' | 'page' | 'items'>;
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

const pale = '#ffd84d',
  ink = '#1b4f8f';
/** Fixed sizes the engine uses for comments. */
export const NOTE_TEXT = 12,
  NOTE_LINE = 2;
export function createEditor(tab: Extract<Tab, { kind: 'document' }>, first: Mode) {
  const info = computed(() => tab.session.info as PdfInfo & { type: 'pdf' }),
    id = tab.session.session;
  const mode = ref<Mode>(first),
    addTool = ref<AddTool>('text'),
    noteTool = ref<NoteTool>('highlight'),
    formTool = ref<'fill' | FieldKind>('fill'),
    editTool = ref<EditTool>('arrange');
  const style = reactive({
    colour: '#1b4f8f',
    size: 12,
    bold: false,
    width: 2,
    fill: '',
    opacity: 1,
    text: '',
    mark: pale,
    substitute: false,
    push: false,
    ratio: true,
    fit: false,
    everywhere: false,
    snap: true,
    rulers: false,
  });
  /** Things kept together or held still, for as long as the document is open. */
  const groups = shallowReactive(new Map<number, Known[][]>()),
    locks = shallowReactive(new Map<number, Known[]>()),
    /** Where the divider between the original and the edited page stands, from 0 to 1, while they are compared. */
    comparing = ref<number | null>(null),
    guides = reactive(new Map<number, { x: number[]; y: number[] }>()),
    /** The part of a picture that will stay visible. */
    cropping = ref<{ page: number; item: ObjectRef; area: Area; round: boolean } | null>(null);
  /** Fonts whose replacement was agreed to in this document. */
  const approved = reactive(new Set<string>()),
    painter = shallowRef<Look | null>(null);
  const contents = shallowReactive(new Map<number, PageContent>()),
    loading = new Map<number, Promise<PageContent | null>>();
  const current = ref(0),
    busy = ref(false),
    failure = ref<FfError | null>(null);
  const selection = ref<Selection | null>(null),
    picked = ref<Target | null>(null),
    /** Things of the page itself that were chosen to arrange. */
    things = ref<{ page: number; items: ObjectRef[] } | null>(null),
    text = shallowRef<TextControl | null>(null),
    draft = ref<Draft | null>(null),
    /** The page after the one being typed on, as it looks with the lines that go there. */
    onward = shallowRef<{ page: number; n: number; area: Area } | null>(null),
    marks = ref<RedactMark[]>([]),
    hits = ref<SearchHit[]>([]),
    hit = ref(-1),
    entries = reactive<Record<string, string>>({}),
    chosen = ref(new Set<number>()),
    searching = ref(false),
    /** Phrases whose matches were marked; each must be gone afterwards. */
    secrets = ref<string[]>([]),
    /** The next rectangle drawn on a page fills the window. */
    zooming = ref(false),
    /** Finishes text being typed on a page. */
    pendingText = shallowRef<(() => Promise<boolean>) | null>(null),
    /** Puts what is prepared on a page, but not yet added, into the document. */
    pendingContent = shallowRef<(() => Promise<boolean>) | null>(null),
    /** Set while the person is asked what to do with areas marked for redaction. */
    askRedaction = shallowRef<((answer: 'remove' | 'keep' | 'cancel') => void) | null>(null),
    /** Resolution of the pages that redaction rebuilds. */
    redactDpi = ref(200),
    /** Finishes a move that is only shown so far. */
    moving = shallowRef<(() => Promise<boolean>) | null>(null),
    /** A text that should be opened for typing; the page it stands on takes it from here. */
    typeIn = shallowRef<{ page: number; block: TextBlock } | null>(null);
  /** Text found in a scanned page, while its paragraphs are chosen. */
  const scan = ref<Scan | null>(null);
  async function readScan(languages: string[]): Promise<void> {
    if (pendingText.value && !(await pendingText.value())) return;
    const page = current.value;
    busy.value = true;
    failure.value = null;
    try {
      const parts = partsOf(await call('readScan', { session: id, page, languages }));
      scan.value = { page, parts, chosen: [], font: '', weight: 'scan' };
      things.value = null;
    } catch (e) {
      failure.value = asError(e);
    } finally {
      busy.value = false;
    }
  }
  /** Puts real text in place of the chosen parts and stays on what is left. */
  async function rebuildScan(): Promise<void> {
    const s = scan.value;
    if (!s?.chosen.length || !(await edit(rebuild(s)))) return;
    editTool.value = 'text';
    const parts = s.parts.filter((_, i) => !s.chosen.includes(i));
    scan.value = parts.length ? { ...s, parts, chosen: [] } : null;
  }
  /** Opens the chosen paragraphs as one text that flows from each to the next. */
  async function link(): Promise<void> {
    const t = things.value;
    if (!t) return;
    // Read by column: from the left, and from the top within a column.
    const list = t.items
      .filter((i) => i.kind === 'text')
      .sort((a, b) => {
        const beside = a.area.x + a.area.w < b.area.x + 1 || b.area.x + b.area.w < a.area.x + 1;
        return beside ? a.area.x - b.area.x : a.area.y - b.area.y;
      });
    try {
      const block = await call('linked', { session: tab.session.session, page: t.page, blocks: list.map((i) => i.index) });
      typeIn.value = { page: t.page, block };
    } catch (e) {
      failure.value = asError(e);
    }
  }

  function load(page: number): Promise<PageContent | null> {
    const have = contents.get(page);
    if (have) return Promise.resolve(have);
    const same = loading.get(page);
    if (same) return same;
    const mine = read(page).finally(() => {
      if (loading.get(page) === mine) loading.delete(page);
    });
    loading.set(page, mine);
    return mine;
  }
  async function read(page: number): Promise<PageContent | null> {
    const at = tab.session.version;
    try {
      const c = await call('page', { session: id, page });
      if (at === tab.session.version) contents.set(page, c);
      return c;
    } catch (e) {
      failure.value = asError(e);
      return null;
    }
  }
  function took(s: typeof tab.session, pagesMoved: boolean, reset = pagesMoved): void {
    Object.assign(tab.session, s);
    contents.clear();
    loading.clear();
    selection.value = picked.value = draft.value = things.value = cropping.value = null;
    hits.value = [];
    hit.value = -1;
    if (!s.samePages || !s.undo) comparing.value = null;
    if (reset) {
      groups.clear();
      locks.clear();
      guides.clear();
    }
    if (pagesMoved) {
      chosen.value = new Set();
      marks.value = [];
      secrets.value = [];
    }
    current.value = Math.min(current.value, info.value.pages.length - 1);
    forget(id, s.version);
    if (Object.keys(entries).length) void dropLostEntries();
  }
  /** Entries typed for fields that no longer exist would make every later save fail. */
  async function dropLostEntries(): Promise<void> {
    const at = tab.session.version,
      names = new Set<string>();
    for (let page = 0; page < info.value.pages.length; page++) {
      const c = contents.get(page) ?? (await call('page', { session: id, page }).catch(() => null));
      if (!c || at !== tab.session.version) return;
      for (const f of c.fields) names.add(f.name);
    }
    for (const n of Object.keys(entries)) if (!names.has(n)) delete entries[n];
  }
  /** Applies one change; the document stays as it was when the change is refused. */
  async function edit(op: Operation, extras: string[] = []): Promise<boolean> {
    if (busy.value) return false;
    busy.value = true;
    failure.value = null;
    try {
      const n = info.value.pages.length,
        s = await call('edit', { session: id, op, extras });
      const pageOp = /pages|page-box|margins|contents|insert|redact/.test(op.op) || (s.info as PdfInfo).pages.length !== n;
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
  /** Changes the chosen things and keeps them chosen. */
  async function arrange(change: Partial<Arrange>): Promise<boolean> {
    const t = things.value;
    if (!t) return false;
    const from = union(t.items.map((i) => i.area)),
      m = { from, ...change, to: change.to ?? from };
    if (!(await edit({ op: 'change-objects', page: t.page, items: t.items, ...change }))) return false;
    const c = await load(t.page),
      items = c && mode.value === 'edit' && editTool.value === 'arrange' ? follow(t.items, thingsOf(c), m) : [];
    if (items.length) things.value = { page: t.page, items };
    if (items.length === t.items.length && !change.copy) remember(t.page, t.items, items);
    return true;
  }
  const isLocked = (page: number, o: ObjectRef) => !!locks.get(page)?.some((k) => matches(k, o));
  /** A thing together with everything in its group. */
  function whole(page: number, o: ObjectRef): ObjectRef[] {
    const g = groups.get(page)?.find((g) => g.some((k) => matches(k, o))),
      c = contents.get(page);
    if (!g || !c) return [o];
    const all = thingsOf(c).filter((x) => g.some((k) => matches(k, x)));
    return all.length ? all : [o];
  }
  /** Notes the new places of things, so that groups and locks survive the move and its undoing. */
  function remember(page: number, before: ObjectRef[], after: ObjectRef[]): void {
    const lists = [...(groups.get(page) ?? []), locks.get(page) ?? []];
    before.forEach((b, i) => {
      const a = after[i];
      if (!a || a.kind !== b.kind) return;
      for (const k of lists.flat()) if (matches(k, b) && !matches(k, a)) k.areas.push(a.area);
    });
  }
  function group(on: boolean): void {
    const t = things.value;
    if (!t) return;
    const rest = (groups.get(t.page) ?? []).filter((g) => !g.some((k) => t.items.some((o) => matches(k, o))));
    groups.set(t.page, on ? [...rest, t.items.map(known)] : rest);
  }
  function lock(on: boolean): void {
    const t = things.value;
    if (!t) return;
    const rest = (locks.get(t.page) ?? []).filter((k) => !t.items.some((o) => matches(k, o)));
    locks.set(t.page, on ? [...rest, ...t.items.map(known)] : rest);
  }
  /** Gives each chosen thing its own new place, in one step. */
  async function place(to: Area[]): Promise<boolean> {
    const t = things.value;
    if (!t || to.length !== t.items.length) return false;
    const still = t.items.every((o, i) => Math.abs(o.area.x - to[i]!.x) + Math.abs(o.area.y - to[i]!.y) < 0.05);
    if (still) return true;
    if (!(await edit({ op: 'place-objects', page: t.page, items: t.items, to }))) return false;
    const c = await load(t.page);
    if (!c) return true;
    const now = thingsOf(c),
      items = t.items.map((o, i) => now.find((n) => matches({ kind: o.kind, areas: [to[i]!] }, n)));
    const found = items.filter((o): o is ObjectRef => !!o);
    if (found.length === t.items.length) {
      remember(t.page, t.items, found);
      if (mode.value === 'edit' && editTool.value === 'arrange') things.value = { page: t.page, items: found };
    }
    return true;
  }
  async function crop(whole = false): Promise<boolean> {
    const k = cropping.value,
      t = things.value,
      page = k?.page ?? t?.page,
      item = k?.item ?? t?.items[0];
    if (page === undefined || !item) return false;
    const ok = await edit({
      op: 'change-objects',
      page,
      items: [item],
      crop: whole ? { area: null, round: false } : { area: k!.area, round: k!.round },
    });
    if (ok) cropping.value = null;
    return ok;
  }
  async function removeThings(): Promise<boolean> {
    const t = things.value;
    if (t?.items.some((o) => isLocked(t.page, o))) return false;
    return !!t && edit({ op: 'delete-objects', page: t.page, items: t.items });
  }
  async function step(which: 'undo' | 'redo'): Promise<void> {
    // A move that is only shown so far would otherwise land after the step before it was undone.
    if (moving.value && !(await moving.value())) return;
    if (busy.value || !tab.session[which]) return;
    busy.value = true;
    failure.value = null;
    try {
      const n = info.value.pages.length,
        s = await call(which, { session: id }),
        moved = (s.info as PdfInfo).pages.length !== n;
      took(s, true, moved);
    } catch (e) {
      report(e);
    } finally {
      busy.value = false;
    }
  }
  let round = 0;
  /** Reports whether these are still the newest results. */
  async function search(text: string, matchCase: boolean, wholeWord: boolean): Promise<boolean> {
    const mine = ++round;
    if (!text.trim()) {
      hits.value = [];
      hit.value = -1;
      searching.value = false;
      return false;
    }
    searching.value = true;
    try {
      const found = await call('search', { session: id, text, matchCase, wholeWord });
      if (mine !== round) return false;
      hits.value = found;
      const i = hits.value.findIndex((h) => h.page >= current.value);
      hit.value = hits.value.length ? Math.max(0, i) : -1;
      return true;
    } catch (e) {
      if (mine === round) report(e);
      return false;
    } finally {
      if (mine === round) searching.value = false;
    }
  }
  /** Puts everything typed but not yet applied into the document. */
  async function settle(): Promise<boolean> {
    if (pendingText.value && !(await pendingText.value())) return false;
    if (pendingContent.value && !(await pendingContent.value())) return false;
    return applyEntries();
  }
  /**
   * Before the document goes anywhere: everything prepared is in it, and the person has
   * decided about areas that are marked for redaction and still readable.
   */
  async function ready(): Promise<boolean> {
    if (!(await settle())) return false;
    if (!marks.value.length) return true;
    askRedaction.value?.('cancel');
    const answer = await new Promise<'remove' | 'keep' | 'cancel'>((r) => (askRedaction.value = r));
    askRedaction.value = null;
    if (answer !== 'remove') return answer === 'keep';
    return edit({ op: 'redact', marks: marks.value, dpi: redactDpi.value, colour: '#000000', mustNotContain: secrets.value });
  }
  async function applyEntries(): Promise<boolean> {
    const values = Object.entries(entries).map(([name, value]) => ({ name, value }));
    if (!values.length) return true;
    if (!(await edit({ op: 'fill-form', values }))) return false;
    for (const v of values) delete entries[v.name];
    return true;
  }
  async function save(replace = false): Promise<boolean> {
    if (!(await ready())) return false;
    try {
      const g = await call('pickSave', {
        name: replace ? tab.file.name : tab.session.dirty ? `${stem(tab.file.name)}-edited.pdf` : tab.file.name,
      });
      if (!g) return false;
      busy.value = true;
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
    } finally {
      busy.value = false;
    }
  }
  const selected = computed(() => {
    const s = selection.value,
      c = s && contents.get(s.page);
    return s && c ? { page: s.page, text: textOf(c.words, s.from, s.to), areas: areasOf(c.words, s.from, s.to) } : null;
  });
  watch(mode, () => {
    selection.value = picked.value = draft.value = things.value = cropping.value = failure.value = null;
  });
  watch(editTool, () => {
    painter.value = null;
    picked.value = things.value = cropping.value = failure.value = null;
  });
  watch([addTool, noteTool, formTool], () => {
    draft.value = null;
  });
  // Yellow suits a highlight and is unreadable as text or thin lines.
  watch(noteTool, (now) => {
    const thin = now === 'free-text' || now === 'ink';
    if (thin && style.mark === pale) style.mark = ink;
    else if (!thin && style.mark === ink) style.mark = pale;
  });
  // A paragraph that is only open for typing is not a change yet.
  const typed = () => !!pendingText.value && (!text.value || text.value.state.dirty),
    pending = computed(
      () => tab.session.dirty || Object.keys(entries).length > 0 || typed() || !!pendingContent.value || marks.value.length > 0,
    ),
    /** Something on screen that the document itself does not hold yet. */
    unfinished = () => typed() || !!pendingContent.value || marks.value.length > 0 || Object.keys(entries).length > 0;
  const author = () => settings.author || 'Reviewer';
  return {
    tab,
    id,
    info,
    mode,
    addTool,
    noteTool,
    formTool,
    editTool,
    things,
    text,
    approved,
    painter,
    arrange,
    place,
    groups,
    locks,
    guides,
    comparing,
    typeIn,
    link,
    scan,
    readScan,
    rebuildScan,
    cropping,
    crop,
    isLocked,
    whole,
    group,
    lock,
    removeThings,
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
    onward,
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
    settle,
    ready,
    unfinished,
    pendingContent,
    askRedaction,
    redactDpi,
    open: ref(true),
    pending,
    pendingText,
    moving,
    searching,
    secrets,
    zooming,
    author,
    goTo: (p: number, y = 0) => {
      void [p, y];
    },
    zoomTo: (p: number, a: Area) => {
      void [p, a];
    },
  };
}
export type Editor = ReturnType<typeof createEditor>;
/** Puts a copy a little below and beside the original. */
export function duplicate(ed: Editor): Promise<boolean> {
  const t = ed.things.value;
  if (!t) return Promise.resolve(false);
  const a = union(t.items.map((i) => i.area));
  return ed.arrange({ copy: true, to: { ...a, x: a.x + 12, y: a.y + 12 } });
}
/** What the print dialog has to know about a file. */
export interface Printable {
  info: { value: PdfInfo };
  tab: { file: OpenedFile; title: string };
  ready(): Promise<boolean>;
}
export const editorKey: InjectionKey<Editor> = Symbol('editor');
