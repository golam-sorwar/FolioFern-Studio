/** The only door to the native side. It carries typed commands and opaque handles, never paths. */
import type { RecoveredReview } from './data';
import type { AddedModel } from '@/bindings/AddedModel';
import type { Capabilities } from '@/bindings/Capabilities';
import type { Components } from '@/bindings/Components';
import type { Command } from '@/bindings/Command';
import type { DataPreview } from '@/bindings/DataPreview';
import type { DocumentCheck } from '@/bindings/DocumentCheck';
import type { Expected } from '@/bindings/Expected';
import type { MarkdownAsk } from '@/bindings/MarkdownAsk';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import type { NeedsPlan } from '@/bindings/NeedsPlan';
import type { Verdict } from '@/bindings/Verdict';
import type { Event as AppEvent } from '@/bindings/Event';
import type { FfError } from '@/bindings/FfError';
import type { FoundTable } from '@/bindings/FoundTable';
import type { Grant } from '@/bindings/Grant';
import type { HiddenItem } from '@/bindings/HiddenItem';
import type { HistoryItem } from '@/bindings/HistoryItem';
import type { InstalledModel } from '@/bindings/InstalledModel';
import type { Interrupted } from '@/bindings/Interrupted';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import type { LanguageGuess } from '@/bindings/LanguageGuess';
import type { Languages } from '@/bindings/Languages';
import type { PdfDetails } from '@/bindings/PdfDetails';
import type { Printer } from '@/bindings/Printer';
import type { PrinterDetails } from '@/bindings/PrinterDetails';
import type { SplitPart } from '@/bindings/SplitPart';
import type { NewField } from '@/bindings/NewField';
import type { OcrPage } from '@/bindings/OcrPage';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PageContent } from '@/bindings/PageContent';
import type { Point } from '@/bindings/Point';
import type { PageDifference } from '@/bindings/PageDifference';
import type { PictureDifference } from '@/bindings/PictureDifference';
import type { RecipeList } from '@/bindings/RecipeList';
import type { Saved } from '@/bindings/Saved';
import type { Replacement } from '@/bindings/Replacement';
import type { ScannerAbilities } from '@/bindings/ScannerAbilities';
import type { Scanners } from '@/bindings/Scanners';
import type { ScratchPlace } from '@/bindings/ScratchPlace';
import type { SearchHit } from '@/bindings/SearchHit';
import type { SensitiveHit } from '@/bindings/SensitiveHit';
import type { Session } from '@/bindings/Session';
import type { Settings } from '@/bindings/Settings';
import type { SizeReport } from '@/bindings/SizeReport';
import type { TextBlock } from '@/bindings/TextBlock';
import type { TextDraft } from '@/bindings/TextDraft';
import type { TransferPlan } from '@/bindings/TransferPlan';
import type { TransferRow } from '@/bindings/TransferRow';
import type { TransferStatus } from '@/bindings/TransferStatus';
import type { Unfinished } from '@/bindings/Unfinished';
import type { Unsaved } from '@/bindings/Unsaved';
import type { RenamePreviewItem } from '@/bindings/RenamePreviewItem';
import type { RenameUndoManifest } from '@/bindings/RenameUndoManifest';
import type { Warning } from '@/bindings/Warning';
import type { WatchFileStatus } from '@/bindings/WatchFileStatus';
import type { WatchRule } from '@/bindings/WatchRule';
import type { MailAttachmentPreview } from '@/bindings/MailAttachmentPreview';
import type { MailAttempt } from '@/bindings/MailAttempt';
import type { MailCheckpoint } from '@/bindings/MailCheckpoint';
import type { MailComparison } from '@/bindings/MailComparison';
import type { MailImportResult } from '@/bindings/MailImportResult';
import type { MailInboxPage } from '@/bindings/MailInboxPage';
import type { MailInlineImage } from '@/bindings/MailInlineImage';
import type { MailMessageDetail } from '@/bindings/MailMessageDetail';
import type { MailProjectView } from '@/bindings/MailProjectView';
import type { MailRetentionPreview } from '@/bindings/MailRetentionPreview';
import type { MailSendResult } from '@/bindings/MailSendResult';
import type { MailServiceStatus } from '@/bindings/MailServiceStatus';
import type { MailTestResult } from '@/bindings/MailTestResult';
import type { MailWorkspace } from '@/bindings/MailWorkspace';

interface Results {
  capabilities: Capabilities;
  pickFiles: OpenedFile[];
  pickInputFolder: OpenedFile[];
  pickFolder: Grant | null;
  pickSave: Grant | null;
  pasteImage: OpenedFile[];
  inspect: OpenedFile;
  forget: null;
  open: Session;
  close: null;
  unsaved: Unsaved[];
  recover:
    { media: OpenedFile } | { file: OpenedFile; session: Session } | { markdown: MarkdownOpened } | { review: RecoveredReview };
  forgetUnsaved: null;
  keepReview: boolean;
  edit: Session;
  undo: Session;
  redo: Session;
  page: PageContent;
  linked: TextBlock;
  draft: TextDraft | null;
  search: SearchHit[];
  findPage: Point[] | null;
  findThings: Point[][];
  fonts: string[];
  addFont: string[] | null;
  addedFonts: string[];
  removeFont: null;
  replacements: Replacement[];
  compare: PageDifference[];
  comparePictures: PictureDifference;
  details: PdfDetails;
  splitPlan: SplitPart[];
  weigh: SizeReport;
  printers: Printer[];
  printFile: null;
  printerDetails: PrinterDetails;
  check: DocumentCheck;
  hidden: HiddenItem[];
  lookAtMedia: unknown;
  sensitive: SensitiveHit[];
  suggestFields: NewField[];
  previewData: DataPreview;
  addTrusted: string[] | null;
  trusted: string[];
  removeTrusted: null;
  cancelCheck: null;
  forecast: Expected[];
  taken: string[];
  planNeeds: NeedsPlan;
  verify: Verdict[];
  zipDrafts: null;
  sourceState: { changed: boolean; missing: boolean };
  saveSession: Session;
  start: string;
  snapshot: JobSnapshot;
  cancel: null;
  prioritize: null;
  queueOrder: string[];
  unfinished: Unfinished[];
  resume: string | null;
  forgetUnfinished: null;
  pickTransfer: Grant | null;
  planTransfer: TransferPlan;
  startTransfer: string;
  transfers: TransferStatus[];
  transferRows: TransferRow[];
  pauseTransfer: null;
  cancelTransfer: null;
  retryTransfer: null;
  forgetTransfer: null;
  saveTransferReport: boolean;
  interruptedTransfers: Interrupted[];
  resumeTransfer: string;
  forgetInterrupted: null;
  scratch: ScratchPlace;
  chooseScratch: ScratchPlace;
  pause: null;
  retry: number;
  forgetJob: null;
  saveDrafts: Saved[];
  openOutput: null;
  revealOutput: null;
  copyOutput: null;
  openWebsite: null;
  useOutput: OpenedFile;
  settings: Settings;
  setSettings: null;
  recipes: RecipeList;
  saveRecipe: null;
  deleteRecipe: null;
  importRecipe: string | null;
  exportRecipe: null;
  watches: WatchRule[];
  watchStatuses: WatchFileStatus[];
  retryWatch: null;
  saveWatch: null;
  deleteWatch: null;
  history: HistoryItem[];
  forgetHistory: null;
  clearHistory: null;
  openFile: null;
  revealFile: null;
  cacheBytes: number;
  clearCache: number;
  releaseMemory: null;
  languages: Languages;
  addLanguages: AddedModel[];
  removeLanguage: null;
  checkLanguages: InstalledModel[];
  tables: FoundTable[];
  scanners: Scanners;
  scannerAbilities: ScannerAbilities;
  scan: number;
  cancelScan: null;
  components: Components;
  addComponents: AddedModel[];
  removeComponent: null;
  checkComponents: Components;
  recognise: OcrPage;
  readScan: OcrPage;
  guessLanguage: LanguageGuess;
  /** Depends on what is asked, see `lib/markdown/desk`. */
  markdown: unknown;
  runTool: unknown;
  previewRename: RenamePreviewItem[];
  applyRename: RenameUndoManifest;
  undoRename: number;
  compareFolders: unknown;
  planSync: unknown;
  applySync: unknown;
  archiveSupport: unknown;
  listArchive: unknown;
  extractArchive: unknown;
  createArchive: { files: number };
  buildTransferManifest: {
    version: number;
    sessionId: string;
    totalFiles: number;
    totalBytes: number;
    entries: { relativePath: string; bytes: number; sha256: string }[];
  };
  saveTransferManifest: { bytes: number; files: number };
  restoredNames: { restored: number; left: string[] };
  openTransferManifest: Results['buildTransferManifest'];
  reviewTransfer: unknown;
  receiveTransfer: unknown;
  mailWorkspace: MailWorkspace;
  mailNewProject: MailProjectView;
  mailUpdateProject: MailProjectView;
  mailDeleteProject: null;
  mailStartProject: MailServiceStatus;
  mailStopProject: MailServiceStatus;
  mailStartSmtp: MailServiceStatus;
  mailStopSmtp: MailServiceStatus;
  mailStartApi: MailServiceStatus;
  mailStopApi: MailServiceStatus;
  mailTestConnection: MailTestResult;
  mailTestApi: MailTestResult;
  mailSendSample: MailSendResult;
  mailInbox: MailInboxPage;
  mailMessage: MailMessageDetail;
  mailInlineImages: MailInlineImage[];
  mailAttachmentPreview: MailAttachmentPreview;
  mailAttachmentPdfPage: { pageCount: number; page: number; width: number; height: number; dataUrl: string };
  mailCheckpoint: MailCheckpoint;
  mailRetentionPreview: MailRetentionPreview;
  mailSetFlags: null;
  mailDeleteMessages: number;
  mailClearInbox: number;
  mailClearAttempts: number;
  mailAttempts: MailAttempt[];
  mailSaveMessage: boolean;
  mailSaveAttachment: boolean;
  mailImportMessages: MailImportResult;
  mailExportMbox: boolean;
  mailCompare: MailComparison;
  mailDisableSimulations: MailProjectView;
}
type Args<K extends Command['do']> = Omit<Extract<Command, { do: K }>, 'do'>;
type Drawn = 'thumb' | 'tile' | 'preview';
export interface Pixels {
  width: number;
  height: number;
  full: [number, number];
  warnings: Warning[];
  data: Uint8ClampedArray<ArrayBuffer>;
}

export const native = '__TAURI_INTERNALS__' in window;

/** Failure reported by the application, always one of the typed codes. */
export class AppError extends Error {
  constructor(readonly info: FfError) {
    super(info.code);
  }
}
export function asError(e: unknown): FfError {
  if (e instanceof AppError) return e.info;
  if (typeof e === 'object' && e !== null && 'code' in e && typeof e.code === 'string') return e as FfError;
  return { code: 'workerCrashed' };
}

async function send(command: object, binary: boolean): Promise<unknown> {
  if (native) {
    const { invoke } = await import('@tauri-apps/api/core');
    try {
      return await invoke(binary ? 'pixels' : 'call', { command });
    } catch (e) {
      throw new AppError(asError(e));
    }
  }
  const r = await fetch('/call', { method: 'POST', body: JSON.stringify(command) });
  if (!r.ok) throw new AppError((await r.json()) as FfError);
  return binary ? r.arrayBuffer() : r.json();
}

/** What each system file window answers when nothing is chosen. */
const chosenNothing: Partial<Record<Command['do'], unknown>> = {
  pickFiles: [],
  pickInputFolder: [],
  pickFolder: null,
  pickSave: null,
  pickTransfer: null,
};
let choosing = false;

export async function call<K extends Exclude<Command['do'], Drawn>>(
  name: K,
  ...args: object extends Args<K> ? [Args<K>?] : [Args<K>]
): Promise<Results[K]> {
  if (!(name in chosenNothing)) return (await send({ do: name, ...args[0] }, false)) as Results[K];
  // A second click while the window is on its way must not put another one behind it.
  if (choosing) return chosenNothing[name] as Results[K];
  choosing = true;
  try {
    return (await send({ do: name, ...args[0] }, false)) as Results[K];
  } finally {
    choosing = false;
  }
}
export async function draw<K extends Drawn>(name: K, args: Args<K>): Promise<Pixels> {
  return unpack((await send({ do: name, ...args }, true)) as ArrayBuffer);
}
/** Pictures and formulas of a Markdown document. */
export async function drawMarkdown(ask: MarkdownAsk): Promise<Pixels> {
  return unpack((await send({ do: 'markdown', ask }, true)) as ArrayBuffer);
}
export function unpack(b: ArrayBuffer): Pixels {
  const v = new DataView(b),
    n = (i: number) => v.getUint32(i * 4, true),
    w = n(4);
  return {
    width: n(0),
    height: n(1),
    full: [n(2), n(3)],
    warnings: JSON.parse(new TextDecoder().decode(new Uint8Array(b, 20, w))) as Warning[],
    data: new Uint8ClampedArray(b, 20 + w),
  };
}

export async function listen(heard: (e: AppEvent) => void, leaving: () => void): Promise<void> {
  if (native) {
    const { listen: on } = await import('@tauri-apps/api/event');
    await Promise.all([on<AppEvent>('app', (e) => heard(e.payload)), on('leave', leaving)]);
    return;
  }
  void (async () => {
    let at = 0;
    for (;;) {
      try {
        const list = (await (await fetch('/events', { method: 'POST', body: String(at) })).json()) as AppEvent[];
        at += list.length;
        list.forEach(heard);
      } catch {
        await new Promise((r) => setTimeout(r, 1000));
      }
    }
  })();
}
/** Window requests: shown and listening, close now, keep open, go on without the window, print this page. */
export async function windowDo(what: 'ready' | 'leave' | 'hide' | 'print'): Promise<void> {
  if (native) await (await import('@tauri-apps/api/core')).invoke(what);
  else if (what === 'print') window.print();
}
/**
 * One step of handing over a screen picture or recording that the page made. Its bytes go as they are,
 * not as text.
 */
export async function take<T>(step: object, bytes: Uint8Array = new Uint8Array()): Promise<T> {
  const headers = { 'x-take': JSON.stringify(step) };
  if (native) {
    const { invoke } = await import('@tauri-apps/api/core');
    try {
      return await invoke<T>('take', bytes, { headers });
    } catch (e) {
      throw new AppError(asError(e));
    }
  }
  const r = await fetch('/take', { method: 'POST', headers, body: bytes as Uint8Array<ArrayBuffer> });
  if (!r.ok) throw new AppError((await r.json()) as FfError);
  return (await r.json()) as T;
}
/** Keeps the window open. Tells whether it could be hidden and found again beside the clock. */
export async function windowStays(): Promise<boolean> {
  return native ? (await import('@tauri-apps/api/core')).invoke<boolean>('stay') : false;
}

/** Only names of actions cross this bridge. Download URLs and signed bytes stay native. */
export interface UpdateOffer {
  version: string;
  notes: string;
  canInstall: boolean;
}
export async function updater(action: 'check' | 'download' | 'cancel' | 'install'): Promise<UpdateOffer | null> {
  if (!native) throw 'desktop';
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<UpdateOffer | null>(action + '_update');
}
export async function updateEvents(open: (check: boolean) => void, progress: (bytes: number, total: number | null) => void) {
  const { listen: on } = await import('@tauri-apps/api/event');
  const stop = await Promise.all([
    on<boolean>('open-updates', (e) => open(e.payload)),
    on<[number, number | null]>('update-progress', (e) => progress(...e.payload)),
  ]);
  return () => stop.forEach((f) => f());
}

/* ── Native capture & floating controller bridge ── */

export interface NativeCaptureCapabilities {
  os: string;
  nativeScreenshot: boolean;
  nativeAreaScreenshot: boolean;
  nativeWindowScreenshot: boolean;
  nativeDisplayScreenshot: boolean;
  nativePointerOption: boolean;
  nativeShadowOption: boolean;
  floatingController: boolean;
  controllerExclusionGuaranteed: boolean;
  clipboardImage: boolean;
  clipboardFile: boolean;
  nativeScreenRecorder: boolean;
  systemAudioNative: boolean;
}

export interface NativeMonitor {
  index: number;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  scaleFactor: number;
  primary: boolean;
}

export interface CaptureSessionSnapshot {
  sessionId?: string;
  phase: string;
  elapsedMs: number;
  bytes: number;
  micOn: boolean;
  micMuted: boolean;
  computerAudio: string;
  cameraOn: boolean;
  drawMode: boolean;
  sourceLabel: string;
  controllerOpen: boolean;
  excludedFromCapture: boolean;
  protectionApplied?: boolean;
}

export interface NativeShotAsk {
  mode: 'area' | 'window' | 'display';
  display?: number;
  rect?: { x: number; y: number; w: number; h: number };
  includePointer?: boolean;
  includeShadow?: boolean;
  hideWindow?: boolean;
  delaySeconds?: number;
  label?: string;
}

export interface NativeShotResult {
  take: string;
  file: OpenedFile;
  width: number;
  height: number;
  bytes: number;
}

export async function nativeCaptureCapabilities(): Promise<NativeCaptureCapabilities | null> {
  if (!native) return null;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<NativeCaptureCapabilities>('capture_capabilities').catch(() => null);
}

export async function nativeCaptureMonitors(): Promise<NativeMonitor[]> {
  if (!native) return [];
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<NativeMonitor[]>('capture_monitors').catch(() => []);
}

export async function nativeCaptureShot(request: NativeShotAsk): Promise<NativeShotResult | null> {
  if (!native) return null;
  const { invoke } = await import('@tauri-apps/api/core');
  try {
    return await invoke<NativeShotResult | null>('capture_native_shot', { request });
  } catch (e) {
    throw new AppError(asError(e));
  }
}

export async function nativeCaptureSync(state: CaptureSessionSnapshot): Promise<boolean> {
  if (!native) return true;
  const { invoke } = await import('@tauri-apps/api/core');
  try {
    await invoke('capture_sync_state', { state });
    return true;
  } catch {
    return false;
  }
}

export async function nativeCaptureState(): Promise<CaptureSessionSnapshot | null> {
  if (!native) return null;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<CaptureSessionSnapshot>('capture_state').catch(() => null);
}

export async function nativeCaptureControl(action: string, sessionId?: string): Promise<void> {
  if (!native) return;
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('capture_control', { action, ...(sessionId ? { sessionId } : {}) }).catch(() => undefined);
}

export async function nativeCaptureController(open: boolean): Promise<boolean> {
  if (!native) return false;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<boolean>('capture_controller', { open }).catch(() => false);
}

export async function nativeCaptureVisibility(visible: boolean): Promise<boolean> {
  if (!native) return false;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<boolean>('capture_window_visibility', { visible }).catch(() => false);
}

export async function onCaptureAction(handler: (action: string) => void): Promise<() => void> {
  if (!native) return () => undefined;
  const { listen: on } = await import('@tauri-apps/api/event');
  return on<string>('capture-action', (e) => handler(e.payload));
}

export async function onCaptureState(handler: (state: CaptureSessionSnapshot) => void): Promise<() => void> {
  if (!native) return () => undefined;
  const { listen: on } = await import('@tauri-apps/api/event');
  return on<CaptureSessionSnapshot>('capture-state', (e) => handler(e.payload));
}
