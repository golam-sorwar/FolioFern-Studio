<script setup lang="ts">
import AppIcon from '@/components/AppIcon.vue';
/**
 * Capture & Record workspace:
 * 1. Screenshot (Area, Window, Display, live desktop snip where supported, guided scrolling capture)
 * 2. Record video (presets, audio/framing controls, floating controller sync, bookmarks, recovery)
 * 3. Inspect & annotate (colour picker, pixel ruler, area crop/copy, OCR, Picture Studio handoff)
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { Point } from '@/bindings/Point';
import AreaDraw from '@/components/AreaDraw.vue';
import LanguageField from '@/components/LanguageField.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ToolShell from '@/components/ToolShell.vue';
import {
  call,
  draw,
  native,
  nativeCaptureCapabilities,
  nativeCaptureController,
  nativeCaptureMonitors,
  nativeCaptureShot,
  nativeCaptureSync,
  nativeCaptureVisibility,
  type NativeCaptureCapabilities,
  type NativeMonitor,
} from '@/lib/bridge';
import {
  application,
  colourAt,
  createRecorder,
  describeCapabilities,
  distance,
  duration,
  estimatedMbPerMinute,
  mediaProblem,
  presetById,
  wholeMilliseconds,
  RECORDING_PRESETS,
  registerCaptureOwner,
  support,
  takePicture,
  textOf,
  webview,
  type CaptureStorageStatus,
  type Colour,
  type Host,
  type RecordingPresetId,
  type Screen,
  type Sink,
  type TakeEntry,
  type TakeStatus,
} from '@/lib/capture';
import { exportOnce } from '@/lib/candidate';
import { mediaUrl } from '@/lib/clip';
import { bytes, explain } from '@/lib/format';
import { unsure } from '@/lib/review';
import { createStitchStream, type StitchResult, type StitchStream } from '@/lib/stitch';
import {
  dropJob,
  finished,
  identify,
  notify,
  openFiles,
  openTool,
  rememberLanguages,
  report,
  settings,
  activeId,
  tabs,
  track,
  unsaved,
} from '@/lib/store';

type Mode = 'screenshot' | 'record' | 'inspect';
type ShotSource = 'area' | 'window' | 'display';

interface SessionTake {
  take: string;
  kind: 'screenshot' | 'recording';
  file: OpenedFile;
  status: TakeStatus;
  createdAt: number;
  width?: number;
  height?: number;
  durationMs?: number;
  bytes?: number;
  label: string;
  bookmarks?: number[];
  copied?: boolean;
}

const props = defineProps<{
  id: string;
  files?: OpenedFile[];
  values?: Record<string, string>;
  host?: Host;
  sink?: Sink;
}>();

const host = props.host ?? webview();
const sink = props.sink ?? application;
const can = support(host);

const initialMode = (): Mode => {
  if (props.files?.length) return 'inspect';
  const v = props.values?.mode;
  if (v === 'record' || v === 'inspect' || v === 'screenshot') return v;
  return 'screenshot';
};
const mode = ref<Mode>(initialMode());

const nativeCaps = ref<NativeCaptureCapabilities | null>(null);
const monitors = ref<NativeMonitor[]>([]);
const storageStatus = ref<CaptureStorageStatus | null>(null);
const capabilityNotes = computed(() => describeCapabilities(host, nativeCaps.value));
const unavailableNotes = computed(() => capabilityNotes.value.filter((n) => n.status !== 'available'));

let gone = false;
let stopActionListen: (() => void) | undefined;
/** Files handed to another tool remain alive until QuireHut closes. */
const handed = new Set<string>();

/* ── Independent multi-take tray & recovery ── */

const recentOpen = ref(false);
const sessionTakes = ref<SessionTake[]>([]);
const diskTakes = ref<TakeEntry[]>([]);

const unsavedCount = computed(
  () =>
    sessionTakes.value.filter((t) => t.status !== 'saved').length +
    diskTakes.value.filter((d) => d.status !== 'saved' && !sessionTakes.value.some((s) => s.take === d.take)).length,
);

async function refreshStorage() {
  try {
    if (sink.list) diskTakes.value = await sink.list();
    if (sink.status) storageStatus.value = await sink.status();
  } catch {
    // Storage listing is advisory; never block capture.
  }
}

function registerTake(entry: SessionTake) {
  const idx = sessionTakes.value.findIndex((t) => t.take === entry.take);
  if (idx >= 0) sessionTakes.value[idx] = entry;
  else sessionTakes.value.unshift(entry);
  void refreshStorage();
}

const savedNotice = (file: OpenedFile) =>
  notify('Saved', file.name, 'info', {
    label: 'Show in folder',
    run: () => void call('revealFile', { handle: file.handle }).catch(report),
  });

const savingTakes = ref(new Set<string>());
async function saveTake(take: string | undefined, customName?: string) {
  if (!take || savingTakes.value.has(take)) return;
  savingTakes.value.add(take);
  try {
    const file = await sink.save(take, customName);
    if (!file) return;
    const item = sessionTakes.value.find((t) => t.take === take);
    // Keep partial takes marked partial so unmount never drops preserved recovery segments.
    if (item && item.status !== 'partial') item.status = 'saved';
    if (rec.result?.take === take) recordingSaved.value = true;
    if (picture.value?.take === take) pictureSaved.value = true;
    savedNotice(file);
    void refreshStorage();
  } catch (e) {
    report(e);
  } finally {
    savingTakes.value.delete(take);
  }
}

async function copyTake(take: string | undefined, asFile = false) {
  if (!take) return;
  if (sink.copy) {
    try {
      await sink.copy(take, asFile);
      const item = sessionTakes.value.find((t) => t.take === take);
      if (item) item.copied = true;
      notify('Copied', asFile ? 'File copied to the clipboard.' : 'Picture copied to the clipboard.');
      return;
    } catch {
      // Fall through to browser clipboard fallback below for PNGs when available.
    }
  }
  if (!asFile && picture.value?.take === take && canvas.value) {
    try {
      const blob = await new Promise<Blob | null>((ok) => canvas.value!.toBlob(ok, 'image/png'));
      if (blob && 'ClipboardItem' in window && navigator.clipboard?.write) {
        await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
        notify('Copied', 'Picture copied to the clipboard.');
        return;
      }
    } catch {
      // Handled below.
    }
  }
  notify('Not copied', 'Clipboard access was unavailable. Use Save as… instead.', 'error');
}

const discardTarget = ref<string | null>(null);

function askDiscard(take: string) {
  if (!take) return;
  if (running.value && rec.take === take) {
    dropping.value = true;
    return;
  }
  discardTarget.value = take;
}

async function discardTake(take: string) {
  if (running.value && rec.take === take) return;
  const idx = sessionTakes.value.findIndex((t) => t.take === take);
  if (idx >= 0) sessionTakes.value.splice(idx, 1);
  if (picture.value?.take === take) forgetPicture(false);
  // Only the recorder that owns this id may be reset. Another take is removed by itself.
  if (!running.value && rec.take === take && rec.result?.take === take) {
    if (handed.has(take)) recorder.reset();
    else await recorder.cancel();
    void refreshStorage();
    return;
  }
  if (rec.result?.take === take && rec.take !== take) rec.result = null;
  if (!handed.has(take)) {
    await sink.drop(take).catch(() => undefined);
  }
  void refreshStorage();
}

async function confirmDiscardTarget() {
  const take = discardTarget.value;
  discardTarget.value = null;
  if (!take || (running.value && rec.take === take)) return;
  await discardTake(take);
}

function showRecording(
  take: string,
  file: OpenedFile,
  saved: boolean,
  details?: { bookmarks?: number[]; durationMs?: number; width?: number; height?: number; label?: string },
) {
  if (running.value) {
    notify('Still recording', 'Stop the current recording before opening another. This one stays in Recent captures.');
    return;
  }
  // The recorder's own result already holds its marks. A different take must not inherit them.
  viewed.value =
    rec.take === take
      ? null
      : {
          take,
          bookmarks: details?.bookmarks ?? [],
          durationMs: details?.durationMs ?? 0,
          width: details?.width ?? 0,
          height: details?.height ?? 0,
          label: details?.label ?? 'Recording',
        };
  rec.result = { take, file };
  rec.phase = 'done';
  recordingSaved.value = saved;
  mode.value = 'record';
}

async function openRecoveredTake(entry: TakeEntry) {
  if (!sink.recover) return;
  if (entry.active || (running.value && rec.take === entry.take)) {
    notify('Still recording', 'This recording is still in progress.');
    return;
  }
  try {
    const res = await sink.recover(entry.take);
    if (!res.file) return;
    registerTake({
      take: entry.take,
      kind: entry.kind,
      file: res.file,
      status: entry.status,
      createdAt: entry.createdAt * 1000,
      width: entry.width || undefined,
      height: entry.height || undefined,
      durationMs: entry.durationMs || undefined,
      bytes: entry.bytes || undefined,
      label: entry.label || (entry.kind === 'screenshot' ? 'Recovered screenshot' : 'Recovered recording'),
      bookmarks: entry.bookmarks ? [...entry.bookmarks] : undefined,
    });
    if (entry.kind === 'screenshot') {
      await show(res.file, entry.take, entry.status === 'saved');
      mode.value = 'inspect';
    } else {
      showRecording(entry.take, res.file, entry.status === 'saved', entry);
    }
    recentOpen.value = false;
  } catch (e) {
    report(e);
  }
}

async function saveAllUnsaved() {
  const live = running.value ? rec.take : '';
  const seen = new Set<string>();
  const ready: string[] = [];
  let skipped = 0;
  const consider = (take: string, status: string, active?: boolean, lost = 0) => {
    if (!take || take === live || active || status === 'saved' || seen.has(take)) return;
    seen.add(take);
    if (status === 'partial' || status === 'incomplete' || lost > 0) skipped += 1;
    else ready.push(take);
  };
  for (const item of sessionTakes.value) consider(item.take, item.status);
  for (const disk of diskTakes.value) consider(disk.take, disk.status, disk.active, disk.lostSegments?.length ?? 0);
  if (skipped) {
    notify(
      'Some captures need a choice',
      skipped === 1
        ? 'One incomplete capture stays unsaved until you recover it.'
        : `${skipped} incomplete captures stay unsaved until you recover each one.`,
    );
  }
  for (const take of ready) await saveTake(take);
}

/* ── Screenshot mode ── */

const shotSource = ref<ShotSource>('area');
const selectedDisplay = ref(1);
const delay = ref(0);
const includePointer = ref(false);
const includeShadow = ref(true);
const hideWindowOnShot = ref(true);
const autoCopyShot = ref(false);
const exportFormat = ref<'png' | 'jpeg' | 'webp'>('png');
const exportQuality = ref(90);
const shooting = ref(false);
const countdown = ref(0);
const shotProblem = ref('');
let abandon = false;

const canTakeShot = computed(() => !can.picture || !!nativeCaps.value?.nativeScreenshot);

async function shoot() {
  if (shooting.value) return;
  shooting.value = true;
  abandon = false;
  shotProblem.value = '';
  try {
    if (nativeCaps.value?.nativeScreenshot && native) {
      if (delay.value > 0 && shotSource.value !== 'display') {
        for (let left = delay.value; left > 0 && !abandon && !gone; left--) {
          countdown.value = left;
          await new Promise((ok) => setTimeout(ok, 1000));
        }
        countdown.value = 0;
        if (abandon || gone) return;
      }
      const res = await nativeCaptureShot({
        mode: shotSource.value,
        display: shotSource.value === 'display' ? selectedDisplay.value : undefined,
        includePointer: includePointer.value,
        includeShadow: includeShadow.value,
        hideWindow: hideWindowOnShot.value,
        delaySeconds: shotSource.value === 'display' ? delay.value : 0,
        label: `Screenshot (${shotSource.value})`,
      });
      if (!res || gone) return;
      registerTake({
        take: res.take,
        kind: 'screenshot',
        file: res.file,
        status: 'unsaved',
        createdAt: Date.now(),
        width: res.width,
        height: res.height,
        bytes: res.bytes,
        label: `Screenshot (${shotSource.value})`,
      });
      await show(res.file, res.take, false);
      mode.value = 'inspect';
      if (autoCopyShot.value) void copyTake(res.take, false);
      return;
    }

    const shot = await takePicture(
      host,
      sink,
      delay.value,
      (left) => (countdown.value = left),
      () => abandon || gone,
    );
    if (!shot) return;
    if (gone) return void sink.drop(shot.take);
    registerTake({
      take: shot.take,
      kind: 'screenshot',
      file: shot.file,
      status: 'unsaved',
      createdAt: Date.now(),
      label: `Screenshot (${shotSource.value})`,
    });
    await show(shot.file, shot.take, false);
    mode.value = 'inspect';
    if (autoCopyShot.value) void copyTake(shot.take, false);
  } catch (e) {
    const ours = typeof e === 'object' && e !== null && 'info' in e;
    if (ours) report(e);
    else shotProblem.value = mediaProblem(e, 'screen');
  } finally {
    countdown.value = 0;
    shooting.value = false;
  }
}

/* ── Guided scrolling screenshot (reuses one permitted stream, supports split export) ── */

const scrollActive = ref(false);
const scrollCount = ref(0);
const scrollPreview = ref<StitchResult | null>(null);
const scrollWorking = ref(false);
const scrollNote = ref('');
let scrollStream: MediaStream | null = null;
let scrollScreen: Screen | null = null;
let scrollStitch: StitchStream | null = null;

function releaseScrollStream() {
  scrollScreen?.close();
  scrollStream?.getTracks().forEach((t) => t.stop());
  scrollScreen = null;
  scrollStream = null;
}

function startScrolling() {
  releaseScrollStream();
  scrollStitch?.release();
  scrollStitch = createStitchStream();
  scrollActive.value = true;
  scrollCount.value = 0;
  scrollPreview.value = null;
  scrollNote.value =
    'Capture the first view of the page, then scroll down and add each next frame without re-picking the window.';
}

async function addScrollFrame() {
  if (scrollWorking.value || !canTakeShot.value) return;
  scrollWorking.value = true;
  shotProblem.value = '';
  try {
    if (!scrollScreen || !scrollStream || scrollStream.getTracks().some((t) => t.readyState === 'ended')) {
      releaseScrollStream();
      scrollStream = await host.devices!.getDisplayMedia!({ video: true, audio: false });
      scrollScreen = await host.see(scrollStream);
    }
    const pngBytes = await scrollScreen.png();
    const bitmap = await createImageBitmap(new Blob([new Uint8Array(pngBytes)], { type: 'image/png' }));
    try {
      const canvas = document.createElement('canvas');
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
      const ctx = canvas.getContext('2d');
      if (!ctx || !scrollStitch) return;
      ctx.drawImage(bitmap, 0, 0);
      const pixels = ctx.getImageData(0, 0, bitmap.width, bitmap.height);
      scrollStitch.add({ width: bitmap.width, height: bitmap.height, data: new Uint8ClampedArray(pixels.data) });
      scrollCount.value = scrollStitch.count();
      scrollPreview.value = scrollStitch.preview();
      scrollNote.value = scrollPreview.value.truncated
        ? 'Single-image height limit reached. Finish to export ordered split parts without losing rows.'
        : `${scrollCount.value} frame${scrollCount.value === 1 ? '' : 's'} · ${scrollPreview.value.height} px tall`;
    } finally {
      bitmap.close();
    }
  } catch (e) {
    releaseScrollStream();
    const ours = typeof e === 'object' && e !== null && 'info' in e;
    if (ours) report(e);
    else shotProblem.value = mediaProblem(e, 'screen');
  } finally {
    scrollWorking.value = false;
  }
}

function undoScrollFrame() {
  if (!scrollStitch?.undo()) return;
  scrollCount.value = scrollStitch.count();
  scrollPreview.value = scrollCount.value ? scrollStitch.preview() : null;
}

function cancelScrolling() {
  releaseScrollStream();
  scrollStitch?.release();
  scrollStitch = null;
  scrollActive.value = false;
  scrollCount.value = 0;
  scrollPreview.value = null;
  scrollNote.value = '';
}

async function saveStitchedPart(part: StitchResult, label: string): Promise<{ take: string; file: OpenedFile } | null> {
  const c = document.createElement('canvas');
  c.width = part.width;
  c.height = part.height;
  const ctx = c.getContext('2d');
  if (!ctx) return null;
  ctx.putImageData(new ImageData(new Uint8ClampedArray(part.data), part.width, part.height), 0, 0);
  const blob = await new Promise<Blob | null>((ok) => c.toBlob(ok, 'image/png'));
  if (!blob) return null;
  const bytesData = new Uint8Array(await blob.arrayBuffer());
  const { take: id } = await sink.start('png', label);
  const CHUNK = 4 << 20;
  for (let at = 0; at < bytesData.length; at += CHUNK) {
    await sink.piece(id, at, bytesData.subarray(at, at + CHUNK));
  }
  const file = await sink.keep(id);
  registerTake({
    take: id,
    kind: 'screenshot',
    file,
    status: 'unsaved',
    createdAt: Date.now(),
    width: part.width,
    height: part.height,
    bytes: bytesData.length,
    label,
  });
  return { take: id, file };
}

async function finishScrolling() {
  if (!scrollStitch || !scrollPreview.value?.width) return;
  scrollWorking.value = true;
  try {
    const parts: StitchResult[] = [];
    let next = scrollStitch.takeNext();
    while (next) {
      parts.push(next);
      next = scrollStitch.takeNext();
    }
    let firstResult: { take: string; file: OpenedFile } | null = null;
    for (let i = 0; i < parts.length; i++) {
      const label = parts.length > 1 ? `Scrolling screenshot (part ${i + 1} of ${parts.length})` : 'Scrolling screenshot';
      const savedPart = await saveStitchedPart(parts[i]!, label);
      if (i === 0) firstResult = savedPart;
    }
    cancelScrolling();
    if (firstResult) {
      await show(firstResult.file, firstResult.take, false);
      mode.value = 'inspect';
      if (parts.length > 1) {
        notify('Split into parts', `Created ${parts.length} ordered parts in Recent captures without dropping rows.`);
      }
    }
  } catch (e) {
    report(e);
  } finally {
    scrollWorking.value = false;
  }
}

/* ── Recording mode ── */

const recorder = createRecorder(host, sink);
const rec = recorder.state;
const presetId = ref<RecordingPresetId>('everyday');
const activePreset = computed(() => presetById(presetId.value));
const recordFit = ref<'fit' | 'fill'>('fit');
const playbackVideo = useTemplateRef<HTMLVideoElement>('playbackVideo');
const microphone = ref(false);
const computer = ref(false);
const onlyArea = ref(false);
const recordCountdown = ref(0);
const timedStopSeconds = ref(0);
const useFloatingController = ref(true);
const minimizeOnRecord = ref(false);
const moreRecordSettings = ref(false);
const videoArea = ref<Area | null>(null);
const recordingSaved = ref(false);
const unplayable = ref(false);
/** Marks and size of a reopened take. Absent while the result is the recording that just finished. */
const viewed = ref<{
  take: string;
  bookmarks: number[];
  durationMs: number;
  width: number;
  height: number;
  label: string;
} | null>(null);
/** Marks shown with the recording on screen. A reopened take keeps the marks it was saved with. */
const shownMarks = computed(() =>
  viewed.value && rec.result && viewed.value.take === rec.result.take ? viewed.value.bookmarks : rec.bookmarks,
);

const running = computed(() =>
  ['asking', 'choosing', 'countdown', 'starting', 'recording', 'paused', 'saving'].includes(rec.phase),
);

const estMbMin = computed(() =>
  estimatedMbPerMinute(
    activePreset.value.videoBitsPerSecond,
    (microphone.value && !can.microphone ? 1 : 0) + (computer.value && !can.sound ? 1 : 0),
  ),
);

const sound = computed(() => {
  if (rec.phase === 'idle' || rec.phase === 'asking') return null;
  const over = rec.phase === 'saving' || rec.phase === 'done';
  const data = rec.phase === 'recording' || rec.phase === 'paused';
  const computerSound = {
    off: 'off',
    on: over ? 'recorded' : data ? 'being recorded' : 'shared',
    missing: over
      ? 'not recorded'
      : 'not being recorded. The choice came without sound: share a whole screen and turn on its sound option',
  }[rec.computer];
  const micLabel = !rec.microphone ? 'off' : rec.micMuted ? 'muted' : 'on';
  return { computerSound, microphone: micLabel, missing: rec.computer === 'missing' };
});

const says = computed(
  () =>
    ({
      idle: 'Nothing is being recorded.',
      asking: 'Waiting for you to choose what to share…',
      choosing: 'Choose the area to record.',
      countdown: `Starting in ${rec.countdown} s…`,
      starting: 'Starting…',
      recording: 'Recording',
      paused: 'Paused',
      saving: 'Finishing the recording…',
      done: 'Recorded',
      recoverable: 'The recording needs attention',
    })[rec.phase],
);

let timer = 0;
const dropping = ref(false);
function cancelRecording() {
  if (rec.phase === 'recording' || rec.phase === 'paused') dropping.value = true;
  else void recorder.cancel();
}
function dropRecording() {
  dropping.value = false;
  void recorder.cancel();
}

let syncBroken = false;
async function pushControllerSync() {
  if (!native) return;
  const ok = await nativeCaptureSync({
    sessionId: rec.sessionId,
    phase: rec.phase,
    elapsedMs: wholeMilliseconds(rec.elapsed),
    bytes: rec.bytes,
    micOn: rec.microphone,
    micMuted: rec.micMuted,
    computerAudio: rec.computer,
    cameraOn: false,
    drawMode: false,
    sourceLabel: onlyArea.value ? 'Selected area' : 'Screen or window',
    controllerOpen: useFloatingController.value,
    excludedFromCapture: false,
  });
  if (!ok && !syncBroken && (rec.phase === 'recording' || rec.phase === 'paused')) {
    syncBroken = true;
    await nativeCaptureVisibility(true);
    notify('Recording controls', 'The recording bar could not be updated. Use this window to stop.');
  } else if (ok) {
    syncBroken = false;
  }
}

function seekBookmark(ms: number) {
  if (playbackVideo.value) {
    playbackVideo.value.currentTime = Math.max(0, ms / 1000);
  }
}

watch(
  () => rec.phase,
  (phase, prev) => {
    clearInterval(timer);
    if (phase !== 'recording' && phase !== 'paused') dropping.value = false;
    if (phase === 'recording') {
      timer = window.setInterval(() => {
        recorder.tick();
        pushControllerSync();
      }, 250);
      if (useFloatingController.value && native) {
        void nativeCaptureController(true).then((opened) => {
          // Only minimize after the floating controller is confirmed open so a stop control stays reachable.
          if (opened && minimizeOnRecord.value && prev === 'starting') {
            void nativeCaptureVisibility(false);
          }
        });
      }
    }
    if (phase === 'recoverable' && native) {
      void nativeCaptureController(false);
      if (minimizeOnRecord.value) void nativeCaptureVisibility(true);
      void refreshStorage();
    }
    if (phase === 'done' && prev === 'saving' && rec.result && rec.take === rec.result.take) {
      viewed.value = null;
      if (native) {
        void nativeCaptureController(false);
        if (minimizeOnRecord.value) void nativeCaptureVisibility(true);
      }
      registerTake({
        take: rec.result.take,
        kind: 'recording',
        file: rec.result.file,
        status: recordingSaved.value ? 'saved' : 'unsaved',
        createdAt: Date.now(),
        width: rec.actual?.width,
        height: rec.actual?.height,
        durationMs: Math.round(rec.elapsed),
        bytes: rec.bytes,
        label: `${activePreset.value.name} recording`,
        bookmarks: [...rec.bookmarks],
      });
      if (sink.meta) {
        const savedTake = rec.result.take;
        void sink
          .meta(savedTake, {
            durationMs: Math.round(rec.elapsed),
            width: rec.actual?.width,
            height: rec.actual?.height,
            bookmarks: [...rec.bookmarks],
            label: `${activePreset.value.name} recording`,
          })
          .catch(() => notify('Recording details', 'The recording is kept. Its marks could not be saved.'));
      }
    } else if (phase === 'done' && native) {
      void nativeCaptureController(false);
      if (minimizeOnRecord.value) void nativeCaptureVisibility(true);
    }
    if (phase === 'idle' && native) {
      void nativeCaptureController(false);
      if (minimizeOnRecord.value) void nativeCaptureVisibility(true);
    }
    pushControllerSync();
    const tab = tabs.find((t) => t.id === props.id);
    if (tab) {
      tab.title = phase === 'recording' ? '● Recording' : phase === 'paused' ? 'Recording paused' : 'Capture & Record';
    }
  },
);

function record() {
  const last = rec.result?.take;
  const lastWasSaved = recordingSaved.value;
  recordingSaved.value = false;
  unplayable.value = false;
  videoArea.value = null;
  void recorder.start({
    microphone: microphone.value && !can.microphone,
    computer: computer.value && !can.sound,
    area: onlyArea.value && !can.area,
    countdownSeconds: recordCountdown.value,
    videoBitsPerSecond: activePreset.value.videoBitsPerSecond,
    maxDurationSeconds: timedStopSeconds.value,
    preset: activePreset.value,
    fit: recordFit.value,
    label: `${activePreset.value.name} recording`,
  });
  // Only drop a previous take automatically if it was already saved and not handed to another tool.
  if (last && lastWasSaved && !handed.has(last)) {
    const idx = sessionTakes.value.findIndex((t) => t.take === last);
    if (idx >= 0) sessionTakes.value.splice(idx, 1);
    void sink.drop(last).catch(() => undefined);
  }
}

function handOn(tool: 'convert-video' | 'repair-media', values: Record<string, string> = {}) {
  if (!rec.result) return;
  handed.add(rec.result.take);
  openTool(tool, [rec.result.file], values);
}

const middle = ([w, h]: [number, number]): Area => ({
  x: Math.round(w / 4),
  y: Math.round(h / 4),
  w: Math.max(1, Math.round(w / 2)),
  h: Math.max(1, Math.round(h / 2)),
});

function discardRecording() {
  const take = rec.result?.take;
  if (take) {
    const idx = sessionTakes.value.findIndex((t) => t.take === take);
    if (idx >= 0) sessionTakes.value.splice(idx, 1);
  }
  if (rec.result && handed.has(rec.result.take)) recorder.reset();
  else void recorder.cancel();
  void refreshStorage();
}

/* ── Inspect & annotate mode ── */

interface Shown {
  file: OpenedFile;
  session: string;
  full: [number, number];
  width: number;
  data: Uint8ClampedArray;
  take?: string;
}
const picture = shallowRef<Shown | null>(null);
const pictureSaved = ref(false);
const opening = ref(false);
const problem = ref('');
const canvas = useTemplateRef<HTMLCanvasElement>('canvas');
const closeSession = (session: string) => void call('close', { session }).catch(() => undefined);

function forgetPicture(dropTake = true) {
  const p = picture.value;
  if (!p) return;
  closeSession(p.session);
  if (dropTake && p.take && !handed.has(p.take)) {
    const idx = sessionTakes.value.findIndex((t) => t.take === p.take);
    if (idx >= 0) sessionTakes.value.splice(idx, 1);
    void sink.drop(p.take).catch(() => undefined);
  }
  picture.value = null;
  problem.value = '';
  clearTools();
}

async function show(file: OpenedFile, take?: string, alreadySaved = false) {
  opening.value = true;
  problem.value = '';
  try {
    const known = await identify(file);
    if (known.error) {
      const x = explain(known.error);
      problem.value = `${known.name}: ${x.title}. ${x.next}`;
      return;
    }
    if (known.info?.type !== 'image') {
      problem.value = `${known.name} is not a picture.`;
      return;
    }
    const { session } = await call('open', { handle: known.handle });
    let pixels;
    try {
      pixels = await draw('preview', { session, steps: [], max: 4096, extras: [] });
    } catch (e) {
      closeSession(session);
      throw e;
    }
    if (gone) return closeSession(session);
    // Switching preview keeps previous unsaved takes alive in the Recent captures tray!
    forgetPicture(false);
    pictureSaved.value = alreadySaved;
    picture.value = { file: known, session, full: pixels.full, width: pixels.width, data: pixels.data, take };
    if (take) {
      const item = sessionTakes.value.find((t) => t.take === take);
      if (item) {
        item.width = pixels.full[0];
        item.height = pixels.full[1];
      }
    }
    await nextTick();
    const c = canvas.value;
    if (c) {
      c.width = pixels.width;
      c.height = pixels.height;
      c.getContext('2d')?.putImageData(new ImageData(pixels.data, pixels.width, pixels.height), 0, 0);
    }
  } catch (e) {
    report(e);
  } finally {
    opening.value = false;
  }
}

async function pick() {
  try {
    const file = (await call('pickFiles', { many: false, kinds: ['image'] }))[0];
    if (file) {
      await show(file);
      mode.value = 'inspect';
    }
  } catch (e) {
    report(e);
  }
}

async function pasteFromClipboard() {
  try {
    const files = await call('pasteImage');
    if (files[0]) {
      await show(files[0]);
      mode.value = 'inspect';
    } else {
      notify('No picture on clipboard', 'Copy a picture first, then paste it here.');
    }
  } catch (e) {
    report(e);
  }
}

async function edit(targetMode: 'mark' | 'crop') {
  const p = picture.value;
  if (!p) return;
  if (p.take) handed.add(p.take);
  await openFiles([p.file], targetMode);
}

async function savePictureFormatted() {
  const p = picture.value;
  if (!p) return;
  if (exportFormat.value === 'png' && p.take) {
    await saveTake(p.take);
    return;
  }
  const stem = p.file.name.replace(/(.)\.[^.]{1,8}$/, '$1');
  const ext = exportFormat.value === 'jpeg' ? 'jpg' : exportFormat.value;
  const encode: Operation =
    exportFormat.value === 'png'
      ? { op: 'encode', format: 'png' }
      : { op: 'encode', format: exportFormat.value, quality: exportQuality.value };
  const saved = await exportOnce(
    p.file.handle,
    [{ op: 'orient', mode: 'auto' }, { op: 'metadata', policy: 'remove-personal' }, encode],
    `${stem}.${ext}`,
  );
  if (saved && p.take) {
    pictureSaved.value = true;
    const item = sessionTakes.value.find((t) => t.take === p.take);
    if (item && item.status !== 'partial') item.status = 'saved';
  }
}

/* ── Area crop / copy / annotate ── */

const area = ref<Area | null>(null);
const cutting = ref(false);
const areaSteps = (a: Area): Operation[] => [
  { op: 'orient', mode: 'auto' },
  { op: 'crop', x: a.x, y: a.y, width: a.w, height: a.h },
  { op: 'metadata', policy: 'remove-personal' },
  { op: 'encode', format: 'png' },
];
const areaName = (name: string) => `${name.replace(/(.)\.[^.]{1,8}$/, '$1')}-area.png`;

async function saveArea() {
  const p = picture.value;
  if (!p || !area.value || cutting.value) return;
  cutting.value = true;
  await exportOnce(p.file.handle, areaSteps(area.value), areaName(p.file.name));
  cutting.value = false;
}

async function copyArea() {
  const p = picture.value;
  if (!p || !area.value || cutting.value) return;
  cutting.value = true;
  let job = '';
  try {
    job = await call('start', {
      request: {
        schema: 1,
        inputs: [{ handle: p.file.handle, revision: '' }],
        steps: areaSteps(area.value),
        pattern: areaName(p.file.name).replace(/[{}]/g, ''),
        resource: settings.resource,
      },
    });
    await track(job);
    const item = (await finished(job)).items[0];
    const output = item?.outputs[0];
    if (output) {
      await call('copyOutput', { handle: output.handle, file: false });
      notify('Copied', 'Selected area copied to the clipboard.');
    } else if (item?.error) {
      report(item.error);
    }
  } catch (e) {
    report(e);
  } finally {
    if (job) void dropJob(job);
    cutting.value = false;
  }
}

async function annotateArea() {
  const p = picture.value;
  if (!p || !area.value || cutting.value) return;
  cutting.value = true;
  let job = '';
  try {
    job = await call('start', {
      request: {
        schema: 1,
        inputs: [{ handle: p.file.handle, revision: '' }],
        steps: areaSteps(area.value),
        pattern: areaName(p.file.name).replace(/[{}]/g, ''),
        resource: settings.resource,
      },
    });
    await track(job);
    const item = (await finished(job)).items[0];
    const output = item?.outputs[0];
    if (output) await openFiles([await call('useOutput', { handle: output.handle, keep: true })], 'mark');
    else if (item?.error) report(item.error);
  } catch (e) {
    report(e);
  } finally {
    if (job) void dropJob(job);
    cutting.value = false;
  }
}

/* ── Colour and distance ── */

const tool = ref<'colour' | 'measure' | 'area'>('colour');
const pointer = ref<Point | null>(null);
const picked = ref<Colour | null>(null);
const marks = ref<Point[]>([]);
const measured = computed(() => (marks.value.length === 2 ? distance(marks.value[0]!, marks.value[1]!) : null));

function place(at: Point) {
  const p = picture.value;
  if (!p || tool.value === 'area') return;
  pointer.value = at;
  if (tool.value === 'measure') {
    marks.value = marks.value.length === 1 ? [marks.value[0]!, at] : [at];
    return;
  }
  const k = p.width / p.full[0];
  picked.value = colourAt(p.data, p.width, Math.floor(at.x * k), Math.floor(at.y * k));
}

function clicked(e: MouseEvent) {
  const p = picture.value;
  const r = canvas.value?.getBoundingClientRect();
  if (!p || !r?.width || !r.height) return;
  const clamp = (v: number, size: number) => Math.min(size - 1, Math.max(0, Math.floor(v * size)));
  place({ x: clamp((e.clientX - r.left) / r.width, p.full[0]), y: clamp((e.clientY - r.top) / r.height, p.full[1]) });
}

function key(e: KeyboardEvent) {
  const p = picture.value;
  if (!p) return;
  const by = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  const at = pointer.value ?? { x: Math.floor(p.full[0] / 2), y: Math.floor(p.full[1] / 2) };
  if (by) {
    const n = e.shiftKey ? 10 : 1;
    pointer.value = {
      x: Math.min(p.full[0] - 1, Math.max(0, at.x + by[0]! * n)),
      y: Math.min(p.full[1] - 1, Math.max(0, at.y + by[1]! * n)),
    };
  } else if (e.key === 'Enter' || e.key === ' ') place(at);
  else return;
  e.preventDefault();
}

async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    notify('Copied', text.length > 80 ? `${text.slice(0, 80)}…` : text);
  } catch {
    notify('Not copied', 'The system did not allow it. Select the text and copy it.', 'error');
  }
}

/* ── OCR ── */

const languages = ref([...settings.ocrLanguages]);
const reading = ref(false);
const words = ref<string | null>(null);
const doubtful = ref(0);
let turn = 0;

async function read() {
  const p = picture.value;
  if (!p || reading.value || !languages.value.length) return;
  const mine = ++turn;
  reading.value = true;
  words.value = null;
  try {
    const page = await call('recognise', {
      handle: p.file.handle,
      page: 0,
      languages: languages.value,
      profile: settings.ocrProfile,
      detect: true,
    });
    void rememberLanguages({ languages: languages.value, profile: settings.ocrProfile });
    if (mine !== turn) return;
    words.value = textOf(page);
    doubtful.value = page.words.filter(unsure).length;
  } catch (e) {
    if (mine === turn) report(e);
  } finally {
    if (mine === turn) reading.value = false;
  }
}

function clearTools() {
  turn++;
  reading.value = false;
  words.value = null;
  pointer.value = null;
  picked.value = null;
  marks.value = [];
  area.value = null;
}

watch(tool, () => {
  marks.value = [];
  if (tool.value === 'area') pointer.value = null;
});

/* ── Lifecycle & authoritative session action routing ── */

function handleCaptureAction(action: string) {
  if (action === 'toggle-pause') {
    if (rec.phase === 'recording') recorder.pause();
    else if (rec.phase === 'paused') recorder.resume();
  } else if (action === 'pause') {
    recorder.pause();
  } else if (action === 'resume') {
    recorder.resume();
  } else if (action === 'stop') {
    void recorder.stop();
  } else if (action === 'discard') {
    dropRecording();
  } else if (action === 'toggle-mic') {
    recorder.toggleMicMute();
    pushControllerSync();
  } else if (action === 'bookmark') {
    recorder.addBookmark();
  } else if (action === 'take-screenshot') {
    mode.value = 'screenshot';
    void shoot();
  } else if (action === 'capture-area') {
    mode.value = 'screenshot';
    shotSource.value = 'area';
    void shoot();
  } else if (action === 'start-recording') {
    mode.value = 'record';
    if (!running.value) record();
  }
}

onMounted(async () => {
  stopActionListen = registerCaptureOwner(props.id, handleCaptureAction, {
    session: () => rec.sessionId,
    live: () => running.value,
    visible: () => activeId.value === props.id,
  });
  if (native) {
    nativeCaps.value = await nativeCaptureCapabilities();
    monitors.value = await nativeCaptureMonitors();
  }
  void refreshStorage();
});

unsaved.set(
  props.id,
  () =>
    running.value ||
    (rec.phase === 'done' && !recordingSaved.value) ||
    sessionTakes.value.some((t) => t.status !== 'saved') ||
    (!!picture.value?.take && !pictureSaved.value),
);

onBeforeUnmount(() => {
  gone = true;
  clearInterval(timer);
  stopActionListen?.();
  releaseScrollStream();
  if (native) void nativeCaptureController(false);
  forgetPicture(false);
  for (const t of sessionTakes.value) {
    if (t.status === 'saved' && !handed.has(t.take)) {
      void sink.drop(t.take).catch(() => undefined);
    }
  }
  if (rec.result && handed.has(rec.result.take)) recorder.reset();
  else if (running.value) void recorder.cancel();
});

if (props.files?.[0]) void show(props.files[0]);
</script>

<template>
  <ToolShell title="Capture & Record" summary="Take screenshots, record your screen, or inspect and annotate pictures">
    <div class="top-bar fit-760">
      <SegmentedControl
        v-model="mode"
        label="Capture mode"
        named
        :options="[
          { value: 'screenshot', label: 'Screenshot', icon: 'image' },
          { value: 'record', label: 'Record video', icon: 'video' },
          { value: 'inspect', label: 'Inspect & annotate', icon: 'highlight' },
        ]"
      />
      <div class="row">
        <p class="summary-strip" data-testid="status-summary">
          <template v-if="mode === 'screenshot'">
            <span>{{ shotSource === 'area' ? 'Area' : shotSource === 'window' ? 'Window' : 'Display' }}</span>
            <span aria-hidden="true">·</span>
            <span>{{ delay ? `${delay} s delay` : 'Immediate' }}</span>
            <span aria-hidden="true">·</span>
            <span>{{ exportFormat.toUpperCase() }}</span>
          </template>
          <template v-else-if="mode === 'record'">
            <span>{{ activePreset.name }} ({{ activePreset.summary }})</span>
            <span aria-hidden="true">·</span>
            <span>Mic {{ microphone && !can.microphone ? 'on' : 'off' }}</span>
            <span aria-hidden="true">·</span>
            <span>Computer audio {{ computer && !can.sound ? 'on' : 'off' }}</span>
            <span aria-hidden="true">·</span>
            <span class="num">~{{ estMbMin }} MB/min</span>
          </template>
          <template v-else>
            <span v-if="picture">{{ picture.file.name }} · {{ picture.full[0] }} × {{ picture.full[1] }} px</span>
            <span v-else>No picture open</span>
          </template>
        </p>
        <button
          type="button"
          class="btn"
          :aria-label="unsavedCount ? `Recent captures, ${unsavedCount} not saved` : 'Recent captures'"
          title="Recent captures"
          data-testid="recent-toggle"
          :aria-expanded="recentOpen"
          @click="recentOpen = !recentOpen"
        >
          <AppIcon name="history" :size="18" /><span class="bar-word">Recent captures</span
          ><span v-if="unsavedCount" class="badge num">{{ unsavedCount }}</span>
        </button>
      </div>
    </div>

    <!-- Recent captures & crash recovery tray -->
    <section v-if="recentOpen" class="tray" aria-label="Recent captures" data-testid="recent-tray">
      <div class="tray-head">
        <strong>Recent captures &amp; recovery</strong>
        <div class="row">
          <button
            v-if="sessionTakes.some((t) => t.status !== 'saved')"
            type="button"
            class="btn"
            data-testid="save-all"
            @click="saveAllUnsaved"
          >
            Save all unsaved
          </button>
          <button type="button" class="btn quiet" @click="recentOpen = false">Close</button>
        </div>
      </div>
      <p class="muted small">
        Unsaved captures stay in QuireHut’s local cache until you save or discard them. Saved copies remain where you placed them.
        <template v-if="storageStatus?.freeBytes"> · {{ bytes(storageStatus.freeBytes) }} free on temporary drive </template>
      </p>
      <p v-if="!sessionTakes.length && !diskTakes.length" class="muted">No recent captures yet.</p>
      <ul v-else class="tray-list">
        <li v-for="item in sessionTakes" :key="item.take" class="tray-item" :data-testid="`take-${item.take}`">
          <div class="tray-meta">
            <strong>{{ item.label }}</strong>
            <span class="pill" :class="item.status">{{ item.status }}</span>
            <span v-if="item.width && item.height" class="muted num">{{ item.width }} × {{ item.height }}</span>
            <span v-else-if="item.durationMs" class="muted num">{{ duration(item.durationMs) }}</span>
            <span v-if="item.bytes" class="muted num">{{ bytes(item.bytes) }}</span>
          </div>
          <div class="row">
            <button
              type="button"
              class="btn"
              @click="
                item.kind === 'screenshot'
                  ? (show(item.file, item.take, item.status === 'saved'), (mode = 'inspect'), (recentOpen = false))
                  : (showRecording(item.take, item.file, item.status === 'saved', item), (recentOpen = false))
              "
            >
              Open
            </button>
            <button type="button" class="btn" @click="copyTake(item.take, item.kind === 'recording')">
              {{ item.kind === 'screenshot' ? 'Copy' : 'Copy file' }}
            </button>
            <button type="button" class="btn primary" :disabled="savingTakes.has(item.take)" @click="saveTake(item.take)">
              Save…
            </button>
            <button type="button" class="btn quiet" @click="askDiscard(item.take)">Discard</button>
          </div>
        </li>
        <li
          v-for="disk in diskTakes.filter((d) => !sessionTakes.some((s) => s.take === d.take))"
          :key="disk.take"
          class="tray-item"
        >
          <div class="tray-meta">
            <strong>{{ disk.label || (disk.kind === 'screenshot' ? 'Screenshot' : 'Recording') }}</strong>
            <span class="pill" :class="disk.status">{{ disk.status }}</span>
            <span v-if="disk.bytes" class="muted num">{{ bytes(disk.bytes) }}</span>
          </div>
          <div class="row">
            <button type="button" class="btn primary" @click="openRecoveredTake(disk)">Recover</button>
            <button type="button" class="btn quiet" @click="askDiscard(disk.take)">Discard</button>
          </div>
        </li>
      </ul>
    </section>

    <!-- ── SCREENSHOT STAGE ── -->
    <div v-show="mode === 'screenshot'" class="stack scroll fill" data-testid="screenshot-section">
      <p v-if="!canTakeShot" class="note warn" data-testid="capture-unavailable">{{ can.picture }}</p>
      <p v-if="shotProblem" class="note bad" role="alert" data-testid="shot-problem">{{ shotProblem }}</p>
      <p v-if="countdown" class="countdown num" role="status">Taking screenshot in {{ countdown }} s</p>

      <div v-if="scrollActive" class="stage-card">
        <h3>Guided scrolling capture</h3>
        <p class="muted">{{ scrollNote }}</p>
        <div class="row">
          <button type="button" class="btn primary" :disabled="scrollWorking || !canTakeShot" @click="addScrollFrame">
            {{ scrollWorking ? 'Capturing…' : scrollCount ? 'Add next scrolled frame' : 'Capture first frame' }}
          </button>
          <button type="button" class="btn" :disabled="!scrollCount || scrollWorking" @click="undoScrollFrame">Undo last</button>
          <button type="button" class="btn primary" :disabled="!scrollPreview || scrollWorking" @click="finishScrolling">
            Finish &amp; stitch
          </button>
          <button type="button" class="btn quiet" @click="cancelScrolling">Cancel</button>
        </div>
        <p v-if="scrollPreview" class="muted num">
          Stitched size: {{ scrollPreview.width }} × {{ scrollPreview.height }} px · {{ scrollPreview.seams.length }} seam{{
            scrollPreview.seams.length === 1 ? '' : 's'
          }}
          <template v-if="scrollPreview.skippedDuplicates">
            · {{ scrollPreview.skippedDuplicates }} unchanged frame skipped
          </template>
        </p>
      </div>

      <div v-else class="stage-card empty-stage">
        <h3>
          {{
            shotSource === 'area'
              ? 'Capture a custom area'
              : shotSource === 'window'
                ? 'Capture a single window'
                : 'Capture a full display'
          }}
        </h3>
        <p class="muted">
          <template v-if="nativeCaps?.nativeScreenshot">
            QuireHut hides briefly while you pick on your live desktop, then opens the result in Inspect &amp; annotate. Press
            Escape to cancel.
          </template>
          <template v-else>
            Choose a window or screen in the system picker. To keep only a custom part, use Area in Inspect &amp; annotate right
            after.
          </template>
        </p>
        <div class="row">
          <button
            type="button"
            class="btn primary"
            data-testid="take-picture"
            :disabled="!canTakeShot || shooting"
            @click="shoot"
          >
            {{ shooting ? 'Capturing…' : 'Take a screen picture' }}
          </button>
          <button v-if="shooting && countdown" type="button" class="btn" @click="abandon = true">Cancel</button>
          <button type="button" class="btn" :disabled="!canTakeShot" @click="startScrolling">Guided scrolling capture…</button>
        </div>
      </div>
    </div>

    <!-- ── RECORD VIDEO STAGE ── -->
    <div v-show="mode === 'record'" class="stack scroll fill" data-testid="screen-section">
      <p v-if="can.record" class="note warn" data-testid="record-unavailable">{{ can.record }}</p>

      <div class="status-bar" data-testid="recording-state" :data-phase="rec.phase">
        <div class="row">
          <span v-if="rec.phase === 'recording' || rec.phase === 'paused'" class="dot" :class="rec.phase" aria-hidden="true" />
          <strong role="status">{{ says }}</strong>
          <span
            v-if="['recording', 'paused', 'saving', 'done'].includes(rec.phase)"
            class="num"
            role="timer"
            data-testid="recording-timer"
            >{{ duration(rec.elapsed) }}</span
          >
          <span v-if="rec.bytes" class="muted num">{{ bytes(rec.bytes) }}</span>
          <span v-if="rec.bookmarks.length" class="muted num">
            · {{ rec.bookmarks.length }} mark{{ rec.bookmarks.length === 1 ? '' : 's' }}
          </span>
        </div>
        <div v-if="running" class="row">
          <button
            v-if="rec.microphone && (rec.phase === 'recording' || rec.phase === 'paused')"
            type="button"
            class="btn"
            :aria-pressed="!rec.micMuted"
            @click="
              recorder.toggleMicMute();
              pushControllerSync();
            "
          >
            {{ rec.micMuted ? 'Unmute mic' : 'Mute mic' }}
          </button>
          <button
            v-if="rec.phase === 'recording' || rec.phase === 'paused'"
            type="button"
            class="btn"
            @click="recorder.addBookmark()"
          >
            Add bookmark
          </button>
          <button v-if="rec.phase === 'recording'" type="button" class="btn" data-testid="record-pause" @click="recorder.pause">
            Pause
          </button>
          <button
            v-if="rec.phase === 'paused'"
            type="button"
            class="btn primary"
            data-testid="record-resume"
            @click="recorder.resume"
          >
            Resume
          </button>
          <button
            v-if="rec.phase === 'recording' || rec.phase === 'paused'"
            type="button"
            class="btn danger"
            data-testid="record-stop"
            @click="recorder.stop"
          >
            Stop
          </button>
          <button
            v-if="rec.phase !== 'saving'"
            type="button"
            class="btn quiet"
            data-testid="record-cancel"
            @click="cancelRecording"
          >
            Cancel
          </button>
        </div>
        <div v-else-if="rec.phase === 'recoverable'" class="row">
          <button type="button" class="btn primary" data-testid="record-retry" @click="recorder.retry()">Try again</button>
          <button type="button" class="btn quiet" @click="askDiscard(rec.take)">Discard</button>
        </div>
      </div>

      <p v-if="sound" class="muted" :class="{ 'note warn': sound.missing }" role="status" data-testid="recording-sound">
        Computer sound: {{ sound.computerSound }} · Microphone: {{ sound.microphone }}
      </p>
      <p v-if="rec.problem" class="note bad" role="alert" data-testid="recording-problem">{{ rec.problem }}</p>
      <p v-if="rec.note" class="note warn" role="alert" data-testid="recording-note">{{ rec.note }}</p>

      <template v-if="rec.phase === 'choosing' && rec.live && rec.size">
        <p class="muted">Nothing is recorded yet. Drag over the picture, or use the middle and adjust it.</p>
        <div class="row">
          <button type="button" class="btn primary" :disabled="!videoArea" @click="videoArea && recorder.choose(videoArea)">
            Record this area
          </button>
          <button type="button" class="btn" @click="videoArea = middle(rec.size)">Use the middle</button>
        </div>
        <div class="chooser">
          <video :srcObject.prop="rec.live" autoplay muted playsinline aria-label="The shared screen" />
          <AreaDraw v-model="videoArea" :size="rec.size" label="Area to record" />
        </div>
      </template>

      <video
        v-else-if="rec.live"
        class="film"
        :srcObject.prop="rec.live"
        autoplay
        muted
        playsinline
        aria-label="What is recorded"
      />

      <template v-else-if="rec.result">
        <p v-if="unplayable" class="note" data-testid="recording-unplayable">
          This window can’t play it here. Save it and open it in your video player. Repair it before you trim or convert it.
        </p>
        <video
          v-else
          ref="playbackVideo"
          class="film"
          :src="mediaUrl(rec.result.file.handle)"
          controls
          preload="metadata"
          aria-label="The recording"
          @error="unplayable = true"
        />
        <p v-if="rec.actual" class="muted small num" data-testid="recording-actual">
          Actual: {{ rec.actual.width }} × {{ rec.actual.height }}
          <template v-if="rec.actual.fps"> · {{ rec.actual.fps }} fps</template>
          <template v-if="rec.segments > 1"> · {{ rec.segments }} segments assembled</template>
        </p>
        <p v-if="viewed && rec.result && viewed.take === rec.result.take" class="muted small num" data-testid="recording-viewed">
          {{ viewed.label }} · {{ duration(viewed.durationMs) }}
          <template v-if="viewed.width && viewed.height"> · {{ viewed.width }} × {{ viewed.height }}</template>
        </p>
        <div v-if="shownMarks.length" class="row" aria-label="Recording bookmarks">
          <button v-for="(bm, i) in shownMarks" :key="i" type="button" class="btn" @click="seekBookmark(bm)">
            Jump to mark {{ i + 1 }} ({{ duration(bm) }})
          </button>
        </div>
        <div class="row">
          <span class="pill" :class="recordingSaved ? 'saved' : 'unsaved'">
            {{ recordingSaved ? 'Saved' : 'Unsaved' }}
          </span>
          <button
            type="button"
            class="btn primary"
            data-testid="save-recording"
            :disabled="savingTakes.has(rec.result.take)"
            @click="saveTake(rec.result.take)"
          >
            Save recording…
          </button>
          <button type="button" class="btn" @click="copyTake(rec.result.take, true)">Copy file</button>
          <button v-if="unplayable" type="button" class="btn" @click="handOn('repair-media')">Repair</button>
          <template v-else>
            <button type="button" class="btn" @click="handOn('convert-video')">Convert or trim</button>
            <button type="button" class="btn" @click="handOn('convert-video', { format: 'gif' })">Make a GIF</button>
          </template>
          <button type="button" class="btn quiet" data-testid="discard-recording" @click="discardRecording">Discard</button>
        </div>
      </template>

      <div v-else-if="rec.phase === 'idle'" class="stage-card empty-stage">
        <h3>Ready to record</h3>
        <p class="muted">
          Choose a window or display to record. Audio stays off until you turn it on. Elapsed time starts only when real video
          arrives.
        </p>
      </div>
    </div>

    <!-- ── INSPECT & ANNOTATE STAGE ── -->
    <div v-show="mode === 'inspect'" class="board" data-testid="picture-section">
      <p v-if="problem" class="note bad" role="alert">{{ problem }}</p>
      <div v-if="picture" class="stage scroll">
        <div
          class="frame"
          tabindex="0"
          role="application"
          aria-label="The picture. Arrow keys move the pointer and Enter picks"
          data-testid="picture-frame"
          @click="clicked"
          @keydown="key"
        >
          <canvas ref="canvas" />
          <svg :viewBox="`0 0 ${picture.full[0]} ${picture.full[1]}`" preserveAspectRatio="none" aria-hidden="true">
            <line
              v-if="marks.length === 2"
              :x1="marks[0]!.x + 0.5"
              :y1="marks[0]!.y + 0.5"
              :x2="marks[1]!.x + 0.5"
              :y2="marks[1]!.y + 0.5"
            />
            <path
              v-for="(m, i) in [...marks, ...(pointer ? [pointer] : [])]"
              :key="i"
              :d="`M${m.x + 0.5} ${m.y + 0.5}h0`"
              class="spot"
            />
          </svg>
          <AreaDraw v-if="tool === 'area'" v-model="area" :size="picture.full" label="Area of the picture" />
        </div>
      </div>
      <div v-else class="stage-card empty-stage">
        <h3>Inspect &amp; annotate a picture</h3>
        <p class="muted">
          {{
            opening
              ? 'Opening…'
              : 'Take a screenshot, open a picture, or paste from your clipboard to annotate, redact, measure or read text.'
          }}
        </p>
        <div class="row">
          <button type="button" class="btn primary" @click="pick">Open a picture…</button>
          <button type="button" class="btn" @click="pasteFromClipboard">Paste from clipboard</button>
        </div>
      </div>
    </div>

    <!-- ── RIGHT INSPECTOR ── -->
    <template #side>
      <!-- SCREENSHOT INSPECTOR -->
      <div v-show="mode === 'screenshot'" class="stack side">
        <h2>Source</h2>
        <SegmentedControl
          v-model="shotSource"
          label="Screenshot source"
          :options="[
            { value: 'area', label: 'Area' },
            { value: 'window', label: 'Window' },
            { value: 'display', label: 'Display' },
          ]"
        />
        <label v-if="shotSource === 'display' && monitors.length > 1" class="stack">
          Display
          <select v-model.number="selectedDisplay" class="select">
            <option v-for="m in monitors" :key="m.index" :value="m.index">{{ m.name }} ({{ m.width }} × {{ m.height }})</option>
          </select>
        </label>

        <label class="stack">
          Wait before taking it
          <select v-model.number="delay" class="select">
            <option :value="0">Not at all</option>
            <option :value="3">3 seconds</option>
            <option :value="5">5 seconds</option>
            <option :value="10">10 seconds</option>
          </select>
        </label>

        <ToggleSwitch v-if="nativeCaps?.nativePointerOption" v-model="includePointer" label="Include pointer" />
        <ToggleSwitch
          v-if="nativeCaps?.nativeShadowOption && shotSource === 'window'"
          v-model="includeShadow"
          label="Include window shadow"
        />
        <ToggleSwitch v-if="nativeCaps?.nativeScreenshot" v-model="hideWindowOnShot" label="Hide QuireHut while capturing" />
        <ToggleSwitch
          v-model="autoCopyShot"
          label="Copy to clipboard automatically"
          hint="Off by default so your clipboard is never overwritten without asking."
        />

        <label class="stack">
          Save format
          <select v-model="exportFormat" class="select">
            <option value="png">PNG (lossless)</option>
            <option value="jpeg">JPEG (smaller file)</option>
            <option value="webp">WebP (modern web)</option>
          </select>
        </label>

        <button
          type="button"
          class="btn primary"
          data-testid="take-picture-side"
          :disabled="!canTakeShot || shooting"
          @click="shoot"
        >
          {{ shooting ? 'Capturing…' : 'Take a screen picture' }}
        </button>

        <details v-if="unavailableNotes.length" class="disclosure" data-testid="device-capabilities">
          <summary>Available on this device</summary>
          <ul class="cap-list">
            <li v-for="n in unavailableNotes" :key="n.id">
              <strong>{{ n.label }}:</strong> {{ n.reason }}
              <span v-if="n.alternative" class="muted"> {{ n.alternative }}</span>
            </li>
          </ul>
        </details>
      </div>

      <!-- RECORD VIDEO INSPECTOR -->
      <div v-show="mode === 'record'" class="stack side">
        <template v-if="!running">
          <h2>Preset</h2>
          <label class="stack">
            Quality &amp; framing
            <select v-model="presetId" class="select" data-testid="record-preset">
              <option v-for="p in RECORDING_PRESETS" :key="p.id" :value="p.id">{{ p.name }} — {{ p.summary }}</option>
            </select>
          </label>
          <p class="muted small num">Planned: {{ activePreset.aspect }} · {{ activePreset.fps }} fps · ~{{ estMbMin }} MB/min</p>

          <h2>Audio &amp; scope</h2>
          <ToggleSwitch
            v-if="!can.area"
            v-model="onlyArea"
            label="Record only an area"
            hint="You draw the area after choosing what to share."
            :disabled="running"
          />
          <ToggleSwitch
            v-if="!can.sound"
            v-model="computer"
            label="Record computer sound"
            hint="The system’s chooser must be asked to share the sound too."
            :disabled="running"
          />
          <ToggleSwitch v-if="!can.microphone" v-model="microphone" label="Record the microphone" :disabled="running" />

          <details
            :open="moreRecordSettings"
            class="disclosure"
            @toggle="moreRecordSettings = ($event.target as HTMLDetailsElement).open"
          >
            <summary>More settings</summary>
            <div class="stack more-body">
              <label class="stack">
                Countdown before recording
                <select v-model.number="recordCountdown" class="select" data-testid="record-countdown">
                  <option :value="0">Off</option>
                  <option :value="3">3 seconds</option>
                  <option :value="5">5 seconds</option>
                  <option :value="10">10 seconds</option>
                </select>
              </label>
              <label class="stack">
                Timed stop
                <select v-model.number="timedStopSeconds" class="select">
                  <option :value="0">Manual stop</option>
                  <option :value="60">1 minute</option>
                  <option :value="300">5 minutes</option>
                  <option :value="900">15 minutes</option>
                  <option :value="1800">30 minutes</option>
                </select>
              </label>
              <ToggleSwitch
                v-if="native"
                v-model="useFloatingController"
                label="Show floating recording bar"
                hint="Always on top so you can pause or stop from another app. Window protection is requested where supported; verify on your system before relying on invisibility."
              />
              <ToggleSwitch
                v-if="native"
                v-model="minimizeOnRecord"
                label="Minimize QuireHut when recording starts"
                hint="Only minimizes after the floating bar opens so Stop stays reachable."
              />
            </div>
          </details>

          <button type="button" class="btn primary" data-testid="record-start" :disabled="!!can.record" @click="record">
            Start recording
          </button>

          <p class="muted small">
            Recordings stream in bounded pieces to local temporary storage and stay recoverable if QuireHut closes before you
            save.
          </p>

          <details v-if="unavailableNotes.length" class="disclosure" data-testid="record-capabilities">
            <summary>Available on this device</summary>
            <ul class="cap-list">
              <li v-for="n in unavailableNotes" :key="n.id">
                <strong>{{ n.label }}:</strong> {{ n.reason }}
                <span v-if="n.alternative" class="muted"> {{ n.alternative }}</span>
              </li>
            </ul>
          </details>
        </template>

        <template v-else>
          <h2>Recording in progress</h2>
          <p class="muted">
            Use Pause, Resume or Stop here, from the floating bar, or from the Capture menu. Stop always keeps what was recorded.
          </p>
          <button
            v-if="native && !useFloatingController"
            type="button"
            class="btn"
            @click="
              useFloatingController = true;
              nativeCaptureController(true);
            "
          >
            Show floating bar
          </button>
          <div v-if="rec.bookmarks.length" class="stack">
            <strong>Bookmarks</strong>
            <ul class="cap-list">
              <li v-for="(bm, i) in rec.bookmarks" :key="i" class="num">Mark {{ i + 1 }} · {{ duration(bm) }}</li>
            </ul>
          </div>
        </template>
      </div>

      <!-- INSPECT & ANNOTATE INSPECTOR -->
      <div v-show="mode === 'inspect'" class="stack side">
        <div class="row">
          <button type="button" class="btn grow" data-testid="open-picture" :disabled="opening" @click="pick">
            Open a picture…
          </button>
          <button type="button" class="btn" @click="pasteFromClipboard">Paste</button>
        </div>

        <template v-if="picture">
          <p class="clip" :title="picture.file.name">
            <strong>{{ picture.file.name }}</strong>
          </p>
          <p class="muted num">{{ picture.full[0] }} × {{ picture.full[1] }} pixels</p>

          <div class="row">
            <button
              v-if="picture.take"
              type="button"
              class="btn grow"
              data-testid="copy-picture"
              @click="copyTake(picture.take, false)"
            >
              Copy image
            </button>
            <button
              v-if="picture.take"
              type="button"
              class="btn primary grow"
              data-testid="save-picture"
              :disabled="savingTakes.has(picture.take)"
              @click="savePictureFormatted"
            >
              Save picture…
            </button>
          </div>
          <div v-if="picture.take" class="row">
            <button type="button" class="btn grow" @click="mode = 'screenshot'">Capture again</button>
            <button type="button" class="btn quiet" data-testid="discard-picture" @click="forgetPicture(true)">Discard</button>
          </div>

          <div class="row">
            <button type="button" class="btn primary grow" data-testid="annotate" @click="edit('mark')">
              Annotate or redact
            </button>
            <button type="button" class="btn" @click="edit('crop')">Crop</button>
          </div>

          <h2>Colour, distance and area</h2>
          <SegmentedControl
            v-model="tool"
            label="What a click on the picture does"
            :options="[
              { value: 'colour', label: 'Colour' },
              { value: 'measure', label: 'Measure' },
              { value: 'area', label: 'Area' },
            ]"
          />
          <p v-if="pointer && tool !== 'area'" class="muted num">Pointer at {{ pointer.x }}, {{ pointer.y }}</p>
          <template v-if="tool === 'colour'">
            <p v-if="picture.width < picture.full[0]" class="muted">
              This picture is shown reduced, and colours are read from what is shown.
            </p>
            <p v-if="!picked" class="muted">Click the picture to read a colour.</p>
            <div v-else class="stack" data-testid="colour">
              <span class="swatch" :style="{ background: picked.hex }" aria-hidden="true" />
              <div v-for="value in [picked.hex, picked.rgb, picked.hsl]" :key="value" class="row">
                <code class="grow selectable">{{ value }}</code>
                <button type="button" class="btn" :aria-label="`Copy ${value}`" @click="copyText(value)">Copy</button>
              </div>
            </div>
          </template>
          <template v-else-if="tool === 'measure'">
            <p v-if="!measured" class="muted">{{ marks.length ? 'Click the other end.' : 'Click both ends.' }}</p>
            <p v-else class="num" data-testid="distance">
              <strong>{{ measured.length }} px</strong> · {{ measured.dx }} across, {{ measured.dy }} down
            </p>
          </template>
          <template v-else>
            <p class="muted num" data-testid="area">
              {{ area ? `${area.w} × ${area.h} pixels at ${area.x}, ${area.y}` : 'Drag over the picture.' }}
            </p>
            <button type="button" class="btn" @click="area = middle(picture.full)">Use the middle</button>
            <div class="row">
              <button type="button" class="btn primary grow" :disabled="!area || cutting" @click="saveArea">Save area…</button>
              <button type="button" class="btn" :disabled="!area || cutting" @click="copyArea">Copy area</button>
            </div>
            <button type="button" class="btn" :disabled="!area || cutting" @click="annotateArea">Annotate area</button>
          </template>
          <p class="muted">For a table in a saved picture: open Scan, insert the picture and choose “Tables as Excel (OCR)”.</p>

          <h2>Text</h2>
          <LanguageField v-model="languages" label="Languages in the picture" />
          <button type="button" class="btn" data-testid="read-text" :disabled="reading || !languages.length" @click="read">
            {{ reading ? 'Reading…' : 'Read the text' }}
          </button>
          <p v-if="words === ''" class="muted" role="status">No text was found.</p>
          <template v-else-if="words">
            <textarea class="input" rows="8" readonly aria-label="The text that was read" :value="words" />
            <p v-if="doubtful" class="note warn">{{ doubtful }} {{ doubtful === 1 ? 'word' : 'words' }} may be wrong.</p>
            <button type="button" class="btn" @click="copyText(words)">Copy the text</button>
          </template>
        </template>
      </div>
    </template>
  </ToolShell>

  <ModalDialog v-if="dropping" title="Discard this recording?" @close="dropping = false">
    <p class="muted">What was recorded so far will be deleted.</p>
    <div class="actions">
      <button type="button" class="btn danger" @click="dropRecording">Discard it</button>
      <button type="button" class="btn primary" autofocus @click="dropping = false">Keep recording</button>
    </div>
  </ModalDialog>
  <ModalDialog v-if="discardTarget" title="Discard this capture?" @close="discardTarget = null">
    <p class="muted">Only this capture is deleted. Other unsaved captures stay where they are.</p>
    <div class="actions">
      <button type="button" class="btn danger" @click="confirmDiscardTarget">Discard it</button>
      <button type="button" class="btn primary" autofocus @click="discardTarget = null">Keep it</button>
    </div>
  </ModalDialog>
</template>

<style scoped>
.top-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 16px;
  flex: none;
}
.summary-strip {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin: 0;
  font-size: 12px;
  color: var(--muted);
}
.badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 18px;
  margin-inline-start: 6px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--tint);
  color: var(--tint-ink);
  font-size: 11px;
  font-weight: 600;
}
.tray {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
  flex: none;
}
.tray-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.tray-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 220px;
  overflow: auto;
}
.tray-item {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--raised);
}
.tray-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.pill {
  display: inline-block;
  padding: 2px 7px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  text-transform: capitalize;
  background: var(--sunken);
  color: var(--ink);
}
.pill.saved {
  background: var(--tint);
  color: var(--tint-ink);
}
.pill.unsaved,
.pill.recoverable {
  background: var(--warn-tint);
  color: var(--warn);
}
.pill.incomplete {
  background: var(--danger-tint);
  color: var(--danger);
}
.stage-card {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 20px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
}
.empty-stage {
  max-width: 560px;
}
.stage-card h3 {
  margin: 0;
  font-size: 16px;
}
.status-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 10px 12px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
}
.disclosure {
  padding: 8px 10px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--sunken);
  font-size: 12px;
}
.disclosure summary {
  cursor: pointer;
  font-weight: 600;
  color: var(--ink);
}
.more-body {
  margin-top: 10px;
}
.cap-list {
  margin: 8px 0 0;
  padding-inline-start: 16px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.small {
  font-size: 12px;
}
.fill,
.board {
  flex: 1;
  min-height: 0;
}
.board {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.stage {
  flex: 1;
  min-height: 0;
  background: var(--stage);
  border-radius: var(--r);
  padding: 12px;
}
.frame {
  position: relative;
  width: fit-content;
  max-width: 100%;
  margin: auto;
  cursor: crosshair;
  outline: none;
}
.frame:focus-visible {
  box-shadow: 0 0 0 2px var(--focus);
}
.frame canvas {
  display: block;
  max-width: 100%;
  height: auto;
}
.frame svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
}
.frame svg line {
  stroke: var(--action);
  stroke-width: 1.5;
  vector-effect: non-scaling-stroke;
}
.frame svg .spot {
  stroke: var(--action);
  stroke-width: 8;
  stroke-linecap: round;
  vector-effect: non-scaling-stroke;
}
.chooser {
  position: relative;
  width: fit-content;
  max-width: 100%;
}
.chooser video,
.film {
  display: block;
  max-width: 100%;
  max-height: 60vh;
  border-radius: var(--r-s);
  background: #000;
}
.dot {
  width: 10px;
  height: 10px;
  border-radius: 50%;
  display: inline-block;
}
.dot.recording {
  background: var(--danger);
}
.dot.paused {
  background: var(--warn);
}
.swatch {
  display: block;
  height: 28px;
  border-radius: var(--r-s);
  border: 1px solid var(--line);
}
.countdown {
  font-size: 20px;
  font-weight: 600;
  color: var(--action);
  margin: 0;
}
.side h2 {
  margin: 8px 0 0;
  font-size: 13px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--muted);
}
.side h2:first-child {
  margin-top: 0;
}
</style>
