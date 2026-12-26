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
import { computed, reactive, ref, shallowReactive, shallowRef, toRaw, watch, watchEffect } from 'vue';
import { asError, call, listen, windowDo, windowStays } from './bridge';
import { explain, note } from './format';
import type { IconName } from './icons';
import { remembered } from './languages';
import { forget } from './tiles';
import { moving, refreshTransfers, transfers } from './transfers';
import { runningRequest, visualRequest } from './search';
import { carriedFile, decideOpen, directAction, type DocRef } from './navigate';
import type { DataTable, RecoveredReview } from './data';
import { start as first, toolById, type Field, type Values } from './tools';

export type Tab =
  | { id: string; kind: 'home' | 'tools' | 'batch' | 'history' | 'settings'; title: string }
  | { id: string; kind: 'tool'; title: string; tool: string; files: OpenedFile[]; values?: Values }
  | { id: string; kind: 'document'; title: string; session: Session; file: OpenedFile; mode: string; visualSignature?: boolean };

const defaults: Settings = {
  theme: 'system',
  motion: 'system',
  language: 'en',
  units: 'mm',
  resource: 'auto',
  conflict: 'number',
  keepRecents: true,
  keepUnsaved: true,
  checkUpdates: false,
  downloadUpdates: false,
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
  pins: [],
  homeSet: 'kept',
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
export function notify(title: string, text = '', tone: Notice['tone'] = 'info', action?: Notice['action'], stays = false): void {
  const id = ++count;
  notices.push({ id, title, text, tone, action });
  if (notices.length > 4) notices.shift();
  // A message that names files stays until the person has dealt with it.
  if (!stays) setTimeout(() => dismiss(id), tone === 'error' ? 12000 : 5000);
}
export function dismiss(id: number): void {
  const i = notices.findIndex((n) => n.id === id);
  if (i >= 0) notices.splice(i, 1);
}
export function report(e: unknown): void {
  const info = asError(e);
  if (info.code === 'cancelled') return;
  const x = explain(info);
  notify(x.title, x.next, 'error', undefined, x.stays);
}

export function show(kind: 'tools' | 'batch' | 'history' | 'settings' | 'home'): void {
  const now = active.value;
  if (
    (kind === 'home' || kind === 'tools') &&
    (now.kind === 'document' || (now.kind === 'tool' && now.tool === 'markdown-studio'))
  ) {
    originId.value = now.id;
    offerCurrent.value = true;
  }
  if (kind !== 'home' && kind !== 'tools') offerCurrent.value = false;
  const title = { tools: 'All tools', batch: 'Batch', history: 'History', settings: 'Settings', home: 'Home' }[kind];
  if (!tabs.some((t) => t.id === kind)) tabs.push({ id: kind, kind, title });
  activeId.value = kind;
}
/** The document named on Home and All Tools, when the person left one open. */
export const originId = ref('');
/** True while that name is on screen. A hidden document is never used. */
export const offerCurrent = ref(false);
export const currentOffer = computed(() => {
  if (!offerCurrent.value || !['home', 'tools'].includes(active.value.kind)) return null;
  const t = tabs.find((t) => t.id === originId.value);
  if (t?.kind === 'document') return { id: t.id, name: t.title, type: t.session.info.type, handle: t.file.handle };
  if (t?.kind === 'tool') return { id: t.id, name: t.title, type: 'markdown', handle: '' };
  return null;
});
export function chooseAnother(): void {
  offerCurrent.value = false;
}
/** The document offered by name on Home and All tools, as input for a typed request. */
export function offeredFiles(): OpenedFile[] {
  const id = currentOffer.value?.id;
  const t = tabs.find((t) => t.id === id);
  return t?.kind === 'document' ? [carryDocument(t)] : [];
}
/**
 * Sets the mode of an open PDF without remounting it.
 * Resolves false when pending text could not be kept. The recorded mode stays as it was.
 */
export const modeSetters = new Map<string, (mode: string) => void | Promise<boolean>>();
/** Image adjustments live in the studio, even after a copy has been saved. */
export const imageEdits = new Map<string, { changed: () => boolean; showExport: () => void; saved: () => string | undefined }>();
export const handovers = new Map<
  string,
  { unfinished: () => boolean; ready: () => Promise<boolean>; markedOnly?: () => object | null }
>();
/** Opens export for the Markdown document already on screen, including unsaved text. */
export const studioActions = new Map<string, { export: () => void }>();
function openMarkdownExport(): boolean {
  const here = active.value;
  const id =
    here.kind === 'tool' && here.tool === 'markdown-studio'
      ? here.id
      : currentOffer.value && tabs.some((t) => t.id === originId.value && t.kind === 'tool' && t.tool === 'markdown-studio')
        ? originId.value
        : '';
  const act = id ? studioActions.get(id) : undefined;
  if (!id || !act) return false;
  activeId.value = id;
  act.export();
  return true;
}
/** Set up a batch, or look at work that is already running. Both live in Batch. */
export const batchPane = ref<'setup' | 'running'>('setup');
export function showRunning(): void {
  batchPane.value = 'running';
  show('batch');
}
let next = 0;
const docRef = (t: Extract<Tab, { kind: 'document' }>): DocRef => ({
  id: t.id,
  handle: t.file.handle,
  type: t.session.info.type,
});
function focusMode(tab: Extract<Tab, { kind: 'document' }>, mode: string, visual = false): void {
  activeId.value = tab.id;
  if (!mode) return;
  const set = modeSetters.get(tab.id);
  // The editor applies the mode only after pending text is kept. A picture has no such step.
  if (set)
    void Promise.resolve(set(mode)).then((ok) => {
      if (visual && ok && tab.mode === 'add') tab.visualSignature = true;
    });
  else tab.mode = mode;
}
// Bind each handover to the bytes and any redaction choice reviewed before the tool loads.
const reviews = new WeakMap<OpenedFile, { id: string; version: number; marks?: object | null }>();
export function sourceProblem(file: OpenedFile): string {
  const review = reviews.get(toRaw(file));
  if (!review) return '';
  const tab = documents.value.find((t) => t.id === review.id && t.session.session === file.handle);
  if (!tab) return 'The document was closed. Open it again before continuing.';
  const edit = handovers.get(tab.id);
  if (edit?.unfinished() && (!review.marks || edit.markedOnly?.() !== review.marks))
    return 'Review the pending edits in the document and open this tool again.';
  if (tab.session.version !== review.version)
    return 'The document changed. Open this tool again from the document to refresh its preview.';
  return '';
}
/** The session the person is editing, never the copy first opened from disk. */
function carryDocument(tab: Extract<Tab, { kind: 'document' }>): OpenedFile {
  const file = carriedFile({
    handle: tab.session.session,
    name: tab.file.name,
    bytes: tab.session.bytes,
    info: tab.session.info,
  });
  reviews.set(file, { id: tab.id, version: tab.session.version, marks: handovers.get(tab.id)?.markedOnly?.() });
  return file;
}
/** An explicit file that is already open is the edited session, matched by handle only. */
function preferSessions(list: OpenedFile[]): OpenedFile[] {
  return list.map((f) => {
    const doc = sourceOf(f);
    return doc?.kind === 'document' ? carryDocument(doc) : f;
  });
}
function sourceOf(file: OpenedFile) {
  return documents.value.find((t) => file.handle && (file.handle === t.file.handle || file.handle === t.session.session));
}
export function editedImage(files: OpenedFile[]) {
  for (const f of files) {
    const source = sourceOf(f);
    if (!source) continue;
    const edits = imageEdits.get(source.id);
    if (!edits?.changed()) continue;
    activeId.value = source.id;
    edits.showExport();
    notify(
      'Save a copy with your edits first',
      'Then choose that copy in the next tool. The original does not include these edits.',
    );
    return true;
  }
  return false;
}
/** Only carry a saved result while it still matches every adjustment in the studio. */
function savedImage(files: OpenedFile[], next: (file: OpenedFile) => void) {
  const source = files.length === 1 && files[0] && sourceOf(files[0]);
  if (!source) return false;
  const edits = imageEdits.get(source.id);
  const handle = edits?.changed() && edits.saved();
  if (!handle) return false;
  const origin = activeId.value;
  void openResult(
    handle,
    () => activeId.value === origin && imageEdits.get(source.id)?.saved() === handle,
    (file) => {
      if (file.info?.type !== 'image') return false;
      next(file);
      return true;
    },
  );
  return true;
}
function prepareSources(files: OpenedFile[], next: (current: OpenedFile[]) => void) {
  const sources = [...new Set(files.map(sourceOf).filter((x) => !!x))];
  const pending = sources.filter((x) => handovers.get(x.id)?.unfinished());
  if (!pending.length) return false;
  void (async () => {
    for (const source of pending) {
      if (!documents.value.includes(source)) return;
      activeId.value = source.id;
      if (!(await handovers.get(source.id)?.ready()) || activeId.value !== source.id) return;
    }
    if (sources.every((x) => documents.value.includes(x)))
      next(
        files.map((f) => {
          const source = sourceOf(f);
          return source ? carryDocument(source) : f;
        }),
      );
  })().catch(report);
  return true;
}
/** Opens a tool with files and, where a form is concerned, values already filled in. */
export function openTool(tool: string, files: OpenedFile[] = [], values: Values = {}, finished = false): void {
  const t = toolById(tool);
  if (!t) return;
  if (locked.value || closing.value) return;
  if (tool === 'markdown-to-pdf' && !files.length && openMarkdownExport()) return;
  const documents = tabs.flatMap((tab) => (tab.kind === 'document' ? [docRef(tab)] : []));
  const activeTab = active.value;
  const origin = documents.find((d) => d.id === originId.value) ?? null;
  const decision = decideOpen(
    {
      view: t.view,
      mode: t.view === 'document' ? t.mode : undefined,
      panel: t.view === 'image' ? t.panel : undefined,
      kinds: t.kinds,
    },
    {
      active:
        activeTab.kind === 'document'
          ? { kind: 'document', id: activeTab.id, handle: activeTab.file.handle, type: activeTab.session.info.type }
          : { kind: activeTab.kind, id: activeTab.id },
      origin,
      offerCurrent: !!currentOffer.value,
      documents,
      files: files.map((f) => ({ handle: f.handle })),
      held: locked.value !== null || closing.value !== null,
    },
  );
  if (decision.do === 'stay') return;
  if (decision.do === 'batch') {
    show('batch');
    return;
  }
  if (decision.do === 'switch') {
    const tab = tabs.find((x) => x.id === decision.tabId);
    if (tab?.kind === 'document') focusMode(tab, decision.mode, values.visualSignature === true);
    return;
  }
  if (decision.do === 'pick' || decision.do === 'open-files') {
    const mode =
      decision.do === 'open-files' ? decision.mode : t.view === 'document' ? t.mode : t.view === 'image' ? t.panel : '';
    void (async () => {
      try {
        await openFiles(
          files.length ? files : await call('pickFiles', { many: true, kinds: t.kinds }),
          mode,
          false,
          values.visualSignature === true,
        );
      } catch (e) {
        report(e);
      }
    })();
    return;
  }
  const from = decision.filesFrom ? tabs.find((x) => x.id === decision.filesFrom) : undefined;
  const input = files.length ? files : from?.kind === 'document' ? [carryDocument(from)] : [];
  if (tool === 'capture' && !files.length) {
    const open = tabs.find((x) => x.kind === 'tool' && x.tool === tool);
    if (open) {
      activeId.value = open.id;
      return;
    }
  }
  if (savedImage(input, (file) => openTool(tool, [file], values))) return;
  if (editedImage(input)) return;
  if (!finished && prepareSources(input, (current) => openTool(tool, current, values, true))) return;
  const chosen = preferSessions(input);
  const same = tabs.find(
    (x) =>
      x.kind === 'tool' &&
      x.tool === tool &&
      !x.files.length &&
      !chosen.length &&
      !Object.keys(values).length &&
      // Its start page may have become a document since.
      (tool !== 'markdown-studio' || x.title === t.name),
  );
  if (same?.kind === 'tool') {
    if (Object.keys(values).length) same.values = { ...same.values, ...values };
    activeId.value = same.id;
    return;
  }
  // A workspace that is already open keeps its draft and only changes panel.
  const open = tabs.find((x) => x.kind === 'tool' && x.tool === tool && !chosen.length);
  if (open?.kind === 'tool' && (tool === 'files' || tool === 'developer-tools' || tool === 'data-studio' || tool === 'capture')) {
    if (Object.keys(values).length) open.values = { ...open.values, ...values };
    activeId.value = open.id;
    return;
  }
  const id = `tool-${++next}`;
  tabs.push({
    id,
    kind: 'tool',
    title: tool === 'markdown-studio' ? (chosen[0]?.name ?? t.name) : t.name,
    tool,
    files: chosen,
    values,
  });
  activeId.value = id;
}
/** Search that names a panel inside a workspace opens that panel. */
let routeSerial = 0;
export function openSearched(query: string, toolId?: string): void {
  if (toolId === 'batch' && runningRequest(query)) return showRunning();
  if (toolId === 'add-content' && visualRequest(query)) return openTool(toolId, [], { visualSignature: true });
  const direct = directAction(query);
  // Another row that was chosen on purpose wins over what the words name.
  if (direct && (!toolId || toolId === direct.tool)) {
    openTool(direct.tool, [], { ...direct.values, routeSerial: ++routeSerial });
    return;
  }
  if (toolId) openTool(toolId);
}
export function togglePin(id: string): void {
  const pins = settings.pins.includes(id) ? settings.pins.filter((x) => x !== id) : [...settings.pins, id];
  void saveSettings({ pins });
}

/** Shows the steps of a typed request together with the files it will work on. */
export function openCommand(text: string, option: number, files: OpenedFile[]): void {
  if (locked.value || closing.value || savedImage(files, (file) => openCommand(text, option, [file])) || editedImage(files))
    return;
  const launch = (current: OpenedFile[]) => {
    const id = `tool-${++next}`;
    tabs.push({ id, kind: 'tool', title: text, tool: 'command', files: current, values: { text, option } });
    activeId.value = id;
  };
  if (!prepareSources(files, launch)) launch(preferSessions(files));
}

/** Tabs holding work outside the native document: unapplied form entries, unsaved results. */
export const unsaved = shallowReactive(new Map<string, () => boolean>());
export const hasUnsaved = (t: Tab): boolean => (t.kind === 'document' && t.session.dirty) || !!unsaved.get(t.id)?.();

/** Reviewed tables waiting for the Data Studio tab that was opened for them. */
export const reviewedTables = new Map<string, DataTable>();
/** Opens Data Studio on reviewed cells. An existing studio keeps its own work. */
export function openReviewedTable(table: DataTable, file?: OpenedFile): void {
  const id = `tool-${++next}`;
  reviewedTables.set(id, table);
  tabs.push({
    id,
    kind: 'tool',
    title: table.sheetName || 'Data Studio',
    tool: 'data-studio',
    files: file ? [file] : [],
  });
  activeId.value = id;
}
/** Comparisons that came back from a crash and wait for their tab. */
export const recoveredReviews = new Map<string, RecoveredReview>();
export function openReview(review: RecoveredReview): void {
  const id = `tool-${++next}`;
  recoveredReviews.set(id, review);
  tabs.push({ id, kind: 'tool', title: 'Data Studio', tool: 'data-studio', files: [] });
  activeId.value = id;
}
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
    while (dialogPending()) await waitForDialog();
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

/** Files that are being read, by their handle, with the name to show. */
export const opening = shallowReactive(new Map<string, string>());
/** Shows that a file is being read. A second request for it, such as from a double click, does nothing. */
export async function whileOpening(key: string, name: string, work: () => Promise<void>): Promise<void> {
  if (opening.has(key)) return;
  opening.set(key, name);
  try {
    await work();
  } finally {
    opening.delete(key);
  }
}

/** A system request can arrive while a different file is asking for a password or permission to close. */
function dialogPending(): boolean {
  return !!(locked.value || closing.value || leaving.value);
}
function waitForDialog(): Promise<void> {
  return new Promise((resolve) => {
    const stop = watch(dialogPending, (pending) => {
      if (pending) return;
      stop();
      resolve();
    });
  });
}

export async function openFiles(files: OpenedFile[], mode = '', again = false, visual = false): Promise<void> {
  const documents: OpenedFile[] = [],
    video: OpenedFile[] = [],
    audio: OpenedFile[] = [];
  for (const raw of files) {
    while (dialogPending()) await waitForDialog();
    try {
      // The same handle is the document already open, including unsaved edits.
      // `again` is the explicit "open the file on disk" action.
      if (!again && raw.handle) {
        const existing = tabs.find((t) => t.kind === 'document' && t.file.handle === raw.handle);
        if (existing?.kind === 'document') {
          focusMode(existing, mode, visual);
          continue;
        }
      }
      await whileOpening(raw.handle || raw.name, raw.name, async () => {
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
        } else if (f.info?.type === 'media') (f.info.details.videoTracks ? video : audio).push(f);
        else if (f.info?.type === 'document') documents.push(f);
        else await openDocument(f, mode, visual);
      });
    } catch (e) {
      report(e);
    }
  }
  // Office and text files have no editor here; the useful next step is a PDF.
  while (dialogPending()) await waitForDialog();
  if (video.length) openTool('convert-video', video);
  if (audio.length) openTool('convert-audio', audio);
  const markdown = (f: OpenedFile) => f.info?.type === 'document' && f.info.format === 'md',
    office = documents.filter((f) => !markdown(f));
  for (const f of documents.filter(markdown)) openTool('markdown-studio', [f]);
  if (office.length) openTool('office-to-pdf', office);
}
export async function openDocument(f: OpenedFile, mode = '', visual = false): Promise<void> {
  const session = await call('open', { handle: f.handle });
  while (dialogPending()) await waitForDialog();
  adopt(f, session, mode, visual);
}
function adopt(f: OpenedFile, session: Session, mode = '', visual = false): void {
  const id = `doc-${session.session}`;
  tabs.push({ id, kind: 'document', title: f.name, session, file: f, mode, ...(visual ? { visualSignature: true } : {}) });
  activeId.value = id;
  if (session.warnings.length) notify(f.name, session.warnings.map(note).join('. '), 'error');
  void refreshHistory();
}
/** Documents whose changes were not saved when the application last ended unexpectedly. */
export const leftovers = ref<Unsaved[]>([]);
export async function recover(u: Unsaved): Promise<void> {
  try {
    await whileOpening(`recover:${u.id}`, u.name, async () => {
      const r = await call('recover', { id: u.id });
      leftovers.value = leftovers.value.filter((x) => x.id !== u.id);
      if ('media' in r) await openFiles([r.media]);
      else if ('markdown' in r) openMarkdown(r.markdown);
      else if ('review' in r) openReview(r.review);
      else adopt(r.file, r.session);
    });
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

/** Tabs with work under way that closing them would stop or lose sight of. */
export const running = shallowReactive(new Map<string, () => boolean>());
export const isRunning = (t: Tab): boolean => !!running.get(t.id)?.();
/** True while a job has not come to an end. */
export function underWay(job: string): boolean {
  const s = jobs.get(job);
  return !!s && !ended(s.state);
}

export const closing = ref<Tab | null>(null);
export function closeTab(id: string, sure = false): void {
  const i = tabs.findIndex((t) => t.id === id),
    t = tabs[i];
  if (!t || t.id === 'home') return;
  if ((hasUnsaved(t) || isRunning(t)) && !sure) {
    activeId.value = id;
    closing.value = t;
    return;
  }
  // The tab goes first, so a second click can't reach its neighbour while the engine closes the file.
  tabs.splice(i, 1);
  unsaved.delete(id);
  running.delete(id);
  savers.delete(id);
  actions.delete(id);
  modeSetters.delete(id);
  handovers.delete(id);
  reviewedTables.delete(id);
  recoveredReviews.delete(id);
  if (originId.value === id) {
    originId.value = '';
    offerCurrent.value = false;
  }
  if (t.kind === 'document') {
    forget(t.session.session);
    void call('close', { session: t.session.session }).catch(report);
  }
  if (activeId.value === id) activeId.value = (tabs[i] ?? tabs[i - 1] ?? home).id;
}

/** Keep the generated copy independent of the job that created it. */
const openingResults = new Set<string>();
export function compressResult(handle: string, current: () => boolean) {
  return openResult(handle, current, (f) => {
    if (f.info?.type !== 'pdf' || f.info.signed) {
      notify('Check the PDF before compressing');
      return false;
    }
    openTool('compress-pdf', [f]);
    return true;
  });
}
async function openResult(handle: string, current: () => boolean, accept: (file: OpenedFile) => boolean) {
  if (openingResults.has(handle) || !current()) return;
  openingResults.add(handle);
  let unused = '';
  try {
    const raw = await call('useOutput', { handle, keep: true });
    unused = raw.handle;
    if (!current()) return;
    const f = await identify(raw);
    if (!current() || locked.value || closing.value) return;
    if (f.error) {
      const x = explain(f.error);
      notify(x.title, x.next, 'error');
      return;
    }
    if (raw.revision !== f.revision) {
      notify('The saved file changed', 'Choose the file again to check the latest version.', 'error');
      return;
    }
    if (accept(f)) unused = '';
  } catch (e) {
    report(e);
  } finally {
    openingResults.delete(handle);
    if (unused) void call('forget', { handles: [unused] }).catch(report);
  }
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
  if (/\.(pdf|jpe?g|jfif|png|webp|avif|hei[cf]|tiff?|bmp|gif|ico|svg|psd|md|markdown|mdown|mkd)$/i.test(h.name))
    await openFiles([h.file]);
  else {
    const handle = h.file.handle;
    await whileOpening(handle, h.name, async () => void (await call('openFile', { handle }))).catch(report);
  }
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
  const names = tabs.filter(hasUnsaved).map((t) => t.title),
    busy = working.value > 0 || tabs.some(isRunning);
  if (!names.length && !busy) {
    void windowDo('leave');
    return;
  }
  leaving.value = { unsaved: names, working: busy };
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
/** Email Sandbox changes from the local SMTP capture service. */
export const mailEvents = shallowReactive(new Map<string, number>());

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
    } else if (e.type === 'opened' || e.type === 'dropped') {
      if (e.type === 'dropped' && dropped.value) dropped.value(e.data);
      else void openFiles(e.data);
    } else if (e.type === 'scanned') scanned.value?.(e.data.file, e.data.blank);
    else if (e.type === 'markdown') outside.set(e.data.session, e.data.change);
    else if (e.type === 'transfer') transfers.set(e.data.id, e.data);
    else if (e.type === 'mail') {
      mailEvents.set(e.data.project, (mailEvents.get(e.data.project) ?? 0) + 1);
    } else Object.assign(settings, e.data);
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
  await tellRestoredNames();
  await refreshTransfers().catch(report);
  capabilities.value = await call('capabilities').catch(() => null);
}
/** Says what a rename that was cut off got back at this start. It stays until it is dismissed. */
export async function tellRestoredNames(): Promise<void> {
  const names = await call('restoredNames').catch(() => null);
  if (!names || (!names.restored && !names.left.length)) return;
  const count = names.restored === 1 ? '1 file has its old name' : `${names.restored} files have their old names`;
  const back = names.restored ? `${count} again.` : '';
  notify(
    names.left.length ? 'An interrupted rename needs a look' : 'An interrupted rename was undone',
    [back, ...names.left.slice(0, 5).map((line) => `${line}.`), names.left.length > 5 ? `And ${names.left.length - 5} more.` : '']
      .filter(Boolean)
      .join(' '),
    names.left.length ? 'error' : 'info',
    undefined,
    true,
  );
}
export const savingSettings = ref(0);
export async function saveSettings(patch: Partial<Settings>): Promise<void> {
  savingSettings.value++;
  const old = { ...settings };
  Object.assign(settings, patch);
  try {
    await call('setSettings', { settings: { ...settings } });
    if (patch.keepUnsaved === false) leftovers.value = [];
  } catch (e) {
    Object.assign(settings, old);
    report(e);
  } finally {
    savingSettings.value--;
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
