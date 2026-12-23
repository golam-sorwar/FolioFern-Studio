<script setup lang="ts">
/** Offline table preparation, column mapping, comparison review, and export. */
import { computed, onBeforeUnmount, reactive, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import {
  addStep,
  canRedoDecision,
  canRedoStep,
  canUndoDecision,
  canUndoStep,
  createDecisionStack,
  createTransformStack,
  defaultImportOptions,
  defaultReconcileOptions,
  describeTransformStep,
  filterEntries,
  formatDecisionAction,
  formatRowLocations,
  invokeDataCommand,
  pushDecision,
  reconcileSummaryInvariant,
  redoDecision,
  redoStep,
  removeStep,
  sliceWindow,
  suggestMappings,
  undoDecision,
  undoStep,
  validateRequiredHeaders,
  type ColumnMapping,
  type DataImportOptions,
  type DataTable,
  type DecisionAction,
  type DecisionStack,
  type FilterOp,
  type JoinKind,
  type MatchStatus,
  type ReconcileEntry,
  type ReconcileOptions,
  type ReconcileProfile,
  type ReconcileReport,
  type TransformStack,
  type TransformStep,
} from '@/lib/data';
import { notify, report } from '@/lib/store';

type StepId = 'open' | 'match' | 'review' | 'save';
type Side = 'left' | 'right';
type TransformOpKind = TransformStep['op'];

const props = defineProps<{
  id?: string;
  files?: OpenedFile[];
  initialLeft?: DataTable | null;
  initialRight?: DataTable | null;
  initialReport?: ReconcileReport | null;
}>();

const STEPS: Array<{ id: StepId; label: string }> = [
  { id: 'open', label: '1. Open' },
  { id: 'match', label: '2. Match columns' },
  { id: 'review', label: '3. Review' },
  { id: 'save', label: '4. Save' },
];

const ROW_HEIGHT = 32;
const ENTRY_HEIGHT = 148;

const step = ref<StepId>('open');
const busy = ref('');
const statusNote = ref('');

const leftFile = ref<OpenedFile | null>(props.files?.[0] ?? null);
const rightFile = ref<OpenedFile | null>(props.files?.[1] ?? null);
const leftOptions = reactive<DataImportOptions>(defaultImportOptions());
const rightOptions = reactive<DataImportOptions>(defaultImportOptions());
const leftTable = shallowRef<DataTable | null>(props.initialLeft ?? null);
const rightTable = shallowRef<DataTable | null>(props.initialRight ?? null);

const inspectSide = ref<Side>('left');
const openMode = ref<'preview' | 'transform'>('preview');

const reconcileOptions = reactive<ReconcileOptions>(defaultReconcileOptions());
const profileName = ref('Standard comparison');

const decisionStack = shallowRef<DecisionStack | null>(props.initialReport ? createDecisionStack(props.initialReport) : null);
const statusFilter = ref<MatchStatus | 'all'>('all');
const searchQuery = ref('');
const decisionNote = ref('');

const transformStack = shallowRef<TransformStack>(createTransformStack());
const transformOp = ref<TransformOpKind>('sort');
const draftTransform = reactive({
  column: '',
  descending: false,
  numeric: false,
  filterOp: 'equals' as FilterOp,
  filterValue: '',
  matchAll: true,
  dedupeColumns: '',
  keepLast: false,
  delimiter: ',',
  splitInto: 'Part 1, Part 2',
  mergeColumns: '',
  separator: ' ',
  mergeInto: 'Combined',
  find: '',
  replace: '',
  caseSensitive: false,
  regex: false,
  dateConvention: 'ymd',
  countryCode: '+1',
  leftKey: '',
  rightKey: '',
  joinKind: 'left' as JoinKind,
  joinPrefix: 'right_',
});

const previewScroller = ref<HTMLElement | null>(null);
const previewScrollTop = ref(0);
const previewViewportHeight = ref(280);

const reviewScroller = ref<HTMLElement | null>(null);
const reviewScrollTop = ref(0);
const reviewViewportHeight = ref(340);

const resizeObserver =
  typeof ResizeObserver !== 'undefined'
    ? new ResizeObserver((entries) => {
        for (const entry of entries) {
          if (entry.target === previewScroller.value && entry.contentRect.height > 0) {
            previewViewportHeight.value = entry.contentRect.height;
          } else if (entry.target === reviewScroller.value && entry.contentRect.height > 0) {
            reviewViewportHeight.value = entry.contentRect.height;
          }
        }
      })
    : null;

watch(previewScroller, (el, prev) => {
  if (prev) resizeObserver?.unobserve(prev);
  if (el) {
    resizeObserver?.observe(el);
    if (el.clientHeight > 0) previewViewportHeight.value = el.clientHeight;
  }
});

watch(reviewScroller, (el, prev) => {
  if (prev) resizeObserver?.unobserve(prev);
  if (el) {
    resizeObserver?.observe(el);
    if (el.clientHeight > 0) reviewViewportHeight.value = el.clientHeight;
  }
});

onBeforeUnmount(() => resizeObserver?.disconnect());

const activeTable = computed<DataTable | null>(() => (inspectSide.value === 'left' ? leftTable.value : rightTable.value));
const activeImportOptions = computed<DataImportOptions>(() => (inspectSide.value === 'left' ? leftOptions : rightOptions));

const previewWindow = computed(() =>
  sliceWindow(activeTable.value?.rows.length ?? 0, previewScrollTop.value, previewViewportHeight.value, ROW_HEIGHT, 5),
);
const visiblePreviewRows = computed(() =>
  (activeTable.value?.rows ?? []).slice(previewWindow.value.start, previewWindow.value.end),
);
const previewBottomSpacer = computed(() =>
  Math.max(0, previewWindow.value.totalHeight - previewWindow.value.offsetY - visiblePreviewRows.value.length * ROW_HEIGHT),
);

const bothLoaded = computed(() => Boolean(leftTable.value && rightTable.value));

const mappingErrors = computed(() => {
  if (!leftTable.value || !rightTable.value) return ['Open both tables before matching columns.'];
  return validateRequiredHeaders(reconcileOptions.mappings, leftTable.value.headers, rightTable.value.headers);
});

const currentReport = computed<ReconcileReport | null>(() => decisionStack.value?.report ?? null);

const filteredEntries = computed<ReconcileEntry[]>(() => {
  if (!currentReport.value) return [];
  return filterEntries(currentReport.value.entries, {
    status: statusFilter.value,
    query: searchQuery.value,
  });
});

const reviewWindow = computed(() =>
  sliceWindow(filteredEntries.value.length, reviewScrollTop.value, reviewViewportHeight.value, ENTRY_HEIGHT, 4),
);
const visibleEntries = computed(() => filteredEntries.value.slice(reviewWindow.value.start, reviewWindow.value.end));
const reviewBottomSpacer = computed(() =>
  Math.max(0, reviewWindow.value.totalHeight - reviewWindow.value.offsetY - visibleEntries.value.length * ENTRY_HEIGHT),
);

const summaryBalanced = computed(() => (currentReport.value ? reconcileSummaryInvariant(currentReport.value.summary) : true));

const statusCounts = computed<Record<MatchStatus | 'all', number>>(() => {
  const s = currentReport.value?.summary;
  if (!s) {
    return { all: 0, matched: 0, changed: 0, 'left-only': 0, 'right-only': 0, ambiguous: 0, invalid: 0 };
  }
  return {
    all: currentReport.value?.entries.length ?? 0,
    matched: s.matched,
    changed: s.changed,
    'left-only': s.leftOnly,
    'right-only': s.rightOnly,
    ambiguous: s.ambiguousGroups,
    invalid: s.invalidLeftRows + s.invalidRightRows,
  };
});

function refreshSuggestedMappings() {
  if (!leftTable.value || !rightTable.value) return;
  reconcileOptions.mappings = suggestMappings(leftTable.value.headers, rightTable.value.headers);
}

watch(
  [leftTable, rightTable],
  ([l, r]) => {
    if (l && !draftTransform.column && l.headers[0]) {
      draftTransform.column = l.headers[0];
      draftTransform.leftKey = l.headers[0];
    }
    if (r && !draftTransform.rightKey && r.headers[0]) {
      draftTransform.rightKey = r.headers[0];
    }
    if (l && r && !reconcileOptions.mappings.length) {
      refreshSuggestedMappings();
    }
  },
  { immediate: true },
);

async function loadSide(side: Side, file: OpenedFile) {
  const opts = side === 'left' ? leftOptions : rightOptions;
  busy.value = `Opening ${file.name}`;
  try {
    const loaded = await invokeDataCommand<DataTable>('dataLoad', {
      handle: file.handle,
      options: { ...opts },
    });
    if (side === 'left') leftTable.value = loaded;
    else rightTable.value = loaded;
    inspectSide.value = side;
    previewScrollTop.value = 0;
    if (previewScroller.value) previewScroller.value.scrollTop = 0;
    if (loaded.sheetName && !opts.sheet) opts.sheet = loaded.sheetName;
    if (loaded.delimiter && !opts.delimiter) opts.delimiter = loaded.delimiter;
    if (loaded.encoding && !opts.encoding) opts.encoding = loaded.encoding;
    if (loaded.dateConvention && !opts.dateConvention) opts.dateConvention = loaded.dateConvention;
    statusNote.value = `Loaded ${loaded.rows.length.toLocaleString()} rows from ${loaded.sourceName}.`;
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

async function pickSideFile(side: Side) {
  if (busy.value) return;
  try {
    const picked = await call('pickFiles', { many: false, kinds: ['file'] });
    const file = picked[0];
    if (!file) return;
    if (side === 'left') {
      leftFile.value = file;
      Object.assign(leftOptions, defaultImportOptions());
    } else {
      rightFile.value = file;
      Object.assign(rightOptions, defaultImportOptions());
    }
    await loadSide(side, file);
  } catch (e) {
    report(e);
  }
}

async function reloadActiveSide() {
  const file = inspectSide.value === 'left' ? leftFile.value : rightFile.value;
  if (!file || busy.value) return;
  await loadSide(inspectSide.value, file);
}

if (leftFile.value && !leftTable.value) void loadSide('left', leftFile.value);
if (rightFile.value && !rightTable.value) void loadSide('right', rightFile.value);

function onPreviewScroll(event: Event) {
  const el = event.target as HTMLElement;
  previewScrollTop.value = el.scrollTop;
}

function onReviewScroll(event: Event) {
  const el = event.target as HTMLElement;
  reviewScrollTop.value = el.scrollTop;
}

function goStep(target: StepId) {
  if (target === 'match' && !bothLoaded.value) return;
  if ((target === 'review' || target === 'save') && !currentReport.value) return;
  step.value = target;
}

function onStepKeydown(event: KeyboardEvent, index: number) {
  if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') return;
  event.preventDefault();
  const delta = event.key === 'ArrowRight' ? 1 : -1;
  const next = STEPS[(index + delta + STEPS.length) % STEPS.length];
  if (next) goStep(next.id);
}

function addMappingRow() {
  const nextLeft = leftTable.value?.headers.find((h) => !reconcileOptions.mappings.some((m) => m.left === h)) ?? '';
  const nextRight = rightTable.value?.headers.find((h) => !reconcileOptions.mappings.some((m) => m.right === h)) ?? '';
  reconcileOptions.mappings = [
    ...reconcileOptions.mappings,
    {
      left: nextLeft,
      right: nextRight,
      isKey: !reconcileOptions.mappings.some((m) => m.isKey),
      isAmount: false,
      isDate: false,
      isCurrency: false,
      isPhone: false,
    },
  ];
}

function removeMappingRow(index: number) {
  reconcileOptions.mappings = reconcileOptions.mappings.filter((_, i) => i !== index);
}

function updateMapping(index: number, patch: Partial<ColumnMapping>) {
  reconcileOptions.mappings = reconcileOptions.mappings.map((row, i) => (i === index ? { ...row, ...patch } : row));
}

function setOptionalNumber(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const parsed = Number.parseInt(trimmed, 10);
  return Number.isFinite(parsed) && parsed >= 0 ? parsed : null;
}

function setOptionalText(raw: string): string | null {
  const trimmed = raw.trim();
  return trimmed ? trimmed : null;
}

async function runCompare() {
  if (!bothLoaded.value || mappingErrors.value.length || busy.value) return;
  busy.value = 'Comparing tables';
  try {
    const result = await invokeDataCommand<ReconcileReport>('dataReconcile', {
      leftHandle: leftFile.value?.handle ?? null,
      rightHandle: rightFile.value?.handle ?? null,
      leftOptions: { ...leftOptions },
      rightOptions: { ...rightOptions },
      options: {
        ...reconcileOptions,
        mappings: reconcileOptions.mappings.map((m) => ({ ...m })),
      },
    });
    decisionStack.value = createDecisionStack(result);
    statusFilter.value = 'all';
    searchQuery.value = '';
    reviewScrollTop.value = 0;
    step.value = 'review';
    statusNote.value = `Compared ${result.summary.leftTotalRows.toLocaleString()} left and ${result.summary.rightTotalRows.toLocaleString()} right rows.`;
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

function applyManualDecision(entryId: string, action: DecisionAction) {
  if (!decisionStack.value) return;
  decisionStack.value = pushDecision(decisionStack.value, {
    entryId,
    action,
    note: decisionNote.value.trim(),
  });
}

function undoLastDecision() {
  if (!decisionStack.value || !canUndoDecision(decisionStack.value)) return;
  decisionStack.value = undoDecision(decisionStack.value);
}

function redoLastDecision() {
  if (!decisionStack.value || !canRedoDecision(decisionStack.value)) return;
  decisionStack.value = redoDecision(decisionStack.value);
}

function buildDraftTransformStep(): TransformStep | null {
  const col = draftTransform.column || activeTable.value?.headers[0] || '';
  switch (transformOp.value) {
    case 'sort':
      return col ? { op: 'sort', column: col, descending: draftTransform.descending, numeric: draftTransform.numeric } : null;
    case 'filter':
      return col
        ? {
            op: 'filter',
            conditions: [{ column: col, op: draftTransform.filterOp, value: draftTransform.filterValue }],
            matchAll: draftTransform.matchAll,
          }
        : null;
    case 'remove-duplicates': {
      const cols = draftTransform.dedupeColumns
        .split(',')
        .map((c) => c.trim())
        .filter(Boolean);
      const chosen = cols.length ? cols : col ? [col] : [];
      return chosen.length ? { op: 'remove-duplicates', columns: chosen, keepLast: draftTransform.keepLast } : null;
    }
    case 'split-column': {
      const into = draftTransform.splitInto
        .split(',')
        .map((c) => c.trim())
        .filter(Boolean);
      return col && into.length ? { op: 'split-column', column: col, delimiter: draftTransform.delimiter, into } : null;
    }
    case 'merge-columns': {
      const cols = draftTransform.mergeColumns
        .split(',')
        .map((c) => c.trim())
        .filter(Boolean);
      return cols.length >= 2 && draftTransform.mergeInto.trim()
        ? { op: 'merge-columns', columns: cols, separator: draftTransform.separator, into: draftTransform.mergeInto.trim() }
        : null;
    }
    case 'find-replace':
      return draftTransform.find
        ? {
            op: 'find-replace',
            column: col || null,
            find: draftTransform.find,
            replace: draftTransform.replace,
            caseSensitive: draftTransform.caseSensitive,
            regex: draftTransform.regex,
          }
        : null;
    case 'normalize-date':
      return col ? { op: 'normalize-date', column: col, inputConvention: draftTransform.dateConvention } : null;
    case 'normalize-phone':
      return col ? { op: 'normalize-phone', column: col, defaultCountryCode: draftTransform.countryCode.trim() || '+1' } : null;
    case 'join':
      return draftTransform.leftKey && draftTransform.rightKey
        ? {
            op: 'join',
            leftKey: draftTransform.leftKey,
            rightKey: draftTransform.rightKey,
            kind: draftTransform.joinKind,
            prefix: draftTransform.joinPrefix,
          }
        : null;
    case 'append':
      return { op: 'append' };
  }
}

function queueTransformStep() {
  const built = buildDraftTransformStep();
  if (!built) {
    notify('Incomplete step', 'Fill in the required columns before adding a transform step.', 'error');
    return;
  }
  transformStack.value = addStep(transformStack.value, built);
}

function dropTransformStep(index: number) {
  transformStack.value = removeStep(transformStack.value, index);
}

function undoTransform() {
  transformStack.value = undoStep(transformStack.value);
}

function redoTransform() {
  transformStack.value = redoStep(transformStack.value);
}

async function applyTransforms() {
  const file = inspectSide.value === 'left' ? leftFile.value : rightFile.value;
  if (!file || busy.value) return;
  busy.value = 'Applying transforms';
  try {
    const transformed = await invokeDataCommand<DataTable>('dataTransform', {
      handle: file.handle,
      rightHandle: rightFile.value?.handle ?? null,
      options: { ...activeImportOptions.value },
      steps: transformStack.value.steps,
    });
    if (inspectSide.value === 'left') leftTable.value = transformed;
    else rightTable.value = transformed;
    previewScrollTop.value = 0;
    statusNote.value = `Preview updated (${transformed.rows.length.toLocaleString()} rows).`;
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

async function loadProfile() {
  if (busy.value) return;
  try {
    const picked = await call('pickFiles', { many: false, kinds: ['file'] });
    const file = picked[0];
    if (!file) return;
    busy.value = 'Loading profile';
    const loaded = await invokeDataCommand<ReconcileProfile>('dataLoadProfile', { handle: file.handle });
    if (loaded?.options) {
      Object.assign(reconcileOptions, defaultReconcileOptions(), loaded.options);
      if (loaded.name) profileName.value = loaded.name;
      notify('Profile loaded', loaded.name || file.name);
    }
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

async function saveProfile() {
  if (busy.value) return;
  try {
    const grant = await call('pickSave', { name: 'comparison-profile.json' });
    if (!grant) return;
    busy.value = 'Saving profile';
    const profile: ReconcileProfile = {
      version: 1,
      name: profileName.value.trim() || 'Comparison profile',
      options: {
        ...reconcileOptions,
        mappings: reconcileOptions.mappings.map((m) => ({ ...m })),
      },
    };
    await invokeDataCommand('dataSaveProfile', { grant: grant.grant, profile });
    notify('Profile saved', 'Reusable column mapping and rules were saved.');
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

async function exportResult(format: 'xlsx' | 'csv' | 'json') {
  if (!currentReport.value || busy.value) return;
  const defaultName =
    format === 'xlsx' ? 'comparison-report.xlsx' : format === 'csv' ? 'comparison-exceptions.csv' : 'comparison-report.json';
  try {
    const grant = await call('pickSave', { name: defaultName });
    if (!grant) return;
    busy.value = `Saving ${format.toUpperCase()}`;
    await invokeDataCommand('dataExport', {
      grant: grant.grant,
      format,
      report: currentReport.value,
      decisions: decisionStack.value?.decisions ?? [],
    });
    notify('Saved', `${defaultName} was written.`);
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

function summarizeValues(rows: Array<Record<string, string>>): string {
  if (!rows.length) return 'No row';
  return rows
    .map((row) =>
      Object.entries(row)
        .map(([k, v]) => `${k}: ${v === '' ? '—' : v}`)
        .join(' · '),
    )
    .join(' | ');
}

const statusLabels: Record<MatchStatus | 'all', string> = {
  all: 'All',
  matched: 'Matched',
  changed: 'Changed',
  'left-only': 'Left only',
  'right-only': 'Right only',
  ambiguous: 'Ambiguous',
  invalid: 'Invalid',
};
</script>

<template>
  <section class="studio" aria-label="Data Studio">
    <header class="topbar">
      <div class="row title-row">
        <h1>Data Studio</h1>
        <span v-if="busy" class="pill busy-pill" role="status" aria-live="polite">{{ busy }}</span>
        <span v-else-if="statusNote" class="hint clip" role="status" aria-live="polite">{{ statusNote }}</span>
      </div>
      <nav class="steps" role="tablist" aria-label="Data Studio steps">
        <button
          v-for="(item, index) in STEPS"
          :key="item.id"
          type="button"
          role="tab"
          class="step-btn"
          :aria-selected="step === item.id"
          :aria-current="step === item.id ? 'step' : undefined"
          :disabled="(item.id === 'match' && !bothLoaded) || ((item.id === 'review' || item.id === 'save') && !currentReport)"
          @click="goStep(item.id)"
          @keydown="onStepKeydown($event, index)"
        >
          {{ item.label }}
        </button>
      </nav>
    </header>

    <!-- Step 1: Open & Transform -->
    <div v-if="step === 'open'" class="stage" role="tabpanel" aria-label="Open tables">
      <div class="source-grid">
        <article class="card">
          <div class="row between">
            <div>
              <h2>Left table</h2>
              <p class="hint">{{ leftTable ? leftTable.sourceName : 'CSV, TSV, XLSX, JSON, XML, HTML, or Markdown' }}</p>
            </div>
            <button type="button" class="btn primary" :disabled="!!busy" @click="pickSideFile('left')">
              {{ leftTable ? 'Change file' : 'Choose left file' }}
            </button>
          </div>
          <div v-if="leftTable" class="meta-strip">
            <span class="badge">{{ leftTable.sourceKind.toUpperCase() }}</span>
            <span class="num">{{ leftTable.rows.length.toLocaleString() }} rows</span>
            <span class="num">{{ leftTable.headers.length }} columns</span>
            <span v-if="leftTable.warnings.length" class="badge warn">{{ leftTable.warnings.length }} warnings</span>
          </div>
        </article>

        <article class="card">
          <div class="row between">
            <div>
              <h2>Right table</h2>
              <p class="hint">{{ rightTable ? rightTable.sourceName : 'CSV, TSV, XLSX, JSON, XML, HTML, or Markdown' }}</p>
            </div>
            <button type="button" class="btn primary" :disabled="!!busy" @click="pickSideFile('right')">
              {{ rightTable ? 'Change file' : 'Choose right file' }}
            </button>
          </div>
          <div v-if="rightTable" class="meta-strip">
            <span class="badge">{{ rightTable.sourceKind.toUpperCase() }}</span>
            <span class="num">{{ rightTable.rows.length.toLocaleString() }} rows</span>
            <span class="num">{{ rightTable.headers.length }} columns</span>
            <span v-if="rightTable.warnings.length" class="badge warn">{{ rightTable.warnings.length }} warnings</span>
          </div>
        </article>
      </div>

      <div class="workspace-card">
        <div class="toolbar">
          <div class="seg compact" role="tablist" aria-label="Table side">
            <button
              type="button"
              role="tab"
              :aria-selected="inspectSide === 'left'"
              :disabled="!leftTable"
              @click="inspectSide = 'left'"
            >
              Left
            </button>
            <button
              type="button"
              role="tab"
              :aria-selected="inspectSide === 'right'"
              :disabled="!rightTable"
              @click="inspectSide = 'right'"
            >
              Right
            </button>
          </div>

          <div class="seg compact" role="tablist" aria-label="Table mode">
            <button type="button" role="tab" :aria-selected="openMode === 'preview'" @click="openMode = 'preview'">
              Preview
            </button>
            <button type="button" role="tab" :aria-selected="openMode === 'transform'" @click="openMode = 'transform'">
              Transform ({{ transformStack.steps.length }})
            </button>
          </div>

          <div v-if="activeTable" class="import-controls">
            <label v-if="activeTable.availableSheets.length > 1" class="inline-field">
              <span class="hint">Sheet</span>
              <select
                class="select compact-input"
                aria-label="Sheet"
                :value="activeImportOptions.sheet ?? activeTable.sheetName ?? ''"
                @change="
                  activeImportOptions.sheet = ($event.target as HTMLSelectElement).value || null;
                  void reloadActiveSide();
                "
              >
                <option v-for="sheet in activeTable.availableSheets" :key="sheet" :value="sheet">{{ sheet }}</option>
              </select>
            </label>

            <label class="inline-field">
              <span class="hint">Delimiter</span>
              <select
                class="select compact-input"
                aria-label="Delimiter"
                :value="activeImportOptions.delimiter ?? ''"
                @change="
                  activeImportOptions.delimiter = ($event.target as HTMLSelectElement).value || null;
                  void reloadActiveSide();
                "
              >
                <option value="">Auto</option>
                <option value=",">Comma (,)</option>
                <option value=";">Semicolon (;)</option>
                <option value="	">Tab</option>
                <option value="|">Pipe (|)</option>
              </select>
            </label>

            <label class="inline-field">
              <span class="hint">Encoding</span>
              <select
                class="select compact-input"
                aria-label="Encoding"
                :value="activeImportOptions.encoding ?? activeTable.encoding"
                @change="
                  activeImportOptions.encoding = ($event.target as HTMLSelectElement).value || null;
                  void reloadActiveSide();
                "
              >
                <option value="utf-8">UTF-8</option>
                <option value="utf-16">UTF-16</option>
                <option value="windows-1252">Windows-1252</option>
                <option value="iso-8859-1">ISO-8859-1</option>
              </select>
            </label>

            <label class="inline-field">
              <span class="hint">Dates</span>
              <select
                class="select compact-input"
                aria-label="Date convention"
                :value="activeImportOptions.dateConvention ?? activeTable.dateConvention"
                @change="
                  activeImportOptions.dateConvention = ($event.target as HTMLSelectElement).value || null;
                  void reloadActiveSide();
                "
              >
                <option value="ymd">YYYY-MM-DD</option>
                <option value="dmy">DD/MM/YYYY</option>
                <option value="mdy">MM/DD/YYYY</option>
                <option value="1900">Excel 1900</option>
                <option value="1904">Excel 1904</option>
              </select>
            </label>
          </div>
        </div>

        <ul v-if="activeTable?.warnings.length" class="warning-list" aria-label="Import warnings">
          <li v-for="(warning, idx) in activeTable.warnings" :key="`${warning.code}-${idx}`" class="warning-item">
            <strong>{{ warning.code }}:</strong> {{ warning.detail }}
          </li>
        </ul>

        <!-- Virtualized Preview Grid -->
        <div
          v-if="openMode === 'preview'"
          ref="previewScroller"
          class="grid-viewport scroll"
          tabindex="0"
          role="region"
          aria-label="Table preview"
          @scroll="onPreviewScroll"
        >
          <p v-if="!activeTable" class="empty-note muted">Choose a file above to inspect rows and column types.</p>
          <table v-else class="data-table">
            <thead>
              <tr>
                <th scope="col" class="row-num">#</th>
                <th v-for="(header, colIdx) in activeTable.headers" :key="`${header}-${colIdx}`" scope="col">
                  <div class="col-head">
                    <span>{{ header || `Column ${colIdx + 1}` }}</span>
                    <span v-if="activeTable.columns[colIdx]" class="type-pill">
                      {{ activeTable.columns[colIdx]?.inferred }}
                    </span>
                    <span v-if="activeTable.columns[colIdx]?.hasLeadingZeros" class="type-pill">0-padded</span>
                    <span v-if="activeTable.columns[colIdx]?.hasLongDigits" class="type-pill">long ID</span>
                  </div>
                </th>
              </tr>
            </thead>
            <tbody>
              <tr v-if="previewWindow.offsetY > 0" class="spacer-row" aria-hidden="true">
                <td :colspan="activeTable.headers.length + 1" :style="{ height: `${previewWindow.offsetY}px` }"></td>
              </tr>
              <tr v-for="row in visiblePreviewRows" :key="row.sourceRow" class="data-row">
                <th scope="row" class="row-num num">{{ row.sourceRow }}</th>
                <td
                  v-for="(_, colIdx) in activeTable.headers"
                  :key="colIdx"
                  :class="{ doubtful: row.doubtful?.includes(colIdx) }"
                >
                  {{ row.cells[colIdx] ?? '' }}
                </td>
              </tr>
              <tr v-if="previewBottomSpacer > 0" class="spacer-row" aria-hidden="true">
                <td :colspan="activeTable.headers.length + 1" :style="{ height: `${previewBottomSpacer}px` }"></td>
              </tr>
            </tbody>
          </table>
        </div>

        <!-- D05 Transform Drawer -->
        <div v-else class="transform-pane scroll" aria-label="Transform table">
          <div class="transform-form">
            <label class="field">
              <span class="label">Operation</span>
              <select v-model="transformOp" class="select" aria-label="Transform operation">
                <option value="sort">Sort</option>
                <option value="filter">Filter</option>
                <option value="remove-duplicates">Remove duplicates</option>
                <option value="split-column">Split column</option>
                <option value="merge-columns">Merge columns</option>
                <option value="find-replace">Find and replace</option>
                <option value="normalize-date">Normalize date</option>
                <option value="normalize-phone">Normalize phone</option>
                <option value="join">Join with right table</option>
                <option value="append">Append right table</option>
              </select>
            </label>

            <label
              v-if="
                transformOp !== 'merge-columns' &&
                transformOp !== 'join' &&
                transformOp !== 'append' &&
                transformOp !== 'remove-duplicates'
              "
              class="field"
            >
              <span class="label">Column</span>
              <select v-model="draftTransform.column" class="select" aria-label="Target column">
                <option value="">All columns</option>
                <option v-for="h in activeTable?.headers ?? []" :key="h" :value="h">{{ h }}</option>
              </select>
            </label>

            <template v-if="transformOp === 'sort'">
              <label class="check-label"> <input v-model="draftTransform.descending" type="checkbox" /> Descending </label>
              <label class="check-label"> <input v-model="draftTransform.numeric" type="checkbox" /> Numeric order </label>
            </template>

            <template v-else-if="transformOp === 'filter'">
              <label class="field">
                <span class="label">Condition</span>
                <select v-model="draftTransform.filterOp" class="select" aria-label="Filter operator">
                  <option value="equals">Equals</option>
                  <option value="not-equals">Does not equal</option>
                  <option value="contains">Contains</option>
                  <option value="starts-with">Starts with</option>
                  <option value="ends-with">Ends with</option>
                  <option value="greater-than">Greater than</option>
                  <option value="less-than">Less than</option>
                  <option value="empty">Is empty</option>
                  <option value="not-empty">Is not empty</option>
                </select>
              </label>
              <label class="field">
                <span class="label">Value</span>
                <input v-model="draftTransform.filterValue" type="text" class="input" placeholder="Match value" />
              </label>
            </template>

            <template v-else-if="transformOp === 'remove-duplicates'">
              <label class="field">
                <span class="label">Columns (comma-separated)</span>
                <input v-model="draftTransform.dedupeColumns" type="text" class="input" placeholder="Invoice ID, Date" />
              </label>
              <label class="check-label"> <input v-model="draftTransform.keepLast" type="checkbox" /> Keep last duplicate </label>
            </template>

            <template v-else-if="transformOp === 'split-column'">
              <label class="field">
                <span class="label">Delimiter</span>
                <input v-model="draftTransform.delimiter" type="text" class="input" />
              </label>
              <label class="field">
                <span class="label">New column names</span>
                <input v-model="draftTransform.splitInto" type="text" class="input" placeholder="First, Last" />
              </label>
            </template>

            <template v-else-if="transformOp === 'merge-columns'">
              <label class="field">
                <span class="label">Columns (comma-separated)</span>
                <input v-model="draftTransform.mergeColumns" type="text" class="input" placeholder="First, Last" />
              </label>
              <label class="field">
                <span class="label">Separator</span>
                <input v-model="draftTransform.separator" type="text" class="input" />
              </label>
              <label class="field">
                <span class="label">Target column</span>
                <input v-model="draftTransform.mergeInto" type="text" class="input" />
              </label>
            </template>

            <template v-else-if="transformOp === 'find-replace'">
              <label class="field">
                <span class="label">Find</span>
                <input v-model="draftTransform.find" type="text" class="input" />
              </label>
              <label class="field">
                <span class="label">Replace</span>
                <input v-model="draftTransform.replace" type="text" class="input" />
              </label>
              <label class="check-label"> <input v-model="draftTransform.caseSensitive" type="checkbox" /> Match case </label>
              <label class="check-label"> <input v-model="draftTransform.regex" type="checkbox" /> Regular expression </label>
            </template>

            <template v-else-if="transformOp === 'normalize-date'">
              <label class="field">
                <span class="label">Input format</span>
                <select v-model="draftTransform.dateConvention" class="select">
                  <option value="ymd">YYYY-MM-DD</option>
                  <option value="dmy">DD/MM/YYYY</option>
                  <option value="mdy">MM/DD/YYYY</option>
                </select>
              </label>
            </template>

            <template v-else-if="transformOp === 'normalize-phone'">
              <label class="field">
                <span class="label">Default country code</span>
                <input v-model="draftTransform.countryCode" type="text" class="input" placeholder="+1" />
              </label>
            </template>

            <template v-else-if="transformOp === 'join'">
              <label class="field">
                <span class="label">Left key</span>
                <select v-model="draftTransform.leftKey" class="select">
                  <option v-for="h in leftTable?.headers ?? []" :key="h" :value="h">{{ h }}</option>
                </select>
              </label>
              <label class="field">
                <span class="label">Right key</span>
                <select v-model="draftTransform.rightKey" class="select">
                  <option v-for="h in rightTable?.headers ?? []" :key="h" :value="h">{{ h }}</option>
                </select>
              </label>
              <label class="field">
                <span class="label">Join kind</span>
                <select v-model="draftTransform.joinKind" class="select">
                  <option value="left">Left</option>
                  <option value="inner">Inner</option>
                  <option value="full">Full</option>
                </select>
              </label>
            </template>

            <div class="row transform-actions">
              <button type="button" class="btn" :disabled="!activeTable" @click="queueTransformStep">Add step</button>
              <button type="button" class="btn quiet" :disabled="!canUndoStep(transformStack)" @click="undoTransform">
                Undo
              </button>
              <button type="button" class="btn quiet" :disabled="!canRedoStep(transformStack)" @click="redoTransform">
                Redo
              </button>
              <button type="button" class="btn primary" :disabled="!activeTable || !!busy" @click="applyTransforms">
                Apply preview
              </button>
            </div>
          </div>

          <ol v-if="transformStack.steps.length" class="step-list" aria-label="Queued transform steps">
            <li v-for="(item, idx) in transformStack.steps" :key="idx" class="step-item">
              <span>{{ idx + 1 }}. {{ describeTransformStep(item) }}</span>
              <button type="button" class="btn quiet" :aria-label="`Remove step ${idx + 1}`" @click="dropTransformStep(idx)">
                Remove
              </button>
            </li>
          </ol>
          <p v-else class="hint">No transform steps queued. Original files are never altered.</p>
        </div>
      </div>

      <footer class="footer-bar">
        <span class="hint">Original files stay untouched.</span>
        <button type="button" class="btn primary" :disabled="!bothLoaded" @click="goStep('match')">Match columns</button>
      </footer>
    </div>

    <!-- Step 2: Match columns -->
    <div v-else-if="step === 'match'" class="stage" role="tabpanel" aria-label="Match columns">
      <div class="workspace-card scroll">
        <div class="toolbar between">
          <div>
            <h2>Column mapping</h2>
            <p class="hint">Exact comparison is used by default. Mark at least one Key column.</p>
          </div>
          <div class="row">
            <button type="button" class="btn" @click="refreshSuggestedMappings">Auto-match</button>
            <button type="button" class="btn" @click="addMappingRow">Add mapping</button>
          </div>
        </div>

        <ul v-if="mappingErrors.length" class="error-list" role="alert">
          <li v-for="err in mappingErrors" :key="err">{{ err }}</li>
        </ul>

        <table class="mapping-table" aria-label="Column mappings">
          <thead>
            <tr>
              <th scope="col">Left column</th>
              <th scope="col">Right column</th>
              <th scope="col">Key</th>
              <th scope="col">Amount</th>
              <th scope="col">Date</th>
              <th scope="col">Currency</th>
              <th scope="col">Phone</th>
              <th scope="col"><span class="sr">Remove</span></th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(mapping, idx) in reconcileOptions.mappings" :key="idx">
              <td>
                <select
                  class="select"
                  :aria-label="`Left column for row ${idx + 1}`"
                  :value="mapping.left"
                  @change="updateMapping(idx, { left: ($event.target as HTMLSelectElement).value })"
                >
                  <option value="">Choose column</option>
                  <option v-for="h in leftTable?.headers ?? []" :key="h" :value="h">{{ h }}</option>
                </select>
              </td>
              <td>
                <select
                  class="select"
                  :aria-label="`Right column for row ${idx + 1}`"
                  :value="mapping.right"
                  @change="updateMapping(idx, { right: ($event.target as HTMLSelectElement).value })"
                >
                  <option value="">Choose column</option>
                  <option v-for="h in rightTable?.headers ?? []" :key="h" :value="h">{{ h }}</option>
                </select>
              </td>
              <td class="center">
                <input
                  type="checkbox"
                  :aria-label="`Key toggle for row ${idx + 1}`"
                  :checked="mapping.isKey"
                  @change="updateMapping(idx, { isKey: ($event.target as HTMLInputElement).checked })"
                />
              </td>
              <td class="center">
                <input
                  type="checkbox"
                  :aria-label="`Amount toggle for row ${idx + 1}`"
                  :checked="mapping.isAmount"
                  @change="updateMapping(idx, { isAmount: ($event.target as HTMLInputElement).checked })"
                />
              </td>
              <td class="center">
                <input
                  type="checkbox"
                  :aria-label="`Date toggle for row ${idx + 1}`"
                  :checked="mapping.isDate"
                  @change="updateMapping(idx, { isDate: ($event.target as HTMLInputElement).checked })"
                />
              </td>
              <td class="center">
                <input
                  type="checkbox"
                  :aria-label="`Currency toggle for row ${idx + 1}`"
                  :checked="mapping.isCurrency"
                  @change="updateMapping(idx, { isCurrency: ($event.target as HTMLInputElement).checked })"
                />
              </td>
              <td class="center">
                <input
                  type="checkbox"
                  :aria-label="`Phone toggle for row ${idx + 1}`"
                  :checked="mapping.isPhone"
                  @change="updateMapping(idx, { isPhone: ($event.target as HTMLInputElement).checked })"
                />
              </td>
              <td>
                <button type="button" class="btn quiet" :aria-label="`Remove mapping ${idx + 1}`" @click="removeMappingRow(idx)">
                  Remove
                </button>
              </td>
            </tr>
          </tbody>
        </table>

        <details class="advanced">
          <summary>Advanced matching rules</summary>
          <div class="advanced-body">
            <div class="rules-grid">
              <label class="check-label"> <input v-model="reconcileOptions.trim" type="checkbox" /> Trim outer spaces </label>
              <label class="check-label">
                <input v-model="reconcileOptions.ignoreCase" type="checkbox" /> Ignore letter case
              </label>
              <label class="check-label">
                <input v-model="reconcileOptions.normalizePhone" type="checkbox" /> Normalize phone numbers
              </label>
              <label class="check-label">
                <input v-model="reconcileOptions.requireMatchingCurrency" type="checkbox" /> Require matching currency
              </label>
            </div>

            <div class="inputs-grid">
              <label class="field">
                <span class="label">Default country code</span>
                <input
                  type="text"
                  class="input"
                  placeholder="+1"
                  :value="reconcileOptions.defaultCountryCode ?? ''"
                  @input="reconcileOptions.defaultCountryCode = setOptionalText(($event.target as HTMLInputElement).value)"
                />
              </label>
              <label class="field">
                <span class="label">Date window (days)</span>
                <input
                  type="number"
                  min="0"
                  class="input"
                  placeholder="Exact"
                  :value="reconcileOptions.dateWindowDays ?? ''"
                  @input="reconcileOptions.dateWindowDays = setOptionalNumber(($event.target as HTMLInputElement).value)"
                />
              </label>
              <label class="field">
                <span class="label">Amount tolerance (inclusive)</span>
                <input
                  type="text"
                  class="input"
                  placeholder="0.00"
                  :value="reconcileOptions.amountTolerance ?? ''"
                  @input="reconcileOptions.amountTolerance = setOptionalText(($event.target as HTMLInputElement).value)"
                />
              </label>
              <label class="field">
                <span class="label">Default currency</span>
                <input
                  type="text"
                  class="input"
                  placeholder="EUR"
                  :value="reconcileOptions.defaultCurrency ?? ''"
                  @input="reconcileOptions.defaultCurrency = setOptionalText(($event.target as HTMLInputElement).value)"
                />
              </label>
            </div>

            <div class="row between profile-bar">
              <label class="inline-field grow">
                <span class="label">Profile name</span>
                <input v-model="profileName" type="text" class="input" />
              </label>
              <div class="row">
                <button type="button" class="btn" :disabled="!!busy" @click="loadProfile">Load profile</button>
                <button type="button" class="btn" :disabled="!!busy" @click="saveProfile">Save profile</button>
              </div>
            </div>
          </div>
        </details>
      </div>

      <footer class="footer-bar">
        <button type="button" class="btn" @click="goStep('open')">Back</button>
        <button type="button" class="btn primary" :disabled="mappingErrors.length > 0 || !!busy" @click="runCompare">
          Compare tables
        </button>
      </footer>
    </div>

    <!-- Step 3: Review -->
    <div v-else-if="step === 'review' && currentReport" class="stage" role="tabpanel" aria-label="Review differences">
      <div class="summary-strip" aria-label="Comparison summary">
        <div class="stat">
          <span class="hint">Matched</span>
          <strong class="num">{{ currentReport.summary.matched.toLocaleString() }}</strong>
        </div>
        <div class="stat">
          <span class="hint">Changed</span>
          <strong class="num">{{ currentReport.summary.changed.toLocaleString() }}</strong>
        </div>
        <div class="stat">
          <span class="hint">Left only</span>
          <strong class="num">{{ currentReport.summary.leftOnly.toLocaleString() }}</strong>
        </div>
        <div class="stat">
          <span class="hint">Right only</span>
          <strong class="num">{{ currentReport.summary.rightOnly.toLocaleString() }}</strong>
        </div>
        <div class="stat">
          <span class="hint">Ambiguous</span>
          <strong class="num">{{ currentReport.summary.ambiguousGroups.toLocaleString() }}</strong>
        </div>
        <div class="stat">
          <span class="hint">Invalid</span>
          <strong class="num">
            {{ (currentReport.summary.invalidLeftRows + currentReport.summary.invalidRightRows).toLocaleString() }}
          </strong>
        </div>
        <div class="stat">
          <span class="hint">Accounted</span>
          <strong class="num" :class="{ bad: !summaryBalanced }">
            {{ currentReport.summary.leftAccountedRows }}/{{ currentReport.summary.leftTotalRows }} ·
            {{ currentReport.summary.rightAccountedRows }}/{{ currentReport.summary.rightTotalRows }}
          </strong>
        </div>
      </div>

      <div v-if="currentReport.summary.currencyTotals.length" class="currency-strip" aria-label="Currency totals">
        <div v-for="tot in currentReport.summary.currencyTotals" :key="tot.currency" class="currency-chip">
          <strong>{{ tot.currency }}</strong>
          <span class="num">Left {{ tot.leftTotal }}</span>
          <span class="num">Right {{ tot.rightTotal }}</span>
          <span class="num">Diff {{ tot.difference }}</span>
        </div>
      </div>

      <div class="workspace-card">
        <div class="toolbar wrap">
          <div class="pill-group" role="group" aria-label="Filter by status">
            <button
              v-for="key in ['all', 'matched', 'changed', 'left-only', 'right-only', 'ambiguous', 'invalid'] as const"
              :key="key"
              type="button"
              class="btn quiet pill-btn"
              :aria-pressed="statusFilter === key"
              @click="statusFilter = key"
            >
              {{ statusLabels[key] }} ({{ statusCounts[key] }})
            </button>
          </div>

          <div class="row filter-right">
            <input
              v-model="searchQuery"
              type="search"
              class="input search-input"
              aria-label="Filter entries"
              placeholder="Search key, value, reason, or row"
            />
            <input
              v-model="decisionNote"
              type="text"
              class="input note-input"
              aria-label="Decision note"
              placeholder="Optional note"
            />
            <button
              type="button"
              class="btn"
              :disabled="!decisionStack || !canUndoDecision(decisionStack)"
              @click="undoLastDecision"
            >
              Undo
            </button>
            <button
              type="button"
              class="btn"
              :disabled="!decisionStack || !canRedoDecision(decisionStack)"
              @click="redoLastDecision"
            >
              Redo
            </button>
          </div>
        </div>

        <div
          ref="reviewScroller"
          class="entries-viewport scroll"
          tabindex="0"
          role="region"
          aria-label="Comparison entries"
          @scroll="onReviewScroll"
        >
          <p v-if="!filteredEntries.length" class="empty-note muted">No entries match the current filter.</p>
          <div v-else class="entries-canvas">
            <div v-if="reviewWindow.offsetY > 0" :style="{ height: `${reviewWindow.offsetY}px` }" aria-hidden="true"></div>
            <article v-for="entry in visibleEntries" :key="entry.id" class="entry-card">
              <div class="row between">
                <div class="row wrap">
                  <span class="badge" :class="`status-${entry.status}`">{{ statusLabels[entry.status] }}</span>
                  <strong>{{ entry.keyValues.join(' / ') || entry.id }}</strong>
                  <span class="hint">{{ formatRowLocations(entry.leftRows, entry.rightRows) }}</span>
                </div>
                <span v-if="entry.decision" class="badge resolved">
                  {{ formatDecisionAction(entry.decision.action) }}
                </span>
              </div>

              <p class="reason">{{ entry.reason }}</p>

              <div class="values-grid">
                <div>
                  <span class="hint">Left:</span>
                  <span class="selectable">{{ summarizeValues(entry.leftValues) }}</span>
                </div>
                <div>
                  <span class="hint">Right:</span>
                  <span class="selectable">{{ summarizeValues(entry.rightValues) }}</span>
                </div>
              </div>

              <ul v-if="entry.diffs.length" class="diff-list">
                <li v-for="(diff, idx) in entry.diffs" :key="idx">
                  <strong>{{ diff.leftColumn }}:</strong>
                  <span class="selectable">{{ diff.leftValue || '—' }}</span> →
                  <span class="selectable">{{ diff.rightValue || '—' }}</span>
                  <span v-if="diff.delta" class="hint num"> (delta {{ diff.delta }})</span>
                </li>
              </ul>

              <div class="row decision-bar">
                <button type="button" class="btn quiet" @click="applyManualDecision(entry.id, 'accept-left')">Accept left</button>
                <button type="button" class="btn quiet" @click="applyManualDecision(entry.id, 'accept-right')">
                  Accept right
                </button>
                <button type="button" class="btn quiet" @click="applyManualDecision(entry.id, 'mark-matched')">
                  Mark matched
                </button>
                <button type="button" class="btn quiet" @click="applyManualDecision(entry.id, 'ignore')">Ignore</button>
              </div>
            </article>
            <div v-if="reviewBottomSpacer > 0" :style="{ height: `${reviewBottomSpacer}px` }" aria-hidden="true"></div>
          </div>
        </div>
      </div>

      <footer class="footer-bar">
        <button type="button" class="btn" @click="goStep('match')">Back</button>
        <button type="button" class="btn primary" @click="goStep('save')">Save results</button>
      </footer>
    </div>

    <!-- Step 4: Save -->
    <div v-else-if="step === 'save' && currentReport" class="stage" role="tabpanel" aria-label="Save results">
      <div class="save-grid">
        <article class="card stack">
          <h2>Excel workbook (.xlsx)</h2>
          <p class="hint">Multi-sheet report with summary, matched rows, changes, and exceptions.</p>
          <button type="button" class="btn primary" :disabled="!!busy" @click="exportResult('xlsx')">Save Excel workbook</button>
        </article>

        <article class="card stack">
          <h2>CSV exceptions (.csv)</h2>
          <p class="hint">Changed, missing, ambiguous, and invalid rows with source row numbers.</p>
          <button type="button" class="btn" :disabled="!!busy" @click="exportResult('csv')">Save CSV exceptions</button>
        </article>

        <article class="card stack">
          <h2>Structured JSON report (.json)</h2>
          <p class="hint">Complete summary, entries, and review decisions for offline audits.</p>
          <button type="button" class="btn" :disabled="!!busy" @click="exportResult('json')">Save JSON report</button>
        </article>

        <article class="card stack">
          <h2>Reusable profile (.json)</h2>
          <p class="hint">Column mappings and rules to repeat this comparison later.</p>
          <button type="button" class="btn" :disabled="!!busy" @click="saveProfile">Save mapping profile</button>
        </article>
      </div>

      <footer class="footer-bar">
        <button type="button" class="btn" @click="goStep('review')">Back</button>
        <span class="hint">Exports contain only your table data and decisions.</span>
      </footer>
    </div>
  </section>
</template>

<style scoped>
.studio {
  height: 100%;
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  gap: 12px;
  padding: 16px 20px;
  min-height: 0;
}

.topbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.title-row {
  gap: 10px;
}

.steps {
  display: flex;
  gap: 4px;
  padding: 3px;
  border-radius: var(--r);
  background: var(--sunken);
}

.step-btn {
  min-height: 30px;
  padding: 0 12px;
  border-radius: 7px;
  font-weight: 550;
  color: var(--muted);
  white-space: nowrap;
}

.step-btn[aria-selected='true'] {
  background: var(--raised);
  color: var(--ink);
  box-shadow: var(--shadow-1);
}

.step-btn:disabled {
  opacity: 0.45;
}

.stage {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-height: 0;
}

.source-grid,
.save-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}

.card,
.workspace-card {
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  padding: 14px 16px;
}

.workspace-card {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.between {
  justify-content: space-between;
}

.wrap {
  flex-wrap: wrap;
}

.meta-strip {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  margin-top: 10px;
  font-size: 13px;
  color: var(--muted);
}

.badge,
.pill,
.type-pill {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 12px;
  font-weight: 550;
  background: var(--sunken);
  color: var(--ink);
}

.busy-pill,
.badge.resolved {
  background: var(--tint);
  color: var(--tint-ink);
}

.badge.warn,
.badge.status-ambiguous,
.badge.status-changed {
  background: var(--warn-tint);
  color: var(--warn);
}

.badge.status-matched {
  background: var(--tint);
  color: var(--tint-ink);
}

.badge.status-invalid {
  background: var(--danger-tint);
  color: var(--danger);
}

.toolbar {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.seg.compact {
  flex: none;
}

.import-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-left: auto;
}

.inline-field {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.compact-input {
  width: auto;
  min-height: 30px;
  padding: 4px 26px 4px 8px;
  font-size: 13px;
}

.warning-list,
.error-list {
  display: grid;
  gap: 4px;
  padding: 8px 12px;
  border-radius: var(--r);
  font-size: 13px;
}

.warning-list {
  background: var(--warn-tint);
  color: var(--warn);
}

.error-list {
  background: var(--danger-tint);
  color: var(--danger);
}

.grid-viewport,
.entries-viewport {
  flex: 1;
  min-height: 180px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--sunken);
}

.data-table,
.mapping-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 13px;
  background: var(--panel);
}

.data-table th,
.data-table td,
.mapping-table th,
.mapping-table td {
  padding: 6px 10px;
  border-bottom: 1px solid var(--line);
  border-right: 1px solid var(--line);
  text-align: left;
  white-space: nowrap;
}

.data-table thead th {
  position: sticky;
  top: 0;
  z-index: 1;
  background: var(--raised);
}

.data-row {
  height: 32px;
}

.spacer-row td {
  padding: 0;
  border: 0;
}

.row-num {
  width: 56px;
  text-align: right;
  color: var(--muted);
}

.col-head {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.type-pill {
  font-size: 11px;
  color: var(--muted);
}

.doubtful {
  background: var(--warn-tint);
}

.empty-note {
  padding: 24px;
  text-align: center;
}

.transform-pane {
  flex: 1;
  min-height: 180px;
  display: grid;
  gap: 12px;
  align-content: start;
}

.transform-form {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
  gap: 10px;
  align-items: end;
}

.transform-actions {
  grid-column: 1 / -1;
  flex-wrap: wrap;
}

.step-list {
  display: grid;
  gap: 6px;
}

.step-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 6px 10px;
  border-radius: var(--r);
  background: var(--sunken);
  font-size: 13px;
}

.center {
  text-align: center;
}

.advanced {
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--sunken);
  padding: 10px 12px;
}

.advanced summary {
  cursor: pointer;
  font-weight: 550;
}

.advanced-body {
  display: grid;
  gap: 12px;
  margin-top: 12px;
}

.rules-grid {
  display: flex;
  flex-wrap: wrap;
  gap: 14px;
}

.check-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
}

.inputs-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
  gap: 10px;
}

.profile-bar {
  padding-top: 8px;
  border-top: 1px solid var(--line);
}

.summary-strip {
  display: grid;
  grid-template-columns: repeat(7, minmax(0, 1fr));
  gap: 8px;
}

.stat {
  display: grid;
  gap: 2px;
  padding: 8px 10px;
  border-radius: var(--r);
  background: var(--panel);
  border: 1px solid var(--line);
}

.currency-strip {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.currency-chip {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  padding: 5px 10px;
  border-radius: var(--r);
  background: var(--panel);
  border: 1px solid var(--line);
  font-size: 13px;
}

.pill-group {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.pill-btn {
  min-height: 28px;
  padding: 0 10px;
  font-size: 12.5px;
}

.filter-right {
  margin-left: auto;
  flex-wrap: wrap;
}

.search-input {
  width: 210px;
  min-height: 30px;
}

.note-input {
  width: 150px;
  min-height: 30px;
}

.entries-canvas {
  display: grid;
  gap: 8px;
  padding: 8px;
}

.entry-card {
  display: grid;
  gap: 6px;
  padding: 10px 12px;
  border-radius: var(--r);
  background: var(--panel);
  border: 1px solid var(--line);
}

.reason {
  font-size: 13px;
}

.values-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
  font-size: 12.5px;
}

.diff-list {
  display: grid;
  gap: 2px;
  font-size: 12.5px;
  color: var(--muted);
}

.decision-bar {
  flex-wrap: wrap;
  padding-top: 4px;
  border-top: 1px solid var(--line);
}

.footer-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

@media (max-width: 1040px) {
  .studio {
    padding: 12px 14px;
  }
  .summary-strip {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }
  .values-grid {
    grid-template-columns: 1fr;
  }
}
</style>
