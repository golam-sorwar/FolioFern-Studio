<script setup lang="ts">
/** Hideable offline Developer Tools workspace (U01–U08) with explicit local copy/save and strict privacy defaults. */
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue';
import { asError, call } from '@/lib/bridge';
import { unsaved } from '@/lib/store';
import { explain } from '@/lib/format';
import { REGEX_TEXT_LIMIT } from '@/lib/regex';
import {
  UNVERIFIED_JWT_BADGE,
  buildCssGradient,
  buildVCardPayload,
  buildWifiPayload,
  compareEnvTexts,
  convertCssUnitsAll,
  copyToClipboard,
  decodeJwtUnverified,
  describeCronExpression,
  devToolById,
  formatEnvDiffPreview,
  formatJsonLocal,
  generateCodeFromJson,
  generateUuidV4,
  inspectHar,
  invokeDevTool,
  lookRegex,
  readTimestamp,
  sanitizeInertMarkup,
  searchDevTools,
  transformTextLocal,
  validateEan13,
  wcagContrast,
  type CssUnit,
  type DevToolId,
  type GradientType,
  type RegexResult,
  type TimeUnit,
} from '@/lib/devtools';

const props = withDefaults(
  defineProps<{
    id?: string;
    initialTool?: DevToolId;
    hidden?: boolean;
  }>(),
  {
    id: 'devtools',
    initialTool: 'structured',
    hidden: false,
  },
);

const emit = defineEmits<{
  'update:hidden': [hidden: boolean];
}>();

const isHidden = ref<boolean>(props.hidden);
const searchQuery = ref('');
const activeToolId = ref<DevToolId>(props.initialTool);
const statusMessage = ref('');
const saving = ref(false);

watch(
  () => props.hidden,
  (next) => {
    isHidden.value = next;
  },
);
watch(
  () => props.initialTool,
  (next) => {
    if (next) activeToolId.value = next;
  },
);

function toggleHidden() {
  isHidden.value = !isHidden.value;
  emit('update:hidden', isHidden.value);
}

const filteredTools = computed(() => searchDevTools(searchQuery.value));
const activeTool = computed(() => devToolById(activeToolId.value));

function selectTool(id: DevToolId) {
  activeToolId.value = id;
  statusMessage.value = '';
}

function onSidebarKeydown(event: KeyboardEvent, index: number) {
  const list = filteredTools.value;
  if (list.length === 0) return;
  let nextIndex: number | null = null;
  if (event.key === 'ArrowDown') nextIndex = (index + 1) % list.length;
  else if (event.key === 'ArrowUp') nextIndex = (index - 1 + list.length) % list.length;
  else if (event.key === 'Home') nextIndex = 0;
  else if (event.key === 'End') nextIndex = list.length - 1;
  if (nextIndex === null) return;
  event.preventDefault();
  const next = list[nextIndex];
  if (next) {
    selectTool(next.id);
    const el = document.getElementById(`devtool-tab-${next.id}`);
    el?.focus();
  }
}

/* ─────────────────────────── U01: Structured Data ─────────────────────────── */
const u01Mode = ref<'format' | 'minify' | 'compare'>('format');
const u01Input = ref('');
const u01Secondary = ref('');

/** Names written twice are kept, but whatever reads the JSON next may keep only one. */
function repeatNote(...lists: string[][]): string {
  const names = [...new Set(lists.flat())].map((n) => `“${n}”`);
  if (!names.length) return '';
  return `${names.join(', ')} ${names.length > 1 ? 'are' : 'is'} written more than once in one object. Nothing was removed.`;
}

const u01Preview = computed(() => {
  if (!u01Input.value.trim()) return { text: '', error: '', note: '' };
  if (u01Mode.value !== 'compare') {
    const res = formatJsonLocal(u01Input.value, u01Mode.value === 'format' ? 2 : 0);
    return { text: res.output, error: res.error ?? '', note: repeatNote(res.repeated) };
  }
  const left = formatJsonLocal(u01Input.value, 2);
  const right = formatJsonLocal(u01Secondary.value || '{}', 2);
  if (!left.ok) return { text: '', error: `Left input: ${left.error}`, note: '' };
  if (!right.ok) return { text: '', error: `Right input: ${right.error}`, note: '' };
  const lLines = left.output.split('\n');
  const rLines = right.output.split('\n');
  const max = Math.max(lLines.length, rLines.length);
  const diff: string[] = [];
  for (let i = 0; i < max; i += 1) {
    const l = lLines[i];
    const r = rLines[i];
    if (l === r) diff.push(`  ${l ?? ''}`);
    else {
      if (l !== undefined) diff.push(`- ${l}`);
      if (r !== undefined) diff.push(`+ ${r}`);
    }
  }
  return { text: diff.join('\n'), error: '', note: repeatNote(left.repeated, right.repeated) };
});

/* ─────────────────────────── U02: Code from JSON ─────────────────────────── */
const u02Target = ref<'typescript' | 'dart' | 'php' | 'sql'>('typescript');
const u02TypeName = ref('InvoiceRecord');
const u02Input = ref('');

const u02Preview = computed(() => {
  if (!u02Input.value.trim()) return { text: '', error: '' };
  const res = generateCodeFromJson(u02Input.value, u02Target.value, u02TypeName.value);
  return { text: res.output, error: res.error ?? '' };
});

/* ─────────────────────────── U03: Text & Encoding ─────────────────────────── */
const u03Mode = ref<'base64-encode' | 'base64-decode' | 'url-encode' | 'url-decode' | 'html-escape' | 'unicode' | 'sort-dedup'>(
  'base64-encode',
);
const u03Input = ref('');

const u03Preview = computed(() => {
  if (!u03Input.value) return { text: '', error: '' };
  const res = transformTextLocal(u03Input.value, u03Mode.value);
  return { text: res.output, error: res.error ?? '' };
});

/* ─────────────────────────── U04: Utilities ─────────────────────────── */
const u04Mode = ref<'regex' | 'uuid' | 'timestamp' | 'cron'>('regex');
const u04Input = ref('');
const u04Pattern = ref('');
const u04Flags = ref('g');
const u04UuidList = ref<string[]>([]);
const u04Timestamp = ref('1735689600');
const u04Unit = ref<TimeUnit>('auto');
const u04Cron = ref('0 9 * * 1-5');
const u04Found = ref<RegexResult | null>(null);
const u04Searching = ref(false);
let stopSearch = () => {};

watch([u04Pattern, u04Input, u04Flags], () => {
  stopSearch();
  u04Found.value = null;
  u04Searching.value = Boolean(u04Pattern.value);
  if (!u04Pattern.value) return;
  const search = lookRegex(u04Pattern.value, u04Input.value, u04Flags.value);
  stopSearch = search.stop;
  void search.answer.then((found) => {
    u04Found.value = found;
    u04Searching.value = false;
  });
});
onBeforeUnmount(() => stopSearch());

function createUuidBatch() {
  u04UuidList.value = Array.from({ length: 5 }, () => generateUuidV4());
}

const u04Preview = computed(() => {
  if (u04Mode.value === 'regex') {
    const res = u04Found.value;
    if (!res) return { text: u04Pattern.value ? '' : 'No matches.', error: '' };
    if (!res.ok) return { text: '', error: res.error ?? 'Invalid pattern' };
    const lines = res.matches.map(
      (m, idx) => `#${idx + 1} @${m.index}: ${m.match}${m.groups.length ? `  groups=[${m.groups.join(', ')}]` : ''}`,
    );
    if (!lines.length) lines.push('No matches.');
    if (res.truncated) lines.push('... more matches are not listed');
    if (res.cut) lines.push(`Only the first ${REGEX_TEXT_LIMIT.toLocaleString('en-US')} characters were searched.`);
    return { text: lines.join('\n'), error: '' };
  }
  if (u04Mode.value === 'uuid') {
    return { text: u04UuidList.value.join('\n'), error: '' };
  }
  if (u04Mode.value === 'timestamp') {
    if (!u04Timestamp.value.trim()) return { text: '', error: '' };
    const res = readTimestamp(u04Timestamp.value, u04Unit.value);
    if (!res.ok) return { text: '', error: res.error };
    const d = new Date(res.ms);
    const how = u04Unit.value === 'auto' ? 'judged from the size of the number' : 'as chosen';
    const lines = [`Read as: ${res.unit}, ${how}`, `UTC: ${d.toISOString()}`, `Local: ${d.toLocaleString()}`];
    lines.push(`Seconds: ${res.ms / 1000}`, `Milliseconds: ${res.ms}`);
    return { text: lines.join('\n'), error: '' };
  }
  if (!u04Cron.value.trim()) return { text: '', error: '' };
  const cronRes = describeCronExpression(u04Cron.value);
  return { text: cronRes.summary, error: cronRes.error ?? '' };
});

/* ─────────────────────────── U05: Logs & .env Compare ─────────────────────────── */
const u05Mode = ref<'env-compare' | 'logs'>('env-compare');
const u05LeftEnv = ref('');
const u05RightEnv = ref('');
const u05RevealSecrets = ref(false);
const u05LogText = ref('');
const u05LogFilter = ref<'ALL' | 'ERROR' | 'WARN' | 'INFO'>('ALL');

const u05EnvRows = computed(() =>
  compareEnvTexts(u05LeftEnv.value, u05RightEnv.value, { revealSecrets: u05RevealSecrets.value }),
);

const u05LogLines = computed(() => {
  const lines = u05LogText.value.replace(/\r\n/g, '\n').split('\n').filter(Boolean);
  if (u05LogFilter.value === 'ALL') return lines;
  return lines.filter((line) => line.toUpperCase().includes(u05LogFilter.value));
});

const u05PreviewText = computed(() => {
  if (u05Mode.value === 'env-compare') return formatEnvDiffPreview(u05EnvRows.value);
  return u05LogLines.value.join('\n');
});

/* ─────────────────────────── U06: HAR & JWT Inspector ─────────────────────────── */
const u06Mode = ref<'jwt' | 'har'>('jwt');
const u06JwtInput = ref('');
const u06HarInput = ref('');
const u06RevealHarSecrets = ref(false);
const u06RevealHarBodies = ref(false);

const harStart = ref(0);
const harSize = 100;
watch(
  u06HarInput,
  () => {
    harStart.value = 0;
    u06RevealHarSecrets.value = false;
    u06RevealHarBodies.value = false;
  },
  { flush: 'sync' },
);
const u06JwtResult = computed(() => decodeJwtUnverified(u06JwtInput.value));
const u06HarResult = computed(() =>
  inspectHar(u06HarInput.value, {
    revealSecrets: u06RevealHarSecrets.value,
    revealBodies: u06RevealHarBodies.value,
  }),
);

const u06PreviewText = computed(() => {
  if (u06Mode.value === 'jwt') {
    const r = u06JwtResult.value;
    if (!r.valid) return '';
    const head = `"warning":${JSON.stringify(r.warning)},"verified":false,"algorithm":${JSON.stringify(r.algorithm)}`;
    return formatJsonLocal(`{${head},"header":${r.headerJson},"payload":${r.payloadJson}}`).output;
  }
  const h = u06HarResult.value;
  if (!h.ok) return '';
  return JSON.stringify(h.entries.slice(harStart.value, harStart.value + harSize), null, 2);
});

/* ─────────────────────────── U07: Design & Web Helpers ─────────────────────────── */
const u07Mode = ref<'contrast' | 'gradient' | 'units' | 'inert-html'>('contrast');
const u07Fg = ref('#1b263b');
const u07Bg = ref('#f4f6f5');
const u07Contrast = computed(() => wcagContrast(u07Fg.value, u07Bg.value));

const u07Gradient = reactive<{ type: GradientType; angle: number; startColor: string; endColor: string }>({
  type: 'linear',
  angle: 135,
  startColor: '#0d5c36',
  endColor: '#4ed98a',
});
const u07GradientCss = computed(() =>
  buildCssGradient({
    type: u07Gradient.type,
    angle: u07Gradient.angle,
    stops: [
      { color: u07Gradient.startColor, position: 0 },
      { color: u07Gradient.endColor, position: 100 },
    ],
  }),
);

const u07UnitVal = ref(16);
const u07UnitFrom = ref<CssUnit>('px');
const u07RootPx = ref(16);
const u07ConvertedUnits = computed(() => convertCssUnitsAll(u07UnitVal.value, u07UnitFrom.value, { rootPx: u07RootPx.value }));

const u07MarkupInput = ref('');
const u07InertResult = computed(() => sanitizeInertMarkup(u07MarkupInput.value));

const u07PreviewText = computed(() => {
  if (u07Mode.value === 'contrast') {
    const c = u07Contrast.value;
    if (!c) return '';
    return `${c.foreground} on ${c.background} — Contrast ${c.ratio}:1 (AA normal: ${c.aaNormal ? 'Pass' : 'Fail'}, AAA normal: ${c.aaaNormal ? 'Pass' : 'Fail'})`;
  }
  if (u07Mode.value === 'gradient') return `background-image: ${u07GradientCss.value};`;
  if (u07Mode.value === 'units') {
    const u = u07ConvertedUnits.value;
    return `px: ${u.px}\nrem: ${u.rem}\nem: ${u.em}\npt: ${u.pt}\nvw: ${u.vw}\nvh: ${u.vh}`;
  }
  return u07InertResult.value.html;
});

/* ─────────────────────────── U08: QR & Barcodes ─────────────────────────── */
const u08Mode = ref<'ean13' | 'code128' | 'wifi' | 'vcard' | 'url'>('ean13');
const u08EanInput = ref('');
const u08EanResult = computed(() => validateEan13(u08EanInput.value));
const u08BarText = ref('');

const emptyWifi = () => ({ ssid: '', password: '', security: 'WPA' as 'WPA' | 'WEP' | 'nopass', hidden: false });
const emptyVCard = () => ({ name: '', org: '', email: '', phone: '' });
const u08Wifi = reactive(emptyWifi());
const u08VCard = reactive(emptyVCard());
const u08UrlPlain = ref('');

const u08PreviewText = computed(() => {
  if (u08Mode.value === 'ean13') {
    const r = u08EanResult.value;
    if (!u08EanInput.value.trim()) return '';
    return r.valid
      ? `EAN-13 valid: ${r.digits} (check digit ${r.actualCheckDigit})`
      : `EAN-13 invalid: ${r.error ?? 'check digit mismatch'}`;
  }
  if (u08Mode.value === 'code128') return u08BarText.value;
  if (u08Mode.value === 'wifi') {
    if (!u08Wifi.ssid) return '';
    return buildWifiPayload(u08Wifi.ssid, u08Wifi.password, u08Wifi.security, u08Wifi.hidden);
  }
  // A contact card has to have a name.
  if (u08Mode.value === 'vcard') return u08VCard.name.trim() ? buildVCardPayload(u08VCard) : '';
  return u08UrlPlain.value.trim();
});

/** What the code in front holds; null when there is nothing to draw. */
const u08Code = computed(() => {
  if (activeToolId.value !== 'codes') return null;
  if (u08Mode.value === 'ean13') {
    return u08EanResult.value.valid ? { symbology: 'ean13', payload: u08EanResult.value.digits } : null;
  }
  const symbology = u08Mode.value === 'code128' ? 'code128' : 'qr';
  return u08PreviewText.value ? { symbology, payload: u08PreviewText.value } : null;
});
// Typed or pasted text is lost with the tab, so closing and restarting ask first. An empty page does not.
const holdsText = () =>
  [u01Input, u01Secondary, u02Input, u03Input, u04Input, u04Pattern, u05LeftEnv, u05RightEnv, u05LogText]
    .concat([u06JwtInput, u06HarInput, u07MarkupInput, u08EanInput, u08BarText, u08UrlPlain])
    .some((field) => !!field.value) || [u08Wifi.ssid, u08Wifi.password, ...Object.values(u08VCard)].some((value) => !!value);
unsaved.set(props.id, holdsText);
onBeforeUnmount(() => unsaved.delete(props.id));
const u08Svg = ref('');
const u08CodeError = ref('');
let drawing = 0;

// The program draws the picture, so the one shown and the one saved are the same.
watch(
  () => JSON.stringify(u08Code.value),
  async () => {
    const turn = ++drawing;
    const code = u08Code.value;
    u08Svg.value = '';
    u08CodeError.value = '';
    if (!code) return;
    try {
      const made = await invokeDevTool<{ svg: string }>('devtools.code', code);
      if (turn === drawing) u08Svg.value = made.svg;
    } catch (e) {
      if (turn === drawing) u08CodeError.value = explain(asError(e)).title;
    }
  },
  { immediate: true },
);

/* ─────────────────────────── Shared actions (Load Example, Clear, Explicit Copy, Save) ─────────────────────────── */

const currentPreviewText = computed(() => {
  switch (activeToolId.value) {
    case 'structured':
      return u01Preview.value.text;
    case 'codegen':
      return u02Preview.value.text;
    case 'text':
      return u03Preview.value.text;
    case 'utilities':
      return u04Preview.value.text;
    case 'logs-env':
      return u05PreviewText.value;
    case 'http-jwt':
      return u06PreviewText.value;
    case 'design':
      return u07PreviewText.value;
    case 'codes':
      return u08PreviewText.value;
  }
});

function loadExampleForActiveTool() {
  const ex = activeTool.value.example;
  statusMessage.value = `Loaded example: ${ex.label}.`;
  switch (activeToolId.value) {
    case 'structured':
      u01Mode.value = 'format';
      u01Input.value = ex.input;
      u01Secondary.value = ex.secondaryInput ?? '';
      break;
    case 'codegen':
      u02Target.value = 'typescript';
      u02Input.value = ex.input;
      break;
    case 'text':
      u03Mode.value = 'base64-encode';
      u03Input.value = ex.input;
      break;
    case 'utilities':
      u04Mode.value = 'regex';
      u04Input.value = ex.input;
      u04Pattern.value = ex.secondaryInput ?? '';
      break;
    case 'logs-env':
      u05Mode.value = 'env-compare';
      u05RevealSecrets.value = false;
      u05LeftEnv.value = ex.input;
      u05RightEnv.value = ex.secondaryInput ?? '';
      break;
    case 'http-jwt':
      u06JwtInput.value = ex.input;
      u06HarInput.value = ex.secondaryInput ?? '';
      u06RevealHarSecrets.value = false;
      u06RevealHarBodies.value = false;
      break;
    case 'design':
      u07Mode.value = 'inert-html';
      u07MarkupInput.value = ex.input;
      break;
    case 'codes':
      u08Mode.value = 'ean13';
      u08EanInput.value = ex.input;
      break;
  }
}

function clearActiveTool() {
  statusMessage.value = '';
  switch (activeToolId.value) {
    case 'structured':
      u01Input.value = '';
      u01Secondary.value = '';
      break;
    case 'codegen':
      u02Input.value = '';
      u02TypeName.value = 'InvoiceRecord';
      break;
    case 'text':
      u03Input.value = '';
      break;
    case 'utilities':
      u04Input.value = '';
      u04Pattern.value = '';
      u04Flags.value = 'g';
      u04UuidList.value = [];
      u04Timestamp.value = '';
      u04Unit.value = 'auto';
      u04Cron.value = '';
      break;
    case 'logs-env':
      u05LeftEnv.value = '';
      u05RightEnv.value = '';
      u05LogText.value = '';
      u05LogFilter.value = 'ALL';
      u05RevealSecrets.value = false;
      break;
    case 'http-jwt':
      u06JwtInput.value = '';
      u06HarInput.value = '';
      u06RevealHarSecrets.value = false;
      u06RevealHarBodies.value = false;
      break;
    case 'design':
      u07MarkupInput.value = '';
      u07Fg.value = '#1b263b';
      u07Bg.value = '#f4f6f5';
      Object.assign(u07Gradient, { type: 'linear', angle: 135, startColor: '#0d5c36', endColor: '#4ed98a' });
      u07UnitVal.value = 16;
      u07UnitFrom.value = 'px';
      u07RootPx.value = 16;
      break;
    case 'codes':
      u08EanInput.value = '';
      u08BarText.value = '';
      u08UrlPlain.value = '';
      Object.assign(u08Wifi, emptyWifi());
      Object.assign(u08VCard, emptyVCard());
      break;
  }
}

function outputText() {
  if (activeToolId.value !== 'http-jwt' || u06Mode.value !== 'har') return currentPreviewText.value;
  const h = u06RevealHarSecrets.value || u06RevealHarBodies.value ? inspectHar(u06HarInput.value) : u06HarResult.value;
  return h.ok ? JSON.stringify(h.entries, null, 2) : '';
}

/** Explicit user-triggered copy ONLY. Never called automatically. */
async function handleExplicitCopy() {
  const res = await copyToClipboard(outputText(), true);
  statusMessage.value = res.ok ? 'Copied output to clipboard.' : (res.reason ?? 'Could not copy.');
}

/** Asks where to save, then has the program write the file there. */
async function saveThrough(name: string, kind: string, params: Record<string, unknown>) {
  saving.value = true;
  try {
    const grant = await call('pickSave', { name });
    if (!grant) {
      statusMessage.value = 'Save cancelled.';
      return;
    }
    await invokeDevTool(kind, params, [], grant.grant);
    statusMessage.value = 'Saved output locally.';
  } catch (e) {
    statusMessage.value = explain(asError(e)).title;
  } finally {
    saving.value = false;
  }
}

async function handleSaveOutput() {
  const content = outputText();
  if (!content) {
    statusMessage.value = 'Nothing to save yet.';
    return;
  }
  await saveThrough(`${activeToolId.value}-output.txt`, 'devtools.save', { tool: activeToolId.value, content });
}

async function handleSaveCode(format: 'svg' | 'png') {
  // Taken before the dialog opens, so that what is saved is what was on the screen.
  const code = u08Code.value;
  if (!code) return;
  await saveThrough(`${code.symbology === 'qr' ? 'qr-code' : code.symbology}.${format}`, 'devtools.code', { ...code, format });
}

defineExpose({
  activeToolId,
  isHidden,
  u05RevealSecrets,
  u06RevealHarSecrets,
  u06RevealHarBodies,
  loadExampleForActiveTool,
  handleExplicitCopy,
});
</script>

<template>
  <section class="devtools-shell" aria-label="Developer Tools Workspace">
    <header class="devtools-header">
      <div class="row">
        <h2>Developer Tools</h2>
        <span class="chip">Offline</span>
        <span class="muted header-note">Local only — clipboard never read or written automatically</span>
      </div>
      <div class="row">
        <button
          type="button"
          class="btn quiet"
          :aria-expanded="!isHidden"
          aria-controls="devtools-workspace-body"
          data-testid="toggle-devtools-btn"
          @click="toggleHidden"
        >
          {{ isHidden ? 'Show Developer Tools' : 'Hide panel' }}
        </button>
      </div>
    </header>

    <div v-if="!isHidden" id="devtools-workspace-body" class="devtools-body">
      <aside class="devtools-sidebar scroll" aria-label="Developer tool picker">
        <div class="sidebar-search">
          <label class="sr" for="devtools-search">Search developer tools</label>
          <input
            id="devtools-search"
            v-model="searchQuery"
            type="search"
            class="input"
            placeholder="Filter tools"
            data-testid="devtools-search-input"
          />
        </div>

        <nav class="tool-list" role="tablist" aria-orientation="vertical" aria-label="Developer tools">
          <button
            v-for="(tool, index) in filteredTools"
            :id="`devtool-tab-${tool.id}`"
            :key="tool.id"
            type="button"
            role="tab"
            :aria-selected="activeToolId === tool.id"
            :aria-controls="`devtool-panel-${tool.id}`"
            :tabindex="activeToolId === tool.id ? 0 : -1"
            class="tool-item"
            :class="{ active: activeToolId === tool.id }"
            :data-testid="`tool-tab-${tool.id}`"
            @click="selectTool(tool.id)"
            @keydown="onSidebarKeydown($event, index)"
          >
            <span class="tool-head">
              <span class="tool-title">{{ tool.title }}</span>
            </span>
            <span class="tool-cat">{{ tool.category }}</span>
          </button>
        </nav>

        <p v-if="filteredTools.length === 0" class="muted empty-search" role="status">
          No matching tool. Clear the filter to show all 8 tools.
        </p>
      </aside>

      <main
        :id="`devtool-panel-${activeTool.id}`"
        class="devtools-main scroll"
        role="tabpanel"
        :aria-labelledby="`devtool-tab-${activeTool.id}`"
      >
        <div class="tool-topbar">
          <div class="stack topbar-info">
            <div class="row wrap">
              <h3>{{ activeTool.title }}</h3>
              <span v-if="activeTool.id === 'logs-env'" class="privacy-badge warn" data-testid="env-privacy-badge">
                {{ u05RevealSecrets ? 'Secrets revealed locally' : 'Secrets masked by default' }}
              </span>
              <span
                v-if="activeTool.id === 'http-jwt' && u06Mode === 'jwt'"
                class="privacy-badge danger"
                data-testid="jwt-unverified-badge"
              >
                {{ UNVERIFIED_JWT_BADGE }}
              </span>
              <span
                v-if="activeTool.id === 'http-jwt' && u06Mode === 'har'"
                class="privacy-badge warn"
                data-testid="har-privacy-badge"
              >
                Copy and Save include all entries with secrets and bodies masked
              </span>
              <span v-if="activeTool.id === 'design'" class="privacy-badge warn" data-testid="design-privacy-badge">
                Inert preview — scripts &amp; remote resources blocked
              </span>
              <span v-if="activeTool.id === 'codes'" class="privacy-badge warn" data-testid="codes-privacy-badge">
                Preview only — links &amp; Wi-Fi never opened automatically
              </span>
            </div>
            <p class="hint">{{ activeTool.summary }}</p>
          </div>
          <div class="row">
            <button type="button" class="btn" data-testid="load-example-btn" @click="loadExampleForActiveTool">
              Load example
            </button>
            <button type="button" class="btn quiet" @click="clearActiveTool">Clear</button>
          </div>
        </div>

        <!-- ─────────────── U01: Structured Data ─────────────── -->
        <div v-if="activeToolId === 'structured'" class="workspace-grid">
          <div class="pane">
            <div class="row wrap">
              <button type="button" class="btn pill" :aria-pressed="u01Mode === 'format'" @click="u01Mode = 'format'">
                Format
              </button>
              <button type="button" class="btn pill" :aria-pressed="u01Mode === 'minify'" @click="u01Mode = 'minify'">
                Minify
              </button>
              <button type="button" class="btn pill" :aria-pressed="u01Mode === 'compare'" @click="u01Mode = 'compare'">
                Compare
              </button>
            </div>
            <label class="label" for="u01-input">Input JSON</label>
            <textarea
              id="u01-input"
              v-model="u01Input"
              class="input code-area selectable"
              rows="8"
              placeholder='{"key":"value"}'
            />
            <template v-if="u01Mode === 'compare'">
              <label class="label" for="u01-secondary">Compare against JSON</label>
              <textarea
                id="u01-secondary"
                v-model="u01Secondary"
                class="input code-area selectable"
                rows="6"
                placeholder='{"key":"next"}'
              />
            </template>
          </div>
          <div class="pane">
            <span class="label">Preview</span>
            <p v-if="u01Preview.error" class="bad" role="alert">{{ u01Preview.error }}</p>
            <p v-if="u01Preview.note" class="hint" role="status">{{ u01Preview.note }}</p>
            <p v-if="u01Mode === 'compare'" class="hint">Compared as written: 1.0 and 1 count as different.</p>
            <pre class="preview-box selectable" data-testid="preview-output">{{
              u01Preview.text || 'Enter JSON or load an example.'
            }}</pre>
          </div>
        </div>

        <!-- ─────────────── U02: Schema & Codegen ─────────────── -->
        <div v-else-if="activeToolId === 'codegen'" class="workspace-grid">
          <div class="pane">
            <div class="row wrap">
              <button type="button" class="btn pill" :aria-pressed="u02Target === 'typescript'" @click="u02Target = 'typescript'">
                TypeScript
              </button>
              <button type="button" class="btn pill" :aria-pressed="u02Target === 'dart'" @click="u02Target = 'dart'">
                Dart
              </button>
              <button type="button" class="btn pill" :aria-pressed="u02Target === 'php'" @click="u02Target = 'php'">PHP</button>
              <button type="button" class="btn pill" :aria-pressed="u02Target === 'sql'" @click="u02Target = 'sql'">
                SQL INSERT
              </button>
            </div>
            <div class="field">
              <label class="label" for="u02-name">Type or table name</label>
              <input id="u02-name" v-model="u02TypeName" class="input" type="text" />
            </div>
            <label class="label" for="u02-input">Sample JSON object or array</label>
            <textarea
              id="u02-input"
              v-model="u02Input"
              class="input code-area selectable"
              rows="8"
              placeholder='[{"id":1,"name":"Alpha"}]'
            />
          </div>
          <div class="pane">
            <span class="label">Generated {{ u02Target.toUpperCase() }} preview</span>
            <p v-if="u02Preview.error" class="bad" role="alert">{{ u02Preview.error }}</p>
            <p v-if="u02Target === 'sql'" class="hint">Quoted as standard SQL, as PostgreSQL and SQLite read it.</p>
            <pre class="preview-box selectable" data-testid="preview-output">{{
              u02Preview.text || 'Provide a JSON sample to generate code.'
            }}</pre>
          </div>
        </div>

        <!-- ─────────────── U03: Text & Encoding ─────────────── -->
        <div v-else-if="activeToolId === 'text'" class="workspace-grid">
          <div class="pane">
            <div class="field">
              <label class="label" for="u03-mode">Transform</label>
              <select id="u03-mode" v-model="u03Mode" class="select">
                <option value="base64-encode">Base64 encode</option>
                <option value="base64-decode">Base64 decode</option>
                <option value="url-encode">URL encode</option>
                <option value="url-decode">URL decode</option>
                <option value="html-escape">HTML entities escape</option>
                <option value="unicode">Unicode code points</option>
                <option value="sort-dedup">Sort &amp; deduplicate lines</option>
              </select>
            </div>
            <label class="label" for="u03-input">Input text</label>
            <textarea
              id="u03-input"
              v-model="u03Input"
              class="input code-area selectable"
              rows="9"
              placeholder="Type or paste text…"
            />
          </div>
          <div class="pane">
            <span class="label">Preview</span>
            <p v-if="u03Preview.error" class="bad" role="alert">{{ u03Preview.error }}</p>
            <pre class="preview-box selectable" data-testid="preview-output">{{ u03Preview.text || 'Output appears here.' }}</pre>
          </div>
        </div>

        <!-- ─────────────── U04: Utilities ─────────────── -->
        <div v-else-if="activeToolId === 'utilities'" class="workspace-grid">
          <div class="pane">
            <div class="row wrap">
              <button type="button" class="btn pill" :aria-pressed="u04Mode === 'regex'" @click="u04Mode = 'regex'">Regex</button>
              <button type="button" class="btn pill" :aria-pressed="u04Mode === 'uuid'" @click="u04Mode = 'uuid'">UUID v4</button>
              <button type="button" class="btn pill" :aria-pressed="u04Mode === 'timestamp'" @click="u04Mode = 'timestamp'">
                Unix Time
              </button>
              <button type="button" class="btn pill" :aria-pressed="u04Mode === 'cron'" @click="u04Mode = 'cron'">Cron</button>
            </div>

            <template v-if="u04Mode === 'regex'">
              <div class="row">
                <div class="field grow">
                  <label class="label" for="u04-pattern">Pattern (bounded)</label>
                  <input id="u04-pattern" v-model="u04Pattern" class="input code-line" type="text" placeholder="INV-(\\d+)" />
                </div>
                <div class="field flags-field">
                  <label class="label" for="u04-flags">Flags</label>
                  <input id="u04-flags" v-model="u04Flags" class="input code-line" type="text" />
                </div>
              </div>
              <label class="label" for="u04-input">Test text</label>
              <textarea id="u04-input" v-model="u04Input" class="input code-area selectable" rows="7" />
            </template>

            <template v-else-if="u04Mode === 'uuid'">
              <p class="hint">Generate local random UUID v4 identifiers offline.</p>
              <button type="button" class="btn primary" @click="createUuidBatch">Generate 5 UUIDs</button>
            </template>

            <template v-else-if="u04Mode === 'timestamp'">
              <div class="field">
                <label class="label" for="u04-ts">Unix timestamp (seconds or ms)</label>
                <input id="u04-ts" v-model="u04Timestamp" class="input code-line" type="text" />
              </div>
              <div class="field">
                <label class="label" for="u04-unit">Unit</label>
                <select id="u04-unit" v-model="u04Unit" class="select">
                  <option value="auto">Automatic</option>
                  <option value="seconds">Seconds</option>
                  <option value="milliseconds">Milliseconds</option>
                </select>
              </div>
            </template>

            <template v-else>
              <div class="field">
                <label class="label" for="u04-cron">5-field cron expression</label>
                <input id="u04-cron" v-model="u04Cron" class="input code-line" type="text" placeholder="0 9 * * 1-5" />
              </div>
            </template>
          </div>
          <div class="pane">
            <span class="label">Preview</span>
            <p v-if="u04Preview.error" class="bad" role="alert">{{ u04Preview.error }}</p>
            <p v-if="u04Mode === 'regex' && u04Searching" class="hint" role="status">Searching…</p>
            <pre class="preview-box selectable" data-testid="preview-output">{{
              u04Preview.text || 'Run a utility to preview results.'
            }}</pre>
          </div>
        </div>

        <!-- ─────────────── U05: Logs & .env Compare ─────────────── -->
        <div v-else-if="activeToolId === 'logs-env'" class="workspace-grid">
          <div class="pane">
            <div class="row wrap">
              <button type="button" class="btn pill" :aria-pressed="u05Mode === 'env-compare'" @click="u05Mode = 'env-compare'">
                .env Compare
              </button>
              <button type="button" class="btn pill" :aria-pressed="u05Mode === 'logs'" @click="u05Mode = 'logs'">
                Log Filter
              </button>
            </div>

            <template v-if="u05Mode === 'env-compare'">
              <label class="check-row">
                <input v-model="u05RevealSecrets" type="checkbox" data-testid="env-reveal-checkbox" />
                <span>Reveal secret values (masked by default)</span>
              </label>
              <label class="label" for="u05-left">Left .env</label>
              <textarea id="u05-left" v-model="u05LeftEnv" class="input code-area selectable" rows="5" />
              <label class="label" for="u05-right">Right .env</label>
              <textarea id="u05-right" v-model="u05RightEnv" class="input code-area selectable" rows="5" />
            </template>

            <template v-else>
              <div class="field">
                <label class="label" for="u05-level">Level filter</label>
                <select id="u05-level" v-model="u05LogFilter" class="select">
                  <option value="ALL">All lines</option>
                  <option value="ERROR">ERROR</option>
                  <option value="WARN">WARN</option>
                  <option value="INFO">INFO</option>
                </select>
              </div>
              <label class="label" for="u05-logs">Log lines</label>
              <textarea id="u05-logs" v-model="u05LogText" class="input code-area selectable" rows="8" />
            </template>
          </div>
          <div class="pane">
            <span class="label">Preview</span>
            <pre class="preview-box selectable" data-testid="preview-output">{{ u05PreviewText }}</pre>
          </div>
        </div>

        <!-- ─────────────── U06: HAR & JWT Inspector ─────────────── -->
        <div v-else-if="activeToolId === 'http-jwt'" class="workspace-grid">
          <div class="pane">
            <div class="row wrap">
              <button
                type="button"
                class="btn pill"
                :aria-pressed="u06Mode === 'jwt'"
                data-testid="u06-mode-jwt"
                @click="u06Mode = 'jwt'"
              >
                JWT Decoder
              </button>
              <button
                type="button"
                class="btn pill"
                :aria-pressed="u06Mode === 'har'"
                data-testid="u06-mode-har"
                @click="u06Mode = 'har'"
              >
                HAR Inspector
              </button>
            </div>

            <template v-if="u06Mode === 'jwt'">
              <label class="label" for="u06-jwt">JWT token (decoded locally, never sent anywhere)</label>
              <textarea
                id="u06-jwt"
                v-model="u06JwtInput"
                class="input code-area selectable"
                rows="7"
                placeholder="eyJhbGci..."
              />
            </template>

            <template v-else>
              <div class="stack tight">
                <label class="check-row">
                  <input v-model="u06RevealHarSecrets" type="checkbox" data-testid="har-reveal-secrets" />
                  <span>Reveal authorization, cookies, and query secrets</span>
                </label>
                <label class="check-row">
                  <input v-model="u06RevealHarBodies" type="checkbox" data-testid="har-reveal-bodies" />
                  <span>Reveal request and response bodies</span>
                </label>
              </div>
              <label class="label" for="u06-har">Local HAR JSON</label>
              <textarea
                id="u06-har"
                v-model="u06HarInput"
                class="input code-area selectable"
                rows="7"
                placeholder='{"log":{"entries":[]}}'
              />
            </template>
          </div>
          <div class="pane">
            <span class="label">Preview</span>
            <template v-if="u06Mode === 'jwt'">
              <p v-if="!u06JwtResult.valid && u06JwtInput.trim()" class="bad" role="alert">{{ u06JwtResult.error }}</p>
              <pre class="preview-box selectable" data-testid="preview-output">{{
                u06PreviewText || 'Paste a JWT or load the synthetic example.'
              }}</pre>
            </template>
            <template v-else>
              <p v-if="u06HarResult.ok" class="hint" data-testid="har-mask-summary">
                Processed {{ u06HarResult.entries.length }} entries and {{ u06HarResult.headerCount }} headers. Masked
                {{ u06HarResult.maskedHeaderCount }} headers, {{ u06HarResult.maskedQueryCount }} URL values and
                {{ u06HarResult.maskedBodyCount }} bodies.
              </p>
              <p v-else-if="u06HarInput.trim()" class="bad" role="alert">{{ u06HarResult.error }}</p>
              <div v-if="u06HarResult.entries.length > harSize" class="row">
                <button type="button" class="btn" :disabled="!harStart" @click="harStart -= harSize">Previous</button>
                <span class="hint" role="status"
                  >Showing {{ harStart + 1 }}–{{ Math.min(harStart + harSize, u06HarResult.entries.length) }} ·
                  {{ Math.max(0, u06HarResult.entries.length - harStart - harSize) }} remaining</span
                >
                <button
                  type="button"
                  class="btn"
                  :disabled="harStart + harSize >= u06HarResult.entries.length"
                  @click="harStart += harSize"
                >
                  Next
                </button>
              </div>
              <pre class="preview-box selectable" data-testid="preview-output">{{
                u06PreviewText || 'Paste a HAR JSON capture or load the example.'
              }}</pre>
            </template>
          </div>
        </div>

        <!-- ─────────────── U07: Design & Web Helpers ─────────────── -->
        <div v-else-if="activeToolId === 'design'" class="workspace-grid">
          <div class="pane">
            <div class="row wrap">
              <button type="button" class="btn pill" :aria-pressed="u07Mode === 'contrast'" @click="u07Mode = 'contrast'">
                WCAG Contrast
              </button>
              <button type="button" class="btn pill" :aria-pressed="u07Mode === 'gradient'" @click="u07Mode = 'gradient'">
                Gradient
              </button>
              <button type="button" class="btn pill" :aria-pressed="u07Mode === 'units'" @click="u07Mode = 'units'">
                CSS Units
              </button>
              <button
                type="button"
                class="btn pill"
                :aria-pressed="u07Mode === 'inert-html'"
                data-testid="u07-mode-inert"
                @click="u07Mode = 'inert-html'"
              >
                Inert HTML/SVG
              </button>
            </div>

            <template v-if="u07Mode === 'contrast'">
              <div class="row">
                <div class="field grow">
                  <label class="label" for="u07-fg">Foreground hex</label>
                  <input id="u07-fg" v-model="u07Fg" class="input code-line" type="text" />
                </div>
                <div class="field grow">
                  <label class="label" for="u07-bg">Background hex</label>
                  <input id="u07-bg" v-model="u07Bg" class="input code-line" type="text" />
                </div>
              </div>
            </template>

            <template v-else-if="u07Mode === 'gradient'">
              <div class="row">
                <div class="field grow">
                  <label class="label" for="u07-gtype">Type</label>
                  <select id="u07-gtype" v-model="u07Gradient.type" class="select">
                    <option value="linear">Linear</option>
                    <option value="radial">Radial</option>
                    <option value="conic">Conic</option>
                  </select>
                </div>
                <div class="field grow">
                  <label class="label" for="u07-gangle">Angle (deg)</label>
                  <input id="u07-gangle" v-model.number="u07Gradient.angle" class="input" type="number" />
                </div>
              </div>
              <div class="row">
                <div class="field grow">
                  <label class="label" for="u07-gstart">Start colour</label>
                  <input id="u07-gstart" v-model="u07Gradient.startColor" class="input code-line" type="text" />
                </div>
                <div class="field grow">
                  <label class="label" for="u07-gend">End colour</label>
                  <input id="u07-gend" v-model="u07Gradient.endColor" class="input code-line" type="text" />
                </div>
              </div>
            </template>

            <template v-else-if="u07Mode === 'units'">
              <div class="row">
                <div class="field grow">
                  <label class="label" for="u07-uval">Value</label>
                  <input id="u07-uval" v-model.number="u07UnitVal" class="input" type="number" />
                </div>
                <div class="field grow">
                  <label class="label" for="u07-ufrom">Unit</label>
                  <select id="u07-ufrom" v-model="u07UnitFrom" class="select">
                    <option value="px">px</option>
                    <option value="rem">rem</option>
                    <option value="em">em</option>
                    <option value="pt">pt</option>
                    <option value="vw">vw</option>
                    <option value="vh">vh</option>
                  </select>
                </div>
                <div class="field grow">
                  <label class="label" for="u07-uroot">Root px</label>
                  <input id="u07-uroot" v-model.number="u07RootPx" class="input" type="number" min="1" />
                </div>
              </div>
            </template>

            <template v-else>
              <label class="label" for="u07-markup">HTML or SVG snippet (sanitized inertly)</label>
              <textarea id="u07-markup" v-model="u07MarkupInput" class="input code-area selectable" rows="8" />
            </template>
          </div>

          <div class="pane">
            <span class="label">Preview</span>
            <template v-if="u07Mode === 'contrast'">
              <div
                v-if="u07Contrast"
                class="contrast-swatch"
                :style="{ color: u07Contrast.foreground, backgroundColor: u07Contrast.background }"
              >
                <strong>Sample heading {{ u07Contrast.ratio }}:1</strong>
                <span
                  >AA Normal: {{ u07Contrast.aaNormal ? 'Pass' : 'Fail' }} · AAA Normal:
                  {{ u07Contrast.aaaNormal ? 'Pass' : 'Fail' }}</span
                >
              </div>
              <p v-else class="bad" role="alert">Enter valid 3- or 6-digit hex colours.</p>
            </template>
            <template v-else-if="u07Mode === 'gradient'">
              <div class="gradient-swatch" :style="{ backgroundImage: u07GradientCss }" aria-label="CSS gradient preview" />
            </template>
            <template v-else-if="u07Mode === 'inert-html'">
              <p class="hint" data-testid="inert-strip-stats">
                Blocked: {{ u07InertResult.blockedScripts }} script(s), {{ u07InertResult.blockedEvents }} event handler(s),
                {{ u07InertResult.blockedRemoteRefs }} remote/active reference(s),
                {{ u07InertResult.blockedDangerousTags }} active tag(s).
              </p>
            </template>
            <pre class="preview-box selectable" data-testid="preview-output">{{
              u07PreviewText || 'Adjust inputs or load an example.'
            }}</pre>
          </div>
        </div>

        <!-- ─────────────── U08: QR & Barcodes ─────────────── -->
        <div v-else class="workspace-grid codes scroll">
          <div class="pane">
            <div class="row wrap">
              <button type="button" class="btn pill" :aria-pressed="u08Mode === 'ean13'" @click="u08Mode = 'ean13'">
                EAN-13
              </button>
              <button type="button" class="btn pill" :aria-pressed="u08Mode === 'code128'" @click="u08Mode = 'code128'">
                Code 128
              </button>
              <button type="button" class="btn pill" :aria-pressed="u08Mode === 'wifi'" @click="u08Mode = 'wifi'">Wi-Fi</button>
              <button type="button" class="btn pill" :aria-pressed="u08Mode === 'vcard'" @click="u08Mode = 'vcard'">vCard</button>
              <button type="button" class="btn pill" :aria-pressed="u08Mode === 'url'" @click="u08Mode = 'url'">
                Link or text
              </button>
            </div>

            <template v-if="u08Mode === 'ean13'">
              <div class="field">
                <label class="label" for="u08-ean">13-digit EAN-13 barcode</label>
                <input id="u08-ean" v-model="u08EanInput" class="input code-line" type="text" placeholder="4006381333931" />
              </div>
            </template>

            <template v-else-if="u08Mode === 'code128'">
              <div class="field">
                <label class="label" for="u08-bar">Text for the barcode</label>
                <input
                  id="u08-bar"
                  v-model="u08BarText"
                  class="input code-line"
                  type="text"
                  placeholder="Up to 80 letters and digits"
                />
              </div>
            </template>

            <template v-else-if="u08Mode === 'wifi'">
              <div class="field">
                <label class="label" for="u08-ssid">Network SSID</label>
                <input id="u08-ssid" v-model="u08Wifi.ssid" class="input" type="text" placeholder="Network name" />
              </div>
              <div class="field">
                <label class="label" for="u08-pass">Password</label>
                <input id="u08-pass" v-model="u08Wifi.password" class="input" type="password" autocomplete="off" />
              </div>
              <div class="field">
                <label class="label" for="u08-sec">Security</label>
                <select id="u08-sec" v-model="u08Wifi.security" class="select">
                  <option value="WPA">WPA/WPA2</option>
                  <option value="WEP">WEP</option>
                  <option value="nopass">Open (none)</option>
                </select>
              </div>
            </template>

            <template v-else-if="u08Mode === 'vcard'">
              <div class="field">
                <label class="label" for="u08-vname">Full name</label>
                <input id="u08-vname" v-model="u08VCard.name" class="input" type="text" placeholder="Needed for a contact" />
              </div>
              <div class="field">
                <label class="label" for="u08-vorg">Organisation</label>
                <input id="u08-vorg" v-model="u08VCard.org" class="input" type="text" />
              </div>
              <div class="field">
                <label class="label" for="u08-vemail">Email</label>
                <input id="u08-vemail" v-model="u08VCard.email" class="input" type="text" placeholder="name@example.com" />
              </div>
              <div class="field">
                <label class="label" for="u08-vphone">Phone</label>
                <input id="u08-vphone" v-model="u08VCard.phone" class="input" type="tel" placeholder="Left out when empty" />
              </div>
            </template>

            <template v-else>
              <div class="field">
                <label class="label" for="u08-url">Link or text</label>
                <input id="u08-url" v-model="u08UrlPlain" class="input code-line" type="text" placeholder="https://example.com" />
              </div>
            </template>
          </div>
          <div class="pane">
            <span class="label">Code and what it holds</span>
            <p class="hint">Nothing is opened, visited or joined.</p>
            <p v-if="u08CodeError" class="bad" role="alert">{{ u08CodeError }}</p>
            <template v-if="u08Svg">
              <img
                class="code-image"
                data-testid="code-image"
                :src="`data:image/svg+xml,${encodeURIComponent(u08Svg)}`"
                :alt="u08Code?.symbology === 'qr' ? 'QR code' : 'Barcode'"
              />
              <div class="row">
                <button type="button" class="btn" :disabled="saving" data-testid="save-svg-btn" @click="handleSaveCode('svg')">
                  Save SVG…
                </button>
                <button type="button" class="btn" :disabled="saving" data-testid="save-png-btn" @click="handleSaveCode('png')">
                  Save PNG…
                </button>
              </div>
            </template>
            <pre class="preview-box selectable" data-testid="preview-output">{{
              u08PreviewText || 'Enter a code or load an example.'
            }}</pre>
          </div>
        </div>

        <footer class="action-bar">
          <span class="hint" role="status" aria-live="polite" data-testid="devtools-status">{{ statusMessage }}</span>
          <div class="row">
            <button
              type="button"
              class="btn primary"
              :disabled="!currentPreviewText"
              data-testid="copy-output-btn"
              @click="handleExplicitCopy"
            >
              Copy
            </button>
            <button
              type="button"
              class="btn"
              :disabled="!currentPreviewText || saving"
              data-testid="save-output-btn"
              @click="handleSaveOutput"
            >
              Save…
            </button>
          </div>
        </footer>
      </main>
    </div>
  </section>
</template>

<style scoped>
.code-image {
  align-self: center;
  max-width: 100%;
  max-height: 200px;
  width: auto;
  height: auto;
}
.devtools-shell {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  background: var(--canvas);
  color: var(--ink);
}

.devtools-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 16px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
  flex: none;
}

.header-note {
  font-size: 12.5px;
}

.chip {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11.5px;
  font-weight: 600;
  background: var(--tint);
  color: var(--tint-ink);
}

.devtools-body {
  display: grid;
  grid-template-columns: 228px minmax(0, 1fr);
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.devtools-sidebar {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  background: var(--panel);
  border-right: 1px solid var(--line);
  min-height: 0;
}

.tool-list {
  display: grid;
  gap: 4px;
}

.tool-item {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 2px;
  width: 100%;
  padding: 8px 10px;
  border-radius: var(--r);
  border: 1px solid transparent;
  text-align: left;
  transition:
    background var(--fast),
    border-color var(--fast);
}

.tool-item:hover {
  background: var(--sunken);
}

.tool-item.active {
  background: var(--tint);
  color: var(--tint-ink);
  border-color: var(--action);
}

.tool-head {
  display: flex;
  align-items: center;
  gap: 6px;
  font-weight: 550;
  font-size: 13px;
}

.tool-cat {
  font-size: 11.5px;
  color: var(--muted);
}

.empty-search {
  font-size: 12.5px;
  padding: 8px 4px;
}

.devtools-main {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 14px 16px;
  min-height: 0;
  min-width: 0;
}

.tool-topbar {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--line);
}

.topbar-info {
  gap: 4px;
  min-width: 0;
}

/* Load example and Clear keep their width; the description wraps instead. */
.tool-topbar > .row {
  flex: none;
}

.wrap {
  flex-wrap: wrap;
}

.tight {
  gap: 6px;
}

.privacy-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 9px;
  border-radius: 999px;
  font-size: 12px;
  font-weight: 600;
}

.privacy-badge.warn {
  background: var(--warn-tint);
  color: var(--warn);
}

.privacy-badge.danger {
  background: var(--danger-tint);
  color: var(--danger);
}

.workspace-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px;
  flex: 1;
  min-height: 0;
}

.pane {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border-radius: var(--r);
  background: var(--panel);
  border: 1px solid var(--line);
  min-width: 0;
  min-height: 0;
}

.pill {
  min-height: 28px;
  padding: 0 10px;
  font-size: 12.5px;
}

.code-area,
.code-line {
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 12.5px;
}

/* A picture and its buttons need their room; the panes scroll rather than run under the bar below. */
.codes {
  grid-auto-rows: minmax(max-content, 1fr);
}

.flags-field {
  width: 72px;
  flex: none;
}

.check-row {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-size: 13px;
}

.preview-box {
  flex: 1;
  margin: 0;
  padding: 10px;
  border-radius: var(--r-s);
  background: var(--sunken);
  border: 1px solid var(--line);
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 12.5px;
  line-height: 1.45;
  white-space: pre-wrap;
  word-break: break-word;
  overflow: auto;
  min-height: 120px;
}

.contrast-swatch {
  display: grid;
  gap: 4px;
  padding: 12px;
  border-radius: var(--r-s);
  border: 1px solid var(--line);
}

.gradient-swatch {
  height: 76px;
  border-radius: var(--r-s);
  border: 1px solid var(--line);
}

.action-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
  flex: none;
}

@media (max-width: 920px) {
  .devtools-body {
    grid-template-columns: 196px minmax(0, 1fr);
  }
  .workspace-grid {
    grid-template-columns: 1fr;
  }
}
</style>
