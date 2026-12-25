<script setup lang="ts">
/** Redesigned Text & Utilities workspace for Regex, UUID v4/v7, Timestamp (with TZ/DST/batch) and Cron builder. */
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModeBar from './ModeBar.vue';
import { TEXT_UTILITIES_MODES, type TextUtilitiesMode } from '@/lib/devtools/navigation';
import {
  COMMON_TIMEZONES,
  builderStateToCron,
  computeCronNextRuns,
  convertTimestamp,
  convertTimestampBatch,
  cronToBuilderState,
  formatUuidList,
  generateUuidBatch,
  validateUuidBits,
  type TimestampInputKind,
  type UuidVersion,
} from '@/lib/devtools/utilities';
import { copyToClipboard, invokeDevTool } from '@/lib/devtools';
import { REGEX_TEXT_LIMIT, lookRegex, type RegexResult } from '@/lib/regex';
import { asError, call } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { useVisible } from '@/lib/shortcuts';

const props = defineProps<{
  activeMode: 'regex' | 'uuid' | 'timestamp' | 'cron';
}>();

const emit = defineEmits<{
  selectMode: [mode: TextUtilitiesMode];
  dirty: [value: boolean];
}>();

const modeBar = ref<{ closeOverlays: () => boolean }>();
const visible = useVisible();
const status = ref('');
const saving = ref(false);
const settings = ref(false);
const split = ref(48);
const panesEl = ref<HTMLElement>();

/* ─────────────────────────── Regex state ─────────────────────────── */
const regexPattern = ref('');
const regexFlags = ref('g');
const regexText = ref('');
const regexReplace = ref('');
const regexResult = ref<RegexResult | null>(null);
const regexSearching = ref(false);
const selectedMatch = ref(0);
let stopRegex = () => {};

watch(
  [regexPattern, regexText, regexFlags, regexReplace],
  () => {
    stopRegex();
    regexResult.value = null;
    selectedMatch.value = 0;
    regexSearching.value = Boolean(regexPattern.value);
    if (!regexPattern.value) return;
    const job = lookRegex(regexPattern.value, regexText.value, regexFlags.value, 2000, regexReplace.value);
    stopRegex = job.stop;
    void job.answer.then((found) => {
      regexResult.value = found;
      regexSearching.value = false;
    });
  },
  { flush: 'sync' },
);

const regexSegments = computed(() => {
  const res = regexResult.value;
  const text = regexText.value;
  if (!res || !res.ok || !res.matches.length || text.length > 20_000) return [];
  const segs: { text: string; hit: boolean; active: boolean }[] = [];
  let pos = 0;
  for (let i = 0; i < res.matches.length; i += 1) {
    const m = res.matches[i]!;
    if (m.index < pos) continue;
    if (m.index > pos) segs.push({ text: text.slice(pos, m.index), hit: false, active: false });
    const end = m.index + m.match.length;
    segs.push({ text: m.match, hit: true, active: i === selectedMatch.value });
    pos = end;
  }
  if (pos < text.length) segs.push({ text: text.slice(pos), hit: false, active: false });
  return segs;
});

const regexReplacePreview = computed(() => regexResult.value?.replacement ?? '');

function applyRegexReplace() {
  if (!regexReplacePreview.value) return;
  regexText.value = regexReplacePreview.value;
  status.value = 'Applied replacement preview to test text.';
}

/* ─────────────────────────── UUID state ─────────────────────────── */
const uuidVersion = ref<UuidVersion>('v4');
const uuidCount = ref(5);
const uuidUppercase = ref(false);
const uuidHyphens = ref(true);
const uuidFormat = ref<'text' | 'csv' | 'json'>('text');
const uuidBatch = ref<string[]>([]);
const uuidError = ref('');

function createUuidBatch() {
  const res = generateUuidBatch(uuidVersion.value, Number(uuidCount.value));
  if (!res.ok) {
    uuidError.value = res.error;
    return;
  }
  uuidError.value = '';
  uuidBatch.value = res.ids;
  status.value = `Generated ${res.ids.length} UUID ${uuidVersion.value} identifier${res.ids.length === 1 ? '' : 's'}.`;
}

const uuidFormatted = computed(() =>
  formatUuidList(uuidBatch.value, {
    uppercase: uuidUppercase.value,
    hyphens: uuidHyphens.value,
    format: uuidFormat.value,
  }),
);

async function copySingleUuid(id: string) {
  const out = formatUuidList([id], { uppercase: uuidUppercase.value, hyphens: uuidHyphens.value, format: 'text' });
  const res = await copyToClipboard(out, true);
  status.value = res.ok ? 'Copied identifier.' : (res.reason ?? 'Could not copy.');
}

/* ─────────────────────────── Timestamp state ─────────────────────────── */
const tsInput = ref('1735689600');
const tsUnit = ref<TimestampInputKind>('auto');
const previousTime = ref<{ input: string; unit: TimestampInputKind; batch: boolean }>();
function inspectSeconds(seconds: string) {
  previousTime.value ??= { input: tsInput.value, unit: tsUnit.value, batch: tsBatchMode.value };
  tsInput.value = seconds;
  tsUnit.value = 'seconds';
  tsBatchMode.value = false;
  status.value = 'Opened a timestamp in seconds.';
}
function restoreTime() {
  const previous = previousTime.value;
  if (!previous) return;
  tsInput.value = previous.input;
  tsUnit.value = previous.unit;
  tsBatchMode.value = previous.batch;
  previousTime.value = undefined;
  status.value = 'Restored the previous time input.';
}
const tsZone = ref('UTC');
const tsBatchMode = ref(false);
const tsTicking = ref(false);
const tsNow = ref(Date.now());
let tickTimer: ReturnType<typeof setInterval> | null = null;

function syncTimer() {
  if (tickTimer) {
    clearInterval(tickTimer);
    tickTimer = null;
  }
  if (tsTicking.value && visible.value && props.activeMode === 'timestamp') {
    tsNow.value = Date.now();
    tickTimer = setInterval(() => {
      tsNow.value = Date.now();
    }, 1000);
  }
}

watch([tsTicking, visible, () => props.activeMode], syncTimer);
onBeforeUnmount(() => {
  stopRegex();
  if (tickTimer) clearInterval(tickTimer);
});

function setNow() {
  const now = Date.now();
  tsNow.value = now;
  tsUnit.value = 'seconds';
  tsInput.value = String(Math.floor(now / 1000));
}

const tsConverted = computed(() => (tsInput.value.trim() ? convertTimestamp(tsInput.value, tsUnit.value, tsZone.value) : null));
const tsBatchResult = computed(() =>
  tsBatchMode.value && tsInput.value.trim() ? convertTimestampBatch(tsInput.value, tsUnit.value, tsZone.value) : null,
);

/* ─────────────────────────── Cron state ─────────────────────────── */
const cronExpr = ref('');
const cronZone = ref('UTC');
const cronRef = ref('');
const cronCount = ref(5);
const cronBuilder = reactive({
  minute: '0',
  hour: '9',
  dayOfMonth: '*',
  month: '*',
  dayOfWeek: '1-5',
});
const cronBuilderEditable = computed(() => cronToBuilderState(cronExpr.value) !== null);

watch(
  cronExpr,
  (val) => {
    const parsed = cronToBuilderState(val);
    if (parsed) Object.assign(cronBuilder, parsed);
  },
  { immediate: true },
);

function applyBuilder() {
  cronExpr.value = builderStateToCron(cronBuilder);
}

const cronExamples = [
  { label: 'Weekdays 09:00', expr: '0 9 * * 1-5' },
  { label: 'Every 15 min', expr: '*/15 * * * *' },
  { label: 'Daily midnight', expr: '0 0 * * *' },
  { label: 'First of month', expr: '30 8 1 * *' },
];

const cronFromMs = computed(() => {
  if (!cronRef.value.trim()) return Date.now();
  const parsed = Date.parse(cronRef.value);
  return Number.isFinite(parsed) ? parsed : Date.now();
});

const cronRuns = computed(() =>
  cronExpr.value.trim() ? computeCronNextRuns(cronExpr.value, cronFromMs.value, cronZone.value, cronCount.value) : null,
);

/* ─────────────────────────── Shared preview & actions ─────────────────────────── */
const dirty = computed(() =>
  Boolean(
    regexPattern.value ||
    regexText.value ||
    regexReplace.value ||
    uuidBatch.value.length ||
    previousTime.value ||
    (tsInput.value && tsInput.value !== '1735689600') ||
    cronExpr.value ||
    cronRef.value,
  ),
);
watch(dirty, (val) => emit('dirty', val), { immediate: true });

const errorText = computed(() => {
  if (props.activeMode === 'regex') return regexResult.value && !regexResult.value.ok ? (regexResult.value.error ?? '') : '';
  if (props.activeMode === 'uuid') return uuidError.value;
  if (props.activeMode === 'timestamp') {
    if (tsBatchMode.value) return '';
    return tsConverted.value && !tsConverted.value.ok ? tsConverted.value.error : '';
  }
  return cronRuns.value && !cronRuns.value.ok ? cronRuns.value.error : '';
});

const previewText = computed(() => {
  if (props.activeMode === 'regex') {
    const res = regexResult.value;
    if (!res) return regexPattern.value ? '' : 'No matches.';
    if (!res.ok) return '';
    const lines = res.matches.map(
      (m, idx) => `#${idx + 1} @${m.index}: ${m.match}${m.groups.length ? `  groups=[${m.groups.join(', ')}]` : ''}`,
    );
    if (!lines.length) lines.push('No matches.');
    if (res.truncated) lines.push('... more matches are not listed');
    if (res.cut) lines.push(`Only the first ${REGEX_TEXT_LIMIT.toLocaleString('en-US')} characters were searched.`);
    return lines.join('\n');
  }
  if (props.activeMode === 'uuid') return uuidFormatted.value;
  if (props.activeMode === 'timestamp') {
    if (!tsInput.value.trim()) return '';
    if (tsBatchMode.value && tsBatchResult.value) {
      return tsBatchResult.value.rows
        .map((r) => `Row ${r.row}: ${r.ok ? `${r.utcIso}  (${r.zoneFormatted})` : `Error — ${r.error}`}`)
        .join('\n');
    }
    const c = tsConverted.value;
    if (!c || !c.ok) return '';
    const lines = [
      `Read as: ${c.usedKind}`,
      `UTC: ${c.utcIso}`,
      `${tsZone.value}: ${c.zoneFormatted}`,
      `Local: ${c.localFormatted}`,
      `Seconds: ${c.unixSeconds}`,
      `Milliseconds: ${c.unixMilliseconds}`,
    ];
    if (c.candidates?.length) {
      lines.push(`Candidates: ${c.candidates.map((x) => `${x.offsetLabel} (${x.utcIso})`).join(', ')}`);
    }
    return lines.join('\n');
  }
  if (!cronExpr.value.trim()) return '';
  const r = cronRuns.value;
  if (!r || !r.ok) return '';
  const fields = cronExpr.value.trim().split(/\s+/);
  const header = `Minute: ${fields[0]} | Hour: ${fields[1]} | Day of month: ${fields[2]} | Month: ${fields[3]} | Day of week: ${fields[4]}`;
  const runs = r.runs.map((run, i) => `${i + 1}. ${run.formatted} (${run.utcIso})`);
  return [header, '', `Next ${r.runs.length} occurrences (${cronZone.value}):`, ...runs].join('\n');
});

function loadExample() {
  if (props.activeMode === 'regex') {
    regexPattern.value = 'order-(\\d+)';
    regexFlags.value = 'g';
    regexText.value = 'order-42 paid\norder-73 pending\norder-108 shipped';
    status.value = 'Loaded example: sample order numbers.';
  } else if (props.activeMode === 'uuid') {
    uuidVersion.value = 'v4';
    uuidCount.value = 5;
    createUuidBatch();
  } else if (props.activeMode === 'timestamp') {
    tsBatchMode.value = false;
    tsUnit.value = 'seconds';
    tsZone.value = 'UTC';
    tsInput.value = '1735689600';
    status.value = 'Loaded example: 2025-01-01 00:00:00 UTC.';
  } else {
    cronExpr.value = '0 9 * * 1-5';
    cronZone.value = 'America/New_York';
    status.value = 'Loaded example: weekdays at 09:00.';
  }
}

function clear() {
  status.value = '';
  switch (props.activeMode) {
    case 'regex':
      regexPattern.value = '';
      regexText.value = '';
      regexReplace.value = '';
      regexFlags.value = 'g';
      break;
    case 'uuid':
      uuidBatch.value = [];
      uuidError.value = '';
      break;
    case 'timestamp':
      tsInput.value = '';
      tsUnit.value = 'auto';
      tsTicking.value = false;
      break;
    case 'cron':
      cronExpr.value = '';
      cronRef.value = '';
      break;
  }
}

async function copyOutput() {
  if (!previewText.value) return;
  const res = await copyToClipboard(previewText.value, true);
  status.value = res.ok ? 'Copied output to clipboard.' : (res.reason ?? 'Could not copy.');
}

async function saveOutput() {
  if (!previewText.value || saving.value) return;
  saving.value = true;
  try {
    const ext = props.activeMode === 'uuid' && uuidFormat.value !== 'text' ? uuidFormat.value : 'txt';
    const grant = await call('pickSave', { name: `utilities-${props.activeMode}.${ext}` });
    if (!grant) {
      status.value = 'Save cancelled.';
      return;
    }
    await invokeDevTool('devtools.save', { tool: 'utilities', content: previewText.value }, [], grant.grant);
    status.value = 'Saved output locally.';
  } catch (e) {
    status.value = explain(asError(e)).title;
  } finally {
    saving.value = false;
  }
}

function onDividerDrag(event: PointerEvent) {
  const el = panesEl.value;
  if (!el) return;
  const bounds = el.getBoundingClientRect();
  if (!bounds.width) return;
  split.value = Math.max(26, Math.min(74, ((event.clientX - bounds.left) / bounds.width) * 100));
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
  } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
    event.preventDefault();
    void saveOutput();
  }
}

defineExpose({
  loadExample,
  clear,
  copyOutput,
  saveOutput,
  createUuidBatch,
  regexPattern,
  regexText,
  tsInput,
  inspectSeconds,
  cronExpr,
});
</script>

<template>
  <section class="dt-ws" aria-label="Dev Utilities" @keydown="onKeydown">
    <div class="dt-bar dt-head fit-560">
      <span class="dt-emblem"><AppIcon name="sliders" :size="20" /></span>
      <div class="dt-name">
        <h2 id="devtool-title">Dev Utilities</h2>
        <p>Regex, UUID v4/v7, timestamps and cron previews</p>
      </div>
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
      <ModeBar
        ref="modeBar"
        :modes="TEXT_UTILITIES_MODES"
        :active="activeMode"
        label="Text and utility modes"
        @select="emit('selectMode', $event)"
      />

      <div class="dt-bar dt-actions">
        <template v-if="activeMode === 'regex'">
          <span class="dt-encoding-chip">Bounded worker · 2 s timeout</span>
          <span class="dt-encoding-chip">Max 512 pattern · 200 matches</span>
        </template>
        <template v-else-if="activeMode === 'uuid'">
          <div class="dt-seg" role="group" aria-label="UUID version">
            <button type="button" class="dt-btn" :aria-pressed="uuidVersion === 'v4'" @click="uuidVersion = 'v4'">v4</button>
            <button type="button" class="dt-btn" :aria-pressed="uuidVersion === 'v7'" @click="uuidVersion = 'v7'">v7</button>
          </div>
          <label class="dt-label">
            <span>Count</span>
            <input v-model.number="uuidCount" class="dt-input num-sm" type="number" min="1" max="500" aria-label="UUID count" />
          </label>
          <button type="button" class="dt-btn accent" data-testid="uuid-generate-btn" @click="createUuidBatch">Generate</button>
          <label class="dt-label"><input v-model="uuidUppercase" class="dt-check" type="checkbox" /><span>Uppercase</span></label>
          <label class="dt-label"><input v-model="uuidHyphens" class="dt-check" type="checkbox" /><span>Hyphens</span></label>
        </template>
        <template v-else-if="activeMode === 'timestamp'">
          <select id="u04-unit" v-model="tsUnit" class="dt-select" aria-label="Unit">
            <option value="auto">Automatic</option>
            <option value="seconds">Seconds</option>
            <option value="milliseconds">Milliseconds</option>
            <option value="iso">ISO 8601</option>
            <option value="local">Local date/time</option>
          </select>
          <select v-model="tsZone" class="dt-select" aria-label="Timezone" data-testid="ts-zone-select">
            <option v-for="z in COMMON_TIMEZONES" :key="z" :value="z">{{ z }}</option>
          </select>
          <button type="button" class="dt-btn" @click="setNow">Now</button>
          <label class="dt-label"><input v-model="tsBatchMode" class="dt-check" type="checkbox" /><span>Batch</span></label>
          <label class="dt-label"><input v-model="tsTicking" class="dt-check" type="checkbox" /><span>Clock</span></label>
        </template>
        <template v-else>
          <select v-model="cronZone" class="dt-select" aria-label="Cron timezone">
            <option v-for="z in COMMON_TIMEZONES" :key="z" :value="z">{{ z }}</option>
          </select>
          <button v-for="ex in cronExamples" :key="ex.expr" type="button" class="dt-btn framed" @click="cronExpr = ex.expr">
            {{ ex.label }}
          </button>
        </template>

        <span class="dt-grow" />
        <button
          v-if="activeMode === 'uuid' || activeMode === 'cron'"
          type="button"
          class="dt-btn"
          :aria-pressed="settings"
          @click="settings = !settings"
        >
          <AppIcon name="sliders" :size="15" />Options
        </button>
      </div>

      <div v-if="settings && activeMode === 'uuid'" class="dt-bar dt-options">
        <label class="dt-label">
          <span>Export format</span>
          <select v-model="uuidFormat" class="dt-select" aria-label="Export format">
            <option value="text">Plain text</option>
            <option value="csv">CSV</option>
            <option value="json">JSON array</option>
          </select>
        </label>
        <span class="dt-option-note"
          >UUID v7 embeds a millisecond timestamp prefix. Formatting keeps generated IDs unchanged.</span
        >
      </div>

      <div v-if="settings && activeMode === 'cron'" class="dt-bar dt-options">
        <label class="dt-label">
          <span>Reference time (ISO)</span>
          <input v-model="cronRef" class="dt-input ref-input" type="text" placeholder="Now (UTC)" />
        </label>
        <label class="dt-label">
          <span>Occurrences</span>
          <input v-model.number="cronCount" class="dt-input num-sm" type="number" min="1" max="20" />
        </label>
        <span class="dt-option-note">Preview only — QuireHut never schedules background jobs.</span>
      </div>
    </div>

    <div v-if="errorText" class="dt-bar dt-alert-bar danger" role="alert">
      <AppIcon name="warning" :size="16" />
      <span>{{ errorText }}</span>
    </div>

    <div
      v-if="activeMode === 'timestamp' && tsConverted && tsConverted.ok && tsConverted.warnings.length && !tsBatchMode"
      class="dt-bar dt-alert-bar warning"
    >
      <AppIcon name="info" :size="16" />
      <span>{{ tsConverted.warnings.join(' · ') }}</span>
    </div>

    <div ref="panesEl" class="dt-panes" :style="{ '--split': split + '%' }">
      <!-- Left pane -->
      <div class="dt-pane">
        <div class="dt-bar dt-title">
          <AppIcon name="edit-text" :size="16" />
          <strong>{{
            activeMode === 'regex'
              ? 'Pattern & test text'
              : activeMode === 'uuid'
                ? 'Generated identifiers'
                : activeMode === 'timestamp'
                  ? 'Input time'
                  : 'Cron expression'
          }}</strong>
        </div>

        <div v-if="activeMode === 'regex'" class="util-form">
          <div class="util-row">
            <label class="util-field grow-field">
              <span>Pattern (bounded)</span>
              <input
                id="u04-pattern"
                v-model="regexPattern"
                class="dt-input full-input mono"
                type="text"
                placeholder="order-(\d+)"
              />
            </label>
            <label class="util-field flags-w">
              <span>Flags</span>
              <input id="u04-flags" v-model="regexFlags" class="dt-input full-input mono" type="text" />
            </label>
          </div>
          <label class="util-field">
            <span>Replacement preview (optional)</span>
            <div class="util-row">
              <input v-model="regexReplace" class="dt-input full-input mono" type="text" placeholder="id:$1" />
              <button type="button" class="dt-btn" :disabled="!regexReplacePreview" @click="applyRegexReplace">Apply</button>
            </div>
          </label>
          <label class="util-field fill-field">
            <span>Test text</span>
            <textarea
              id="u04-input"
              v-model="regexText"
              class="dt-textarea bordered mono selectable"
              placeholder="Paste sample text to search…"
            />
          </label>
          <div v-if="regexSegments.length" class="match-highlight selectable" aria-label="Highlighted matches">
            <span v-for="(seg, idx) in regexSegments" :key="idx" :class="seg.hit ? (seg.active ? 'hit-active' : 'hit') : ''">{{
              seg.text
            }}</span>
          </div>
        </div>

        <div v-else-if="activeMode === 'uuid'" class="util-form scroll-body">
          <p class="dt-hint">
            Click <strong>Generate</strong> to create a new batch. Changing case or hyphens keeps the same IDs.
          </p>
          <div v-if="uuidBatch.length" class="uuid-list">
            <div v-for="(id, i) in uuidBatch" :key="i" class="uuid-row">
              <span class="uuid-index">{{ i + 1 }}</span>
              <code class="mono selectable">{{
                formatUuidList([id], { uppercase: uuidUppercase, hyphens: uuidHyphens, format: 'text' })
              }}</code>
              <span class="dt-chip" :class="validateUuidBits(id).valid ? 'valid' : 'invalid'">
                v{{ validateUuidBits(id).version }}
              </span>
              <button type="button" class="dt-btn" @click="copySingleUuid(id)">Copy</button>
            </div>
          </div>
          <div v-else class="dt-blank">
            <b>No IDs generated yet</b>
            <span>Choose v4 (random) or v7 (time-ordered) and click Generate.</span>
          </div>
        </div>

        <div v-else-if="activeMode === 'timestamp'" class="util-form">
          <label class="util-field" :class="{ 'fill-field': tsBatchMode }">
            <span>{{
              tsBatchMode ? 'One timestamp per line (up to 500 rows)' : 'Unix timestamp, ISO 8601, or YYYY-MM-DD HH:mm'
            }}</span>
            <textarea
              v-if="tsBatchMode"
              id="u04-ts"
              v-model="tsInput"
              class="dt-textarea bordered mono selectable"
              placeholder="1735689600&#10;1735689600000&#10;2025-01-01T00:00:00Z"
            />
            <input v-else id="u04-ts" v-model="tsInput" class="dt-input full-input mono" type="text" placeholder="1735689600" />
          </label>
          <button v-if="previousTime" class="dt-btn framed" type="button" data-testid="restore-time" @click="restoreTime">
            Restore previous input
          </button>
          <div v-if="tsTicking" class="dt-hint mono">Current UTC: {{ new Date(tsNow).toISOString() }}</div>
          <p class="dt-option-note">
            Switching units interprets the same text explicitly. DST fall-back times show both offsets; skipped spring-forward
            times report an error.
          </p>
        </div>

        <div v-else class="util-form">
          <label class="util-field">
            <span>5-field cron expression</span>
            <input id="u04-cron" v-model="cronExpr" class="dt-input full-input mono" type="text" placeholder="0 9 * * 1-5" />
          </label>
          <div v-if="cronBuilderEditable" class="cron-grid">
            <label class="util-field"
              ><span>Minute</span><input v-model="cronBuilder.minute" class="dt-input full-input mono" @change="applyBuilder"
            /></label>
            <label class="util-field"
              ><span>Hour</span><input v-model="cronBuilder.hour" class="dt-input full-input mono" @change="applyBuilder"
            /></label>
            <label class="util-field"
              ><span>Day (month)</span
              ><input v-model="cronBuilder.dayOfMonth" class="dt-input full-input mono" @change="applyBuilder"
            /></label>
            <label class="util-field"
              ><span>Month</span><input v-model="cronBuilder.month" class="dt-input full-input mono" @change="applyBuilder"
            /></label>
            <label class="util-field"
              ><span>Day (week)</span
              ><input v-model="cronBuilder.dayOfWeek" class="dt-input full-input mono" @change="applyBuilder"
            /></label>
          </div>
          <p v-else class="dt-option-note">Complex expression kept in text mode so nothing is lost.</p>
          <p v-if="cronRuns && cronRuns.ok" class="dt-option-note">{{ cronRuns.note }}</p>
        </div>
      </div>

      <div
        class="dt-divider"
        role="separator"
        aria-label="Resize input"
        aria-orientation="vertical"
        :aria-valuenow="Math.round(split)"
        tabindex="0"
        @pointerdown="($event.currentTarget as HTMLElement).setPointerCapture($event.pointerId)"
        @pointermove="($event.currentTarget as HTMLElement).hasPointerCapture($event.pointerId) && onDividerDrag($event)"
        @keydown.left.prevent="split = Math.max(26, split - 3)"
        @keydown.right.prevent="split = Math.min(74, split + 3)"
      />

      <!-- Right pane -->
      <div class="dt-pane">
        <div class="dt-bar dt-title">
          <AppIcon name="info" :size="16" />
          <strong>Result</strong>
          <span class="dt-grow" />
          <button type="button" class="dt-btn accent" :disabled="!previewText" data-testid="copy-output-btn" @click="copyOutput">
            <AppIcon name="copy" :size="15" />Copy
          </button>
          <button
            type="button"
            class="dt-btn"
            :disabled="!previewText || saving"
            aria-label="Save…"
            title="Save…"
            data-testid="save-output-btn"
            @click="saveOutput"
          >
            <AppIcon name="save" :size="15" /><span class="word">Save…</span>
          </button>
        </div>

        <div v-if="activeMode === 'regex' && regexResult && regexResult.ok && regexResult.matches.length" class="match-pills">
          <button
            v-for="(m, idx) in regexResult.matches.slice(0, 40)"
            :key="idx"
            type="button"
            class="dt-btn"
            :aria-pressed="selectedMatch === idx"
            @click="selectedMatch = idx"
          >
            #{{ idx + 1 }} @{{ m.index }}
          </button>
        </div>

        <div v-if="activeMode === 'regex' && regexReplacePreview" class="replace-box selectable">
          <span class="dt-option-note">Replacement preview:</span>
          <pre class="mono">{{ regexReplacePreview }}</pre>
        </div>

        <pre class="dt-textarea selectable result-pre" data-testid="preview-output">{{
          previewText || (activeMode === 'regex' && regexSearching ? 'Searching…' : 'Run a utility to preview results.')
        }}</pre>
      </div>
    </div>

    <footer class="dt-bar dt-status" role="status" aria-live="polite" data-testid="devtools-status">
      <span v-if="status">{{ status }}</span>
      <span v-else-if="activeMode === 'regex' && regexSearching">Searching…</span>
      <span v-else-if="errorText" class="dt-chip invalid">Check input</span>
      <span v-else class="dt-chip valid">Ready</span>
      <span class="dt-grow" />
      <span v-if="activeMode === 'regex' && regexResult?.ok">
        {{ regexResult.matches.length }} match{{ regexResult.matches.length === 1 ? '' : 'es' }}
        <template v-if="regexResult.truncated"> (truncated)</template>
      </span>
      <span v-else-if="activeMode === 'uuid' && uuidBatch.length">{{ uuidBatch.length }} IDs ({{ uuidVersion }})</span>
      <span v-else-if="activeMode === 'cron' && cronRuns?.ok">{{ cronRuns.runs.length }} upcoming</span>
    </footer>
  </section>
</template>

<style scoped src="./workspace.css"></style>
<style scoped>
.util-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  flex: 1;
  min-height: 0;
}
.scroll-body {
  overflow: auto;
}
.util-row {
  display: flex;
  gap: 8px;
  align-items: center;
}
.util-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
  color: var(--muted);
}
.grow-field {
  flex: 1;
}
.flags-w {
  width: 72px;
  flex: none;
}
.fill-field {
  flex: 1;
  min-height: 120px;
}
.full-input {
  width: 100% !important;
}
.num-sm {
  width: 74px !important;
}
.ref-input {
  width: 210px !important;
}
.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}
.bordered {
  border: 1px solid var(--line) !important;
  border-radius: 8px !important;
  background: var(--sunken) !important;
}
.match-highlight {
  max-height: 120px;
  overflow: auto;
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid var(--line);
  background: var(--sunken);
  white-space: pre-wrap;
  font:
    12.5px / 1.5 ui-monospace,
    SFMono-Regular,
    Menlo,
    Consolas,
    monospace;
}
.hit {
  background: var(--warn-tint);
  color: var(--ink);
  border-radius: 3px;
}
.hit-active {
  background: var(--action);
  color: var(--on-action);
  border-radius: 3px;
}
.match-pills {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--line);
  max-height: 76px;
  overflow: auto;
}
.replace-box {
  padding: 6px 10px;
  border-bottom: 1px solid var(--line);
  background: color-mix(in srgb, var(--tint) 35%, transparent);
  max-height: 110px;
  overflow: auto;
}
.replace-box pre {
  margin: 4px 0 0;
  white-space: pre-wrap;
  font-size: 12px;
}
.uuid-list {
  display: grid;
  gap: 6px;
}
.uuid-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 4px 8px;
  border-radius: 8px;
  border: 1px solid var(--line);
  background: var(--sunken);
}
.uuid-row code {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: 12px;
}
.uuid-index {
  color: var(--muted);
  font-size: 11px;
  width: 22px;
  text-align: right;
}
.cron-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(90px, 1fr));
  gap: 8px;
}
.result-pre {
  white-space: pre-wrap;
  word-break: break-word;
}
</style>
