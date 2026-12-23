/** Application state shared by the views. Documents and results stay on the native side. */
import type { Capabilities } from '@/bindings/Capabilities';
import type { FfError } from '@/bindings/FfError';
import type { HistoryItem } from '@/bindings/HistoryItem';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import type { MarkdownChange } from '@/bindings/MarkdownChange';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { Session } from '@/bindings/Session';
import type { Unsaved } from '@/bindings/Unsaved';
import type { Settings } from '@/bindings/Settings';
import { computed, reactive, ref, shallowReactive, shallowRef, watchEffect } from 'vue';
import { asError, call, listen, windowDo, windowStays } from './bridge';
import { explain, note } from './format';
import type { IconName } from './icons';
import { remembered } from './languages';
import { moving, refreshTransfers, transfers } from './transfers';
import { start as first, toolById, type Field, type Values } from './tools';

export type Tab =
  | { id: string; kind: 'home' | 'tools' | 'batch' | 'history' | 'settings'; title: string }
  | { id: string; kind: 'tool'; title: string; tool: string; files: OpenedFile[]; values?: Values }
  | { id: string; kind: 'document'; title: string; session: Session; file: OpenedFile; mode: string };

const defaults: Settings = {
  theme: 'system',
  motion: 'system',
  language: 'en',
  units: 'mm',
  resource: 'auto',
  conflict: 'number',
  keepRecents: true,
  keepUnsaved: true,
  favourites: [],
  author: 'Reviewer',
  shortcuts: {},
  sidebarCollapsed: false,
  ocrLanguages: ['eng'],
  sizes: [],
  prints: [],
  ocrFavourites: [],
  ocrRecent: [],
  ocrProfile: 'any',
  clipEmail: { bytes: 20_000_000, height: 480 },
  clipMessaging: { bytes: 16_000_000, height: 720 },
  markdown: { mode: 'split', size: 15, leading: 1.6, width: 80, side: true, typewriter: false, focus: false },
};
export const settings = reactive<Settings>({ ...defaults });
export const capabilities = ref<Capabilities | null>(null);

const home: Tab = { id: 'home', kind: 'home', title: 'Home' };
export const tabs = reactive<Tab[]>([home]);
export const activeId = ref('home');
export const active = computed<Tab>(() => tabs.find((t) => t.id === activeId.value) ?? home);
export const documents = computed(() => tabs.filter((t): t is Extract<Tab, { kind: 'document' }> => t.kind === 'document'));

export interface Notice {
  id: number;
  title: string;
  text: string;
  tone: 'info' | 'error';
  action?: { label: string; run: () => void };
}
export const notices = reactive<Notice[]>([]);
let count = 0;
export function notify(title: string, text = '', tone: Notice['tone'] = 'info', action?: Notice['action']): void {
  const id = ++count;
  notices.push({ id, title, text, tone, action });
  if (notices.length > 4) notices.shift();
  setTimeout(() => dismiss(id), tone === 'error' ? 12000 : 5000);
}
export function dismiss(id: number): void {
  const i = notices.findIndex((n) => n.id === id);
  if (i >= 0) notices.splice(i, 1);
}
export function report(e: unknown): void {
  const info = asError(e);
  if (info.code === 'cancelled') return;
  const x = explain(info);
  notify(x.title, x.next, 'error');
}

export function show(kind: 'tools' | 'batch' | 'history' | 'settings' | 'home'): void {
  const title = { tools: 'All tools', batch: 'Batch', history: 'History', settings: 'Settings', home: 'Home' }[kind];
  if (!tabs.some((t) => t.id === kind)) tabs.push({ id: kind, kind, title });
  activeId.value = kind;
}
/** Set up a batch, or look at work that is already running. Both live in Batch. */
export const batchPane = ref<'setup' | 'running'>('setup');
export function showRunning(): void {
  batchPane.value = 'running';
  show('batch');
}
let next = 0;
/** Opens a tool with files and, where a form is concerned, values already filled in. */
export function openTool(tool: string, files: OpenedFile[] = [], values: Values = {}): void {
  const t = toolById(tool);
  if (!t) return;
  if (t.view === 'batch') {
    show('batch');
    return;
  }
  if (t.view === 'document' || t.view === 'image') {
    const mode = t.view === 'document' ? t.mode : t.panel;
    void (async () => {
      try {
        await openFiles(files.length ? files : await call('pickFiles', { many: true, kinds: t.kinds }), mode);
      } catch (e) {
        report(e);
      }
    })();
    return;
  }
  const same = tabs.find(
    (x) =>
      x.kind === 'tool' &&
      x.tool === tool &&
      !x.files.length &&
      !files.length &&
      !Object.keys(values).length &&
      // Its start page may have become a document since.
      (tool !== 'markdown-studio' || x.title === t.name),
  );
  if (same) {
    activeId.value = same.id;
    return;
  }
  const id = `tool-${++next}`;
  tabs.push({ id, kind: 'tool', title: tool === 'markdown-studio' ? (files[0]?.name ?? t.name) : t.name, tool, files, values });
  activeId.value = id;
}

/** Shows the steps of a typed request together with the files it will work on. */
export function openCommand(text: string, option: number, files: OpenedFile[]): void {
  const id = `tool-${++next}`;
  tabs.push({ id, kind: 'tool', title: text, tool: 'command', files, values: { text, option } });
  activeId.value = id;
}

/** Tabs holding work outside the native document: unapplied form entries, unsaved results. */
export const unsaved = shallowReactive(new Map<string, () => boolean>());
export const hasUnsaved = (t: Tab): boolean => (t.kind === 'document' && t.session.dirty) || !!unsaved.get(t.id)?.();

/** Markdown documents that are already open and wait for their tab, by its name. */
export const written = new Map<string, MarkdownOpened>();
/** Opens a tab for a Markdown document that came from a crash or from another tab. */
export function openMarkdown(o: MarkdownOpened): void {
  const id = `tool-${++next}`;
  written.set(id, o);
  tabs.push({ id, kind: 'tool', title: o.name, tool: 'markdown-studio', files: [] });
  activeId.value = id;
}
/** What other programs did to the files of open Markdown documents. */
export const outside = shallowReactive(new Map<string, MarkdownChange>());
/** Saves the work of a tab before it closes. Tells whether it did. */
export const savers = shallowReactive(new Map<string, () => Promise<boolean>>());
export interface Action {
  label: string;
  words?: string;
  icon: IconName;
  run: () => void;
}
/** What the tab in front can do, for the box that finds tools. */
export const actions = shallowReactive(new Map<string, Action[]>());

/** The file whose password is being asked for. */
export const locked = ref<{ file: OpenedFile; error: FfError; done: (f: OpenedFile | null) => void } | null>(null);
let prompts: Promise<unknown> = Promise.resolve();
/** Asks for one password at a time, however many protected files arrive together. */
function askPassword(file: OpenedFile, error: FfError): Promise<OpenedFile | null> {
  const answer = prompts.then(async () => {
    const f = await new Promise<OpenedFile | null>((done) => {
      locked.value = { file, error, done };
    });
    locked.value = null;
    return f;
  });
  prompts = answer;
  return answer;
}
/** Reads facts about a file, asking for its password when needed. */
export async function identify(f: OpenedFile): Promise<OpenedFile> {
  if (!f.handle || f.info) return f;
  let r = await call('inspect', { handle: f.handle });
  while (r.error?.code === 'passwordRequired' || r.error?.code === 'wrongPassword') {
    const answer = await askPassword(r, r.error);
    if (!answer) break;
    r = answer;
  }
  return r;
}

export async function openFiles(files: OpenedFile[], mode = ''): Promise<void> {
  const documents: OpenedFile[] = [],
    video: OpenedFile[] = [],
    audio: OpenedFile[] = [];
  for (const raw of files) {
    try {
      const f = await identify(raw);
      if (f.error) {
        const x = explain(f.error);
        if (f.error.code !== 'passwordRequired')
          notify(
            `${f.name}: ${x.title}`,
            x.next,
            'error',
            f.error.code === 'damaged' && /\.pdf$/i.test(f.name)
              ? { label: 'Repair', run: () => openTool('repair-pdf', [raw]) }
              : undefined,
          );
        continue;
      }
      if (f.info?.type === 'media') {
        (f.info.details.width ? video : audio).push(f);
        continue;
      }
      if (f.info?.type === 'document') {
        documents.push(f);
        continue;
      }
      await openDocument(f, mode);
    } catch (e) {
      report(e);
    }
  }
  // Office and text files have no editor here; the useful next step is a PDF.
  if (video.length) openTool('convert-video', video);
  if (audio.length) openTool('convert-audio', audio);
  const markdown = (f: OpenedFile) => f.info?.type === 'document' && f.info.format === 'md',
    office = documents.filter((f) => !markdown(f));
  for (const f of documents.filter(markdown)) openTool('markdown-studio', [f]);
  if (office.length) openTool('office-to-pdf', office);
}
export async function openDocument(f: OpenedFile, mode = ''): Promise<void> {
  adopt(f, await call('open', { handle: f.handle }), mode);
}
function adopt(f: OpenedFile, session: Session, mode = ''): void {
  const id = `doc-${session.session}`;
  tabs.push({ id, kind: 'document', title: f.name, session, file: f, mode });
  activeId.value = id;
  if (session.warnings.length) notify(f.name, session.warnings.map(note).join('. '), 'error');
  void refreshHistory();
}
/** Documents whose changes were not saved when the application last ended unexpectedly. */
export const leftovers = ref<Unsaved[]>([]);
export async function recover(u: Unsaved): Promise<void> {
  try {
    const r = await call('recover', { id: u.id });
    leftovers.value = leftovers.value.filter((x) => x.id !== u.id);
    if ('markdown' in r) openMarkdown(r.markdown);
    else adopt(r.file, r.session);
  } catch (e) {
    report(e);
  }
}
export async function forgetUnsaved(u: Unsaved): Promise<void> {
  try {
    await call('forgetUnsaved', { id: u.id });
    leftovers.value = leftovers.value.filter((x) => x.id !== u.id);
  } catch (e) {
    report(e);
  }
}
export async function pickAndOpen(): Promise<void> {
  try {
    await openFiles(await call('pickFiles', { many: true, kinds: [] }));
  } catch (e) {
    report(e);
  }
}

export const closing = ref<Tab | null>(null);
export function closeTab(id: string, sure = false): void {
  const i = tabs.findIndex((t) => t.id === id),
    t = tabs[i];
  if (!t || t.id === 'home') return;
  if (hasUnsaved(t) && !sure) {
    activeId.value = id;
    closing.value = t;
    return;
  }
  // The tab goes first, so a second click can't reach its neighbour while the engine closes the file.
  tabs.splice(i, 1);
  unsaved.delete(id);
  savers.delete(id);
  actions.delete(id);
  if (t.kind === 'document') void call('close', { session: t.session.session }).catch(report);
  if (activeId.value === id) activeId.value = (tabs[i] ?? tabs[i - 1] ?? home).id;
}

/** Shows a transfer in the tab it belongs to. */
export function openTransfer(id: string): void {
  const t = tabs.find((t) => t.kind === 'tool' && t.values?.transfer === id);
  if (t) activeId.value = t.id;
  else openTool('copy-files', [], { transfer: id });
}

/** Files that were opened and saved, from the newest. */
export const history = ref<HistoryItem[]>([]);
export async function refreshHistory(): Promise<void> {
  history.value = settings.keepRecents ? await call('history').catch(() => []) : [];
}
/** Shows a file of the history: here when there is an editor for it, otherwise in the computer's own program. */
export async function reopen(h: HistoryItem): Promise<void> {
  if (!h.file) return;
  if (/\.(pdf|jpe?g|png|webp|avif|hei[cf]|tiff?|bmp|gif|ico|md|markdown|mdown|mkd)$/i.test(h.name)) await openFiles([h.file]);
  else await call('openFile', { handle: h.file.handle }).catch(report);
}

/** Live state of every job started in this window, updated from events. */
export const jobs = shallowReactive(new Map<string, JobSnapshot>());
const seen = new Map<string, number>();
export async function track(job: string): Promise<JobSnapshot> {
  const s = await call('snapshot', { job });
  if (!jobs.has(job)) jobs.set(job, s);
  return s;
}
const waiting = new Map<string, (() => void)[]>();
export const ended = (s: string) => s === 'completed' || s === 'failed' || s === 'cancelled';
/** Resolves when a job has stopped, whatever the outcome. */
export async function finished(job: string): Promise<JobSnapshot> {
  // Listen before asking: a quick job may end while the first answer is on its way.
  const end = new Promise<void>((r) => waiting.set(job, [...(waiting.get(job) ?? []), r]));
  const s = await track(job);
  if (!ended(s.state)) await end;
  else {
    waiting.get(job)?.forEach((f) => f());
    waiting.delete(job);
  }
  const last = await call('snapshot', { job });
  fresh.delete(job);
  jobs.set(job, last);
  return last;
}

/** Stops a job if it still runs, then releases its unsaved results. */
export async function dropJob(job: string): Promise<void> {
  try {
    await call('cancel', { job });
    await finished(job);
    await call('forgetJob', { job });
  } catch {
    // Already gone.
  }
  jobs.delete(job);
  seen.delete(job);
}

export const dropped = ref<((f: OpenedFile[]) => void) | null>(null);
export const palette = ref(false);

/** Tasks and transfers that go on or wait. */
export const working = computed(
  () => [...jobs.values()].filter((j) => !ended(j.state)).length + [...transfers.values()].filter((t) => moving(t.state)).length,
);
/** Closing the window: at once when nothing would be lost, otherwise after a question. */
export const leaving = ref<{ unsaved: string[]; working: boolean; background?: boolean } | null>(null);
function leave() {
  const names = tabs.filter(hasUnsaved).map((t) => t.title);
  if (!names.length && !working.value) {
    void windowDo('leave');
    return;
  }
  leaving.value = { unsaved: names, working: working.value > 0 };
  void windowStays().then((can) => {
    if (leaving.value) leaving.value.background = can && leaving.value.working;
  }, report);
}

/** Many small steps arrive while a batch runs; the table takes them in once per frame. */
const fresh = new Map<string, { state: JobSnapshot['state']; items: Map<number, JobSnapshot['items'][number]> }>();
function later(job: string, index: number, item: JobSnapshot['items'][number], state: JobSnapshot['state']) {
  if (!fresh.size) setTimeout(takeIn, 16);
  const f = fresh.get(job) ?? { state, items: new Map() };
  f.state = state;
  f.items.set(index, item);
  fresh.set(job, f);
}
function takeIn() {
  for (const [job, f] of fresh) {
    const old = jobs.get(job);
    if (!old) continue;
    const items = [...old.items];
    for (const [i, x] of f.items) items[i] = x;
    jobs.set(job, { job, state: f.state, items });
  }
  fresh.clear();
}

/** The view that waits for pages from a scanner. */
export const scanned = shallowRef<((file: OpenedFile, blank: boolean) => void) | null>(null);

export async function start(): Promise<void> {
  const listening = listen((e) => {
    if (e.type === 'job') {
      const { job, index, item, state, sequence } = e.data,
        old = jobs.get(job);
      if ((seen.get(job) ?? 0) > sequence) return;
      seen.set(job, sequence);
      if (old) later(job, index, item, state);
      if (ended(state)) {
        waiting.get(job)?.forEach((f) => f());
        waiting.delete(job);
      }
    } else if (e.type === 'opened') {
      if (dropped.value) dropped.value(e.data);
      else void openFiles(e.data);
    } else if (e.type === 'scanned') scanned.value?.(e.data.file, e.data.blank);
    else if (e.type === 'markdown') outside.set(e.data.session, e.data.change);
    else if (e.type === 'transfer') transfers.set(e.data.id, e.data);
    else Object.assign(settings, e.data);
  }, leave);
  try {
    Object.assign(settings, await call('settings'));
  } catch (e) {
    report(e);
  }
  watchEffect(() => {
    const r = document.documentElement;
    r.dataset.theme = settings.theme;
    r.dataset.motion = settings.motion;
  });
  await listening;
  void windowDo('ready');
  void refreshHistory();
  leftovers.value = await call('unsaved').catch(() => []);
  await refreshTransfers().catch(report);
  capabilities.value = await call('capabilities').catch(() => null);
}
export async function saveSettings(patch: Partial<Settings>): Promise<void> {
  const old = { ...settings };
  Object.assign(settings, patch);
  try {
    await call('setSettings', { settings: { ...settings } });
  } catch (e) {
    Object.assign(settings, old);
    report(e);
  }
}

/** First settings of a tool, with the recognition languages chosen last time. */
export function firstValues(fields: Field[]): Values {
  const v = first(fields);
  if ('languages' in v && settings.ocrLanguages.length) v.languages = [...settings.ocrLanguages];
  if ('profile' in v) v.profile = settings.ocrProfile;
  if ('mailLimit' in v)
    Object.assign(v, {
      mailLimit: settings.clipEmail.bytes,
      mailHeight: settings.clipEmail.height,
      chatLimit: settings.clipMessaging.bytes,
      chatHeight: settings.clipMessaging.height,
    });
  return v;
}
/** Remembers what was chosen for recognition, installed or not. */
export async function rememberLanguages(v: Values): Promise<void> {
  if (!Array.isArray(v.languages) || !v.languages.length || v.ocr === false) return;
  const now = v.languages.slice(0, 16);
  const profile = typeof v.profile === 'string' ? (v.profile as Settings['ocrProfile']) : settings.ocrProfile;
  if (now.join() === settings.ocrLanguages.join() && profile === settings.ocrProfile) return;
  await saveSettings({ ocrLanguages: now, ocrRecent: remembered(now, settings.ocrRecent), ocrProfile: profile });
}

/** Remembers the limits for email and messages when they were used. */
export async function rememberClips(v: Values): Promise<void> {
  if (v.preset === 'email')
    await saveSettings({ clipEmail: { bytes: v.mailLimit as number | null, height: Number(v.mailHeight) } });
  if (v.preset === 'messaging')
    await saveSettings({ clipMessaging: { bytes: v.chatLimit as number | null, height: Number(v.chatHeight) } });
}

/** Steps prepared elsewhere for the batch view to pick up. */
export const handoff = ref<{ steps: Operation[]; pattern: string; files: OpenedFile[]; extras?: OpenedFile[] } | null>(null);
