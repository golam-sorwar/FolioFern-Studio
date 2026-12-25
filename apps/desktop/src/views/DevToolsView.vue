<script setup lang="ts">
/** Hideable offline Developer Tools workspace (U01–U08) with explicit local copy/save and strict privacy defaults. */
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { asError, call } from '@/lib/bridge';
import EmailSandboxView from '@/views/EmailSandboxView.vue';
import type { IconName } from '@/lib/icons';
import { unsaved } from '@/lib/store';
import { explain } from '@/lib/format';
import { compareJsonSemantic } from '@/lib/exact_json';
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
  htmlCheckReport,
  htmlFacts,
  htmlPreviewDocument,
  htmlTextContent,
  inspectHar,
  invokeDevTool,
  lookRegex,
  maskLogLine,
  readTimestamp,
  sanitizeInertMarkup,
  searchDevTools,
  splitEmailSource,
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
    routeSerial?: number;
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
watch([() => props.initialTool, () => props.routeSerial], ([next]) => {
  selectTool(next);
  if (!filteredTools.value.some((tool) => tool.id === next)) searchQuery.value = '';
  if (isHidden.value) toggleHidden();
});

function toggleHidden() {
  isHidden.value = !isHidden.value;
  emit('update:hidden', isHidden.value);
}

const filteredTools = computed(() => searchDevTools(searchQuery.value));
const tabStop = computed(
  () => filteredTools.value.find((tool) => tool.id === activeToolId.value)?.id ?? filteredTools.value[0]?.id,
);
const activeTool = computed(() => devToolById(activeToolId.value));
const toolIcons: Record<DevToolId, IconName> = {
  structured: 'code',
  codegen: 'code',
  text: 'text',
  utilities: 'sliders',
  'logs-env': 'doc',
  'http-jwt': 'shield',
  design: 'contrast',
  email: 'folder',
  codes: 'grid',
};

function selectTool(id: DevToolId) {
  activeToolId.value = id;
  statusMessage.value = '';
}

function onSidebarKeydown(event: KeyboardEvent, index: number) {
  const list = filteredTools.value;
  if (list.length === 0) return;
  let nextIndex: number | null = null;
  if (event.key === 'ArrowDown' || event.key === 'ArrowRight') nextIndex = (index + 1) % list.length;
  else if (event.key === 'ArrowUp' || event.key === 'ArrowLeft') nextIndex = (index - 1 + list.length) % list.length;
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
  const compared = compareJsonSemantic(u01Input.value, u01Secondary.value || '{}');
  if (!compared.ok) {
    const label = compared.side === 'left' ? 'Left input' : 'Right input';
    return { text: '', error: `${label}: ${compared.error}`, note: '' };
  }
  const note = repeatNote(compared.leftRepeated, compared.rightRepeated);
  if (compared.equal) {
    return { text: 'No differences.', error: '', note };
  }
  const diff: string[] = [];
  for (const item of compared.diffs) {
    const path = item.path || '/';
    if (item.kind === 'added') {
      diff.push(`+ ${path}: ${item.right}`);
    } else if (item.kind === 'removed') {
      diff.push(`- ${path}: ${item.left}`);
    } else {
      diff.push(`- ${path}: ${item.left}`);
      diff.push(`+ ${path}: ${item.right}`);
    }
  }
  return { text: diff.join('\n'), error: '', note };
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
onBeforeUnmount(() => {
  stopSearch();
  u07Resize?.disconnect();
});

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
  const filtered = u05LogFilter.value === 'ALL' ? lines : lines.filter((line) => line.toUpperCase().includes(u05LogFilter.value));
  return u05RevealSecrets.value ? filtered : filtered.map((line) => maskLogLine(line));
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
const u07Mode = ref<'contrast' | 'gradient' | 'units' | 'html-render'>('contrast');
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
const u07Email = computed(() => splitEmailSource(u07MarkupInput.value));
const u07InertResult = computed(() => sanitizeInertMarkup(u07Email.value.body));
const u07Dark = ref(false);
const u07Images = ref(false);
const u07PreviewDocument = computed(() => {
  let html = u07InertResult.value.html;
  if (!u07Images.value) {
    html = html.replace(
      /<img\b[^>]*>/gi,
      '<span style="display:inline-block;padding:3px 7px;border:1px dashed #999;border-radius:4px;font-size:12px;color:#666">[Image hidden]</span>',
    );
  }
  let doc = htmlPreviewDocument(html);
  const style = `<style>html,body{margin:0;padding:12px;font-family:system-ui,-apple-system,"Segoe UI",sans-serif;line-height:1.5;box-sizing:border-box}img{max-width:100%;height:auto}${
    u07Dark.value
      ? 'html{color-scheme:dark;background:#111;color:#eee}body{background:#111;color:#eee}a{color:#8ab4f8}'
      : 'html{color-scheme:light;background:#fff;color:#111}body{background:#fff;color:#111}'
  }</style>`;
  return doc.replace(/(<head\b[^>]*>)/i, `$1${style}`);
});
const u07HtmlView = ref<'preview' | 'text' | 'source' | 'check' | 'tech'>('preview');
const u07HtmlTabs = [
  { id: 'preview', label: 'Preview' },
  { id: 'text', label: 'Text' },
  { id: 'source', label: 'HTML Source' },
  { id: 'check', label: 'HTML Check' },
  { id: 'tech', label: 'Tech Info' },
] as const;
const u07Devices = [
  { id: 'mobile', label: 'Mobile', width: 375 },
  { id: 'tablet', label: 'Tablet', width: 768 },
  { id: 'desktop', label: 'Desktop', width: 1024 },
] as const;
const u07PreviewWidth = ref(1024);
const u07SecondWidth = ref(375);
const u07Zoom = ref(100);
const u07Compare = ref(false);
const u07Stage = ref<HTMLElement | null>(null);
const u07StageW = ref(560);
const u07StageH = ref(320);
let u07Resize: ResizeObserver | null = null;
watch(u07Stage, (el) => {
  u07Resize?.disconnect();
  u07Resize = null;
  if (!el) return;
  const measure = () => {
    u07StageW.value = Math.max(240, el.clientWidth);
    u07StageH.value = Math.max(180, el.clientHeight);
  };
  measure();
  if (typeof ResizeObserver !== 'undefined') {
    u07Resize = new ResizeObserver(measure);
    u07Resize.observe(el);
  }
});
const safePreviewWidth = (w: number) =>
  Number.isFinite(Number(w)) ? Math.min(2000, Math.max(200, Math.round(Number(w)))) : 1024;
const u07PreviewPx = computed(() => safePreviewWidth(u07PreviewWidth.value));
const u07SecondPx = computed(() => safePreviewWidth(u07SecondWidth.value));
const u07Scale = (width: number, columns: number) => {
  const available = Math.max(160, (u07StageW.value - 12 * (columns + 1)) / columns);
  return Math.max(0.15, Math.min(available / width, Math.max(0.2, u07Zoom.value / 100)));
};
const u07FrameHeight = (scale: number) => Math.max(160, u07StageH.value / scale);
const u07HtmlText = computed(() => htmlTextContent(u07InertResult.value.html));
const u07CheckReport = computed(() => htmlCheckReport(u07Email.value.body));
const u07Facts = computed(() => htmlFacts(u07Email.value.body, u07InertResult.value.html));
const u07FactRows = computed(() => {
  const f = u07Facts.value;
  return [
    { label: 'Characters typed', value: f.characters.toLocaleString('en-US') },
    { label: 'Sanitized characters', value: f.sanitizedCharacters.toLocaleString('en-US') },
    { label: 'Visible text characters', value: f.textCharacters.toLocaleString('en-US') },
    { label: 'Title', value: f.title || 'None' },
    { label: 'Language', value: f.language || 'Not set' },
    { label: 'Headings', value: String(f.headings) },
    { label: 'Links', value: String(f.links) },
    { label: 'Pictures', value: `${f.images} (${f.imagesWithoutAlt} without alt text)` },
    { label: 'Forms', value: String(f.forms) },
    { label: 'Tables', value: String(f.tables) },
    { label: 'Style blocks and attributes', value: String(f.styles) },
  ];
});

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
    case 'email':
      return '';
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
      u07Mode.value = 'html-render';
      u07HtmlView.value = 'preview';
      u07MarkupInput.value = ex.input;
      break;
    case 'codes':
      u08Mode.value = 'ean13';
      u08EanInput.value = ex.input;
      break;
    case 'email':
      statusMessage.value = 'Use Connection setup to configure a project or send a sample email.';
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
    case 'email':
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
      <div class="row wrap">
        <h1>Developer Tools</h1>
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
            placeholder="Search tools…"
            data-testid="devtools-search-input"
          />
        </div>

        <span class="sidebar-label">Tools · {{ filteredTools.length }}</span>
        <nav class="tool-list" role="tablist" aria-orientation="vertical" aria-label="Developer tools">
          <button
            v-for="(tool, index) in filteredTools"
            :id="`devtool-tab-${tool.id}`"
            :key="tool.id"
            type="button"
            role="tab"
            :aria-selected="activeToolId === tool.id"
            aria-controls="devtool-panel"
            :tabindex="tabStop === tool.id ? 0 : -1"
            class="tool-item"
            :class="{ active: activeToolId === tool.id }"
            :data-testid="`tool-tab-${tool.id}`"
            @click="selectTool(tool.id)"
            @keydown="onSidebarKeydown($event, index)"
          >
            <span class="tool-icon"><AppIcon :name="toolIcons[tool.id]" :size="17" /></span>
            <span class="tool-text">
              <span class="tool-title">{{ tool.title }}</span>
              <span class="tool-cat">{{ tool.category }}</span>
            </span>
            <span class="tool-code">{{ tool.code }}</span>
          </button>
        </nav>

        <p v-if="filteredTools.length === 0" class="muted empty-search" role="status">
          No matching tool. Clear the filter to show all 9 tools.
        </p>
      </aside>

      <div
        id="devtool-panel"
        class="devtools-main"
        :class="{ 'mail-main': activeTool.id === 'email' }"
        role="tabpanel"
        aria-labelledby="devtool-title"
      >
        <div class="tool-topbar fit-760">
          <div class="stack topbar-info">
            <div class="row wrap">
              <h2 id="devtool-title">{{ activeTool.title }}</h2>
              <span class="chip subtle">{{ activeTool.code }}</span>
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
              <span v-if="activeTool.id === 'email'" class="privacy-badge warn" data-testid="email-privacy-badge">
                Local only — never delivers
              </span>
            </div>
            <p class="hint">{{ activeTool.summary }}</p>
          </div>
          <div v-if="activeTool.id !== 'email'" class="row">
            <button
              type="button"
              class="btn"
              aria-label="Load example"
              title="Load example"
              data-testid="load-example-btn"
              @click="loadExampleForActiveTool"
            >
              <AppIcon name="doc" :size="16" /><span class="bar-word">Load example</span>
            </button>
            <button type="button" class="btn quiet" aria-label="Clear" title="Clear" @click="clearActiveTool">
              <AppIcon name="trash" :size="16" /><span class="bar-word">Clear</span>
            </button>
          </div>
        </div>

        <EmailSandboxView v-if="activeTool.id === 'email'" />
        <template v-else>
          <div v-if="activeToolId === 'structured'" class="option-bar" role="group" aria-label="JSON mode">
            <button type="button" class="option-tab" :aria-pressed="u01Mode === 'format'" @click="u01Mode = 'format'">
              Format
            </button>
            <button type="button" class="option-tab" :aria-pressed="u01Mode === 'minify'" @click="u01Mode = 'minify'">
              Minify
            </button>
            <button type="button" class="option-tab" :aria-pressed="u01Mode === 'compare'" @click="u01Mode = 'compare'">
              Compare
            </button>
          </div>
          <div v-else-if="activeToolId === 'codegen'" class="option-bar" role="group" aria-label="Generated language">
            <button type="button" class="option-tab" :aria-pressed="u02Target === 'typescript'" @click="u02Target = 'typescript'">
              TypeScript
            </button>
            <button type="button" class="option-tab" :aria-pressed="u02Target === 'dart'" @click="u02Target = 'dart'">
              Dart
            </button>
            <button type="button" class="option-tab" :aria-pressed="u02Target === 'php'" @click="u02Target = 'php'">PHP</button>
            <button type="button" class="option-tab" :aria-pressed="u02Target === 'sql'" @click="u02Target = 'sql'">
              SQL INSERT
            </button>
          </div>
          <div v-else-if="activeToolId === 'utilities'" class="option-bar" role="group" aria-label="Utility">
            <button type="button" class="option-tab" :aria-pressed="u04Mode === 'regex'" @click="u04Mode = 'regex'">Regex</button>
            <button type="button" class="option-tab" :aria-pressed="u04Mode === 'uuid'" @click="u04Mode = 'uuid'">UUID v4</button>
            <button type="button" class="option-tab" :aria-pressed="u04Mode === 'timestamp'" @click="u04Mode = 'timestamp'">
              Unix Time
            </button>
            <button type="button" class="option-tab" :aria-pressed="u04Mode === 'cron'" @click="u04Mode = 'cron'">Cron</button>
          </div>
          <div v-else-if="activeToolId === 'logs-env'" class="option-bar" role="group" aria-label="Logs or environment">
            <button type="button" class="option-tab" :aria-pressed="u05Mode === 'env-compare'" @click="u05Mode = 'env-compare'">
              .env Compare
            </button>
            <button type="button" class="option-tab" :aria-pressed="u05Mode === 'logs'" @click="u05Mode = 'logs'">
              Log Filter
            </button>
          </div>
          <div v-else-if="activeToolId === 'http-jwt'" class="option-bar" role="group" aria-label="Inspection type">
            <button
              type="button"
              class="option-tab"
              :aria-pressed="u06Mode === 'jwt'"
              data-testid="u06-mode-jwt"
              @click="u06Mode = 'jwt'"
            >
              JWT Decoder
            </button>
            <button
              type="button"
              class="option-tab"
              :aria-pressed="u06Mode === 'har'"
              data-testid="u06-mode-har"
              @click="u06Mode = 'har'"
            >
              HAR Inspector
            </button>
          </div>
          <div v-else-if="activeToolId === 'design'" class="option-stack">
            <div class="option-bar" role="group" aria-label="Design or web helper">
              <button type="button" class="option-tab" :aria-pressed="u07Mode === 'contrast'" @click="u07Mode = 'contrast'">
                WCAG Contrast
              </button>
              <button type="button" class="option-tab" :aria-pressed="u07Mode === 'gradient'" @click="u07Mode = 'gradient'">
                Gradient
              </button>
              <button type="button" class="option-tab" :aria-pressed="u07Mode === 'units'" @click="u07Mode = 'units'">
                CSS Units
              </button>
              <button
                type="button"
                class="option-tab"
                :aria-pressed="u07Mode === 'html-render'"
                data-testid="u07-mode-html-render"
                @click="((u07Mode = 'html-render'), (u07HtmlView = 'preview'))"
              >
                HTML Preview
              </button>
            </div>
            <div v-if="u07Mode === 'html-render'" class="option-bar secondary" role="group" aria-label="HTML preview view">
              <button
                v-for="tab in u07HtmlTabs"
                :key="tab.id"
                type="button"
                class="option-tab"
                :aria-pressed="u07HtmlView === tab.id"
                :data-testid="`u07-html-tab-${tab.id}`"
                @click="u07HtmlView = tab.id"
              >
                {{ tab.label
                }}<span v-if="tab.id === 'check' && u07CheckReport.warnings" class="tab-count">{{
                  u07CheckReport.warnings
                }}</span>
              </button>
            </div>
          </div>
          <div v-else-if="activeToolId === 'codes'" class="option-bar" role="group" aria-label="Code type">
            <button type="button" class="option-tab" :aria-pressed="u08Mode === 'ean13'" @click="u08Mode = 'ean13'">
              EAN-13
            </button>
            <button type="button" class="option-tab" :aria-pressed="u08Mode === 'code128'" @click="u08Mode = 'code128'">
              Code 128
            </button>
            <button type="button" class="option-tab" :aria-pressed="u08Mode === 'wifi'" @click="u08Mode = 'wifi'">Wi-Fi</button>
            <button type="button" class="option-tab" :aria-pressed="u08Mode === 'vcard'" @click="u08Mode = 'vcard'">vCard</button>
            <button type="button" class="option-tab" :aria-pressed="u08Mode === 'url'" @click="u08Mode = 'url'">
              Link or text
            </button>
          </div>

          <!-- ─────────────── U01: Structured Data ─────────────── -->
          <div v-if="activeToolId === 'structured'" class="workspace-grid">
            <div class="pane">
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
              <pre class="preview-box selectable" data-testid="preview-output">{{
                u03Preview.text || 'Output appears here.'
              }}</pre>
            </div>
          </div>

          <!-- ─────────────── U04: Utilities ─────────────── -->
          <div v-else-if="activeToolId === 'utilities'" class="workspace-grid">
            <div class="pane">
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
              <label class="check-row">
                <input v-model="u05RevealSecrets" type="checkbox" data-testid="env-reveal-checkbox" />
                <span>Reveal secret values (masked by default)</span>
              </label>
              <template v-if="u05Mode === 'env-compare'">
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
                <label class="label" for="u07-markup">HTML snippet</label>
                <textarea
                  id="u07-markup"
                  v-model="u07MarkupInput"
                  class="input code-area selectable grow-area"
                  placeholder="Paste HTML or an email source with headers…"
                />
              </template>
            </div>

            <div class="pane" :class="{ 'preview-pane': u07Mode === 'html-render' && u07HtmlView === 'preview' }">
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
              <template v-else-if="u07Mode === 'html-render'">
                <template v-if="u07HtmlView === 'preview'">
                  <div class="preview-toolbar">
                    <div class="row wrap" role="group" aria-label="Preview width">
                      <button
                        v-for="device in u07Devices"
                        :key="device.id"
                        type="button"
                        class="btn pill"
                        :aria-pressed="u07PreviewPx === device.width && !u07Compare"
                        :data-testid="`u07-device-${device.id}`"
                        @click="((u07PreviewWidth = device.width), (u07Compare = false))"
                      >
                        {{ device.label }}
                      </button>
                      <label class="field-inline">
                        <span class="label">Width</span>
                        <input
                          v-model.number="u07PreviewWidth"
                          class="input width-input"
                          type="number"
                          min="200"
                          max="2000"
                          aria-label="Preview width in pixels"
                        />
                      </label>
                    </div>
                    <div class="row wrap">
                      <label class="check-row"><input v-model="u07Dark" type="checkbox" /><span>Dark</span></label>
                      <label class="check-row"><input v-model="u07Images" type="checkbox" /><span>Images</span></label>
                      <label class="check-row"><input v-model="u07Compare" type="checkbox" /><span>Compare widths</span></label>
                      <label class="field-inline">
                        <span class="label">Zoom</span>
                        <input v-model.number="u07Zoom" type="range" min="50" max="150" step="10" aria-label="Preview zoom" />
                        <span class="hint">{{ u07Zoom }}%</span>
                      </label>
                      <label v-if="u07Compare" class="field-inline">
                        <span class="label">Second</span>
                        <input
                          v-model.number="u07SecondWidth"
                          class="input width-input"
                          type="number"
                          min="200"
                          max="2000"
                          aria-label="Second preview width"
                        />
                      </label>
                    </div>
                  </div>
                  <div ref="u07Stage" class="preview-stage-fill" data-testid="html-preview-stage">
                    <template v-if="!u07Compare">
                      <div
                        class="frame-fit"
                        :style="{
                          width: u07PreviewPx * u07Scale(u07PreviewPx, 1) + 'px',
                          height: '100%',
                        }"
                      >
                        <iframe
                          class="mail-frame"
                          data-testid="html-preview"
                          title="Rendered HTML preview"
                          sandbox=""
                          :style="{
                            width: u07PreviewPx + 'px',
                            height: u07FrameHeight(u07Scale(u07PreviewPx, 1)) + 'px',
                            transform: `scale(${u07Scale(u07PreviewPx, 1)})`,
                          }"
                          :srcdoc="u07PreviewDocument"
                        />
                      </div>
                    </template>
                    <div v-else class="preview-compare-fill">
                      <div v-for="w in [u07PreviewPx, u07SecondPx]" :key="w" class="compare-fit">
                        <span class="hint">{{ w }} px</span>
                        <div
                          class="frame-fit"
                          :style="{
                            width: w * u07Scale(w, 2) + 'px',
                            height: '100%',
                          }"
                        >
                          <iframe
                            class="mail-frame"
                            title="Email HTML preview comparison"
                            sandbox=""
                            :style="{
                              width: w + 'px',
                              height: u07FrameHeight(u07Scale(w, 2)) + 'px',
                              transform: `scale(${u07Scale(w, 2)})`,
                            }"
                            :srcdoc="u07PreviewDocument"
                          />
                        </div>
                      </div>
                    </div>
                  </div>
                  <p class="hint preview-note" data-testid="inert-strip-stats">
                    Scripts and remote resources blocked. Local preview only, not an email-client test.
                  </p>
                </template>
                <pre v-else-if="u07HtmlView === 'text'" class="preview-box selectable" data-testid="u07-html-text">{{
                  u07HtmlText || 'No visible text found.'
                }}</pre>
                <pre v-else-if="u07HtmlView === 'source'" class="preview-box selectable" data-testid="u07-html-source">{{
                  u07InertResult.html || 'No sanitized HTML yet.'
                }}</pre>
                <template v-else-if="u07HtmlView === 'check'">
                  <div class="check-summary">
                    <div class="check-score">
                      <strong>{{ u07CheckReport.score }}%</strong>
                      <span class="hint">local check score</span>
                    </div>
                    <div>
                      <div class="score-track" aria-hidden="true">
                        <span :style="{ width: u07CheckReport.score + '%' }" />
                      </div>
                      <p class="hint">Local checks only. Client support percentages need testing in those clients.</p>
                    </div>
                  </div>
                  <ul class="html-findings" data-testid="u07-html-check">
                    <li v-for="(item, i) in u07CheckReport.issues" :key="i">{{ item }}</li>
                  </ul>
                  <table v-if="u07CheckReport.features.length" class="data-table" data-testid="u07-html-features">
                    <thead>
                      <tr>
                        <th>Feature</th>
                        <th>Lines</th>
                        <th>Note</th>
                      </tr>
                    </thead>
                    <tbody>
                      <tr v-for="feature in u07CheckReport.features" :key="feature.name">
                        <td>
                          {{ feature.name }}
                          <span class="tag" :class="feature.status">{{ feature.status }}</span>
                        </td>
                        <td>{{ feature.lines.join(', ') }}</td>
                        <td>{{ feature.detail }}</td>
                      </tr>
                    </tbody>
                  </table>
                </template>
                <template v-else>
                  <div class="tech-card">
                    <h4>Document Info</h4>
                    <dl class="html-facts" data-testid="u07-html-tech">
                      <template v-for="row in u07FactRows" :key="row.label">
                        <dt>{{ row.label }}</dt>
                        <dd>{{ row.value }}</dd>
                      </template>
                    </dl>
                  </div>
                  <div class="tech-card" data-testid="u07-html-headers">
                    <h4>Email Headers</h4>
                    <table v-if="u07Email.headers.length" class="data-table">
                      <thead>
                        <tr>
                          <th>Name</th>
                          <th>Value</th>
                        </tr>
                      </thead>
                      <tbody>
                        <tr v-for="header in u07Email.headers" :key="header.name">
                          <td>{{ header.name }}</td>
                          <td>{{ header.value }}</td>
                        </tr>
                      </tbody>
                    </table>
                    <p v-else class="hint">
                      No email headers found. Paste an email source with headers above the blank line to read them.
                    </p>
                  </div>
                  <div class="tech-card" data-testid="u07-html-smtp">
                    <h4>SMTP Transaction Info</h4>
                    <p class="hint">
                      The SMTP envelope is only in the mail server's transaction log, not in the HTML or message headers.
                    </p>
                    <table class="data-table">
                      <thead>
                        <tr>
                          <th>Name</th>
                          <th>Value</th>
                        </tr>
                      </thead>
                      <tbody>
                        <tr>
                          <td>MAIL FROM</td>
                          <td>Not in the message</td>
                        </tr>
                        <tr>
                          <td>RCPT TO</td>
                          <td>Not in the message</td>
                        </tr>
                      </tbody>
                    </table>
                  </div>
                </template>
              </template>
              <template v-else>
                <pre class="preview-box selectable" data-testid="preview-output">{{
                  u07PreviewText || 'Adjust inputs or load an example.'
                }}</pre>
              </template>
            </div>
          </div>

          <!-- ─────────────── U08: QR & Barcodes ─────────────── -->
          <div v-else class="workspace-grid codes scroll">
            <div class="pane">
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
                  <input
                    id="u08-url"
                    v-model="u08UrlPlain"
                    class="input code-line"
                    type="text"
                    placeholder="https://example.com"
                  />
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
        </template>
      </div>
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
  overflow: auto;
  background: var(--canvas);
  color: var(--ink);
}

.mail-main > .tool-topbar {
  flex: none;
}

.mail-main > .email-sandbox {
  flex: 1 0 auto;
  height: auto;
  min-height: 320px;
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
  gap: 8px;
  padding: 12px;
  background: var(--panel);
  border-right: 1px solid var(--line);
  min-height: 0;
}

.sidebar-label {
  padding: 2px 2px 0;
  color: var(--muted);
  font-size: 11px;
  font-weight: 650;
  letter-spacing: 0.05em;
  text-transform: uppercase;
}

.tool-list {
  display: grid;
  gap: 4px;
}

.tool-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 6px 8px;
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

.tool-icon {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  flex: none;
  border-radius: 8px;
  background: var(--sunken);
  color: var(--muted);
}

.tool-item.active .tool-icon {
  background: var(--panel);
  color: var(--action);
}

.tool-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  flex: 1;
}

.tool-title {
  font-size: 13px;
  line-height: 1.2;
}

.tool-cat {
  font-size: 11px;
  color: var(--muted);
}

.tool-code {
  flex: none;
  font-size: 12px;
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}

.empty-search {
  font-size: 12.5px;
  padding: 8px 4px;
}

.devtools-main {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px 16px;
  min-height: 0;
  min-width: 0;
  overflow: auto;
}

.tool-topbar {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px 12px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--line);
  flex: none;
}

.stack.topbar-info {
  flex: 1 1 280px;
}

.chip.subtle {
  background: var(--sunken);
  color: var(--muted);
}

.option-stack {
  display: grid;
  gap: 6px;
  flex: none;
}

.option-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 3px;
  padding: 4px;
  border-radius: var(--r);
  border: 1px solid var(--line);
  background: var(--sunken);
  flex: none;
}

.option-bar.secondary {
  padding: 3px 4px;
  background: transparent;
  border-style: dashed;
}

.option-tab {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-height: 30px;
  padding: 0 11px;
  border-radius: 7px;
  border: 1px solid transparent;
  color: var(--muted);
  font-size: 12.5px;
  white-space: nowrap;
}

.option-tab:hover {
  color: var(--ink);
  background: color-mix(in srgb, var(--panel) 65%, transparent);
}

.option-tab[aria-pressed='true'] {
  background: var(--raised);
  color: var(--ink);
  border-color: var(--line);
  box-shadow: var(--shadow-1);
}

[data-theme='contrast'] .option-tab[aria-pressed='true'] {
  background: #000;
  color: #fff;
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
  grid-auto-rows: minmax(0, 1fr);
  gap: 12px;
  flex: 1;
  min-height: 210px;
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
  overflow: auto;
}

.preview-pane {
  overflow: hidden;
}

.grow-area {
  flex: 1;
  min-height: 130px;
  resize: none;
}

.field-inline {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
}

.width-input {
  width: 72px;
}

.check-row {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 12.5px;
}

.preview-toolbar {
  display: grid;
  gap: 5px;
  flex: none;
}

.preview-stage-fill {
  flex: 1;
  min-height: 0;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  overflow: hidden;
  padding: 8px;
  border-radius: var(--r);
  border: 1px solid var(--line);
  background: var(--sunken);
}

.frame-fit {
  overflow: hidden;
  flex: none;
  max-width: 100%;
}

.mail-frame {
  display: block;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: #fff;
  transform-origin: top left;
}

.preview-compare-fill {
  display: flex;
  gap: 12px;
  width: 100%;
  height: 100%;
  min-height: 0;
}

.compare-fit {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  justify-items: center;
  gap: 4px;
}

.preview-note {
  flex: none;
  margin: 0;
  font-size: 11.5px;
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

.html-findings {
  margin: 0;
  padding: 10px 10px 10px 24px;
  border-radius: var(--r-s);
  border: 1px solid var(--line);
  background: var(--sunken);
  display: grid;
  gap: 6px;
  font-size: 13px;
}

.html-facts {
  margin: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 2fr);
  gap: 6px 12px;
  font-size: 13px;
}

.html-facts dt {
  color: var(--muted);
}

.html-facts dd {
  margin: 0;
  overflow-wrap: anywhere;
}

.tab-count {
  display: inline-block;
  margin-left: 5px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--danger);
  color: var(--panel);
  font-size: 11px;
  line-height: 16px;
}

.data-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}

.data-table th,
.data-table td {
  padding: 6px 8px;
  border-bottom: 1px solid var(--line);
  text-align: left;
  vertical-align: top;
  overflow-wrap: anywhere;
}

.data-table th {
  color: var(--muted);
  font-weight: 600;
}

.data-table tr:last-child td {
  border-bottom: 0;
}

.tag {
  display: inline-block;
  margin-left: 4px;
  padding: 0 5px;
  border-radius: 999px;
  font-size: 10.5px;
  background: var(--sunken);
  color: var(--muted);
}

.tag.blocked {
  background: var(--danger-tint);
  color: var(--danger);
}

.tag.review {
  background: var(--warn-tint);
  color: var(--warn);
}

.tech-card {
  display: grid;
  gap: 8px;
  padding: 10px;
  border-radius: var(--r-s);
  border: 1px solid var(--line);
  background: var(--panel);
}

.tech-card h4 {
  margin: 0;
  font-size: 13.5px;
}

.check-summary,
.spam-summary {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px;
  border-radius: var(--r-s);
  border: 1px solid var(--line);
  background: var(--panel);
}

.check-score,
.spam-gauge {
  display: grid;
  justify-items: center;
  min-width: 64px;
  font-size: 11px;
}

.check-score strong {
  font-size: 22px;
  line-height: 1.1;
}

.spam-gauge strong {
  font-size: 26px;
  line-height: 1.1;
}

.score-track {
  height: 6px;
  border-radius: 999px;
  background: var(--sunken);
  overflow: hidden;
  margin-bottom: 4px;
}

.score-track span {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: var(--action);
}

.check-summary > div:last-child,
.spam-summary > div:last-child {
  flex: 1;
  min-width: 0;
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

@media (max-width: 1250px) {
  .devtools-body {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(200px, 1fr);
    overflow: auto;
  }
  .devtools-sidebar {
    flex-direction: row;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 10px;
    padding: 8px 12px;
    border-right: 0;
    border-bottom: 1px solid var(--line);
    min-height: 96px;
    max-height: 34vh;
    overflow-y: auto;
  }
  .sidebar-search {
    flex: 1 1 190px;
    max-width: 260px;
  }
  .sidebar-label {
    display: none;
  }
  .tool-list {
    display: flex;
    flex-wrap: wrap;
    flex: 1 1 480px;
    gap: 4px;
  }
  .tool-item {
    width: auto;
    flex: 0 1 auto;
    padding: 5px 8px;
  }
  .tool-item .tool-cat,
  .tool-item .tool-code {
    display: none;
  }
  .tool-icon {
    width: 22px;
    height: 22px;
  }
}

@media (max-width: 920px) {
  .header-note {
    display: none;
  }
  .devtools-main {
    padding: 10px 12px;
  }
  .workspace-grid {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: repeat(2, minmax(0, 1fr));
    min-height: 432px;
  }
  .codes {
    grid-template-rows: auto minmax(0, 1fr);
  }
  .action-bar {
    flex-wrap: wrap;
  }
}

@media (max-width: 680px) {
  .devtools-sidebar {
    max-height: 40vh;
  }
  .sidebar-search {
    max-width: none;
    flex-basis: 100%;
  }
  .tool-list {
    flex-basis: 100%;
  }
  .tool-title {
    font-size: 12px;
  }
}
</style>
