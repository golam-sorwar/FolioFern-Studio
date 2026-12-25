<script setup lang="ts">
/** Redesigned Diagnostics workspace consolidating Log Filter, .env Compare, HAR Inspector and JWT Decoder. */
import { computed, nextTick, onActivated, onDeactivated, onBeforeUnmount, reactive, ref, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import {
  encodings,
  firstPosition,
  afterSection,
  type LogPosition,
  type LogSection,
  type TextRead,
  type ReadEncoding,
} from '@/lib/devtools/files';
import AppIcon from '@/components/AppIcon.vue';
import ModeBar from './ModeBar.vue';
import { DIAGNOSTICS_MODES, type DiagnosticsMode } from '@/lib/devtools/navigation';
import {
  buildHarRows,
  compareEnvDetailed,
  compareHarEntries,
  exportKeysOnlyTemplate,
  exportMaskedEnvReport,
  filterAndSortHarRows,
  filterLogEntries,
  foldRepeatedEvents,
  inspectJwtDetailed,
  maskedMessage,
  maskWithCustomKeys,
  maskedEventJson,
  parseLogEntries,
  summarizeHar,
  type HarFilterState,
  type LogSeverity,
} from '@/lib/devtools/diagnostics';
import { UNVERIFIED_JWT_BADGE, copyToClipboard, formatJsonLocal, inspectHar, invokeDevTool } from '@/lib/devtools';
import { asError, call } from '@/lib/bridge';
import { bytes, explain } from '@/lib/format';

const props = defineProps<{
  activeMode: DiagnosticsMode;
}>();

const emit = defineEmits<{
  selectMode: [mode: DiagnosticsMode];
  dirty: [value: boolean];
  openTimestamp: [seconds: string];
}>();

const modeBar = ref<{ closeOverlays: () => boolean }>();
const status = ref('');
const saving = ref(false);
const settings = ref(false);

/* ─────────────────────────── Logs state ─────────────────────────── */
const logText = ref('');
const readEncoding = ref<ReadEncoding>('auto');
const logFile = ref<OpenedFile>();
const section = ref<LogSection>();
const positions = ref<LogPosition[]>([]);
const position = computed(() => positions.value.at(-1) ?? firstPosition());
const scanning = ref(false);
const progress = ref(0);
let scanId = 0;
function stopReading() {
  scanId++;
  if (scanning.value) status.value = 'Stopped. The current section is unchanged.';
  scanning.value = false;
}
function resetFile() {
  stopReading();
  section.value = undefined;
  positions.value = [];
  logFile.value = undefined;
}
const logSeverity = ref<'ALL' | LogSeverity>('ALL');
const logQuery = ref('');
const logCase = ref(false);
const logFold = ref(false);
const logRawView = ref(false);
const logSelectedId = ref<number | null>(null);
const logStart = ref(0);
const logPageSize = 200;
const logAfter = ref('');
const logBefore = ref('');
const includeUntimed = ref(true);
const customSecretKeysText = ref('');
const revealSecrets = ref(false);

const customSecretKeys = computed(() =>
  customSecretKeysText.value
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean),
);

const parsedLogs = computed(() => {
  const events = parseLogEntries(logText.value, customSecretKeys.value);
  for (const event of events) {
    event.lineStart += position.value.firstLine - 1;
    event.lineEnd += position.value.firstLine - 1;
  }
  return events;
});
const logFilters = computed(() => ({
  severity: logSeverity.value,
  query: logQuery.value,
  caseSensitive: logCase.value,
  includeUntimed: includeUntimed.value,
  fromMs: Date.parse(logAfter.value),
  toMs: Date.parse(logBefore.value),
}));
const filteredLogs = computed(() => filterLogEntries(parsedLogs.value, logFilters.value));
watch([logFilters, customSecretKeys, readEncoding, () => props.activeMode], stopReading, { flush: 'sync' });
onDeactivated(stopReading);
onBeforeUnmount(stopReading);
const foldedLogs = computed(() => foldRepeatedEvents(filteredLogs.value.matched));
const logCount = computed(() => (logFold.value ? foldedLogs.value.length : filteredLogs.value.matched.length));
watch([filteredLogs, logFold], () => {
  logStart.value = 0;
  logSelectedId.value = null;
});
watch(logStart, () => {
  logSelectedId.value = null;
});
const selectedLogEvent = computed(
  () =>
    filteredLogs.value.matched.find((e) => e.id === logSelectedId.value) ??
    (logFold.value ? foldedLogs.value[logStart.value]?.events[0] : filteredLogs.value.matched[logStart.value]) ??
    null,
);

/* ─────────────────────────── .env state ─────────────────────────── */
const leftEnv = ref('');
const rightEnv = ref('');
const envFilter = ref<'ALL' | 'changed' | 'added' | 'removed' | 'same'>('ALL');
const envTrim = ref(false);
const envPreserveOrder = ref(false);
const envResult = computed(() =>
  compareEnvDetailed(leftEnv.value, rightEnv.value, {
    trimValues: envTrim.value,
    preserveOrder: envPreserveOrder.value,
    customSecretKeys: customSecretKeys.value,
  }),
);
const visibleEnvRows = computed(() =>
  envFilter.value === 'ALL' ? envResult.value.rows : envResult.value.rows.filter((r) => r.status === envFilter.value),
);

function swapEnv() {
  const prev = leftEnv.value;
  leftEnv.value = rightEnv.value;
  rightEnv.value = prev;
  status.value = 'Swapped Baseline and Compare with.';
}

/* ─────────────────────────── HAR state ─────────────────────────── */
const harInput = ref('');
const harCompareInput = ref('');
const harRevealSecrets = ref(false);
const harRevealBodies = ref(false);
const harStart = ref(0);
const harPageSize = 100;
const harSelectedIdx = ref<number>(0);
const harDetailTab = ref<'overview' | 'headers' | 'query' | 'request' | 'response' | 'timing'>('overview');
const harShowCompare = ref(false);

const harFilter = reactive<HarFilterState>({
  query: '',
  method: 'ALL',
  statusFamily: 'ALL',
  host: 'ALL',
  sortBy: 'index',
  sortDir: 'asc',
});

watch(
  harInput,
  () => {
    harStart.value = 0;
    harSelectedIdx.value = 0;
    harRevealSecrets.value = false;
    harRevealBodies.value = false;
  },
  { flush: 'sync' },
);

watch(harFilter, () => {
  harStart.value = 0;
  harSelectedIdx.value = -1;
});
const harInspection = computed(() =>
  inspectHar(harInput.value, {
    revealSecrets: harRevealSecrets.value,
    revealBodies: harRevealBodies.value,
  }),
);
const harMaskedAll = computed(() => inspectHar(harInput.value, { revealSecrets: false, revealBodies: false }));
const harRows = computed(() => (harInspection.value.ok ? buildHarRows(harInspection.value.entries) : []));
const harHosts = computed(() => Array.from(new Set(harRows.value.map((r) => r.host))).sort());
const harMethods = computed(() => Array.from(new Set(harRows.value.map((r) => r.entry.method))).sort());
const harSummary = computed(() => summarizeHar(harRows.value));
const harFiltered = computed(() => filterAndSortHarRows(harRows.value, harFilter));
const harPageRows = computed(() => harFiltered.value.slice(harStart.value, harStart.value + harPageSize));
const harSelectedRow = computed(
  () => harPageRows.value.find((r) => r.index === harSelectedIdx.value) ?? harPageRows.value[0] ?? null,
);
const harCompareRows = computed(() => {
  if (!harShowCompare.value || !harCompareInput.value.trim()) return [];
  const other = inspectHar(harCompareInput.value, { revealSecrets: false, revealBodies: false });
  if (!other.ok || !harMaskedAll.value.ok) return [];
  return compareHarEntries(buildHarRows(harMaskedAll.value.entries), buildHarRows(other.entries));
});

/* ─────────────────────────── JWT state ─────────────────────────── */
const jwtInput = ref('');
const jwtShowToken = ref(false);
const jwtFreezeIso = ref('');
const now = ref(Date.now());
let timer: ReturnType<typeof setInterval> | undefined;
const mounted = ref(true);
function conceal() {
  jwtShowToken.value = false;
  revealSecrets.value = false;
  harRevealSecrets.value = false;
  harRevealBodies.value = false;
}
watch([leftEnv, rightEnv, logText, jwtInput], conceal);
onDeactivated(() => {
  mounted.value = false;
  conceal();
});
onActivated(() => {
  mounted.value = true;
});
watch(
  [mounted, () => props.activeMode, jwtFreezeIso],
  () => {
    clearInterval(timer);
    now.value = Date.now();
    if (mounted.value && props.activeMode === 'jwt' && !jwtFreezeIso.value.trim())
      timer = setInterval(() => (now.value = Date.now()), 1000);
  },
  { immediate: true },
);
onBeforeUnmount(() => clearInterval(timer));
const jwtRefMs = computed(() => {
  if (!jwtFreezeIso.value.trim()) return now.value;
  const parsed = Date.parse(jwtFreezeIso.value);
  return Number.isFinite(parsed) ? parsed : Date.now();
});
const timeError = computed(() => !!jwtFreezeIso.value.trim() && !Number.isFinite(Date.parse(jwtFreezeIso.value)));
const jwtResult = computed(() => inspectJwtDetailed(jwtInput.value, jwtRefMs.value));

// Always reset sensitive reveals whenever switching modes.
watch(
  () => props.activeMode,
  () => {
    conceal();
    settings.value = false;
    status.value = '';
  },
);

const dirty = computed(() =>
  Boolean(logText.value || leftEnv.value || rightEnv.value || harInput.value || harCompareInput.value || jwtInput.value),
);
watch(dirty, (v) => emit('dirty', v), { immediate: true });

/* ─────────────────────────── Previews & safe masked exports ─────────────────────────── */
const previewText = computed(() => {
  if (props.activeMode === 'logs') {
    return filteredLogs.value.matched
      .flatMap((ev) => ev.rawLines.map((l) => maskWithCustomKeys(l, customSecretKeys.value, revealSecrets.value)))
      .join('\n');
  }
  if (props.activeMode === 'env-compare') {
    if (!envResult.value.rows.length) return 'No .env keys parsed.';
    return exportMaskedEnvReport(visibleEnvRows.value);
  }
  if (props.activeMode === 'har') {
    if (!harInspection.value.ok) return '';
    return JSON.stringify(
      harPageRows.value.map((row) => row.entry),
      null,
      2,
    );
  }
  const j = jwtResult.value;
  if (!j.valid || !j.headerJson || !j.payloadJson) return '';
  const head = `"warning":${JSON.stringify(j.warning)},"verified":false,"algorithm":${JSON.stringify(j.algorithm)}`;
  return formatJsonLocal(`{${head},"header":${j.headerJson},"payload":${j.payloadJson}}`).output;
});

/** Ordinary Copy and Save exports stay MASKED by default even after temporary reveal. */
function safeExportText(): string {
  if (props.activeMode === 'logs') {
    return filteredLogs.value.matched
      .flatMap((ev) => ev.rawLines.map((l) => maskWithCustomKeys(l, customSecretKeys.value, false)))
      .join('\n');
  }
  if (props.activeMode === 'env-compare') {
    return exportMaskedEnvReport(envResult.value.rows);
  }
  if (props.activeMode === 'har') {
    return harMaskedAll.value.ok ? JSON.stringify(harMaskedAll.value.entries, null, 2) : '';
  }
  return previewText.value;
}

async function copyOutput() {
  const out = safeExportText();
  if (!out) return;
  const res = await copyToClipboard(out, true);
  status.value = res.ok
    ? props.activeMode === 'jwt'
      ? 'Copied unverified claims to clipboard.'
      : 'Copied masked report to clipboard.'
    : (res.reason ?? 'Could not copy.');
}

async function copyEnvTemplate() {
  const out = exportKeysOnlyTemplate(envResult.value.rows);
  const res = await copyToClipboard(out, true);
  status.value = res.ok ? 'Copied keys-only template.' : (res.reason ?? 'Could not copy.');
}

async function copySelectedLogJson() {
  if (!selectedLogEvent.value) return;
  const res = await copyToClipboard(maskedEventJson(selectedLogEvent.value, customSecretKeys.value), true);
  status.value = res.ok ? 'Copied masked event JSON.' : (res.reason ?? 'Could not copy.');
}

async function saveOutput() {
  const content = safeExportText();
  if (!content || saving.value) return;
  saving.value = true;
  try {
    const mode = props.activeMode;
    const handles = [...sourceHandles];
    const grant = await call('pickSave', { name: mode === 'jwt' ? 'unverified-claims.json' : `diagnostics-${mode}-masked.txt` });
    if (!grant) {
      status.value = 'Save cancelled.';
      return;
    }
    await invokeDevTool('devtools.save', { tool: mode, content }, handles, grant.grant);
    status.value = 'Saved output locally.';
  } catch (e) {
    status.value = explain(asError(e)).title;
  } finally {
    saving.value = false;
  }
}

const sourceHandles = new Set<string>();
async function readSection(f: OpenedFile, pos: LogPosition, encoding: ReadEncoding) {
  return invokeDevTool<LogSection>('devtools.logPage', { offset: pos.offset, encoding }, [f.handle]);
}
function showSection(f: OpenedFile, data: LogSection, history: LogPosition[]) {
  sourceHandles.add(f.handle);
  conceal();
  logFile.value = f;
  positions.value = history;
  section.value = data;
  logText.value = data.text;
  status.value = 'Opened ' + f.name + ' · ' + encodings[data.encoding] + '.';
}
async function scan(action: 'previous' | 'next' | 'find' | 'report' | 'first') {
  const f = logFile.value,
    current = section.value;
  if (!f || !current || scanning.value || saving.value) return;
  const id = ++scanId;
  const history = action === 'report' || action === 'first' ? [] : positions.value.slice();
  if (action === 'previous') history.pop();
  let at =
    action === 'previous'
      ? (history.pop() ?? firstPosition())
      : history.length
        ? afterSection(position.value, current)
        : firstPosition();
  const parts: string[] = [];
  let size = 0,
    count = 0;
  scanning.value = true;
  progress.value = at.offset;
  status.value = '';
  try {
    while (id === scanId) {
      const data = await readSection(f, at, current.encoding);
      if (id !== scanId) return;
      if (data.total !== current.total) {
        status.value = 'The file changed while reading. Reopen it to retry.';
        return;
      }
      if (data.next <= at.offset && data.next < data.total) {
        status.value = 'Could not advance in this file. Reopen it to retry.';
        return;
      }
      progress.value = data.next;
      if (action !== 'report') history.push(at);
      if (action === 'next' || action === 'previous' || action === 'first') {
        showSection(f, data, history);
        return;
      }
      const matched = filterLogEntries(parseLogEntries(data.text, customSecretKeys.value), logFilters.value).matched;
      if (action === 'find' && matched.length) {
        showSection(f, data, history);
        return;
      }
      if (action === 'report' && matched.length) {
        const part = matched
          .flatMap((ev) => ev.rawLines.map((line) => maskWithCustomKeys(line, customSecretKeys.value, false)))
          .join('\n');
        size += new TextEncoder().encode(part).length + (parts.length ? 1 : 0);
        if (size > 8 * 1024 * 1024) {
          status.value = 'Report exceeds 8 MiB. Narrow the filter or save a section.';
          return;
        }
        count += matched.length;
        parts.push(part);
      }
      if (data.next >= data.total) break;
      at = afterSection(at, data);
    }
    if (id !== scanId) return;
    if (action === 'find') {
      status.value = 'No matching events in later sections.';
      return;
    }
    if (!parts.length) {
      status.value = 'No matches in this file.';
      return;
    }
    scanning.value = false;
    saving.value = true;
    const grant = await call('pickSave', { name: f.name.replace(/\.[^.]+$/, '') + '-filtered.txt' });
    if (id !== scanId) return;
    if (!grant) {
      status.value = 'Save cancelled.';
      return;
    }
    await invokeDevTool('devtools.save', { tool: 'logs', content: parts.join('\n') }, [f.handle], grant.grant);
    if (id === scanId) status.value = 'Saved ' + count + ' masked events from the whole file.';
  } catch (e) {
    if (id === scanId) status.value = explain(asError(e)).title + ' Reopen the file to retry.';
  } finally {
    if (id === scanId) scanning.value = false;
    if (action === 'report') saving.value = false;
  }
}
async function openFileIntoCurrent() {
  const mode = props.activeMode;
  const source = mode === 'logs' ? logText : mode === 'env-compare' ? leftEnv : mode === 'har' ? harInput : jwtInput;
  const before = source.value;
  stopReading();
  const id = scanId;
  try {
    const files = await call('pickFiles', { many: false, kinds: ['file'], any: true });
    const f = files[0];
    if (!f || id !== scanId) return;
    if (mode === 'logs') {
      scanning.value = true;
      progress.value = 0;
      const data = await readSection(f, firstPosition(), readEncoding.value);
      if (id === scanId && mounted.value && source.value === before) showSection(f, data, [firstPosition()]);
      return;
    }
    const data = await invokeDevTool<TextRead>('devtools.open', { encoding: readEncoding.value }, [f.handle]);
    if (id !== scanId) return;
    if (!mounted.value || mode !== props.activeMode || source.value !== before) {
      status.value = 'The input changed. Open the file again.';
      return;
    }
    sourceHandles.add(f.handle);
    conceal();
    source.value = data.text;
    status.value = `Opened ${f.name} · ${encodings[data.encoding]}.`;
  } catch (e) {
    if (id === scanId) status.value = explain(asError(e)).title;
  } finally {
    if (id === scanId) scanning.value = false;
  }
}

function loadExample() {
  if (props.activeMode === 'logs') {
    resetFile();
    logText.value =
      '2026-01-15T10:20:01Z INFO Server started on port 8080\n' +
      '2026-01-15T10:20:05Z WARN Cache miss for key user_42\n' +
      '2026-01-15T10:20:10Z ERROR Payment failed token=sk_test_example_123456\n' +
      '    at chargeOrder (orders.ts:42:11)\n' +
      '    at handleRequest (server.ts:99:7)\n' +
      '2026-01-15T10:20:10Z ERROR Payment failed token=sk_test_example_123456';
    status.value = 'Loaded synthetic log sample.';
  } else if (props.activeMode === 'env-compare') {
    leftEnv.value =
      'APP_ENV=staging\nPORT=3000\nAPI_SECRET=staging_secret_value_111\nDATABASE_URL=postgres://user:pass@localhost/app';
    rightEnv.value =
      'APP_ENV=production\nPORT=4000\nAPI_SECRET=prod_secret_value_999\nDATABASE_URL=postgres://user:pass@localhost/app\nFEATURE_OFFLINE=true';
    revealSecrets.value = false;
    status.value = 'Loaded synthetic .env comparison.';
  } else if (props.activeMode === 'har') {
    harInput.value = JSON.stringify(
      {
        log: {
          version: '1.2',
          entries: [
            {
              time: 42,
              request: {
                method: 'GET',
                url: 'https://api.example.test/v1/health',
                headers: [{ name: 'Accept', value: 'application/json' }],
              },
              response: {
                status: 200,
                headers: [
                  { name: 'Content-Type', value: 'application/json' },
                  { name: 'Content-Length', value: '15' },
                ],
                content: { text: '{"status":"ok"}' },
              },
            },
            {
              time: 318,
              request: {
                method: 'POST',
                url: 'https://api.example.test/v1/orders?api_key=sk_test_example_9988',
                headers: [
                  { name: 'Authorization', value: 'Bearer synthetic.token.sig' },
                  { name: 'Cookie', value: 'session_id=sess_example_123' },
                ],
                postData: { text: '{"orderId":1042,"secret":"private"}' },
              },
              response: {
                status: 502,
                headers: [
                  { name: 'Content-Type', value: 'application/json' },
                  { name: 'Content-Length', value: '48' },
                ],
                content: { text: '{"error":"upstream timeout"}' },
              },
            },
          ],
        },
      },
      null,
      2,
    );
    harRevealSecrets.value = false;
    harRevealBodies.value = false;
    status.value = 'Loaded synthetic HAR recording.';
  } else {
    jwtInput.value =
      'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCIsImtpZCI6ImRlbW8tMSJ9.' +
      'eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS50ZXN0Iiwic3ViIjoidXNlcl80MiIsImF1ZCI6WyJhcGkiLCJ3ZWIiXSwiaWF0IjoxNzM1Njg5NjAwLCJleHAiOjE3OTg3NjE2MDB9.' +
      'synthetic_signature_not_checked';
    status.value = 'Loaded synthetic unverified JWT.';
  }
}

function clear() {
  conceal();
  harRevealSecrets.value = false;
  harRevealBodies.value = false;
  status.value = '';
  if (props.activeMode === 'logs') {
    resetFile();
    logText.value = '';
    logQuery.value = '';
    logSeverity.value = 'ALL';
    logCase.value = false;
    logAfter.value = '';
    logBefore.value = '';
    includeUntimed.value = true;
  } else if (props.activeMode === 'env-compare') {
    leftEnv.value = '';
    rightEnv.value = '';
  } else if (props.activeMode === 'har') {
    harInput.value = '';
    harCompareInput.value = '';
  } else {
    jwtInput.value = '';
    jwtFreezeIso.value = '';
  }
}

function onKeydown(event: KeyboardEvent) {
  if (event.isComposing) return;
  if (event.key === 'Escape') {
    if (modeBar.value?.closeOverlays()) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (settings.value) {
      event.preventDefault();
      event.stopPropagation();
      settings.value = false;
    }
  }
}

function formatEpoch(sec: number | null): string {
  if (sec === null) return 'Not supplied';
  const d = new Date(sec * 1000);
  return `${sec} · ${d.toISOString()}`;
}

const headingTitle = computed(() =>
  props.activeMode === 'logs' || props.activeMode === 'env-compare' ? 'Logs & .env Compare' : 'HAR & JWT Inspector',
);
const headingSubtitle = computed(() =>
  props.activeMode === 'logs' || props.activeMode === 'env-compare'
    ? 'Investigate logs and compare settings with secrets masked by default'
    : 'Inspect local traffic captures and decode JWT claims without verification',
);

function selectMode(mode: DiagnosticsMode) {
  emit('selectMode', mode);
  void nextTick(() => {
    document.querySelector<HTMLButtonElement>(`[data-mode-id="${mode}"]`)?.focus();
  });
}

defineExpose({
  revealSecrets,
  harRevealSecrets,
  harRevealBodies,
  loadExample,
  clear,
  copyOutput,
  saveOutput,
});
</script>

<template>
  <section class="dt-ws" :aria-label="headingTitle" @keydown="onKeydown">
    <div class="dt-bar dt-head fit-560">
      <span class="dt-emblem"
        ><AppIcon :name="activeMode === 'logs' || activeMode === 'env-compare' ? 'doc' : 'shield'" :size="20"
      /></span>
      <div class="dt-name">
        <h2 id="devtool-title">{{ headingTitle }}</h2>
        <p>{{ headingSubtitle }}</p>
      </div>
      <select
        class="dt-select file-encoding"
        v-model="readEncoding"
        aria-label="Open file encoding"
        title="Encoding for the next file you open"
      >
        <option value="auto">Auto · Unicode</option>
        <option v-for="(label, id) in encodings" :key="id" :value="id">{{ label }}</option>
      </select>
      <button type="button" class="dt-btn" aria-label="Open" title="Open" @click="openFileIntoCurrent">
        <AppIcon name="open" :size="15" /><span class="bar-word">Open</span>
      </button>
      <button
        type="button"
        class="dt-btn"
        aria-label="Load example"
        title="Load example"
        data-testid="load-example-btn"
        @click="loadExample"
      >
        <AppIcon name="doc" :size="15" /><span class="bar-word">Load example</span>
      </button>
      <button type="button" class="dt-btn" aria-label="Clear" title="Clear" @click="clear">
        <AppIcon name="trash" :size="15" /><span class="bar-word">Clear</span>
      </button>
      <slot name="size" />
    </div>

    <div class="dt-deck">
      <ModeBar ref="modeBar" :modes="DIAGNOSTICS_MODES" :active="activeMode" label="Diagnostics modes" @select="selectMode" />

      <div class="dt-bar dt-actions">
        <!-- Logs actions -->
        <template v-if="activeMode === 'logs'">
          <select id="u05-level" v-model="logSeverity" class="dt-select" aria-label="Level filter">
            <option value="ALL">All levels</option>
            <option value="ERROR">ERROR</option>
            <option value="WARN">WARN</option>
            <option value="INFO">INFO</option>
            <option value="DEBUG">DEBUG</option>
            <option value="UNKNOWN">Unknown</option>
          </select>
          <input v-model="logQuery" class="dt-input" type="search" placeholder="Filter text…" aria-label="Filter logs" />
          <label class="dt-label"><input v-model="logFold" class="dt-check" type="checkbox" /><span>Fold repeats</span></label>
          <label class="dt-label"><input v-model="logRawView" class="dt-check" type="checkbox" /><span>Raw lines</span></label>
          <label class="dt-label">
            <input v-model="revealSecrets" class="dt-check" type="checkbox" data-testid="env-reveal-checkbox" />
            <span>Reveal locally</span>
          </label>
        </template>

        <!-- .env actions -->
        <template v-else-if="activeMode === 'env-compare'">
          <div class="dt-seg" role="group" aria-label="Filter status">
            <button
              v-for="st in ['ALL', 'changed', 'added', 'removed', 'same'] as const"
              :key="st"
              type="button"
              class="dt-btn"
              :aria-pressed="envFilter === st"
              @click="envFilter = st"
            >
              {{ st === 'ALL' ? 'All' : st[0]!.toUpperCase() + st.slice(1) }}
            </button>
          </div>
          <button type="button" class="dt-btn framed" @click="swapEnv">Swap</button>
          <button type="button" class="dt-btn framed" :disabled="!envResult.rows.length" @click="copyEnvTemplate">
            Keys template
          </button>
          <label class="dt-label">
            <input v-model="revealSecrets" class="dt-check" type="checkbox" data-testid="env-reveal-checkbox" />
            <span>Reveal locally</span>
          </label>
        </template>

        <!-- HAR actions -->
        <template v-else-if="activeMode === 'har'">
          <input
            v-model="harFilter.query"
            class="dt-input"
            type="search"
            placeholder="Find requests…"
            aria-label="Find requests"
          />
          <select v-model="harFilter.statusFamily" class="dt-select" aria-label="Status filter">
            <option value="ALL">All status</option>
            <option value="2xx">2xx</option>
            <option value="3xx">3xx</option>
            <option value="4xx">4xx</option>
            <option value="5xx">5xx</option>
            <option value="failed">Failed</option>
          </select>
          <select v-model="harFilter.method" class="dt-select" aria-label="Method filter">
            <option value="ALL">All methods</option>
            <option v-for="m in harMethods" :key="m" :value="m">{{ m }}</option>
          </select>
          <select v-model="harFilter.host" class="dt-select" aria-label="Host filter">
            <option value="ALL">All hosts</option>
            <option v-for="h in harHosts" :key="h" :value="h">{{ h }}</option>
          </select>
          <label class="dt-label"><input v-model="harShowCompare" class="dt-check" type="checkbox" /><span>Compare</span></label>
          <label class="dt-label">
            <input v-model="harRevealSecrets" class="dt-check" type="checkbox" data-testid="har-reveal-secrets" />
            <span>Reveal secrets</span>
          </label>
          <label class="dt-label">
            <input v-model="harRevealBodies" class="dt-check" type="checkbox" data-testid="har-reveal-bodies" />
            <span>Reveal bodies</span>
          </label>
        </template>

        <!-- JWT actions -->
        <template v-else>
          <span class="dt-chip invalid" data-testid="jwt-unverified-badge">{{ UNVERIFIED_JWT_BADGE }}</span>
          <label class="dt-label"><input v-model="jwtShowToken" class="dt-check" type="checkbox" /><span>Show token</span></label>
          <input
            v-model="jwtFreezeIso"
            class="dt-input wide-in"
            type="text"
            placeholder="Freeze clock (ISO)"
            aria-label="Freeze reference clock"
          />
        </template>

        <span class="dt-grow" />
        <button v-if="activeMode !== 'jwt'" type="button" class="dt-btn" :aria-pressed="settings" @click="settings = !settings">
          <AppIcon name="sliders" :size="15" />Options
        </button>
      </div>

      <div v-if="settings" class="dt-bar dt-options">
        <label v-if="activeMode === 'logs' || activeMode === 'env-compare'" class="dt-label">
          <span>Custom secret keys</span>
          <input v-model="customSecretKeysText" class="dt-input wide-in" type="text" placeholder="X_CUSTOM_TOKEN, MY_KEY" />
        </label>
        <template v-if="activeMode === 'env-compare'">
          <label class="dt-label"><input v-model="envTrim" class="dt-check" type="checkbox" /><span>Trim values</span></label>
          <label class="dt-label"
            ><input v-model="envPreserveOrder" class="dt-check" type="checkbox" /><span>Preserve order</span></label
          >
        </template>
        <template v-if="activeMode === 'har'">
          <label class="dt-label"
            >Sort by<select v-model="harFilter.sortBy" class="dt-select">
              <option value="index">Recording order</option>
              <option value="status">Status</option>
              <option value="duration">Duration</option>
              <option value="size">Size</option>
            </select></label
          >
          <select aria-label="Sort direction" class="dt-select" v-model="harFilter.sortDir">
            <option value="asc">Ascending</option>
            <option value="desc">Descending</option>
          </select>
        </template>
        <template v-if="activeMode === 'logs'">
          <label class="dt-label"><input type="checkbox" v-model="logCase" />Match case</label>
          <label class="dt-label">From<input class="dt-input" type="datetime-local" v-model="logAfter" /></label>
          <label class="dt-label">Until<input class="dt-input" type="datetime-local" v-model="logBefore" /></label>
          <label class="dt-label"><input type="checkbox" v-model="includeUntimed" /> Include untimed events</label>
        </template>
        <span class="dt-option-note">Copy and Save always write masked reports, even while local reveal is enabled.</span>
      </div>
    </div>

    <!-- Privacy banner -->
    <div
      v-if="activeMode === 'logs' || activeMode === 'env-compare'"
      class="dt-bar dt-alert-bar warning"
      data-testid="env-privacy-badge"
    >
      <AppIcon name="shield" :size="16" />
      <span>{{
        revealSecrets
          ? 'Secrets revealed locally on screen only — Copy and Save stay masked.'
          : 'Secrets masked by default. Review exports before sharing.'
      }}</span>
    </div>
    <div v-else-if="activeMode === 'har'" class="dt-bar dt-alert-bar warning" data-testid="har-privacy-badge">
      <AppIcon name="shield" :size="16" />
      <span>Copy and Save include all entries with secrets and bodies masked.</span>
    </div>

    <!-- Body: Log Filter -->
    <div v-if="activeMode === 'logs'" class="dt-panes diag-grid">
      <div class="dt-pane">
        <div class="dt-bar dt-title"><AppIcon name="doc" :size="16" /><strong>Log input &amp; events</strong></div>
        <div v-if="logFile && section" class="file-section">
          <div class="dt-hint selectable" data-testid="log-position">
            {{ logFile.name }} · {{ encodings[section.encoding] }} · Line {{ position.firstLine }} · {{ bytes(section.next) }} of
            {{ bytes(section.total) }}
          </div>
          <progress aria-label="File position" :max="section.total || 1" :value="scanning ? progress : section.next" />
          <div v-if="!scanning && (section.next < section.total || position.offset)" class="file-nav">
            <button type="button" class="dt-btn framed" :disabled="!position.offset || saving" @click="scan('first')">
              First
            </button>
            <button type="button" class="dt-btn framed" :disabled="!position.offset || saving" @click="scan('previous')">
              Previous section
            </button>
            <button type="button" class="dt-btn framed" :disabled="section.next >= section.total || saving" @click="scan('next')">
              Next section
            </button>
            <button type="button" class="dt-btn framed" :disabled="section.next >= section.total || saving" @click="scan('find')">
              Find next match
            </button>
          </div>
        </div>
        <div v-if="scanning" class="dt-bar">
          <span role="status">Reading {{ bytes(progress) }}…</span
          ><button type="button" class="dt-btn framed" @click="stopReading">Stop</button>
        </div>
        <div class="diag-split">
          <textarea
            id="u05-logs"
            :readonly="!!logFile"
            v-model="logText"
            class="dt-textarea bordered mono selectable log-box"
            placeholder="Paste lines or open a log. Clear a file to paste a new excerpt."
            aria-label="Log lines"
          />
          <div v-if="logCount > logPageSize" class="dt-bar">
            <button class="dt-btn" :disabled="!logStart" @click="logStart -= logPageSize">Previous</button>
            <span>{{ logStart + 1 }}–{{ Math.min(logStart + logPageSize, logCount) }} of {{ logCount }}</span>
            <button class="dt-btn" :disabled="logStart + logPageSize >= logCount" @click="logStart += logPageSize">Next</button>
          </div>
          <div class="event-list" :key="logStart">
            <template v-if="!logFold">
              <button
                v-for="ev in filteredLogs.matched.slice(logStart, logStart + logPageSize)"
                :key="ev.id"
                type="button"
                class="event-row"
                :class="{ active: selectedLogEvent?.id === ev.id }"
                @click="logSelectedId = ev.id"
              >
                <span class="dt-chip" :class="ev.severity === 'ERROR' ? 'invalid' : ev.severity === 'WARN' ? 'warn' : ''">
                  {{ ev.severity }}
                </span>
                <span class="ev-line">L{{ ev.lineStart }}</span>
                <span class="ev-msg">{{ maskedMessage(ev, customSecretKeys, revealSecrets) }}</span>
              </button>
            </template>
            <template v-else>
              <div v-for="g in foldedLogs.slice(logStart, logStart + logPageSize)" :key="g.key" class="event-row">
                <span class="dt-chip warn">×{{ g.count }}</span>
                <span class="ev-msg">{{ maskedMessage(g.events[0]!, customSecretKeys, revealSecrets) }}</span>
              </div>
            </template>
          </div>
        </div>
      </div>
      <div class="dt-divider" aria-hidden="true" />
      <div class="dt-pane">
        <div class="dt-bar dt-title">
          <AppIcon name="info" :size="16" /><strong>Filtered events</strong>
          <span class="dt-grow" />
          <button type="button" class="dt-btn" :disabled="!selectedLogEvent" @click="copySelectedLogJson">
            Copy masked JSON
          </button>
          <button type="button" class="dt-btn accent" :disabled="!previewText" data-testid="copy-output-btn" @click="copyOutput">
            {{ logFile ? 'Copy section' : 'Copy' }}
          </button>
          <button
            type="button"
            class="dt-btn"
            :disabled="!previewText || saving"
            data-testid="save-output-btn"
            @click="saveOutput"
          >
            {{ logFile ? 'Save section…' : 'Save…' }}
          </button>
          <button v-if="logFile" type="button" class="dt-btn framed" :disabled="scanning || saving" @click="scan('report')">
            Save all matches…
          </button>
        </div>
        <div v-if="selectedLogEvent && !logRawView" class="ev-detail">
          <div class="dt-hint">
            Lines {{ selectedLogEvent.lineStart }}–{{ selectedLogEvent.lineEnd }}
            <template v-if="selectedLogEvent.timestamp"> · {{ selectedLogEvent.timestamp }}</template>
            <template v-if="selectedLogEvent.truncatedStack"> · Stack truncated at 200 frames</template>
          </div>
          <button
            v-if="selectedLogEvent.timestampMs !== null"
            type="button"
            class="dt-btn framed"
            @click="emit('openTimestamp', String(Math.floor(selectedLogEvent.timestampMs! / 1000)))"
          >
            Open time in Unix Time
          </button>
        </div>
        <pre class="dt-textarea selectable result-pre" data-testid="preview-output">{{
          previewText || 'Paste logs or load an example to filter events.'
        }}</pre>
      </div>
    </div>

    <!-- Body: .env Compare -->
    <div v-else-if="activeMode === 'env-compare'" class="env-layout">
      <div class="env-inputs">
        <div class="dt-pane">
          <div class="dt-bar dt-title"><AppIcon name="edit-text" :size="16" /><strong>Baseline</strong></div>
          <textarea
            id="u05-left"
            v-model="leftEnv"
            class="dt-textarea mono selectable"
            placeholder="KEY=value"
            aria-label="Baseline .env"
          />
        </div>
        <div class="dt-pane">
          <div class="dt-bar dt-title"><AppIcon name="compare" :size="16" /><strong>Compare with</strong></div>
          <textarea
            id="u05-right"
            v-model="rightEnv"
            class="dt-textarea mono selectable"
            placeholder="KEY=value"
            aria-label="Compare with .env"
          />
        </div>
      </div>
      <div v-if="envResult.baselineWarnings.length || envResult.compareWarnings.length" class="dt-bar dt-alert-bar warning">
        <AppIcon name="warning" :size="15" />
        <span>{{
          [
            ...envResult.baselineWarnings.map((w) => 'Baseline: ' + w.message),
            ...envResult.compareWarnings.map((w) => 'Compare: ' + w.message),
          ]
            .slice(0, 3)
            .join(' · ')
        }}</span>
      </div>
      <div class="dt-pane env-table-pane">
        <div class="dt-bar dt-title">
          <strong
            >Comparison ({{ envResult.counts.changed }} changed · {{ envResult.counts.added }} added ·
            {{ envResult.counts.removed }} removed · {{ envResult.counts.same }} same)</strong
          >
          <span class="dt-grow" />
          <button
            type="button"
            class="dt-btn accent"
            :disabled="!envResult.rows.length"
            data-testid="copy-output-btn"
            @click="copyOutput"
          >
            Copy masked
          </button>
          <button
            type="button"
            class="dt-btn"
            :disabled="!envResult.rows.length || saving"
            data-testid="save-output-btn"
            @click="saveOutput"
          >
            Save…
          </button>
        </div>
        <div class="table-scroll">
          <table class="diag-table">
            <thead>
              <tr>
                <th>Key</th>
                <th>Baseline</th>
                <th>Compare with</th>
                <th>Status</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in visibleEnvRows" :key="row.key">
                <td class="mono">{{ row.key }} <span v-if="row.isSecret" class="dt-chip warn">secret</span></td>
                <td class="mono">
                  {{ row.baselinePresent ? (revealSecrets ? row.baselineRaw : row.baselineMasked) : '(missing)' }}
                </td>
                <td class="mono">
                  {{ row.comparePresent ? (revealSecrets ? row.compareRaw : row.compareMasked) : '(missing)' }}
                </td>
                <td>
                  <span
                    class="dt-chip"
                    :class="
                      row.status === 'changed'
                        ? 'warn'
                        : row.status === 'added'
                          ? 'valid'
                          : row.status === 'removed'
                            ? 'invalid'
                            : ''
                    "
                    >{{ row.status }}</span
                  >
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <pre class="sr" data-testid="preview-output">{{ previewText }}</pre>
      </div>
    </div>

    <!-- Body: HAR Inspector -->
    <div v-else-if="activeMode === 'har'" class="env-layout">
      <div class="har-top">
        <div class="dt-pane har-input-pane">
          <div class="dt-bar dt-title"><strong>Local HAR JSON</strong></div>
          <textarea
            id="u06-har"
            v-model="harInput"
            class="dt-textarea mono selectable"
            placeholder='{"log":{"entries":[]}}'
            aria-label="Local HAR JSON"
          />
        </div>
        <div v-if="harShowCompare" class="dt-pane har-input-pane">
          <div class="dt-bar dt-title"><strong>Compare recording (baseline)</strong></div>
          <textarea
            v-model="harCompareInput"
            class="dt-textarea mono selectable"
            placeholder='{"log":{"entries":[]}}'
            aria-label="Baseline HAR JSON"
          />
        </div>
      </div>

      <p v-if="harInspection.ok" class="dt-hint" data-testid="har-mask-summary">
        Processed {{ harInspection.entries.length }} entries and {{ harInspection.headerCount }} headers. Masked
        {{ harInspection.maskedHeaderCount }} headers, {{ harInspection.maskedQueryCount }} URL values and
        {{ harInspection.maskedBodyCount }} bodies. · Matching {{ harFiltered.length }} · Failed {{ harSummary.failed }} · Known
        {{ bytes(harSummary.knownBytes) }} · Slowest {{ harSummary.slowestMs }} ms
      </p>
      <p v-else-if="harInput.trim()" class="dt-alert-bar danger" role="alert">{{ harInspection.error }}</p>

      <div class="dt-panes diag-grid">
        <div class="dt-pane">
          <div class="dt-bar dt-title">
            <strong>{{ harShowCompare ? 'HAR comparison' : 'Requests' }}</strong>
            <span class="dt-grow" />
            <template v-if="harFiltered.length > harPageSize">
              <button type="button" class="dt-btn" :disabled="!harStart" @click="harStart -= harPageSize">Previous</button>
              <span class="dt-hint">{{ harStart + 1 }}–{{ Math.min(harStart + harPageSize, harFiltered.length) }}</span>
              <button
                type="button"
                class="dt-btn"
                :disabled="harStart + harPageSize >= harFiltered.length"
                @click="harStart += harPageSize"
              >
                Next
              </button>
            </template>
          </div>
          <div class="table-scroll">
            <table v-if="!harShowCompare" class="diag-table">
              <thead>
                <tr>
                  <th>Method</th>
                  <th>Host</th>
                  <th>Path</th>
                  <th>Status</th>
                  <th>Duration</th>
                </tr>
              </thead>
              <tbody>
                <tr
                  tabindex="0"
                  @keydown.enter="harSelectedIdx = r.index"
                  @keydown.space.prevent="harSelectedIdx = r.index"
                  v-for="r in harPageRows"
                  :key="r.index"
                  class="click-row"
                  :class="{ selected: harSelectedRow?.index === r.index }"
                  @click="harSelectedIdx = r.index"
                >
                  <td class="mono">{{ r.entry.method }}</td>
                  <td class="mono">{{ r.host }}</td>
                  <td class="mono path-cell">{{ r.path }}</td>
                  <td>
                    <span class="dt-chip" :class="r.entry.status >= 400 ? 'invalid' : 'valid'">{{ r.entry.status }}</span>
                  </td>
                  <td class="mono">
                    {{ r.entry.timeMs === null ? 'Unknown' : r.entry.timeMs + ' ms' }}
                    <span v-if="r.entry.timeMs !== null" class="wf-bar" aria-hidden="true">
                      <span
                        :style="{
                          width: Math.max(4, Math.round((r.entry.timeMs / Math.max(1, harSummary.slowestMs)) * 100)) + '%',
                        }"
                      />
                    </span>
                  </td>
                </tr>
              </tbody>
            </table>
            <table v-else class="diag-table">
              <thead>
                <tr>
                  <th>Request</th>
                  <th>Status</th>
                  <th>Δ Duration</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="item in harCompareRows" :key="item.key">
                  <td class="mono">{{ item.key }}</td>
                  <td>{{ item.baselineStatus ?? '—' }} → {{ item.compareStatus ?? '—' }}</td>
                  <td class="mono">
                    {{
                      item.durationDeltaMs !== null ? `${item.durationDeltaMs >= 0 ? '+' : ''}${item.durationDeltaMs} ms` : '—'
                    }}
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>
        <div class="dt-divider" aria-hidden="true" />
        <div class="dt-pane">
          <div class="dt-bar dt-title">
            <div class="dt-seg">
              <button
                v-for="t in ['overview', 'headers', 'query', 'request', 'response', 'timing'] as const"
                :key="t"
                type="button"
                class="dt-btn"
                :aria-pressed="harDetailTab === t"
                @click="harDetailTab = t"
              >
                {{ t[0]!.toUpperCase() + t.slice(1) }}
              </button>
            </div>
            <span class="dt-grow" />
            <button
              type="button"
              class="dt-btn accent"
              :disabled="!harMaskedAll.ok"
              data-testid="copy-output-btn"
              @click="copyOutput"
            >
              Copy
            </button>
            <button
              type="button"
              class="dt-btn"
              :disabled="!harMaskedAll.ok || saving"
              data-testid="save-output-btn"
              @click="saveOutput"
            >
              Save…
            </button>
          </div>
          <div v-if="harSelectedRow" class="detail-body">
            <template v-if="harDetailTab === 'overview'">
              <p class="mono">{{ harSelectedRow.entry.method }} {{ harSelectedRow.entry.url }}</p>
              <p>
                Status: {{ harSelectedRow.entry.status }} · Duration:
                {{ harSelectedRow.entry.timeMs === null ? 'Unknown' : harSelectedRow.entry.timeMs + ' ms' }} · Type:
                {{ harSelectedRow.contentType || 'Unknown' }}
              </p>
            </template>
            <template v-else-if="harDetailTab === 'headers'">
              <strong>Request headers</strong>
              <p v-for="(h, i) in harSelectedRow.entry.requestHeaders" :key="'rq' + i" class="mono">
                {{ h.name }}: {{ h.value }}
              </p>
              <strong>Response headers</strong>
              <p v-for="(h, i) in harSelectedRow.entry.responseHeaders" :key="'rs' + i" class="mono">
                {{ h.name }}: {{ h.value }}
              </p>
            </template>
            <template v-else-if="harDetailTab === 'query'">
              <pre class="mono">{{
                harSelectedRow.entry.url.split('#')[0]?.split('?').slice(1).join('?').split('&').join('\n') ||
                'No query parameters recorded.'
              }}</pre>
            </template>
            <template v-else-if="harDetailTab === 'request'">
              <pre class="mono">{{ harSelectedRow.entry.requestBody ?? 'No request body recorded.' }}</pre>
            </template>
            <template v-else-if="harDetailTab === 'response'">
              <pre class="mono">{{ harSelectedRow.entry.responseBody ?? 'No response body recorded.' }}</pre>
            </template>
            <template v-else>
              <p>Duration {{ harSelectedRow.entry.timeMs === null ? 'unknown' : harSelectedRow.entry.timeMs + ' ms' }}</p>
              <p v-for="(ms, key) in harSelectedRow.entry.timings" :key="key">{{ key }} · {{ ms }} ms</p>
              <p v-if="!Object.keys(harSelectedRow.entry.timings ?? {}).length">No timing details recorded.</p>
            </template>
          </div>
          <pre class="sr" data-testid="preview-output">{{ previewText }}</pre>
        </div>
      </div>
    </div>

    <!-- Body: JWT Decoder -->
    <div v-else class="dt-panes diag-grid">
      <div class="dt-pane">
        <div class="dt-bar dt-title"><AppIcon name="lock" :size="16" /><strong>JWT token (never sent anywhere)</strong></div>
        <div class="util-form">
          <textarea
            id="u06-jwt"
            v-model="jwtInput"
            class="dt-textarea bordered mono selectable"
            :class="{ concealed: !jwtShowToken && jwtInput }"
            placeholder="eyJhbGci..."
            aria-label="JWT token"
          />
          <p v-if="timeError" role="alert">Enter a valid reference time or clear it to use the current time.</p>
          <div v-if="jwtResult.valid" class="jwt-summary">
            <div>
              <strong>Algorithm:</strong> <code>{{ jwtResult.algorithm ?? 'Not stated' }}</code>
            </div>
            <div>
              <strong>Key ID:</strong> <code>{{ jwtResult.keyId ?? 'Not stated' }}</code>
            </div>
            <div>
              <strong>Issuer:</strong> <code>{{ jwtResult.issuer ?? 'Not stated' }}</code>
            </div>
            <div>
              <strong>Subject:</strong> <code>{{ jwtResult.subject ?? 'Not stated' }}</code>
            </div>
            <div>
              <strong>Audience:</strong>
              <code>{{ jwtResult.audience.length ? jwtResult.audience.join(', ') : 'Not stated' }}</code>
            </div>
            <div class="dt-chip warn">{{ jwtResult.timingStatus }}</div>
            <div>
              <strong>Issued (iat):</strong> <code>{{ formatEpoch(jwtResult.iat) }}</code>
            </div>
            <div>
              <strong>Not before (nbf):</strong> <code>{{ formatEpoch(jwtResult.nbf) }}</code>
            </div>
            <div>
              <strong>Expires (exp):</strong> <code>{{ formatEpoch(jwtResult.exp) }}</code>
              <button
                v-if="jwtResult.exp !== null"
                type="button"
                class="dt-btn framed"
                @click="emit('openTimestamp', String(jwtResult.exp))"
              >
                Open timestamp
              </button>
            </div>
          </div>
          <p v-else-if="jwtInput.trim()" class="dt-alert-bar danger" role="alert">{{ jwtResult.error }}</p>
        </div>
      </div>
      <div class="dt-divider" aria-hidden="true" />
      <div class="dt-pane">
        <div class="dt-bar dt-title">
          <AppIcon name="warning" :size="16" /><strong>Decoded claims (unverified)</strong>
          <span class="dt-grow" />
          <button type="button" class="dt-btn accent" :disabled="!previewText" data-testid="copy-output-btn" @click="copyOutput">
            Copy claims
          </button>
          <button
            type="button"
            class="dt-btn"
            :disabled="!previewText || saving"
            data-testid="save-output-btn"
            @click="saveOutput"
          >
            Save…
          </button>
        </div>
        <pre class="dt-textarea selectable result-pre" data-testid="preview-output">{{
          previewText || 'Paste a JWT or load the synthetic example.'
        }}</pre>
      </div>
    </div>

    <footer class="dt-bar dt-status" role="status" aria-live="polite" data-testid="devtools-status">
      <span v-if="status">{{ status }}</span>
      <span v-else-if="activeMode === 'jwt'" class="dt-chip invalid">{{ UNVERIFIED_JWT_BADGE }}</span>
      <span v-else class="dt-chip valid">Local only</span>
      <span class="dt-grow" />
      <span v-if="activeMode === 'logs'">{{ filteredLogs.matched.length }} events{{ logFile ? ' in section' : '' }}</span>
      <span v-else-if="activeMode === 'env-compare'">{{ envResult.rows.length }} keys</span>
      <span v-else-if="activeMode === 'har'">{{ harFiltered.length }} matching requests</span>
    </footer>
  </section>
</template>

<style scoped src="./workspace.css"></style>
<style scoped>
.file-section {
  padding: 6px 10px;
  border-bottom: 1px solid var(--line);
  overflow-wrap: anywhere;
}
.file-section progress {
  width: 100%;
  height: 6px;
  accent-color: var(--action);
}
.file-nav {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}
.file-encoding {
  width: 126px !important;
}
.wide-in {
  width: 200px !important;
}
.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}
.diag-split {
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
  flex: 1;
  min-height: 0;
}
.log-box {
  height: 120px;
  flex: none;
}
.event-list {
  min-height: 100px;
  flex: 1;
  overflow: auto;
  display: grid;
  gap: 4px;
  align-content: start;
}
.event-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 8px;
  border-radius: 7px;
  border: 1px solid var(--line);
  background: var(--sunken);
  text-align: left;
  cursor: pointer;
}
.event-row.active {
  border-color: var(--action);
  background: var(--tint);
}
.ev-line {
  font-size: 11px;
  color: var(--muted);
  flex: none;
}
.ev-msg {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
}
.ev-detail {
  padding: 8px 12px;
  border-bottom: 1px solid var(--line);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.env-layout {
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
  flex: 1;
  min-height: 0;
}
.env-inputs,
.har-top {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
  gap: 10px;
  flex: none;
  height: 140px;
}
.har-input-pane {
  height: 100%;
}
.env-table-pane {
  flex: 1;
  min-height: 160px;
}
.table-scroll {
  flex: 1;
  overflow: auto;
}
.diag-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}
.diag-table th,
.diag-table td {
  padding: 6px 10px;
  border-bottom: 1px solid var(--line);
  text-align: left;
  vertical-align: top;
}
.diag-table th {
  color: var(--muted);
  font-weight: 600;
  position: sticky;
  top: 0;
  background: var(--panel);
}
.click-row {
  cursor: pointer;
}
.click-row.selected {
  background: var(--tint);
}
.path-cell {
  max-width: 240px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wf-bar {
  display: inline-block;
  width: 56px;
  height: 6px;
  background: var(--sunken);
  border-radius: 99px;
  margin-left: 6px;
  vertical-align: middle;
  overflow: hidden;
}
.wf-bar span {
  display: block;
  height: 100%;
  background: var(--action);
}
.detail-body {
  padding: 10px 12px;
  overflow: auto;
  flex: 1;
  font-size: 12px;
}
.detail-body pre {
  white-space: pre-wrap;
  word-break: break-word;
}
.util-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  flex: 1;
  min-height: 0;
  overflow: auto;
}
.concealed {
  filter: blur(4px);
}
.concealed:focus {
  filter: none;
}
.jwt-summary {
  display: grid;
  gap: 6px;
  font-size: 12px;
  padding: 10px;
  border-radius: 8px;
  border: 1px solid var(--line);
  background: var(--sunken);
}
.bordered {
  border: 1px solid var(--line) !important;
  border-radius: 8px !important;
  background: var(--sunken) !important;
}
.result-pre {
  white-space: pre-wrap;
  word-break: break-word;
}
</style>
