<script setup lang="ts">
/** Redesigned Text & Utilities workspace shell for Transform (complete Base64 workflow) and Lines. */
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from 'vue';
import { encodings, type Encoding, type ReadEncoding, type TextRead } from '@/lib/devtools/files';
import AppIcon from '@/components/AppIcon.vue';
import ModeBar from './ModeBar.vue';
import {
  BASE64_MAX_INPUT_BYTES,
  DEFAULT_BASE64_OPTIONS,
  byteLengthUtf8,
  runBase64,
  type Base64Alphabet,
  type Base64Direction,
  type Base64WrapWidth,
} from '@/lib/devtools/base64';
import { TEXT_UTILITIES_MODES, type TextUtilitiesMode } from '@/lib/devtools/navigation';
import {
  DEFAULT_LINE_OPTIONS,
  buildQueryString,
  computeTextStats,
  formatTextStats,
  inspectUnicodeText,
  parseQueryString,
  parseSafePreset,
  runHtmlEntities,
  runPipeline,
  runUrlTransform,
  serializeSafePreset,
  stepLabelFor,
  transformCaseText,
  transformEscape,
  transformLines,
  type CaseKind,
  type DedupPolicy,
  type EscapeFormat,
  type LineEndingPolicy,
  type LineSortMode,
  type PipelineStep,
  type PipelineStepKind,
  type UnicodeNormalizationForm,
} from '@/lib/devtools/textTransforms';
import { copyToClipboard, invokeDevTool } from '@/lib/devtools';
import { asError, call } from '@/lib/bridge';
import { bytes, explain, plural } from '@/lib/format';
import { label as keyName, useVisible } from '@/lib/shortcuts';
import { dropped } from '@/lib/store';
import type { OpenedFile } from '@/bindings/OpenedFile';

export type TransformKind = 'base64' | 'url' | 'html' | 'unicode' | 'case' | 'escape' | 'stats' | 'pipeline';

interface DraftSnapshot {
  text: string;
  file?: OpenedFile;
  kind: TransformKind;
  direction: Base64Direction;
  alphabet: Base64Alphabet;
}

interface ModeState {
  text: string;
  file?: OpenedFile;
  scrollTop: number;
  cursor: number;
  line: number;
  column: number;
  history: DraftSnapshot[];
}

const SAVE_MAX_BYTES = 8 * 1024 * 1024;
const MAX_HISTORY = 10;
const BASE64_EXAMPLE = 'QuireHut — offline tools & café 100% local';
const LINES_EXAMPLE = ' pear \napple\npear\nbanana\n\napple';

const props = defineProps<{
  activeMode: 'transform' | 'lines';
  requestedTransform?: TransformKind;
  transformSerial?: number;
}>();

const emit = defineEmits<{
  selectMode: [mode: TextUtilitiesMode];
  dirty: [value: boolean];
}>();

const modeBar = ref<{ closeOverlays: () => boolean }>();
const inputEl = ref<HTMLTextAreaElement>();
const outputEl = ref<HTMLTextAreaElement>();
const outputMirror = ref<HTMLElement>();
const optionsBtn = ref<HTMLButtonElement>();
const findBtn = ref<HTMLButtonElement>();
const findBox = ref<HTMLInputElement>();
const goBox = ref<HTMLInputElement>();
const panesEl = ref<HTMLElement>();

const visible = useVisible();
const status = ref('');
const saving = ref(false);
const settings = ref(false);
const readEncoding = ref<ReadEncoding>('auto');
const writeEncoding = ref<Encoding>('utf-8');
const writeBom = ref(false);
watch(writeEncoding, (value) => {
  writeBom.value = value.startsWith('utf-16');
});
const search = ref(false);
const findText = ref('');
const goLine = ref(1);
const split = ref(48);
const fontSize = ref(13);
const wrap = ref(false);
const sync = ref(false);
const live = ref(true);

const transformKind = ref<TransformKind>('base64');
const b64Direction = ref<Base64Direction>('encode');
const b64Alphabet = ref<Base64Alphabet>('standard');
const b64Padding = ref(DEFAULT_BASE64_OPTIONS.padding);
const b64Wrap = ref<Base64WrapWidth>(DEFAULT_BASE64_OPTIONS.lineWrap);
const b64Strict = ref(DEFAULT_BASE64_OPTIONS.strict);
const urlDirection = ref<'encode' | 'decode'>('encode');
const urlFormPlus = ref(false);
const urlQueryMode = ref(false);
const htmlDirection = ref<'escape' | 'unescape'>('escape');
const unicodeNorm = ref<UnicodeNormalizationForm>('none');
const caseKind = ref<CaseKind>('camel');
const escapeFormat = ref<EscapeFormat>('json');
const escapeDirection = ref<'escape' | 'unescape'>('escape');

const lineOpts = reactive({
  trim: DEFAULT_LINE_OPTIONS.trim,
  removeEmpty: DEFAULT_LINE_OPTIONS.removeEmpty,
  dedup: DEFAULT_LINE_OPTIONS.dedup as DedupPolicy,
  sort: DEFAULT_LINE_OPTIONS.sort as LineSortMode,
  caseSensitive: DEFAULT_LINE_OPTIONS.caseSensitive,
  lineEnding: DEFAULT_LINE_OPTIONS.lineEnding as LineEndingPolicy,
  finalNewline: DEFAULT_LINE_OPTIONS.finalNewline as 'preserve' | 'add' | 'strip',
});

const pipelineSteps = ref<PipelineStep[]>([]);
const presetName = ref('My text pipeline');
let stepSeq = 1;

function addPipelineStep(kind: PipelineStepKind) {
  pipelineSteps.value.push({
    id: `step-${stepSeq++}`,
    kind,
    enabled: true,
    label: stepLabelFor(kind),
    options:
      kind === 'base64-encode' || kind === 'base64-decode'
        ? {
            urlSafe: b64Alphabet.value === 'url-safe',
            padding: b64Padding.value,
            lineWrap: b64Wrap.value,
            strict: b64Strict.value,
          }
        : kind === 'url-encode' || kind === 'url-decode'
          ? { formPlus: urlFormPlus.value }
          : kind === 'case'
            ? { caseKind: caseKind.value }
            : kind === 'lines'
              ? { lineOptions: { ...lineOpts } }
              : undefined,
  });
  status.value = `Added step: ${stepLabelFor(kind)}.`;
}

function addCurrentAsStep() {
  let kind: PipelineStepKind = 'base64-encode';
  if (props.activeMode === 'lines') kind = 'lines';
  else if (transformKind.value === 'base64') kind = b64Direction.value === 'encode' ? 'base64-encode' : 'base64-decode';
  else if (transformKind.value === 'url') kind = urlDirection.value === 'encode' ? 'url-encode' : 'url-decode';
  else if (transformKind.value === 'html') kind = htmlDirection.value === 'escape' ? 'html-escape' : 'html-unescape';
  else if (transformKind.value === 'unicode')
    kind = unicodeNorm.value === 'none' ? 'unicode-nfc' : (`unicode-${unicodeNorm.value.toLowerCase()}` as PipelineStepKind);
  else if (transformKind.value === 'case') kind = 'case';
  else if (transformKind.value === 'escape') kind = escapeDirection.value === 'escape' ? 'escape-json' : 'unescape-json';
  addPipelineStep(kind);
  transformKind.value = 'pipeline';
  if (props.activeMode === 'lines') emit('selectMode', 'transform');
}

function moveStep(index: number, delta: -1 | 1) {
  const next = index + delta;
  if (next < 0 || next >= pipelineSteps.value.length) return;
  const list = [...pipelineSteps.value];
  const [item] = list.splice(index, 1);
  list.splice(next, 0, item!);
  pipelineSteps.value = list;
}

function removeStep(index: number) {
  pipelineSteps.value.splice(index, 1);
}

async function savePreset() {
  const content = serializeSafePreset(presetName.value, pipelineSteps.value);
  try {
    const grant = await call('pickSave', { name: 'text-pipeline-preset.json' });
    if (!grant) {
      status.value = 'Preset save cancelled.';
      return;
    }
    await invokeDevTool('devtools.save', { tool: 'text-preset', content }, [], grant.grant);
    status.value = 'Saved safe preset (settings only, no input text).';
  } catch (e) {
    status.value = explain(asError(e)).title;
  }
}

async function loadPreset() {
  try {
    const files = await call('pickFiles', { many: false, kinds: ['file'] });
    const f = files[0];
    if (!f) return;
    const data = await invokeDevTool<{ text: string }>('devtools.open', {}, [f.handle]);
    const parsed = parseSafePreset(data.text);
    if (!parsed.ok) {
      status.value = parsed.error;
      return;
    }
    presetName.value = parsed.name;
    pipelineSteps.value = parsed.steps;
    transformKind.value = 'pipeline';
    status.value = `Loaded preset “${parsed.name}” (${parsed.steps.length} steps).`;
  } catch (e) {
    status.value = explain(asError(e)).title;
  }
}

const modeStates = reactive<Record<'transform' | 'lines', ModeState>>({
  transform: { text: '', file: undefined, scrollTop: 0, cursor: 0, line: 1, column: 1, history: [] },
  lines: { text: '', file: undefined, scrollTop: 0, cursor: 0, line: 1, column: 1, history: [] },
});

const currentState = computed(() => modeStates[props.activeMode]);

watch([() => props.requestedTransform, () => props.transformSerial], ([next]) => {
  if (next) transformKind.value = next;
});

// Keep explicit preferences only (never drafts or file handles).
const prefKey = 'quirehut.text.appearance';
try {
  const saved = JSON.parse(localStorage.getItem(prefKey) || '{}');
  if ([11, 12, 13, 14, 15, 16, 18, 20].includes(saved.size)) fontSize.value = saved.size;
  wrap.value = saved.wrap === true;
} catch {
  /* Use defaults when storage is unavailable. */
}
watch([fontSize, wrap], () => {
  try {
    localStorage.setItem(prefKey, JSON.stringify({ size: fontSize.value, wrap: wrap.value }));
  } catch {
    /* Session only. */
  }
});

const hasDraft = computed(() => !!(modeStates.transform.text || modeStates.lines.text));
watch(hasDraft, (value) => emit('dirty', value), { immediate: true });

interface ComputedOutput {
  ok: boolean;
  output: string;
  inputBytes: number;
  outputBytes: number;
  error: string | null;
  errorOffset: number | null;
  errorLine: number | null;
  errorColumn: number | null;
  warnings: string[];
}

function evaluateCurrent(): ComputedOutput {
  const text = currentState.value.text;
  if (!text) {
    return {
      ok: true,
      output: '',
      inputBytes: 0,
      outputBytes: 0,
      error: null,
      errorOffset: null,
      errorLine: null,
      errorColumn: null,
      warnings: [],
    };
  }
  if (props.activeMode === 'lines') {
    const res = transformLines(text, lineOpts);
    return {
      ok: res.ok,
      output: res.output,
      inputBytes: byteLengthUtf8(text),
      outputBytes: byteLengthUtf8(res.output),
      error: res.error,
      errorOffset: res.errorOffset,
      errorLine: null,
      errorColumn: null,
      warnings: res.warnings,
    };
  }
  if (transformKind.value === 'base64') {
    const res = runBase64(text, {
      direction: b64Direction.value,
      alphabet: b64Alphabet.value,
      padding: b64Padding.value,
      lineWrap: b64Wrap.value,
      strict: b64Strict.value,
    });
    return {
      ok: res.ok,
      output: res.output,
      inputBytes: res.inputBytes,
      outputBytes: res.outputBytes,
      error: res.error,
      errorOffset: res.errorOffset,
      errorLine: res.errorLine,
      errorColumn: res.errorColumn,
      warnings: res.warnings,
    };
  }
  if (transformKind.value === 'url') {
    if (urlQueryMode.value) {
      const parsed = parseQueryString(text, urlFormPlus.value);
      const output = buildQueryString(parsed, urlFormPlus.value);
      return {
        ok: true,
        output,
        inputBytes: byteLengthUtf8(text),
        outputBytes: byteLengthUtf8(output),
        error: null,
        errorOffset: null,
        errorLine: null,
        errorColumn: null,
        warnings: [
          `${parsed.pairs.length} query pair${parsed.pairs.length === 1 ? '' : 's'} preserved (order, duplicates and blanks).`,
        ],
      };
    }
    const res = runUrlTransform(text, urlDirection.value, urlFormPlus.value);
    return {
      ok: res.ok,
      output: res.output,
      inputBytes: byteLengthUtf8(text),
      outputBytes: byteLengthUtf8(res.output),
      error: res.error,
      errorOffset: res.errorOffset,
      errorLine: null,
      errorColumn: null,
      warnings: res.warnings,
    };
  }
  if (transformKind.value === 'html') {
    const res = runHtmlEntities(text, htmlDirection.value);
    return {
      ok: res.ok,
      output: res.output,
      inputBytes: byteLengthUtf8(text),
      outputBytes: byteLengthUtf8(res.output),
      error: res.error,
      errorOffset: res.errorOffset,
      errorLine: null,
      errorColumn: null,
      warnings: res.warnings,
    };
  }
  if (transformKind.value === 'unicode') {
    const res = inspectUnicodeText(text, unicodeNorm.value);
    return {
      ok: res.ok,
      output: res.output,
      inputBytes: byteLengthUtf8(text),
      outputBytes: byteLengthUtf8(res.output),
      error: res.error,
      errorOffset: res.errorOffset,
      errorLine: null,
      errorColumn: null,
      warnings: res.warnings,
    };
  }
  if (transformKind.value === 'case') {
    const res = transformCaseText(text, caseKind.value);
    return {
      ok: res.ok,
      output: res.output,
      inputBytes: byteLengthUtf8(text),
      outputBytes: byteLengthUtf8(res.output),
      error: res.error,
      errorOffset: res.errorOffset,
      errorLine: null,
      errorColumn: null,
      warnings: res.warnings,
    };
  }
  if (transformKind.value === 'escape') {
    const res = transformEscape(text, escapeFormat.value, escapeDirection.value);
    return {
      ok: res.ok,
      output: res.output,
      inputBytes: byteLengthUtf8(text),
      outputBytes: byteLengthUtf8(res.output),
      error: res.error,
      errorOffset: res.errorOffset,
      errorLine: null,
      errorColumn: null,
      warnings: res.warnings,
    };
  }
  if (transformKind.value === 'stats') {
    const output = formatTextStats(computeTextStats(text));
    return {
      ok: true,
      output,
      inputBytes: byteLengthUtf8(text),
      outputBytes: byteLengthUtf8(output),
      error: null,
      errorOffset: null,
      errorLine: null,
      errorColumn: null,
      warnings: [],
    };
  }
  const pipe = runPipeline(text, pipelineSteps.value);
  return {
    ok: pipe.ok,
    output: pipe.output,
    inputBytes: byteLengthUtf8(text),
    outputBytes: byteLengthUtf8(pipe.output),
    error: pipe.error,
    errorOffset: null,
    errorLine: null,
    errorColumn: null,
    warnings: pipe.warnings,
  };
}

const committed = ref<ComputedOutput>(evaluateCurrent());
const stale = ref(false);

function runNow() {
  committed.value = evaluateCurrent();
  stale.value = false;
  if (committed.value.error) status.value = '';
}

watch(
  [
    () => props.activeMode,
    () => currentState.value.text,
    transformKind,
    b64Direction,
    b64Alphabet,
    b64Padding,
    b64Wrap,
    b64Strict,
    urlDirection,
    urlFormPlus,
    urlQueryMode,
    htmlDirection,
    unicodeNorm,
    caseKind,
    escapeFormat,
    escapeDirection,
    lineOpts,
    pipelineSteps,
  ],
  (_next, prev) => {
    status.value = '';
    const modeChanged = prev && _next[0] !== prev[0];
    if (live.value || modeChanged) {
      runNow();
    } else {
      stale.value = true;
    }
  },
  { flush: 'sync', deep: true },
);

watch(live, (on) => {
  if (on && stale.value) runNow();
});

// Restore scroll/cursor when switching between Transform and Lines.
watch(
  () => props.activeMode,
  async () => {
    status.value = '';
    settings.value = false;
    search.value = false;
    await nextTick();
    const el = inputEl.value;
    if (el) {
      el.scrollTop = currentState.value.scrollTop;
      const pos = Math.min(currentState.value.cursor, currentState.value.text.length);
      el.setSelectionRange(pos, pos);
    }
  },
);

const result = computed(() => committed.value);
const canUseOutput = computed(() => result.value.ok && !!result.value.output && !stale.value);
const lineCount = computed(() => {
  const t = currentState.value.text;
  if (!t) return 0;
  return t.replace(/\r\n?/g, '\n').split('\n').length;
});

function snapshot() {
  const s = currentState.value;
  s.history.unshift({
    text: s.text,
    file: s.file,
    kind: transformKind.value,
    direction: b64Direction.value,
    alphabet: b64Alphabet.value,
  });
  if (s.history.length > MAX_HISTORY) s.history.length = MAX_HISTORY;
}

function replaceText(next: string, nextFile?: OpenedFile) {
  if (byteLengthUtf8(next) > BASE64_MAX_INPUT_BYTES) {
    status.value = 'Input exceeds the 2 MiB limit. Choose a smaller file or excerpt.';
    return false;
  }
  const s = currentState.value;
  snapshot();
  s.text = next;
  s.file = nextFile;
  s.cursor = 0;
  s.line = 1;
  s.column = 1;
  s.scrollTop = 0;
  status.value = '';
  void nextTick(() => {
    if (inputEl.value) {
      inputEl.value.setSelectionRange(0, 0);
      inputEl.value.scrollTop = 0;
      inputEl.value.scrollLeft = 0;
    }
  });
  return true;
}

function undo() {
  const s = currentState.value;
  const last = s.history.shift();
  if (!last) return;
  s.text = last.text;
  s.file = last.file;
  if (props.activeMode === 'transform') {
    transformKind.value = last.kind;
    b64Direction.value = last.direction;
    b64Alphabet.value = last.alphabet;
  }
  status.value = 'Restored previous input.';
  void nextTick(() => inputEl.value?.focus());
}

function clear() {
  if (!currentState.value.text && !currentState.value.file) return;
  replaceText('');
  findText.value = '';
  status.value = '';
}

function loadExample() {
  if (props.activeMode === 'lines') {
    if (replaceText(LINES_EXAMPLE)) status.value = 'Loaded example: sample line list.';
  } else {
    transformKind.value = 'base64';
    b64Direction.value = 'encode';
    b64Alphabet.value = 'standard';
    if (replaceText(BASE64_EXAMPLE)) status.value = 'Loaded example: Sample multilingual text.';
  }
}

function useAsInput() {
  if (!canUseOutput.value) return;
  const out = result.value.output;
  if (!replaceText(out, currentState.value.file)) return;
  if (props.activeMode === 'transform') {
    if (transformKind.value === 'base64') {
      b64Direction.value = b64Direction.value === 'encode' ? 'decode' : 'encode';
    } else if (transformKind.value === 'url') {
      urlDirection.value = urlDirection.value === 'encode' ? 'decode' : 'encode';
    }
  }
  status.value = 'Moved result to input.';
}

async function paste() {
  const before = currentState.value.text;
  try {
    const text = await navigator.clipboard.readText();
    if (before === currentState.value.text && text) replaceText(text);
    else status.value = 'Input unchanged.';
  } catch {
    status.value = 'Paste into the input with your keyboard.';
    inputEl.value?.focus();
  }
}

async function loadFiles(files: OpenedFile[]) {
  const f = files[0];
  if (!f || files.length !== 1) {
    if (files.length) status.value = 'Choose one file at a time.';
    return;
  }
  const target = currentState.value;
  const original = target.text;
  try {
    const data = await invokeDevTool<TextRead>('devtools.open', { encoding: readEncoding.value }, [f.handle]);
    if (currentState.value !== target || target.text !== original) {
      status.value = 'The input changed. Open the file again.';
      return;
    }
    if (replaceText(data.text, f))
      status.value = `Opened ${f.name} · ${encodings[data.encoding] ?? 'UTF-8'}${data.bom ? ' with byte order mark' : ''}.`;
  } catch (e) {
    status.value = explain(asError(e)).title;
  }
}

async function openFile() {
  try {
    await loadFiles(await call('pickFiles', { many: false, kinds: ['file'], any: true }));
  } catch (e) {
    status.value = explain(asError(e)).title;
  }
}

function releaseDrop() {
  if (dropped.value === loadFiles) dropped.value = null;
}

watch(
  visible,
  (on) => {
    if (on) dropped.value = loadFiles;
    else releaseDrop();
  },
  { immediate: true },
);
onBeforeUnmount(releaseDrop);

async function copyOutput() {
  if (!canUseOutput.value) return;
  const res = await copyToClipboard(result.value.output, true);
  status.value = res.ok ? 'Copied output to clipboard.' : (res.reason ?? 'Could not copy.');
}

async function copyInput() {
  if (!currentState.value.text) return;
  const res = await copyToClipboard(currentState.value.text, true);
  status.value = res.ok ? 'Copied input to clipboard.' : (res.reason ?? 'Could not copy.');
}

function suggestedFileName(): string {
  const stem = currentState.value.file?.name.replace(/\.[^.]+$/, '') || 'text';
  if (props.activeMode === 'lines') return `${stem}-lines.txt`;
  if (transformKind.value === 'base64') {
    const suffix = b64Direction.value === 'encode' ? 'base64' : 'decoded';
    return `${stem}-${suffix}.txt`;
  }
  return `${stem}-${transformKind.value}.txt`;
}

async function saveOutput() {
  return saveText(false);
}
async function saveText(input: boolean) {
  if (saving.value || (input ? !currentState.value.text : !canUseOutput.value)) return;
  const content = input ? currentState.value.text : result.value.output;
  const handle = currentState.value.file?.handle;
  const encoding = writeEncoding.value;
  const bom = writeBom.value;
  if (byteLengthUtf8(content) > SAVE_MAX_BYTES) {
    status.value = 'Output exceeds the 8 MiB save limit. Reduce the input or save a smaller excerpt.';
    return;
  }
  saving.value = true;
  try {
    const grant = await call('pickSave', {
      name: input
        ? (currentState.value.file?.name.replace(/\.[^.]+$/, '') || 'text') + '-' + encoding + '.txt'
        : suggestedFileName(),
    });
    if (!grant) {
      status.value = 'Save cancelled.';
      return;
    }
    await invokeDevTool('devtools.save', { tool: 'text', content, encoding, bom }, handle ? [handle] : [], grant.grant);
    status.value = input ? 'Saved input as ' + encodings[encoding] + '.' : 'Saved output locally. ' + encodings[encoding] + '.';
  } catch (e) {
    status.value = explain(asError(e)).title;
  } finally {
    saving.value = false;
  }
}

function updateCursor() {
  const el = inputEl.value;
  if (!el) return;
  const s = currentState.value;
  s.cursor = el.selectionStart;
  const before = el.value.slice(0, s.cursor);
  let line = 1;
  for (let i = before.indexOf('\n'); i >= 0; i = before.indexOf('\n', i + 1)) line += 1;
  s.line = line;
  s.column = s.cursor - before.lastIndexOf('\n');
}

function onInputScroll() {
  const el = inputEl.value;
  if (!el) return;
  currentState.value.scrollTop = el.scrollTop;
  if (sync.value && outputEl.value) {
    const ratio = el.scrollTop / Math.max(1, el.scrollHeight - el.clientHeight);
    outputEl.value.scrollTop = ratio * Math.max(0, outputEl.value.scrollHeight - outputEl.value.clientHeight);
    syncOutputMirror();
  }
}

function syncOutputMirror() {
  const el = outputEl.value;
  if (!el) return;
  if (outputMirror.value) {
    outputMirror.value.scrollTop = el.scrollTop;
    outputMirror.value.scrollLeft = el.scrollLeft;
  }
  if (sync.value && inputEl.value) {
    const ratio = el.scrollTop / Math.max(1, el.scrollHeight - el.clientHeight);
    const target = ratio * Math.max(0, inputEl.value.scrollHeight - inputEl.value.clientHeight);
    if (Math.abs(inputEl.value.scrollTop - target) > 1) inputEl.value.scrollTop = target;
  }
}

async function revealOffset(offset: number, length = 1) {
  await nextTick();
  const el = inputEl.value;
  if (!el) return;
  const start = Math.max(0, Math.min(el.value.length, offset));
  const end = Math.max(start, Math.min(el.value.length, start + length));
  el.focus();
  el.setSelectionRange(start, end);
  updateCursor();
  const lh = parseFloat(getComputedStyle(el).lineHeight) || 21;
  el.scrollTop = Math.max(0, (currentState.value.line - 3) * lh);
  currentState.value.scrollTop = el.scrollTop;
}

function jumpToError() {
  if (result.value.errorOffset !== null) {
    void revealOffset(result.value.errorOffset, 1);
  }
}

function findNext() {
  const needle = findText.value;
  const el = inputEl.value;
  if (!needle || !el) return;
  const text = el.value;
  const after = text.indexOf(needle, el.selectionEnd);
  const at = after >= 0 ? after : text.indexOf(needle);
  if (at < 0) {
    status.value = 'No matches.';
    return;
  }
  void revealOffset(at, needle.length);
}

function jumpToLine() {
  const el = inputEl.value;
  if (!el) return;
  const lines = el.value.split('\n');
  const target = Math.max(1, Math.min(lines.length, Math.floor(goLine.value || 1)));
  let offset = 0;
  for (let i = 0; i < target - 1; i += 1) offset += lines[i]!.length + 1;
  void revealOffset(offset, 0);
}

function restoreDefaults() {
  b64Padding.value = DEFAULT_BASE64_OPTIONS.padding;
  b64Wrap.value = DEFAULT_BASE64_OPTIONS.lineWrap;
  b64Strict.value = DEFAULT_BASE64_OPTIONS.strict;
  fontSize.value = 13;
  wrap.value = false;
  sync.value = false;
  live.value = true;
  status.value = 'Restored default settings.';
}

function closeOptions() {
  settings.value = false;
  void nextTick(() => optionsBtn.value?.focus());
}

function closeSearch() {
  search.value = false;
  void nextTick(() => findBtn.value?.focus());
}

function openSearch(focusLine = false) {
  search.value = true;
  void nextTick(() => (focusLine ? goBox.value : findBox.value)?.focus());
}

function onKeydown(event: KeyboardEvent) {
  if (event.isComposing) return;
  if (event.key === 'Escape') {
    if (modeBar.value?.closeOverlays()) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (search.value) {
      event.preventDefault();
      event.stopPropagation();
      closeSearch();
      return;
    }
    if (settings.value) {
      event.preventDefault();
      event.stopPropagation();
      closeOptions();
      return;
    }
    return;
  }
  if (!(event.ctrlKey || event.metaKey)) return;
  const key = event.key.toLowerCase();
  if (key === 's') {
    event.preventDefault();
    void saveOutput();
  } else if (key === 'enter') {
    event.preventDefault();
    runNow();
  } else if (key === 'f' && !event.shiftKey) {
    event.preventDefault();
    openSearch(false);
  } else if (key === 'g') {
    event.preventDefault();
    openSearch(true);
  }
}

function onDividerDrag(event: PointerEvent) {
  const el = panesEl.value;
  if (!el) return;
  const bounds = el.getBoundingClientRect();
  if (!bounds.width) return;
  split.value = Math.max(26, Math.min(74, ((event.clientX - bounds.left) / bounds.width) * 100));
}

defineExpose({
  loadExample,
  clear,
  copyOutput,
  saveOutput,
  undo,
  useAsInput,
  transformKind,
  b64Direction,
  b64Alphabet,
  b64Padding,
  b64Wrap,
  b64Strict,
  live,
});
</script>

<template>
  <section class="dt-ws" :style="{ '--dt-size': fontSize + 'px' }" aria-label="Text & Encoding" @keydown="onKeydown">
    <div class="dt-bar dt-head fit-560">
      <span class="dt-emblem"><AppIcon name="text" :size="20" /></span>
      <div class="dt-name">
        <h2 id="devtool-title">Text &amp; Encoding</h2>
        <p>Convert and inspect text locally</p>
      </div>
      <button type="button" class="dt-btn" aria-label="Open" title="Open" @click="openFile">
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
      <button
        type="button"
        class="dt-btn"
        aria-label="Clear"
        title="Clear"
        :disabled="!currentState.text && !currentState.file"
        @click="clear"
      >
        <AppIcon name="trash" :size="15" /><span class="bar-word">Clear</span>
      </button>
      <button
        v-if="currentState.history.length"
        type="button"
        class="dt-btn"
        aria-label="Undo"
        title="Undo"
        data-testid="undo-btn"
        @click="undo"
      >
        <AppIcon name="undo" :size="15" /><span class="bar-word">Undo</span>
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
        <template v-if="activeMode === 'transform'">
          <select id="u03-mode" v-model="transformKind" class="dt-select" aria-label="Transform">
            <option value="base64">Base64</option>
            <option value="url">URL</option>
            <option value="html">HTML entities</option>
            <option value="unicode">Unicode</option>
            <option value="case">Case</option>
            <option value="escape">Escape</option>
            <option value="stats">Statistics</option>
            <option value="pipeline">Pipeline</option>
          </select>

          <template v-if="transformKind === 'base64'">
            <div class="dt-seg" role="group" aria-label="Base64 direction">
              <button
                type="button"
                class="dt-btn"
                :aria-pressed="b64Direction === 'encode'"
                data-testid="b64-encode-btn"
                @click="b64Direction = 'encode'"
              >
                Encode
              </button>
              <button
                type="button"
                class="dt-btn"
                :aria-pressed="b64Direction === 'decode'"
                data-testid="b64-decode-btn"
                @click="b64Direction = 'decode'"
              >
                Decode
              </button>
            </div>
            <select v-model="b64Alphabet" class="dt-select" aria-label="Base64 alphabet" data-testid="b64-alphabet-select">
              <option value="standard">Standard</option>
              <option value="url-safe">URL-safe</option>
            </select>
            <span class="dt-encoding-chip" title="Base64 works on UTF-8 bytes. Choose file encodings in Options.">UTF-8</span>
          </template>

          <template v-else-if="transformKind === 'url'">
            <div class="dt-seg" role="group" aria-label="URL direction">
              <button type="button" class="dt-btn" :aria-pressed="urlDirection === 'encode'" @click="urlDirection = 'encode'">
                Encode
              </button>
              <button type="button" class="dt-btn" :aria-pressed="urlDirection === 'decode'" @click="urlDirection = 'decode'">
                Decode
              </button>
            </div>
            <label class="dt-label"><input v-model="urlFormPlus" class="dt-check" type="checkbox" /><span>Form +</span></label>
            <label class="dt-label"
              ><input v-model="urlQueryMode" class="dt-check" type="checkbox" /><span>Query round-trip</span></label
            >
          </template>
          <div v-else-if="transformKind === 'html'" class="dt-seg" role="group" aria-label="HTML entities direction">
            <button type="button" class="dt-btn" :aria-pressed="htmlDirection === 'escape'" @click="htmlDirection = 'escape'">
              Escape
            </button>
            <button type="button" class="dt-btn" :aria-pressed="htmlDirection === 'unescape'" @click="htmlDirection = 'unescape'">
              Unescape
            </button>
          </div>
          <select v-else-if="transformKind === 'unicode'" v-model="unicodeNorm" class="dt-select" aria-label="Unicode mode">
            <option value="none">Inspect code points</option>
            <option value="NFC">Normalize NFC</option>
            <option value="NFD">Normalize NFD</option>
            <option value="NFKC">Normalize NFKC</option>
            <option value="NFKD">Normalize NFKD</option>
          </select>
          <select v-else-if="transformKind === 'case'" v-model="caseKind" class="dt-select" aria-label="Case style">
            <option value="lower">lower case</option>
            <option value="upper">UPPER CASE</option>
            <option value="title">Title Case</option>
            <option value="camel">camelCase</option>
            <option value="pascal">PascalCase</option>
            <option value="snake">snake_case</option>
            <option value="kebab">kebab-case</option>
          </select>
          <template v-else-if="transformKind === 'escape'">
            <select v-model="escapeFormat" class="dt-select" aria-label="Escape format">
              <option value="json">JSON string</option>
              <option value="js">JS string</option>
            </select>
            <div class="dt-seg" role="group" aria-label="Escape direction">
              <button
                type="button"
                class="dt-btn"
                :aria-pressed="escapeDirection === 'escape'"
                @click="escapeDirection = 'escape'"
              >
                Escape
              </button>
              <button
                type="button"
                class="dt-btn"
                :aria-pressed="escapeDirection === 'unescape'"
                @click="escapeDirection = 'unescape'"
              >
                Unescape
              </button>
            </div>
          </template>
          <template v-else-if="transformKind === 'pipeline'">
            <button type="button" class="dt-btn framed" @click="savePreset">Save preset…</button>
            <button type="button" class="dt-btn framed" @click="loadPreset">Load preset…</button>
          </template>
          <button
            v-if="transformKind !== 'stats' && transformKind !== 'pipeline'"
            type="button"
            class="dt-btn framed"
            data-testid="add-step-btn"
            @click="addCurrentAsStep"
          >
            Add step
          </button>
        </template>
        <template v-else>
          <label class="dt-label"><input v-model="lineOpts.trim" class="dt-check" type="checkbox" /><span>Trim</span></label>
          <label class="dt-label"
            ><input v-model="lineOpts.removeEmpty" class="dt-check" type="checkbox" /><span>Drop empty</span></label
          >
          <select v-model="lineOpts.dedup" class="dt-select" aria-label="Deduplicate">
            <option value="keep-first">Keep first</option>
            <option value="keep-last">Keep last</option>
            <option value="none">Keep duplicates</option>
          </select>
          <select v-model="lineOpts.sort" class="dt-select" aria-label="Sort order">
            <option value="lex-asc">Sort A→Z</option>
            <option value="lex-desc">Sort Z→A</option>
            <option value="natural-asc">Natural A→Z</option>
            <option value="natural-desc">Natural Z→A</option>
            <option value="none">No sort</option>
          </select>
          <button type="button" class="dt-btn framed" @click="addCurrentAsStep">Add step</button>
        </template>

        <span class="dt-grow" />

        <button v-if="stale || !live" type="button" class="dt-btn accent" data-testid="process-btn" @click="runNow">
          Process
        </button>
        <label class="dt-label">
          <input v-model="live" class="dt-switch" type="checkbox" data-testid="live-toggle" />
          <span>Live</span>
        </label>

        <button
          ref="optionsBtn"
          type="button"
          class="dt-btn"
          :aria-pressed="settings"
          data-testid="options-btn"
          @click="settings ? closeOptions() : (settings = true)"
        >
          <AppIcon name="sliders" :size="15" />Options
        </button>
      </div>

      <div v-if="settings" class="dt-bar dt-options" data-testid="options-panel">
        <div class="dt-option-group">
          <label class="dt-label"
            >Open as
            <select class="dt-select" aria-label="Open text encoding" v-model="readEncoding">
              <option value="auto">Auto · Unicode</option>
              <option v-for="(label, id) in encodings" :key="id" :value="id">{{ label }}</option>
            </select>
          </label>
          <label class="dt-label"
            >Save as
            <select class="dt-select" aria-label="Save text encoding" v-model="writeEncoding">
              <option v-for="(label, id) in encodings" :key="id" :value="id">{{ label }}</option>
            </select>
          </label>
          <label v-if="writeEncoding.startsWith('utf-')" class="dt-label"
            ><input type="checkbox" v-model="writeBom" />Byte order mark</label
          >
          <button type="button" class="dt-btn framed" :disabled="saving || !currentState.text" @click="saveText(true)">
            Save input as…
          </button>
        </div>
        <div v-if="activeMode === 'transform' && transformKind === 'base64'" class="dt-option-group">
          <label class="dt-label">
            <input v-model="b64Padding" class="dt-check" type="checkbox" data-testid="b64-padding-check" />
            <span>Keep padding (=)</span>
          </label>
          <label class="dt-label">
            <span>Line wrap</span>
            <select
              v-model.number="b64Wrap"
              class="dt-select"
              :disabled="b64Direction === 'decode'"
              aria-label="Line wrap"
              data-testid="b64-wrap-select"
            >
              <option :value="0">None</option>
              <option :value="64">64 chars</option>
              <option :value="76">76 chars</option>
            </select>
          </label>
          <label class="dt-label">
            <input v-model="b64Strict" class="dt-check" type="checkbox" data-testid="b64-strict-check" />
            <span>Strict errors</span>
          </label>
        </div>
        <div v-else-if="activeMode === 'lines'" class="dt-option-group">
          <label class="dt-label"
            ><input v-model="lineOpts.caseSensitive" class="dt-check" type="checkbox" /><span>Case sensitive</span></label
          >
          <label class="dt-label">
            <span>Line endings</span>
            <select v-model="lineOpts.lineEnding" class="dt-select" aria-label="Line endings">
              <option value="preserve">Preserve</option>
              <option value="lf">LF</option>
              <option value="crlf">CRLF</option>
            </select>
          </label>
          <label class="dt-label">
            <span>Final newline</span>
            <select v-model="lineOpts.finalNewline" class="dt-select" aria-label="Final newline">
              <option value="preserve">Preserve</option>
              <option value="add">Add</option>
              <option value="strip">Strip</option>
            </select>
          </label>
        </div>
        <div v-if="activeMode === 'transform' && transformKind === 'pipeline'" class="dt-option-group">
          <span class="dt-option-note"
            >{{ pipelineSteps.length }} step{{ pipelineSteps.length === 1 ? '' : 's' }} · Presets omit input text &amp;
            secrets.</span
          >
          <button
            v-for="(step, idx) in pipelineSteps"
            :key="step.id"
            type="button"
            class="dt-btn framed"
            @click="step.enabled = !step.enabled"
          >
            {{ idx + 1 }}. {{ step.label }} ({{ step.enabled ? 'on' : 'off' }})
          </button>
          <button type="button" class="dt-btn framed" @click="moveStep(pipelineSteps.length - 1, -1)">Move last up</button>
          <button type="button" class="dt-btn framed" @click="removeStep(pipelineSteps.length - 1)">Remove last</button>
        </div>
        <div class="dt-option-group">
          <label class="dt-label">
            <span>Font</span>
            <select v-model.number="fontSize" class="dt-select" aria-label="Font size">
              <option v-for="n in [11, 12, 13, 14, 15, 16, 18, 20]" :key="n" :value="n">{{ n }}</option>
            </select>
          </label>
          <label class="dt-label"><input v-model="wrap" class="dt-check" type="checkbox" /><span>Wrap</span></label>
          <label class="dt-label"><input v-model="sync" class="dt-check" type="checkbox" /><span>Sync scroll</span></label>
          <label class="dt-label"><input v-model="live" class="dt-check" type="checkbox" /><span>Live preview</span></label>
        </div>
        <span class="dt-grow" />
        <button type="button" class="dt-btn" data-testid="restore-defaults-btn" @click="restoreDefaults">Restore defaults</button>
        <button type="button" class="dt-btn accent" data-testid="options-done-btn" @click="closeOptions">Done</button>
      </div>

      <div v-if="search" class="dt-bar dt-finder" data-testid="finder-panel">
        <input
          ref="findBox"
          v-model="findText"
          class="dt-input"
          type="text"
          aria-label="Find text"
          placeholder="Find"
          @keydown.enter="findNext"
        />
        <button type="button" class="dt-btn" @click="findNext">Find next</button>
        <input
          ref="goBox"
          v-model.number="goLine"
          class="dt-input"
          type="number"
          min="1"
          aria-label="Line number"
          placeholder="Line"
          @keydown.enter="jumpToLine"
        />
        <button type="button" class="dt-btn" @click="jumpToLine">Go to line</button>
        <span class="dt-grow" />
        <button type="button" class="dt-btn" @click="closeSearch">Close</button>
      </div>
    </div>

    <div v-if="!result.ok && result.error && !stale" class="dt-bar dt-alert-bar danger">
      <AppIcon name="warning" :size="16" />
      <button
        type="button"
        class="dt-btn"
        role="alert"
        :disabled="result.errorOffset === null"
        :title="result.errorOffset !== null ? 'Jump to this position in the input' : undefined"
        data-testid="transform-error"
        @click="jumpToError"
      >
        {{ result.error }}
      </button>
    </div>

    <div v-if="result.warnings.length && !stale" class="dt-bar dt-alert-bar warning" data-testid="transform-warnings">
      <AppIcon name="info" :size="16" />
      <span>{{ result.warnings.join(' · ') }}</span>
    </div>

    <div ref="panesEl" class="dt-panes" :style="{ '--split': split + '%' }">
      <div class="dt-pane">
        <div class="dt-bar dt-title">
          <AppIcon :name="currentState.file ? 'doc' : 'edit-text'" :size="16" />
          <strong :title="currentState.file?.name">{{ currentState.file?.name || 'Input' }}</strong>
          <small v-if="currentState.text">{{ plural(lineCount, 'line') }}</small>
          <span class="dt-grow" />
          <button v-if="!currentState.text" type="button" class="dt-btn" aria-label="Paste" title="Paste" @click="paste">
            <AppIcon name="paste" :size="15" /><span class="word">Paste</span>
          </button>
          <button ref="findBtn" type="button" class="dt-btn" aria-label="Find" title="Find" @click="openSearch(false)">
            <AppIcon name="search" :size="15" />
          </button>
          <button
            type="button"
            class="dt-btn"
            :disabled="!currentState.text"
            aria-label="Copy input"
            title="Copy input"
            @click="copyInput"
          >
            <AppIcon name="copy" :size="15" /><span class="word">Copy input</span>
          </button>
        </div>
        <div class="dt-editor-wrap">
          <textarea
            id="u03-input"
            ref="inputEl"
            v-model="currentState.text"
            class="dt-textarea selectable"
            :class="{ wrap }"
            aria-label="Input text"
            :wrap="wrap ? 'soft' : 'off'"
            :spellcheck="false"
            autocapitalize="off"
            autocomplete="off"
            autocorrect="off"
            placeholder="Paste text, open a file or drop it here…"
            @scroll="onInputScroll"
            @click="updateCursor"
            @keyup="updateCursor"
            @select="updateCursor"
          />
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

      <div class="dt-pane">
        <div class="dt-bar dt-title">
          <AppIcon :name="activeMode === 'lines' ? 'align-left' : 'convert'" :size="16" />
          <strong>{{ stale ? 'Previous result' : 'Result' }}</strong>
          <span class="dt-grow" />
          <button
            type="button"
            class="dt-btn"
            :disabled="!canUseOutput"
            aria-label="Use as input"
            title="Use as input"
            data-testid="use-as-input-btn"
            @click="useAsInput"
          >
            <AppIcon name="undo" :size="15" /><span class="word">Use as input</span>
          </button>
          <button type="button" class="dt-btn accent" :disabled="!canUseOutput" data-testid="copy-output-btn" @click="copyOutput">
            <AppIcon name="copy" :size="15" />Copy
          </button>
          <button
            type="button"
            class="dt-btn"
            :disabled="!canUseOutput || saving"
            aria-label="Save…"
            title="Save…"
            data-testid="save-output-btn"
            @click="saveOutput"
          >
            <AppIcon name="save" :size="15" /><span class="word">Save…</span>
          </button>
        </div>

        <div v-if="result.output" class="dt-editor-wrap">
          <pre
            ref="outputMirror"
            class="dt-mirror selectable"
            :class="{ wrap }"
            data-testid="preview-output"
            aria-hidden="true"
            >{{ result.output }}</pre>
          <textarea
            ref="outputEl"
            readonly
            class="dt-textarea overlay selectable"
            :class="{ wrap }"
            aria-label="Result"
            :value="result.output"
            :wrap="wrap ? 'soft' : 'off'"
            :spellcheck="false"
            @scroll="syncOutputMirror"
          />
        </div>

        <div v-else class="dt-blank">
          <span class="dt-emblem" :class="{ wrong: !result.ok && !stale }">
            <AppIcon :name="!result.ok && !stale ? 'warning' : activeMode === 'lines' ? 'align-left' : 'convert'" :size="26" />
          </span>
          <b>{{ stale ? 'Preview paused' : !result.ok && result.error ? 'Check the input' : 'Ready for your text' }}</b>
          <template v-if="!currentState.text">
            <span>Drop a text file or paste text. Choose file encodings in Options.</span>
            <span class="dt-starts">
              <button type="button" class="dt-btn accent" @click="openFile">
                <AppIcon name="open" :size="15" />Choose a file…
              </button>
              <button type="button" class="dt-btn framed" @click="loadExample">
                <AppIcon name="doc" :size="15" />Try an example
              </button>
            </span>
            <span class="dt-keys" aria-hidden="true">
              <kbd>{{ keyName('Mod+F') }}</kbd> Find <kbd>{{ keyName('Mod+G') }}</kbd> Line <kbd>{{ keyName('Mod+S') }}</kbd> Save
            </span>
          </template>
          <span v-else-if="stale">Choose Process or turn Live back on to update the result.</span>
          <span v-else-if="!result.ok">The result appears as soon as the input can be decoded.</span>
        </div>
      </div>
    </div>

    <footer class="dt-bar dt-status" role="status" aria-live="polite" data-testid="devtools-status">
      <span v-if="status">{{ status }}</span>
      <span v-else-if="stale" class="dt-chip warn">Preview paused</span>
      <span v-else-if="!result.ok && result.error" class="dt-chip invalid">1 error</span>
      <span v-else-if="currentState.text" class="dt-chip valid">✓ Valid</span>
      <span v-else>Open · {{ readEncoding === 'auto' ? 'Auto' : encodings[readEncoding] }}</span>
      <span v-if="result.warnings.length && !stale" class="dt-chip warn">
        {{ plural(result.warnings.length, 'warning') }}
      </span>
      <template v-if="currentState.text">
        <span title="Text size in UTF-8">In {{ bytes(result.inputBytes) }}</span>
        <span v-if="!stale && result.ok" title="Text size in UTF-8">Out {{ bytes(result.outputBytes) }}</span
        ><span>Save · {{ encodings[writeEncoding] }}</span>
      </template>
      <span class="dt-grow" />
      <span>Ln {{ currentState.line }} · Col {{ currentState.column }}</span>
    </footer>
  </section>
</template>

<style scoped src="./workspace.css"></style>
