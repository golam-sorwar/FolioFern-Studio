<script setup lang="ts">
/** Offline capture, annotation/permanent removal, extraction/measurement, and screen recording workspace. */
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue';
import type { DataTable } from '@/lib/data';
import {
  addAnnotation,
  canRedoAnnotation,
  canUndoAnnotation,
  commitPermanentRemoval,
  createAnnotationHistory,
  createRecordingState,
  defaultAudioSources,
  defaultCaptureOptions,
  discardInterruptedSegments,
  extractTableFromOcrRows,
  finishStoppingRecording,
  formatRecordingTimer,
  handleRecordingInterruption,
  isDestructiveTool,
  logicalToPhysicalRect,
  measureSpan,
  ocrTableToDataTable,
  pauseRecording,
  recordSegment,
  recoverInterruptedSegments,
  redoAnnotation,
  resolveCapturePermission,
  resumeRecording,
  sampleRgba,
  startRecording,
  stopRecording,
  tickRecording,
  toggleAudioSource,
  undoAnnotation,
  validateShortcut,
  type AnnotationHistory,
  type AnnotationTool,
  type AudioSourceOption,
  type CaptureExportFormat,
  type CaptureMode,
  type CaptureOptions,
  type CaptureOutcome,
  type DisplayInfo,
  type OcrCaptureMode,
  type PermissionState,
  type RecordingFormat,
  type RecordingState,
  type ReversibleTool,
  type ScrollStitchSeam,
} from '@/lib/capture';

export type CaptureTabId = 'capture' | 'annotate' | 'extract' | 'record';

const props = withDefaults(
  defineProps<{
    initialTab?: CaptureTabId;
    displays?: DisplayInfo[];
    permissionState?: PermissionState;
    scrollSupported?: boolean;
    scrollUnsupportedReason?: string;
    initialSeams?: ScrollStitchSeam[];
    initialOcrLines?: string[];
    initialRecordingState?: RecordingState | null;
    audioSources?: AudioSourceOption[];
    hidden?: boolean;
  }>(),
  {
    initialTab: 'capture',
    displays: () => [
      { id: 'disp-1', name: 'Built-in Retina Display', x: 0, y: 0, width: 1512, height: 982, scaleFactor: 2, primary: true },
      { id: 'disp-2', name: 'External 27" Monitor', x: 1512, y: 0, width: 2560, height: 1440, scaleFactor: 1.5, primary: false },
    ],
    permissionState: 'granted',
    scrollSupported: true,
    scrollUnsupportedReason: 'Scrolling capture is unavailable for hardware-protected or non-scrollable windows.',
    initialSeams: () => [
      { frameIndex: 1, overlapRows: 42, confidence: 0.99, uncertain: false },
      { frameIndex: 2, overlapRows: 38, confidence: 0.84, uncertain: true },
    ],
    initialOcrLines: () => [
      'Item\tQty\tUnit Price\tTotal',
      'Paper A4\t4\t6.50\t26.00',
      'Ink Cartridge\t2\t[?]\t48.00',
      'Folder Pack\t10\t1.20\t12.00',
    ],
    initialRecordingState: null,
    audioSources: () => defaultAudioSources(),
    hidden: false,
  },
);

const emit = defineEmits<{
  capture: [payload: { options: CaptureOptions; outcome: CaptureOutcome }];
  export: [payload: { format: CaptureExportFormat; history: AnnotationHistory }];
  'send-to-data-studio': [table: DataTable];
  'record-start': [state: RecordingState];
  'record-stop': [state: RecordingState];
  'recover-segments': [segments: RecordingState['segments']];
  'update:hidden': [hidden: boolean];
}>();

const TABS: Array<{ id: CaptureTabId; label: string }> = [
  { id: 'capture', label: 'Screen Capture' },
  { id: 'annotate', label: 'Annotate & Conceal' },
  { id: 'extract', label: 'Extract & Measure' },
  { id: 'record', label: 'Record' },
];

const REVERSIBLE_TOOLS: Array<{ id: ReversibleTool; label: string }> = [
  { id: 'arrow', label: 'Arrow' },
  { id: 'step', label: 'Step number' },
  { id: 'highlight', label: 'Highlight' },
  { id: 'box', label: 'Box' },
  { id: 'text', label: 'Text' },
  { id: 'crop', label: 'Crop' },
  { id: 'blur', label: 'Blur' },
  { id: 'pixelate', label: 'Pixelate' },
];

const EXPORT_FORMATS: Array<{ id: CaptureExportFormat; label: string }> = [
  { id: 'png', label: 'PNG' },
  { id: 'jpeg', label: 'JPEG' },
  { id: 'webp', label: 'WebP' },
  { id: 'pdf', label: 'PDF' },
  { id: 'clipboard', label: 'Clipboard' },
];

const RECORDING_FORMATS: Array<{ id: RecordingFormat; label: string }> = [
  { id: 'mp4', label: 'MP4' },
  { id: 'webm', label: 'WebM' },
  { id: 'gif', label: 'GIF' },
];

const DELAY_OPTIONS = [0, 3, 5, 10];

const activeTab = ref<CaptureTabId>(props.initialTab);
const isHidden = ref<boolean>(props.hidden);

watch(
  () => props.hidden,
  (next) => {
    isHidden.value = next;
  },
);

function toggleHidden() {
  isHidden.value = !isHidden.value;
  emit('update:hidden', isHidden.value);
}

function onTabKeydown(event: KeyboardEvent, index: number) {
  if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') return;
  event.preventDefault();
  const delta = event.key === 'ArrowRight' ? 1 : -1;
  const nextIndex = (index + delta + TABS.length) % TABS.length;
  const nextTab = TABS[nextIndex];
  if (nextTab) activeTab.value = nextTab.id;
}

/* ─────────────────────────── S01: Screen Capture state ─────────────────────────── */

const captureOptions = reactive<CaptureOptions>(defaultCaptureOptions(props.displays[0]?.id ?? null));
const currentPermission = ref<PermissionState>(props.permissionState);
const captureOutcome = ref<CaptureOutcome | null>(null);
const capturedAssets = ref<string[]>([]);

watch(
  () => props.permissionState,
  (next) => {
    currentPermission.value = next;
  },
);

const shortcutCheck = computed(() => validateShortcut(captureOptions.shortcut));

const selectedDisplay = computed(
  () => props.displays.find((d) => d.id === captureOptions.displayId) ?? props.displays[0] ?? null,
);

function setCaptureMode(mode: CaptureMode) {
  captureOptions.mode = mode;
}

function runCapture(overridePermission?: PermissionState) {
  const permission = overridePermission ?? currentPermission.value;
  const display = selectedDisplay.value;
  const rect = display
    ? logicalToPhysicalRect({ x: 0, y: 0, width: display.width, height: display.height }, display.scaleFactor)
    : null;
  const candidateId = `capture-${Date.now()}-${capturedAssets.value.length + 1}`;
  const outcome = resolveCapturePermission(permission, candidateId, rect);
  captureOutcome.value = outcome;
  if (outcome.savedPixels && outcome.assetId) {
    capturedAssets.value = [...capturedAssets.value, outcome.assetId];
  }
  emit('capture', { options: { ...captureOptions }, outcome });
}

/* ─────────────────────────── S02: Annotate & Conceal state ─────────────────────────── */

const activeTool = ref<AnnotationTool>('arrow');
const annotationColour = ref('#0D5C36');
const removalFillColour = ref('#1D1D1F');
const annotationText = ref('Check this figure');
const history = ref<AnnotationHistory>(createAnnotationHistory());
const lastExportNotice = ref('');

const canUndo = computed(() => canUndoAnnotation(history.value));
const canRedo = computed(() => canRedoAnnotation(history.value));
const permanentModeSelected = computed(() => isDestructiveTool(activeTool.value));

function selectTool(tool: AnnotationTool) {
  activeTool.value = tool;
}

function addSampleReversibleAnnotation() {
  if (isDestructiveTool(activeTool.value)) return;
  const index = history.value.present.length;
  history.value = addAnnotation(history.value, {
    id: `ann-${Date.now()}-${index}`,
    tool: activeTool.value,
    rect: { x: 24 + index * 12, y: 24 + index * 10, width: 140, height: 48 },
    colour: annotationColour.value,
    strokeWidth: 2,
    text: activeTool.value === 'text' ? annotationText.value : undefined,
  });
}

function applyPermanentRemoval() {
  const index = history.value.permanentRemovals.length;
  history.value = commitPermanentRemoval(
    history.value,
    `perm-${Date.now()}-${index}`,
    { x: 40 + index * 16, y: 36 + index * 12, width: 180, height: 44 },
    removalFillColour.value,
  );
}

function handleUndo() {
  history.value = undoAnnotation(history.value);
}

function handleRedo() {
  history.value = redoAnnotation(history.value);
}

function handleExport(format: CaptureExportFormat) {
  const cleanNote = history.value.metadataStripped
    ? 'Flattened pixels with EXIF, layers, and thumbnails removed.'
    : 'Saved offline without watermarks.';
  lastExportNotice.value = `Exported ${format.toUpperCase()}. ${cleanNote}`;
  emit('export', { format, history: history.value });
}

/* ─────────────────────────── S03: Extract & Measure state ─────────────────────────── */

const ocrMode = ref<OcrCaptureMode>('table');
const ocrRawInput = ref(props.initialOcrLines.join('\n'));
const copiedLabel = ref('');

const sampledRgb = reactive({ r: 13, g: 92, b: 54, a: 255 });
const sampledColour = computed(() => sampleRgba(sampledRgb.r, sampledRgb.g, sampledRgb.b, sampledRgb.a));

const rulerEnabled = ref(false);
const rulerPoints = reactive({ x1: 120, y1: 80, x2: 420, y2: 480 });
const rulerScaleFactor = computed(() => selectedDisplay.value?.scaleFactor ?? 1);
const rulerReading = computed(() =>
  measureSpan(rulerPoints.x1, rulerPoints.y1, rulerPoints.x2, rulerPoints.y2, rulerScaleFactor.value),
);

const seams = ref<ScrollStitchSeam[]>(props.initialSeams.map((s) => ({ ...s })));
const uncertainSeamCount = computed(() => seams.value.filter((s) => s.uncertain).length);

const ocrTable = computed(() => extractTableFromOcrRows(ocrRawInput.value.split('\n')));

const ocrPlainText = computed(() =>
  ocrRawInput.value
    .split('\n')
    .map((l) => l.trim().replace(/\t+/g, ' '))
    .filter(Boolean)
    .join('\n'),
);

function isDoubtfulCell(rowIndex: number, colIndex: number): boolean {
  return ocrTable.value.doubtfulCells.some(([r, c]) => r === rowIndex && c === colIndex);
}

function sendTableToDataStudio() {
  const table = ocrTableToDataTable(ocrTable.value, 'Captured OCR table');
  emit('send-to-data-studio', table);
}

function copyColourValue(kind: 'HEX' | 'RGB' | 'HSL', value: string) {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    void navigator.clipboard.writeText(value);
  }
  copiedLabel.value = `Copied ${kind}: ${value}`;
}

/* ─────────────────────────── S04: Recording state ─────────────────────────── */

const recording = ref<RecordingState>(
  props.initialRecordingState ? { ...props.initialRecordingState } : createRecordingState(props.audioSources),
);
const recordingNotice = ref('');
let timerHandle: ReturnType<typeof setInterval> | null = null;

function stopTimerLoop() {
  if (timerHandle !== null) {
    clearInterval(timerHandle);
    timerHandle = null;
  }
}

function startTimerLoop() {
  stopTimerLoop();
  timerHandle = setInterval(() => {
    recording.value = tickRecording(recording.value, Date.now());
  }, 250);
}

onBeforeUnmount(() => {
  stopTimerLoop();
});

const formattedTimer = computed(() => formatRecordingTimer(recording.value.elapsedMs));
const isRecordingActive = computed(() => recording.value.phase === 'recording' || recording.value.phase === 'paused');

function handleStartRecording() {
  const now = Date.now();
  const next = startRecording(recording.value, now, true, currentPermission.value);
  recording.value = next;
  if (next.phase === 'recording') {
    recordingNotice.value = '';
    startTimerLoop();
    emit('record-start', next);
  }
}

function handlePauseRecording() {
  const next = pauseRecording(recording.value, Date.now());
  recording.value = next;
}

function handleResumeRecording() {
  const next = resumeRecording(recording.value, Date.now());
  recording.value = next;
}

function handleStopRecording() {
  stopTimerLoop();
  const now = Date.now();
  let next = recordSegment(recording.value, {
    id: `seg-${now}`,
    durationMs: Math.max(1000, recording.value.elapsedMs),
    sizeBytes: Math.max(64_000, Math.round(recording.value.elapsedMs * 120)),
    complete: true,
  });
  next = stopRecording(next, now);
  emit('record-stop', next);
  recording.value = finishStoppingRecording(next);
  recordingNotice.value = `Saved ${recording.value.format.toUpperCase()} recording (${formatRecordingTimer(next.elapsedMs)}).`;
}

function handleToggleAudio(id: string) {
  recording.value = toggleAudioSource(recording.value, id);
}

function setRecordingFormat(format: RecordingFormat) {
  recording.value = { ...recording.value, format };
}

function handleRecoverSegments() {
  const { state, recovered } = recoverInterruptedSegments(recording.value);
  recording.value = state;
  if (recovered.length > 0) {
    recordingNotice.value = `Recovered ${recovered.length} saved segment(s).`;
    emit('recover-segments', recovered);
  }
}

function handleDiscardSegments() {
  recording.value = discardInterruptedSegments(recording.value);
  recordingNotice.value = 'Interrupted recording segments discarded.';
}

function simulateInterruption(kind: 'permission-revoked' | 'disk-full') {
  stopTimerLoop();
  recording.value = handleRecordingInterruption(recording.value, kind, Date.now());
}

defineExpose({
  activeTab,
  captureOptions,
  history,
  recording,
  runCapture,
  simulateInterruption,
});
</script>

<template>
  <section class="capture-shell" aria-label="Capture and Recording Workspace">
    <header class="capture-header">
      <div class="header-title">
        <h2>Capture &amp; Record</h2>
        <span class="badge-offline">Offline</span>
        <div
          v-if="recording.indicatorVisible || isRecordingActive"
          class="rec-pill"
          role="status"
          aria-live="polite"
          data-testid="recording-indicator"
        >
          <span class="rec-dot" :class="{ paused: recording.phase === 'paused' }" aria-hidden="true" />
          <span class="rec-label">{{ recording.phase === 'paused' ? 'Paused' : 'Recording' }}</span>
          <span class="rec-timer" data-testid="recording-timer">{{ formattedTimer }}</span>
        </div>
      </div>
      <div class="header-actions">
        <button
          type="button"
          class="btn ghost"
          :aria-expanded="!isHidden"
          aria-controls="capture-workspace-body"
          @click="toggleHidden"
        >
          {{ isHidden ? 'Show Capture panel' : 'Hide panel' }}
        </button>
      </div>
    </header>

    <div v-if="!isHidden" id="capture-workspace-body" class="capture-body">
      <nav class="tab-bar" role="tablist" aria-label="Capture tools">
        <button
          v-for="(tab, index) in TABS"
          :id="`capture-tab-${tab.id}`"
          :key="tab.id"
          type="button"
          role="tab"
          :aria-selected="activeTab === tab.id"
          :aria-controls="`capture-panel-${tab.id}`"
          :tabindex="activeTab === tab.id ? 0 : -1"
          class="tab-btn"
          :class="{ active: activeTab === tab.id }"
          @click="activeTab = tab.id"
          @keydown="onTabKeydown($event, index)"
        >
          {{ tab.label }}
        </button>
      </nav>

      <!-- S01: Screen Capture -->
      <div
        v-show="activeTab === 'capture'"
        id="capture-panel-capture"
        role="tabpanel"
        aria-labelledby="capture-tab-capture"
        class="panel-grid"
      >
        <div class="card">
          <h3>Capture mode</h3>
          <div class="chips" role="radiogroup" aria-label="Capture mode">
            <button
              v-for="mode in ['region', 'display', 'window', 'scroll'] as const"
              :key="mode"
              type="button"
              role="radio"
              :aria-checked="captureOptions.mode === mode"
              class="chip"
              @click="setCaptureMode(mode)"
            >
              {{ mode === 'region' ? 'Region' : mode === 'display' ? 'Display' : mode === 'window' ? 'Window' : 'Scrolling' }}
            </button>
          </div>

          <div class="field-row">
            <label for="capture-delay">Delay</label>
            <select id="capture-delay" v-model.number="captureOptions.delaySeconds" class="input-select">
              <option v-for="sec in DELAY_OPTIONS" :key="sec" :value="sec">
                {{ sec === 0 ? 'None (immediate)' : `${sec} seconds` }}
              </option>
            </select>
          </div>

          <label class="toggle-row">
            <input v-model="captureOptions.includeCursor" type="checkbox" />
            <span>Include mouse cursor</span>
          </label>

          <div class="field-row">
            <label for="capture-shortcut">Keyboard shortcut</label>
            <input
              id="capture-shortcut"
              v-model="captureOptions.shortcut"
              type="text"
              class="input-text"
              aria-describedby="capture-shortcut-hint"
            />
          </div>
          <p id="capture-shortcut-hint" class="hint" :class="{ error: !shortcutCheck.valid }">
            {{ shortcutCheck.valid ? `Active shortcut: ${shortcutCheck.normalized}` : shortcutCheck.reason }}
          </p>

          <div class="action-row">
            <button
              type="button"
              class="btn primary"
              :disabled="!shortcutCheck.valid"
              data-testid="start-capture-btn"
              @click="runCapture()"
            >
              Capture now
            </button>
            <span class="muted-note">Interactive only. Never runs unattended in recipes.</span>
          </div>

          <div
            v-if="captureOutcome && !captureOutcome.savedPixels"
            class="banner warn"
            role="alert"
            data-testid="capture-permission-banner"
          >
            <strong>Capture stopped:</strong> {{ captureOutcome.message }}
          </div>
          <div v-else-if="captureOutcome && captureOutcome.savedPixels" class="banner ok" role="status">
            {{ captureOutcome.message }} ({{ capturedAssets.length }} captured in session)
          </div>
        </div>

        <div class="card">
          <h3>Displays &amp; DPI scaling</h3>
          <ul class="display-list" aria-label="Available displays">
            <li v-for="d in props.displays" :key="d.id">
              <button
                type="button"
                class="display-item"
                :class="{ selected: captureOptions.displayId === d.id }"
                :aria-pressed="captureOptions.displayId === d.id"
                @click="captureOptions.displayId = d.id"
              >
                <span class="display-name">
                  {{ d.name }}
                  <em v-if="d.primary" class="pill-mini">Primary</em>
                </span>
                <span class="display-meta">
                  {{ d.width }} &times; {{ d.height }} logical &middot; {{ d.scaleFactor }}x scale &middot;
                  {{ Math.round(d.width * d.scaleFactor) }} &times; {{ Math.round(d.height * d.scaleFactor) }} px
                </span>
              </button>
            </li>
          </ul>
        </div>
      </div>

      <!-- S02: Annotate & Conceal -->
      <div
        v-show="activeTab === 'annotate'"
        id="capture-panel-annotate"
        role="tabpanel"
        aria-labelledby="capture-tab-annotate"
        class="panel-grid"
      >
        <div class="card">
          <h3>Reversible annotations</h3>
          <p class="hint">Cosmetic mark-up and blur/pixelate layers can be edited or undone before saving.</p>
          <div class="chips" role="toolbar" aria-label="Reversible annotation tools">
            <button
              v-for="tool in REVERSIBLE_TOOLS"
              :key="tool.id"
              type="button"
              class="chip"
              :aria-pressed="activeTool === tool.id"
              :data-tool="tool.id"
              @click="selectTool(tool.id)"
            >
              {{ tool.label }}
            </button>
          </div>

          <div class="field-row compact">
            <label for="annotation-colour">Stroke colour</label>
            <input id="annotation-colour" v-model="annotationColour" type="color" class="colour-swatch" />
            <label v-if="activeTool === 'text'" for="annotation-text">Label</label>
            <input v-if="activeTool === 'text'" id="annotation-text" v-model="annotationText" type="text" class="input-text" />
          </div>

          <div class="action-row">
            <button
              type="button"
              class="btn"
              :disabled="permanentModeSelected"
              data-testid="add-annotation-btn"
              @click="addSampleReversibleAnnotation"
            >
              Add {{ permanentModeSelected ? 'annotation' : activeTool }}
            </button>
            <button type="button" class="btn ghost" :disabled="!canUndo" data-testid="undo-annotation-btn" @click="handleUndo">
              Undo
            </button>
            <button type="button" class="btn ghost" :disabled="!canRedo" data-testid="redo-annotation-btn" @click="handleRedo">
              Redo
            </button>
          </div>

          <div class="danger-box" aria-label="Permanent removal controls">
            <div class="danger-head">
              <h4>Permanent removal (irreversible)</h4>
              <button
                type="button"
                class="btn danger"
                :aria-pressed="permanentModeSelected"
                data-tool="permanent-remove"
                @click="selectTool('permanent-remove')"
              >
                Permanent removal
              </button>
            </div>
            <p class="danger-copy">
              Destructively overwrites every pixel inside the region with an opaque fill and strips layers, thumbnails, and
              metadata. Blur and pixelate are cosmetic only; use permanent removal for private data.
            </p>
            <div class="action-row">
              <label for="removal-fill">Fill</label>
              <input id="removal-fill" v-model="removalFillColour" type="color" class="colour-swatch" />
              <button type="button" class="btn danger" data-testid="apply-permanent-removal-btn" @click="applyPermanentRemoval">
                Apply permanent removal
              </button>
            </div>
          </div>
        </div>

        <div class="card">
          <h3>Layers &amp; export</h3>
          <div class="summary-split">
            <div>
              <h4>Reversible items ({{ history.present.length }})</h4>
              <ul v-if="history.present.length > 0" class="item-list">
                <li v-for="item in history.present" :key="item.id">
                  <span>{{ item.tool }}{{ item.stepNumber ? ` #${item.stepNumber}` : '' }}</span>
                  <span class="muted-note">{{ item.rect.width }}&times;{{ item.rect.height }}</span>
                </li>
              </ul>
              <p v-else class="hint">No reversible annotations yet.</p>
            </div>

            <div>
              <h4>Committed permanent removals ({{ history.permanentRemovals.length }})</h4>
              <ul v-if="history.permanentRemovals.length > 0" class="item-list">
                <li v-for="region in history.permanentRemovals" :key="region.id" class="locked-row">
                  <span>Removed {{ region.rect.width }}&times;{{ region.rect.height }}</span>
                  <span class="pill-danger">Irreversible</span>
                </li>
              </ul>
              <p v-else class="hint">No permanent removals applied.</p>
            </div>
          </div>

          <p v-if="history.metadataStripped" class="hint" data-testid="metadata-stripped-note">
            Export flattens all layers and strips EXIF, thumbnails, and text metadata.
          </p>

          <div class="export-bar" role="group" aria-label="Export annotated capture">
            <button
              v-for="fmt in EXPORT_FORMATS"
              :key="fmt.id"
              type="button"
              class="btn"
              :data-export="fmt.id"
              @click="handleExport(fmt.id)"
            >
              Export {{ fmt.label }}
            </button>
          </div>
          <p v-if="lastExportNotice" class="hint" role="status">{{ lastExportNotice }}</p>
        </div>
      </div>

      <!-- S03: Extract & Measure -->
      <div
        v-show="activeTab === 'extract'"
        id="capture-panel-extract"
        role="tabpanel"
        aria-labelledby="capture-tab-extract"
        class="panel-grid"
      >
        <div class="card">
          <h3>Offline OCR extraction</h3>
          <div class="chips" role="radiogroup" aria-label="OCR extraction mode">
            <button
              type="button"
              role="radio"
              class="chip"
              :aria-checked="ocrMode === 'plain-text'"
              @click="ocrMode = 'plain-text'"
            >
              Plain text
            </button>
            <button
              type="button"
              role="radio"
              class="chip"
              :aria-checked="ocrMode === 'code-indent'"
              @click="ocrMode = 'code-indent'"
            >
              Indentation-preserving code
            </button>
            <button type="button" role="radio" class="chip" :aria-checked="ocrMode === 'table'" @click="ocrMode = 'table'">
              Reviewed table
            </button>
          </div>

          <label for="ocr-source-input" class="sr-only">Recognised text lines</label>
          <textarea id="ocr-source-input" v-model="ocrRawInput" rows="4" class="code-area" />

          <div v-if="ocrMode === 'table'" class="table-review">
            <div class="table-scroll">
              <table v-if="ocrTable.headers.length > 0" class="ocr-table">
                <thead>
                  <tr>
                    <th v-for="(header, hIdx) in ocrTable.headers" :key="hIdx">{{ header }}</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="(row, rIdx) in ocrTable.rows" :key="rIdx">
                    <td v-for="(cell, cIdx) in row" :key="cIdx" :class="{ doubtful: isDoubtfulCell(rIdx, cIdx) }">
                      {{ cell || '—' }}
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
            <div class="action-row">
              <button
                type="button"
                class="btn primary"
                :disabled="ocrTable.headers.length === 0"
                data-testid="send-to-data-studio-btn"
                @click="sendTableToDataStudio"
              >
                Send to Data Studio
              </button>
              <span v-if="ocrTable.doubtfulCells.length > 0" class="hint">
                {{ ocrTable.doubtfulCells.length }} doubtful cell(s) highlighted for review.
              </span>
            </div>
          </div>

          <pre v-else-if="ocrMode === 'code-indent'" class="code-preview">{{ ocrRawInput }}</pre>
          <pre v-else class="code-preview">{{ ocrPlainText }}</pre>
        </div>

        <div class="card">
          <h3>Colour sampler &amp; pixel ruler</h3>
          <div class="colour-panel">
            <span class="colour-chip-lg" :style="{ backgroundColor: sampledColour.hex }" aria-hidden="true" />
            <div class="colour-readouts">
              <div class="readout-row">
                <code>{{ sampledColour.hex }}</code>
                <button type="button" class="btn mini" @click="copyColourValue('HEX', sampledColour.hex)">Copy HEX</button>
              </div>
              <div class="readout-row">
                <code>{{ sampledColour.rgb }}</code>
                <button type="button" class="btn mini" @click="copyColourValue('RGB', sampledColour.rgb)">Copy RGB</button>
              </div>
              <div class="readout-row">
                <code>{{ sampledColour.hsl }}</code>
                <button type="button" class="btn mini" @click="copyColourValue('HSL', sampledColour.hsl)">Copy HSL</button>
              </div>
            </div>
          </div>
          <p v-if="copiedLabel" class="hint" role="status">{{ copiedLabel }}</p>

          <div class="ruler-block">
            <button
              type="button"
              class="btn"
              :aria-pressed="rulerEnabled"
              data-testid="ruler-toggle-btn"
              @click="rulerEnabled = !rulerEnabled"
            >
              {{ rulerEnabled ? 'Pixel ruler: On' : 'Pixel ruler: Off' }}
            </button>
            <div v-if="rulerEnabled" class="ruler-readout" data-testid="ruler-readout">
              <span
                ><strong>{{ rulerReading.physicalPx.toFixed(1) }} px</strong> physical</span
              >
              <span
                ><strong>{{ rulerReading.logicalDip.toFixed(1) }} dip</strong> ({{ rulerReading.scaleFactor }}x)</span
              >
              <span
                >dx {{ rulerReading.dx }} &middot; dy {{ rulerReading.dy }} &middot;
                {{ rulerReading.angleDeg.toFixed(1) }}&deg;</span
              >
            </div>
          </div>

          <div class="seam-block">
            <h4>Scrolling capture seams</h4>
            <div v-if="!props.scrollSupported" class="banner warn" role="alert" data-testid="scroll-unsupported-warning">
              {{ props.scrollUnsupportedReason }}
            </div>
            <ul v-else class="item-list">
              <li v-for="seam in seams" :key="seam.frameIndex">
                <span>Frame {{ seam.frameIndex }} &middot; {{ seam.overlapRows }} px overlap</span>
                <span :class="seam.uncertain ? 'pill-warn' : 'pill-ok'">
                  {{ Math.round(seam.confidence * 100) }}%{{ seam.uncertain ? ' — review seam' : '' }}
                </span>
              </li>
            </ul>
            <p v-if="props.scrollSupported && uncertainSeamCount > 0" class="hint">
              {{ uncertainSeamCount }} seam(s) flagged for visual inspection before saving.
            </p>
          </div>
        </div>
      </div>

      <!-- S04: Record -->
      <div
        v-show="activeTab === 'record'"
        id="capture-panel-record"
        role="tabpanel"
        aria-labelledby="capture-tab-record"
        class="panel-grid"
      >
        <div class="card">
          <h3>Screen recording</h3>
          <div class="rec-status-box" role="status" aria-live="polite">
            <template v-if="isRecordingActive">
              <span class="rec-dot" :class="{ paused: recording.phase === 'paused' }" aria-hidden="true" />
              <strong>{{ recording.phase === 'paused' ? 'Recording paused' : 'Recording in progress' }}</strong>
              <span class="rec-timer">{{ formattedTimer }}</span>
            </template>
            <template v-else>
              <strong>Idle</strong>
              <span class="muted-note">Press Start recording when ready. Recording never begins automatically.</span>
            </template>
          </div>

          <div class="action-row" role="group" aria-label="Recording controls">
            <button
              type="button"
              class="btn primary"
              :disabled="recording.phase !== 'idle'"
              data-testid="record-start-btn"
              @click="handleStartRecording"
            >
              Start recording
            </button>
            <button
              v-if="recording.phase === 'recording'"
              type="button"
              class="btn"
              data-testid="record-pause-btn"
              @click="handlePauseRecording"
            >
              Pause
            </button>
            <button
              v-if="recording.phase === 'paused'"
              type="button"
              class="btn"
              data-testid="record-resume-btn"
              @click="handleResumeRecording"
            >
              Resume
            </button>
            <button
              type="button"
              class="btn danger"
              :disabled="!isRecordingActive"
              data-testid="record-stop-btn"
              @click="handleStopRecording"
            >
              Stop
            </button>
          </div>

          <div
            v-if="recording.phase === 'recovering' || recording.error"
            class="banner warn"
            role="alert"
            data-testid="recording-recovery-banner"
          >
            <strong>{{ recording.error?.message ?? 'Recording was interrupted.' }}</strong>
            <p class="banner-detail">{{ recording.error?.recoveryAction }}</p>
            <div v-if="recording.segments.length > 0" class="action-row">
              <button type="button" class="btn primary" data-testid="recover-segments-btn" @click="handleRecoverSegments">
                Recover {{ recording.segments.length }} saved segment(s)
              </button>
              <button type="button" class="btn ghost" data-testid="discard-segments-btn" @click="handleDiscardSegments">
                Discard
              </button>
            </div>
          </div>

          <p v-if="recordingNotice" class="hint" role="status">{{ recordingNotice }}</p>
        </div>

        <div class="card">
          <h3>Audio &amp; output format</h3>
          <div class="audio-list" role="group" aria-label="Audio inputs">
            <label v-for="src in recording.audioSources" :key="src.id" class="toggle-row">
              <input
                type="checkbox"
                :checked="src.enabled"
                :disabled="!src.supported || isRecordingActive"
                @change="handleToggleAudio(src.id)"
              />
              <span>
                {{ src.label }}
                <em class="muted-note">({{ src.kind }}{{ src.supported ? '' : ' — unavailable' }})</em>
              </span>
            </label>
          </div>

          <label class="toggle-row">
            <input v-model="recording.includeCursor" type="checkbox" :disabled="isRecordingActive" />
            <span>Show cursor in recording</span>
          </label>

          <h4>Export format</h4>
          <div class="chips" role="radiogroup" aria-label="Recording export format">
            <button
              v-for="fmt in RECORDING_FORMATS"
              :key="fmt.id"
              type="button"
              role="radio"
              class="chip"
              :aria-checked="recording.format === fmt.id"
              :disabled="isRecordingActive"
              @click="setRecordingFormat(fmt.id)"
            >
              {{ fmt.label }}
            </button>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.capture-shell {
  display: grid;
  gap: 12px;
  padding: 14px;
  background: var(--canvas);
  color: var(--ink);
  font-family: var(--font);
  max-width: 100%;
  box-sizing: border-box;
}
.capture-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}
.header-title {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}
.header-title h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 650;
}
.badge-offline {
  font-size: 11px;
  font-weight: 600;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--tint);
  color: var(--tint-ink);
}
.rec-pill {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 4px 10px;
  border-radius: 999px;
  background: var(--danger-tint);
  color: var(--danger);
  border: 1px solid var(--danger);
  font-size: 12px;
  font-weight: 650;
}
.rec-dot {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  background: var(--danger);
  flex: none;
}
.rec-dot.paused {
  background: var(--warn);
}
.rec-timer {
  font-variant-numeric: tabular-nums;
}
.capture-body {
  display: grid;
  gap: 12px;
}
.tab-bar {
  display: flex;
  gap: 6px;
  border-bottom: 1px solid var(--line);
  padding-bottom: 8px;
  flex-wrap: wrap;
}
.tab-btn {
  min-height: 32px;
  padding: 0 12px;
  border-radius: var(--r);
  border: 1px solid transparent;
  background: transparent;
  color: var(--muted);
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}
.tab-btn:hover {
  background: var(--sunken);
  color: var(--ink);
}
.tab-btn.active {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
}
.panel-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
  align-items: start;
}
.card {
  display: grid;
  gap: 10px;
  padding: 14px;
  border-radius: var(--r-l);
  background: var(--panel);
  border: 1px solid var(--line);
  min-width: 0;
}
.card h3 {
  margin: 0;
  font-size: 14px;
  font-weight: 650;
}
.card h4 {
  margin: 0;
  font-size: 13px;
  font-weight: 620;
}
.chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.chip {
  min-height: 30px;
  padding: 0 11px;
  border-radius: var(--r);
  border: 1px solid var(--line);
  background: var(--raised);
  color: var(--ink);
  font-size: 12.5px;
  font-weight: 550;
  cursor: pointer;
}
.chip:hover:not(:disabled) {
  border-color: var(--line-strong);
}
.chip[aria-checked='true'],
.chip[aria-pressed='true'] {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
}
.field-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.field-row label {
  font-size: 12.5px;
  font-weight: 550;
  color: var(--muted);
  min-width: 110px;
}
.field-row.compact label {
  min-width: auto;
}
.input-select,
.input-text,
.code-area {
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--raised);
  color: var(--ink);
  padding: 6px 8px;
  font-size: 12.5px;
  font-family: inherit;
}
.code-area {
  width: 100%;
  box-sizing: border-box;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  resize: vertical;
}
.colour-swatch {
  width: 34px;
  height: 28px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: transparent;
  padding: 1px;
}
.toggle-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  cursor: pointer;
}
.action-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.btn {
  min-height: 32px;
  padding: 0 12px;
  border-radius: var(--r);
  border: 1px solid var(--line);
  background: var(--raised);
  color: var(--ink);
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
}
.btn.mini {
  min-height: 24px;
  padding: 0 8px;
  font-size: 11.5px;
}
.btn.primary {
  background: var(--action);
  border-color: var(--action);
  color: var(--on-action);
}
.btn.danger {
  background: var(--danger-tint);
  border-color: var(--danger);
  color: var(--danger);
}
.btn.ghost {
  background: transparent;
}
.btn:disabled,
.chip:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.hint {
  margin: 0;
  font-size: 12px;
  color: var(--muted);
}
.hint.error {
  color: var(--danger);
}
.muted-note {
  font-size: 12px;
  color: var(--muted);
}
.banner {
  padding: 9px 11px;
  border-radius: var(--r);
  font-size: 12.5px;
  display: grid;
  gap: 6px;
}
.banner.warn {
  background: var(--warn-tint);
  border: 1px solid var(--warn);
  color: var(--warn);
}
.banner.ok {
  background: var(--tint);
  border: 1px solid var(--action);
  color: var(--tint-ink);
}
.banner-detail {
  margin: 0;
  font-size: 12px;
}
.display-list,
.item-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 6px;
}
.display-item {
  width: 100%;
  display: grid;
  gap: 2px;
  text-align: left;
  padding: 8px 10px;
  border-radius: var(--r);
  border: 1px solid var(--line);
  background: var(--sunken);
  color: var(--ink);
  cursor: pointer;
}
.display-item.selected {
  background: var(--tint);
  border-color: var(--action);
}
.display-name {
  font-size: 13px;
  font-weight: 600;
  display: flex;
  align-items: center;
  gap: 6px;
}
.display-meta {
  font-size: 12px;
  color: var(--muted);
}
.pill-mini,
.pill-danger,
.pill-warn,
.pill-ok {
  font-style: normal;
  font-size: 11px;
  font-weight: 600;
  padding: 1px 6px;
  border-radius: 999px;
}
.pill-mini,
.pill-ok {
  background: var(--tint);
  color: var(--tint-ink);
}
.pill-danger {
  background: var(--danger-tint);
  color: var(--danger);
}
.pill-warn {
  background: var(--warn-tint);
  color: var(--warn);
}
.danger-box {
  display: grid;
  gap: 8px;
  padding: 10px 12px;
  border-radius: var(--r);
  background: var(--danger-tint);
  border: 1px solid var(--danger);
}
.danger-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.danger-copy {
  margin: 0;
  font-size: 12px;
  color: var(--ink);
}
.summary-split {
  display: grid;
  gap: 10px;
}
.item-list li {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 8px;
  border-radius: var(--r-s);
  background: var(--sunken);
  font-size: 12.5px;
}
.export-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.table-review {
  display: grid;
  gap: 8px;
}
.table-scroll {
  overflow-x: auto;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
}
.ocr-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}
.ocr-table th,
.ocr-table td {
  padding: 5px 8px;
  border-bottom: 1px solid var(--line);
  text-align: left;
}
.ocr-table th {
  background: var(--sunken);
  font-weight: 600;
}
.ocr-table td.doubtful {
  background: var(--warn-tint);
  color: var(--warn);
  font-weight: 600;
}
.code-preview {
  margin: 0;
  padding: 8px;
  border-radius: var(--r-s);
  background: var(--sunken);
  font-size: 12px;
  overflow-x: auto;
}
.colour-panel {
  display: flex;
  align-items: center;
  gap: 12px;
}
.colour-chip-lg {
  width: 48px;
  height: 48px;
  border-radius: var(--r);
  border: 1px solid var(--line-strong);
  flex: none;
}
.colour-readouts {
  display: grid;
  gap: 4px;
  flex: 1;
}
.readout-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 12px;
}
.ruler-block,
.seam-block,
.audio-list {
  display: grid;
  gap: 8px;
}
.ruler-readout {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  padding: 7px 9px;
  border-radius: var(--r-s);
  background: var(--sunken);
  font-size: 12px;
}
.rec-status-box {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  padding: 9px 11px;
  border-radius: var(--r);
  background: var(--sunken);
  font-size: 13px;
}
.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0 0 0 0);
  white-space: nowrap;
}
.tab-btn:focus-visible,
.chip:focus-visible,
.btn:focus-visible,
.display-item:focus-visible,
.input-select:focus-visible,
.input-text:focus-visible,
.code-area:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}
@media (max-width: 960px) {
  .panel-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
